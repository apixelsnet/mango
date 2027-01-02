//! How extensions reach their sites.
//!
//! Every request an extension makes comes through here: to public addresses only, or to the
//! source's own server where that is at home; through the proxy where the owner set one. An
//! answer that is a check, such as Cloudflare's, is told apart from the site's own, and its
//! address is kept: a web view opens that very address, since a site's front page is often
//! not checked. The cookies of a passed check come back here.

use super::{former, Problem};
use crate::net::names_this_network;
use mango_ext_runtime::{
    host::{Host, Request, Response},
    net::{Cause, Failure, Net, Settings},
    Cookie, Cookies, Source,
};
use reqwest::Url;
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime},
};

pub const CHECK_SAYS: &str = "This site requires verification (Cloudflare). Open the web view to complete it.";
pub const BANNED_SAYS: &str = "This site blocks requests from this server (Cloudflare). The web view cannot resolve this; a proxy may restore access.";
pub const STILL_BANNED_SAYS: &str = "This site blocks this source’s requests (Cloudflare), even after verification. The web view cannot resolve this.";
/// What a solver could not do. Like the texts above, they reach the reader as they are.
pub const UNSEEN_SAYS: &str = "The site's Cloudflare check stopped this request, but the solver was not shown one, so it could not help.";
pub const UNSOLVED_SAYS: &str = "The site's Cloudflare check stopped this request and the solver could not get past it. The site may be blocking this server.";
const AT_HOME: &str = "that address is on this machine or its network";

/// The cookie Cloudflare gives for a passed check. It holds for one address and one browser.
const CLEARANCE: &str = "cf_clearance";
/// How long the address a check stopped is the one a web view opens. After it, the site's front page is.
const CHECKED_FOR: Duration = Duration::from_secs(6 * 3600);
/// How long a site may say nothing.
const SILENCE: Duration = Duration::from_secs(30);
/// The largest answer read, in bytes. The core reads no larger picture either.
const LONGEST: u64 = 64 << 20;
/// How much of a page is looked at to see whether it is a check.
const PEEK: usize = 64 << 10;

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a site answered in place of what was asked.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Barrier {
    /// A check a person can pass in a browser.
    Check,
    /// This server, or what the source asks, is turned away; there is nothing to pass.
    Banned,
}

/// Reads the start of an answer Cloudflare gave with an error status. None: it is the site's
/// own answer, passed on by Cloudflare, and the source knows best what it means.
fn barrier(mitigated: Option<&str>, page: &str) -> Option<Barrier> {
    let challenged = mitigated.is_some_and(|said| said.eq_ignore_ascii_case("challenge"));
    if challenged || page.contains("_cf_chl_opt") || page.contains("/cdn-cgi/challenge-platform/h/") {
        return Some(Barrier::Check);
    }
    let refused = page.contains("cf-error-details") || page.contains("Attention Required! | Cloudflare") || error_number(page, "error code: ").is_some();
    refused.then_some(Barrier::Banned)
}

/// The number of Cloudflare's refusal after `before`: 1 and three more digits.
fn error_number<'a>(page: &'a str, before: &str) -> Option<&'a str> {
    page.match_indices(before).find_map(|(at, _)| {
        let number = page.get(at + before.len()..at + before.len() + 4)?;
        (number.starts_with('1') && number.bytes().all(|b| b.is_ascii_digit())).then_some(number)
    })
}

/// What Cloudflare's page says of a refusal: its number where it has one, or else its headline.
fn refusal(page: &str) -> String {
    if let Some(number) = error_number(page, "error code: ").or_else(|| error_number(page, "cf-error-code\">")) {
        return format!("error {number}");
    }
    let title = page.split_once("<title>").and_then(|(_, rest)| rest.split('<').next()).unwrap_or_default().trim();
    match title {
        "" => "no reason given".into(),
        title => title.chars().take(80).collect(),
    }
}

/// The part of a host name that is one site: `example.org` of `api.example.org`. Countries
/// that sell names below a second word of their own, such as `co.uk`, keep three parts.
fn site(host: &str) -> String {
    const SHARED: [&str; 22] =
        ["ac", "art", "biz", "blog", "co", "com", "edu", "go", "gob", "gov", "id", "info", "mil", "ne", "net", "nom", "or", "org", "sch", "web", "my", "name"];
    let host = host.trim_start_matches('.').trim_end_matches('.').to_ascii_lowercase();
    if host.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_ok() {
        return host;
    }
    let parts: Vec<&str> = host.split('.').collect();
    let country = parts.last().is_some_and(|last| last.len() == 2);
    let shared = country && parts.len() > 2 && SHARED.contains(&parts[parts.len() - 2]);
    parts[parts.len().saturating_sub(if shared { 3 } else { 2 })..].join(".")
}

fn host_of(url: &Url) -> String {
    url.host_str().unwrap_or_default().trim_matches(['[', ']']).trim_end_matches('.').to_ascii_lowercase()
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

fn set_header(headers: &mut Vec<(String, String)>, name: &str, value: String) {
    headers.retain(|(known, _)| !known.eq_ignore_ascii_case(name));
    headers.push((name.into(), value));
}

/// The seconds a `Retry-After` header names, as a number or as a date.
fn retry_after(header: &str, now: SystemTime) -> Option<u64> {
    let text = header.trim();
    let seconds = match text.parse::<u64>() {
        Ok(seconds) => seconds,
        Err(_) => httpdate::parse_http_date(text).ok()?.duration_since(now).ok()?.as_secs() + 1,
    };
    (seconds > 0).then_some(seconds)
}

/// The proxy the owner set.
struct Through {
    net: Net,
    host: String,
    port: u16,
    /// The sites sent through it, each with its subdomains. Empty: every site.
    sites: Vec<String>,
    /// Hosts that are always reached directly: the proxy itself and the solver.
    direct: Vec<String>,
    signs_in: bool,
}

impl Through {
    fn new(asked: &Wishes) -> Result<Option<Self>, String> {
        if asked.proxy_url.is_empty() {
            return Ok(None);
        }
        let mut url = Url::parse(&asked.proxy_url).map_err(|e| format!("MANGO_HOST_PROXY_URL: {e}"))?;
        let host = host_of(&url);
        let port = url.port_or_known_default().unwrap_or(80);
        let signs_in = !asked.proxy_username.is_empty();
        // Names are looked up by the proxy, which may know some that this machine does not.
        let scheme = match url.scheme() {
            "http" => "http",
            "socks5" => "socks5h",
            _ => return Err("MANGO_HOST_PROXY_URL starts with http:// or socks5://".into()),
        };
        if signs_in {
            if scheme == "http" {
                return Err("MANGO_HOST_PROXY_USERNAME needs a socks5:// proxy".into());
            }
            let kept = url.set_username(&asked.proxy_username).and_then(|()| url.set_password(Some(&asked.proxy_password)));
            kept.map_err(|()| "MANGO_HOST_PROXY_URL cannot carry a name and password")?;
        }
        let address = format!("{scheme}{}", url.as_str().strip_prefix(url.scheme()).unwrap_or_default());
        // What is at home is refused before it gets here: past a proxy, no lookup tells.
        let net = Net::new(Settings { local: true, proxy: Some(address.trim_end_matches('/').into()), longest: LONGEST, ..Settings::default() })?;
        let mut direct = vec![host.clone()];
        direct.extend(Url::parse(&asked.solver_url).ok().map(|url| host_of(&url)));
        Ok(Some(Self { net, host, port, sites: asked.proxy_sites.clone(), direct, signs_in }))
    }

    fn takes(&self, host: &str) -> bool {
        let here = host == "localhost" || host.starts_with("127.") || host == "::1" || self.direct.iter().any(|name| name == host);
        let named = self.sites.is_empty() || self.sites.iter().any(|site| host == site || host.strip_suffix(site.as_str()).is_some_and(|rest| rest.ends_with('.')));
        named && !here
    }

    /// A failure in words that say whether it is the proxy's.
    fn told(&self, failure: Failure) -> String {
        if failure.cause != Cause::Connect {
            return failure.text;
        }
        let (text, at) = (&failure.text, format!("{}:{}", self.host, self.port));
        let has = |words: &str| text.contains(words);
        if has("credentials not accepted") || (self.signs_in && has("authentication")) {
            return format!("The proxy at {at} turned its name and password down");
        }
        if has("authentication") || has("proxy authorization required") {
            return format!("The proxy at {at} wants a name and password");
        }
        // The proxy was there, and could not reach the site.
        if (has("SOCKS error") || has("tunnel error")) && !has("underlying connection") && !has("io error") {
            return failure.text;
        }
        format!("Could not reach the proxy at {at}")
    }
}

/// A browser that checks are handed to.
struct Solver {
    /// Where it is asked.
    url: String,
    timeout: Duration,
}

/// What the core asks of the network. See `HostConfig` and the host's settings.
#[derive(Default)]
pub struct Wishes {
    pub solver_url: String,
    pub solver_secs: u64,
    pub proxy_url: String,
    pub proxy_sites: Vec<String>,
    pub proxy_username: String,
    pub proxy_password: String,
}

/// What all extensions share of the network. One of these for the whole program.
pub struct Way {
    /// To public addresses only.
    far: Net,
    /// To anywhere: for a source's own server, and the solver.
    near: Net,
    through: Option<Through>,
    solver: Option<Solver>,
    /// A check takes a browser, so they are passed one at a time.
    solving: Mutex<()>,
    pub cookies: Cookies,
    /// The last address of each site a check stopped, by [`site`].
    stopped: Mutex<HashMap<String, (String, Instant)>>,
    /// The browser a person passed each site's check in: the clearance holds with its user agent only.
    agents: Mutex<BTreeMap<String, String>>,
    /// The same of the solver. It is asked again after a start.
    solvers: Mutex<HashMap<String, String>>,
    /// The sites that asked for fewer requests and said for how long: when, and the seconds.
    slow: Mutex<HashMap<String, (Instant, u64)>>,
    folder: PathBuf,
    /// The cookies as they were last written down.
    saved: Mutex<Vec<Cookie>>,
}

impl Way {
    /// `former` is the folder of the Java host, whose cookies are taken over once.
    pub fn new(asked: Wishes, folder: &Path, former: Option<&Path>) -> Result<Self, String> {
        let net = |local| Net::new(Settings { local, longest: LONGEST, ..Settings::default() });
        let through = Through::new(&asked)?;
        let solver = (!asked.solver_url.is_empty())
            .then(|| Solver { url: format!("{}/v1", asked.solver_url.trim_end_matches('/')), timeout: Duration::from_secs(asked.solver_secs.max(5)) });
        let way = Self {
            far: net(false)?,
            near: net(true)?,
            through,
            solver,
            solving: Mutex::default(),
            cookies: Cookies::default(),
            stopped: Mutex::default(),
            agents: Mutex::default(),
            solvers: Mutex::default(),
            slow: Mutex::default(),
            folder: folder.to_owned(),
            saved: Mutex::default(),
        };
        way.recall(former);
        Ok(way)
    }

    fn cookie_file(&self) -> PathBuf {
        self.folder.join("cookies.json")
    }

    fn agent_file(&self) -> PathBuf {
        self.folder.join("web-view-agents.json")
    }

    /// Reads what was kept, or takes it over from the Java host the first time.
    fn recall(&self, former: Option<&Path>) {
        match super::read_json::<Vec<Cookie>>(&self.cookie_file()) {
            Some(kept) => {
                kept.into_iter().for_each(|cookie| self.cookies.put(cookie));
                *held(&self.saved) = self.lasting();
            }
            None => {
                for (address, cookie) in former.map(former::cookies).unwrap_or_default() {
                    self.cookies.set(&address, &cookie);
                }
            }
        }
        let agents = super::read_json(&self.agent_file()).or_else(|| super::read_json(&former?.join("web-view-agents.json")));
        *held(&self.agents) = agents.unwrap_or_default();
    }

    /// The cookies that outlive a browser.
    fn lasting(&self) -> Vec<Cookie> {
        self.cookies.all().into_iter().filter(|cookie| cookie.expires.is_some()).collect()
    }

    /// Writes the cookies down when they changed.
    pub fn save(&self) {
        let now = self.lasting();
        let mut saved = held(&self.saved);
        if *saved != now {
            match super::write_json(&self.cookie_file(), &now) {
                Ok(()) => *saved = now,
                Err(why) => eprintln!("the sources' cookies could not be written down: {why}"),
            }
        }
    }

    /// What the site of `home`, or a part of it such as `api.` before its name, asked for since `since`.
    pub fn asked_to_wait(&self, home: &str, since: Instant) -> Option<u64> {
        let host = host_of(&Url::parse(home).ok()?);
        let site = host.strip_prefix("www.").unwrap_or(&host);
        let slow = held(&self.slow);
        let of_it = |name: &str| name.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'));
        slow.iter().find(|(name, (at, _))| *at >= since && of_it(name)).map(|(_, (_, seconds))| *seconds)
    }

    /// The clearance of a passed check is sent with the user agent of the browser it was passed in.
    fn dress(&self, request: &mut Request) {
        if !cleared(request) {
            return;
        }
        let Ok(url) = Url::parse(&request.url) else { return };
        let site = site(&host_of(&url));
        let agent = held(&self.agents).get(&site).cloned().or_else(|| held(&self.solvers).get(&site).cloned());
        if let Some(agent) = agent {
            set_header(&mut request.headers, "User-Agent", agent);
        }
    }

    /// Has the solver pass the check that stopped `request`, and gives what the site answers then.
    fn solve(&self, outside: &Outside, solver: &Solver, mut request: Request) -> Result<Response, String> {
        let _one_at_a_time = held(&self.solving);
        // It may have been passed for another request while this one waited.
        let before = clearance(&request);
        self.wear(&mut request);
        if clearance(&request) != before {
            let answer = outside.send(&request)?;
            if seen(&answer).is_none() {
                return Ok(answer);
            }
        }
        let cookies: Vec<Value> =
            pairs(header(&request.headers, "Cookie").unwrap_or_default()).map(|(name, value)| json!({ "name": name, "value": value })).collect();
        let limit = solver.timeout.min(outside.left());
        let mut ask = json!({ "cmd": "request.get", "url": request.url, "session": "mango", "maxTimeout": limit.as_millis() as u64, "cookies": cookies });
        if request.method.eq_ignore_ascii_case("POST") {
            ask["cmd"] = "request.post".into();
            ask["postData"] = String::from_utf8_lossy(request.body.as_deref().unwrap_or_default()).into();
        }
        let asked = Request {
            url: solver.url.clone(),
            method: "POST".into(),
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: Some(ask.to_string().into_bytes()),
            use_cookie_store: false,
        };
        let answer = self.near.send(&asked, limit + Duration::from_secs(5), limit + Duration::from_secs(5)).map_err(|why| {
            eprintln!("the solver did not answer: {why}");
            UNSOLVED_SAYS
        })?;
        let told: Value = serde_json::from_slice(answer.body.as_deref().unwrap_or_default()).unwrap_or_default();
        let solution = &told["solution"];
        if answer.code != 200 || !solution["status"].as_u64().is_some_and(|code| (200..300).contains(&code)) {
            eprintln!("the solver did not pass a check: HTTP {}, {}", answer.code, told["message"].as_str().unwrap_or("no reason given"));
            return Err(UNSOLVED_SAYS.into());
        }
        let brought: Vec<Cookie> = solution["cookies"].as_array().into_iter().flatten().filter_map(cookie_from).collect();
        let shown = brought.iter().any(|cookie| cookie.name == CLEARANCE);
        let host = Url::parse(&request.url).map(|url| host_of(&url)).unwrap_or_default();
        if let Some(agent) = solution["userAgent"].as_str().filter(|agent| !agent.is_empty() && shown) {
            held(&self.solvers).insert(site(&host), agent.into());
            held(&self.agents).remove(&site(&host));
        }
        brought.into_iter().for_each(|cookie| self.cookies.put(cookie));
        self.wear(&mut request);
        let answer = outside.send(&request)?;
        match seen(&answer) {
            None => Ok(answer),
            Some(_) if shown => Err(UNSOLVED_SAYS.into()),
            Some(_) => Err(UNSEEN_SAYS.into()),
        }
    }

    /// Gives a request the cookies as they are now, over those it was made with.
    fn wear(&self, request: &mut Request) {
        let now = self.cookies.header(&request.url).unwrap_or_default();
        let mut worn: Vec<(&str, &str)> = pairs(&now).collect();
        let made_with = header(&request.headers, "Cookie").unwrap_or_default().to_owned();
        for (name, value) in pairs(&made_with) {
            if !worn.iter().any(|(known, _)| *known == name) {
                worn.push((name, value));
            }
        }
        if !worn.is_empty() {
            let text = worn.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("; ");
            set_header(&mut request.headers, "Cookie", text);
        }
        self.dress(request);
    }

    /// What a web view opens for a source: the address a check stopped lately, or else its site.
    pub fn opening(&self, source: &Source) -> Result<Value, Problem> {
        let home = home(source)?;
        let last = held(&self.stopped).get(&site(&host_of(&home))).filter(|(_, at)| at.elapsed() < CHECKED_FOR).map(|(address, _)| address.clone());
        let address = last.clone().unwrap_or_else(|| home.to_string());
        let place = Url::parse(&address).map(|url| site(&host_of(&url))).unwrap_or_default();
        let known = held(&self.agents).contains_key(&place);
        // A clearance of another browser, such as a solver's, would only be turned down.
        let cookies = self.cookies.all().into_iter().filter(|cookie| site(&cookie.domain) == place && (cookie.name != CLEARANCE || known));
        let cookies: Vec<Value> = cookies.map(cookie_json).collect();
        Ok(json!({ "address": address, "checked": last.is_some(), "ownHost": host_of(&home), "cookies": cookies }))
    }

    /// Takes what a web view brought back: the cookies of the source's site, and the browser they hold for.
    pub fn hand_over(&self, source: &Source, body: &Value) -> Result<(), Problem> {
        let home = home(source)?;
        let opened = body["address"].as_str().and_then(|address| Url::parse(address).ok()).ok_or_else(|| Problem::bad("address"))?;
        let agent = body["agent"].as_str().ok_or_else(|| Problem::bad("agent"))?;
        // The page may have led elsewhere, to a sign-in for one. Only the source's own sites are kept.
        let sites: HashSet<String> = [&home, &opened].map(|url| site(&host_of(url))).into();
        let brought = body["cookies"].as_array().ok_or_else(|| Problem::bad("cookies"))?.iter().filter_map(cookie_from);
        let brought: Vec<Cookie> = brought.filter(|cookie| sites.contains(&site(&cookie.domain))).collect();
        let cleared: HashSet<String> = brought.iter().filter(|cookie| cookie.name == CLEARANCE).map(|cookie| site(&cookie.domain)).collect();
        brought.into_iter().for_each(|cookie| self.cookies.put(cookie));
        for site in &sites {
            held(&self.stopped).remove(site);
        }
        if !cleared.is_empty() && !agent.is_empty() {
            let mut agents = held(&self.agents);
            for site in cleared {
                held(&self.solvers).remove(&site);
                agents.insert(site, agent.into());
            }
            if let Err(why) = super::write_json(&self.agent_file(), &*agents) {
                eprintln!("the browser that passed a check could not be written down: {why}");
            }
        }
        self.save();
        Ok(())
    }
}

fn home(source: &Source) -> Result<Url, Problem> {
    let home = Url::parse(&source.base_url).ok().filter(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some());
    home.ok_or_else(|| Problem::new(422, "no_site", "This source has no site to open"))
}

/// The names and values of a `Cookie` header.
fn pairs(header: &str) -> impl Iterator<Item = (&str, &str)> {
    header.split(';').filter_map(|pair| pair.trim().split_once('='))
}

fn clearance(request: &Request) -> Option<String> {
    let cookies = header(&request.headers, "Cookie")?;
    let found = pairs(cookies).find(|(name, _)| *name == CLEARANCE).map(|(_, value)| value.to_owned());
    found
}

fn cleared(request: &Request) -> bool {
    clearance(request).is_some()
}

fn start_of(answer: &Response) -> String {
    let body = answer.body.as_deref().unwrap_or_default();
    String::from_utf8_lossy(&body[..body.len().min(PEEK)]).into_owned()
}

/// Whether an answer is Cloudflare's own, in place of the site's.
fn seen(answer: &Response) -> Option<Barrier> {
    let theirs = matches!(answer.code, 403 | 503) && from_cloudflare(answer);
    theirs.then(|| barrier(header(&answer.headers, "cf-mitigated"), &start_of(answer)))?
}

fn from_cloudflare(answer: &Response) -> bool {
    header(&answer.headers, "Server").is_some_and(|server| server.to_ascii_lowercase().starts_with("cloudflare"))
}

fn cookie_json(cookie: Cookie) -> Value {
    let domain = if cookie.host_only { cookie.domain } else { format!(".{}", cookie.domain) };
    let mut told =
        json!({ "name": cookie.name, "value": cookie.value, "domain": domain, "path": cookie.path, "secure": cookie.secure, "httpOnly": cookie.http_only });
    // Seconds. Left out for a cookie that goes with the browser.
    if let Some(expires) = cookie.expires {
        told["expires"] = expires.into();
    }
    told
}

/// None for what is no cookie.
fn cookie_from(told: &Value) -> Option<Cookie> {
    let text = |key: &str| told[key].as_str().map(str::to_owned);
    let domain = text("domain")?.to_ascii_lowercase();
    let expires = ["expires", "expiry"].iter().find_map(|key| told[*key].as_f64()).filter(|at| *at > 0.0);
    Some(Cookie {
        name: text("name").filter(|name| !name.is_empty())?,
        value: text("value")?,
        host_only: !domain.starts_with('.'),
        domain: domain.trim_start_matches('.').to_owned(),
        path: text("path").unwrap_or_else(|| "/".into()),
        secure: told["secure"].as_bool().unwrap_or(false),
        http_only: told["httpOnly"].as_bool().unwrap_or(false),
        expires: expires.map(|at| at as i64),
    })
}

/// The network as one copy of an extension sees it.
pub struct Outside {
    way: Arc<Way>,
    /// The hosts of its own sources. One that reads a server at home is set to an address
    /// there by the owner, and may go there.
    own: RefCell<HashSet<String>>,
    /// When the call that runs now has to be done.
    until: Cell<Instant>,
}

impl Outside {
    pub fn new(way: Arc<Way>) -> Self {
        Self { way, own: RefCell::default(), until: Cell::new(Instant::now()) }
    }

    pub fn belongs_to(&self, sources: &[Source]) {
        *self.own.borrow_mut() = sources.iter().filter_map(|source| Url::parse(&source.base_url).ok()).map(|url| host_of(&url)).collect();
    }

    pub fn until(&self, at: Instant) {
        self.until.set(at);
    }

    fn left(&self) -> Duration {
        self.until.get().saturating_duration_since(Instant::now()).max(Duration::from_secs(1))
    }

    fn send(&self, request: &Request) -> Result<Response, String> {
        let way = &*self.way;
        let url = Url::parse(&request.url).map_err(|e| format!("{e}: {}", request.url))?;
        let host = host_of(&url);
        let own = self.own.borrow().contains(&host);
        let answer = match way.through.as_ref().filter(|through| through.takes(&host)) {
            Some(_) if !own && names_this_network(&url) => return Err(AT_HOME.into()),
            Some(through) => through.net.send(request, SILENCE, self.left()).map_err(|why| through.told(why))?,
            None => {
                let net = if own { &way.near } else { &way.far };
                net.send(request, SILENCE, self.left()).map_err(|why| why.text)?
            }
        };
        if matches!(answer.code, 429 | 503) {
            if let Some(seconds) = header(&answer.headers, "Retry-After").and_then(|said| retry_after(said, SystemTime::now())) {
                held(&way.slow).insert(host, (Instant::now(), seconds));
            }
        }
        Ok(answer)
    }
}

impl Host for Outside {
    fn http(&self, request: &Request) -> Result<Response, String> {
        let way = &*self.way;
        let mut request = request.clone();
        way.dress(&mut request);
        let mut answer = self.send(&request)?;
        if !matches!(answer.code, 403 | 503) || !from_cloudflare(&answer) {
            return Ok(answer);
        }
        let Some(barrier) = seen(&answer) else {
            // Without the name, code that extensions share no longer takes it for a check.
            answer.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("Server"));
            return Ok(answer);
        };
        let host = Url::parse(&request.url).map(|url| host_of(&url)).unwrap_or_default();
        let passed = cleared(&request);
        match (barrier, &way.solver) {
            (Barrier::Check, solver) => {
                held(&way.stopped).insert(site(&host), (request.url.clone(), Instant::now()));
                match solver {
                    Some(solver) => way.solve(self, solver, request),
                    None => Err(CHECK_SAYS.into()),
                }
            }
            (Barrier::Banned, _) => {
                let with = if passed { "with" } else { "without" };
                eprintln!("Cloudflare refused a request to {host}: {}, {with} a passed check", refusal(&start_of(&answer)));
                Err(if passed { STILL_BANNED_SAYS } else { BANNED_SAYS }.into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_is_told_from_a_ban_and_from_the_sites_own_answer() {
        assert_eq!(barrier(Some("Challenge"), ""), Some(Barrier::Check));
        assert_eq!(barrier(None, "<script>window._cf_chl_opt={}"), Some(Barrier::Check));
        assert_eq!(barrier(None, "error code: 1020"), Some(Barrier::Banned));
        assert_eq!(barrier(None, "error code: 502"), None);
        assert_eq!(barrier(None, "<title>Members only</title>"), None);
        assert_eq!(refusal("error code: 1015"), "error 1015");
        assert_eq!(refusal("<title> Access denied </title>"), "Access denied");
        assert_eq!(refusal(""), "no reason given");
    }

    #[test]
    fn a_site_is_the_part_of_a_name_that_was_bought() {
        for (host, is) in [
            ("api.example.org", "example.org"),
            ("example.org", "example.org"),
            (".cdn.img.example.to", "example.to"),
            ("www.example.co.uk", "example.co.uk"),
            ("read.example.com.br", "example.com.br"),
            ("127.0.0.1", "127.0.0.1"),
            ("localhost", "localhost"),
        ] {
            assert_eq!(site(host), is, "{host}");
        }
    }

    #[test]
    fn a_wait_is_read_as_a_number_or_a_date() {
        let now = httpdate::parse_http_date("Sat, 02 Jan 2027 10:00:00 GMT").unwrap();
        assert_eq!(retry_after(" 90 ", now), Some(90));
        assert_eq!(retry_after("Sat, 02 Jan 2027 10:02:00 GMT", now), Some(121));
        assert_eq!(retry_after("Sat, 02 Jan 2027 09:00:00 GMT", now), None);
        assert_eq!(retry_after("0", now), None);
        assert_eq!(retry_after("soon", now), None);
    }

    fn proxied(sites: &[&str]) -> Through {
        let asked = Wishes {
            proxy_url: "socks5://proxy.example:1080".into(),
            proxy_sites: sites.iter().map(|site| site.to_string()).collect(),
            proxy_username: "someone".into(),
            proxy_password: "p@ss:word/".into(),
            solver_url: "http://solver.example:8191".into(),
            ..Wishes::default()
        };
        Through::new(&asked).unwrap().unwrap()
    }

    #[test]
    fn named_sites_go_through_the_proxy_and_this_machine_never_does() {
        let some = proxied(&["example.org"]);
        assert!(some.takes("example.org") && some.takes("img.example.org"));
        assert!(!some.takes("notexample.org") && !some.takes("example.com"));
        let every = proxied(&[]);
        assert!(every.takes("example.com"));
        for host in ["localhost", "127.0.0.1", "::1", "proxy.example", "solver.example"] {
            assert!(!every.takes(host), "{host}");
        }
    }

    #[test]
    fn a_failure_says_whether_it_is_the_proxys() {
        let through = proxied(&[]);
        let told = |text: &str| through.told(Failure { cause: Cause::Connect, text: text.into() });
        assert_eq!(told("failed to connect to a.example: tcp connect error"), "Could not reach the proxy at proxy.example:1080");
        assert_eq!(
            told("failed to connect to a.example: SOCKS error: credentials not accepted"),
            "The proxy at proxy.example:1080 turned its name and password down"
        );
        let unreachable = "failed to connect to a.example: SOCKS error: host unreachable";
        assert_eq!(told(unreachable), unreachable);
    }

    #[test]
    fn a_page_brings_back_only_its_own_sites_cookies() {
        let folder = super::super::tests::folder("brought");
        let way = Way::new(Wishes::default(), &folder, None).unwrap();
        let source: Source = serde_json::from_value(
            json!({ "id": 1, "name": "One", "lang": "en", "baseUrl": "https://read.example.org", "homeUrl": "", "supportsLatest": true, "configurable": false }),
        )
        .unwrap();
        let cookie = |name: &str, domain: &str| json!({ "name": name, "value": "v", "domain": domain, "path": "/", "expires": 4_000_000_000i64 });
        let brought = [cookie(CLEARANCE, ".example.org"), cookie("session", "read.example.org"), cookie("other", ".elsewhere.example")];
        way.hand_over(&source, &json!({ "address": "https://read.example.org/a", "agent": "Browser/1", "cookies": brought })).unwrap();
        let names: Vec<String> = way.cookies.all().into_iter().map(|cookie| cookie.name).collect();
        assert_eq!(names, [CLEARANCE, "session"]);

        // It is there again after a start, and the request that carries it speaks as that browser.
        let way = Way::new(Wishes::default(), &folder, None).unwrap();
        let mut request = Request {
            url: "https://api.example.org/list".into(),
            method: "GET".into(),
            headers: vec![("user-agent".into(), "Source/1".into()), ("Cookie".into(), "own=1".into())],
            body: None,
            use_cookie_store: true,
        };
        way.wear(&mut request);
        assert_eq!(header(&request.headers, "User-Agent"), Some("Browser/1"));
        assert_eq!(header(&request.headers, "Cookie"), Some("cf_clearance=v; own=1"));
        let page = way.opening(&source).unwrap();
        assert_eq!((page["address"].as_str(), page["checked"].as_bool()), (Some("https://read.example.org/"), Some(false)));
        assert_eq!(page["cookies"].as_array().unwrap().len(), 2);
    }
}
