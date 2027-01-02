//! Supervisor for the extension host, a child process: a JVM, or `mango extensions`, which
//! needs no Java. Both speak the same protocol, so only how they are started differs.
//!
//! The host is started on the first call, pinged while it runs, restarted with a
//! backoff when it fails, and stopped once it has been idle. Every call carries a
//! time limit, and calls to one source are capped.

use crate::{
    config::{HostConfig, ProxySetting, Runtime},
    error::{AppError, Result},
    problems,
};
use reqwest::Method;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex as StdMutex,
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{oneshot, watch, Mutex, OwnedSemaphorePermit, Semaphore},
};

/// The archive of classes the host writes as it stops, and starts from the next time.
pub const CLASSES: &str = "host.jsa";
const PROTOCOL: u32 = 8;
/// The Java lines that get security fixes, each with its first release that has those of
/// November 2026. A line that is not here, and is older than the last one, gets none any more.
const SAFE_JAVA: [[u32; 4]; 3] = [[21, 0, 13, 1], [25, 0, 5, 1], [27, 0, 1, 1]];
/// Cap on one image from a source.
const MAX_IMAGE: usize = 64 << 20;
const PING_EVERY: Duration = Duration::from_secs(15);
const PING_TIMEOUT: Duration = Duration::from_secs(5);
const FIRST_PING: Duration = Duration::from_secs(3);
/// The host exits by itself when nothing has called it for this long. Pings keep
/// it alive while the core runs, so this only fires when the core is gone.
const ORPHAN_SECS: u64 = 60;
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// A host that dies sooner than this after starting counts as a failed start.
const SETTLED: Duration = Duration::from_secs(10);
/// A call waits this long for a backoff to pass before it gives up.
const PATIENCE: Duration = Duration::from_secs(2);
/// How long a host gets to exit after being asked, before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(5);
/// The host stops after this many quiet seconds, or sooner if set so, once a person's web view was closed.
const BROWSER_LEFT_SECS: u64 = 60;
/// How long a source whose site asks for fewer requests is not asked for page lists, by how
/// often in a row it did. A site that says how long goes before these, up to `REST_MAX`.
const RESTS: [Duration; 4] = [Duration::from_secs(30), Duration::from_secs(60), Duration::from_secs(120), Duration::from_secs(300)];
const REST_MAX: Duration = Duration::from_secs(3600);
/// A site that asked for fewer requests this long ago, and not since, starts over with the first of them.
const RESTED: Duration = Duration::from_secs(900);

struct Running {
    child: Child,
    /// The host exits when this closes. See `shut`.
    stdin: Option<ChildStdin>,
    port: u16,
    token: String,
    since: Instant,
}

struct Slot {
    running: Option<Running>,
    failures: u32,
    retry_at: Option<Instant>,
    last_ping: Instant,
    missed_pings: u32,
    health: Option<Value>,
}

impl Slot {
    /// Forgets a host that exited by itself. One that did so right after its start counts as
    /// a failure, and the next start waits longer for each.
    fn fell(&mut self, young: bool) {
        self.running = None;
        self.health = None;
        if young {
            self.failures += 1;
            self.retry_at = Some(Instant::now() + backoff(self.failures));
        }
    }
}

/// Options for one call.
#[derive(Default)]
pub struct Call {
    /// Overrides the configured call limit.
    pub timeout: Option<Duration>,
    /// The source the call goes to, so the per-source cap applies.
    pub source: Option<i64>,
    /// Leave the source alone while its site asks for fewer requests: the call is then
    /// answered here, with how long to wait, and never reaches the site.
    pub rests: bool,
}

/// A source whose site asked for fewer requests.
struct Rest {
    until: Instant,
    /// How often in a row it asked.
    times: usize,
}

impl Rest {
    /// The rest after one more such answer. `asked` is what the site itself said, in seconds.
    fn after(before: Option<&Rest>, asked: Option<u64>, now: Instant) -> Self {
        let before = before.filter(|rest| now.saturating_duration_since(rest.until) < RESTED);
        let times = match before {
            // Calls that were on their way together are one answer, not several in a row.
            Some(rest) if rest.until > now => rest.times,
            Some(rest) => rest.times + 1,
            None => 1,
        };
        let wait = asked.map(|secs| Duration::from_secs(secs.max(1)).min(REST_MAX)).unwrap_or(RESTS[times.min(RESTS.len()) - 1]);
        Self { until: before.map_or(now + wait, |rest| rest.until.max(now + wait)), times }
    }
}

pub struct Host {
    cfg: HostConfig,
    dir: PathBuf,
    /// This program, for the host that is part of it. Found at the start: an update may put
    /// another file in its place while it runs.
    itself: Option<PathBuf>,
    /// The Java host's folder, whose settings the other one takes over.
    former: PathBuf,
    data: PathBuf,
    http: reqwest::Client,
    slot: Mutex<Slot>,
    in_flight: AtomicUsize,
    last_used: StdMutex<Instant>,
    caps: StdMutex<HashMap<i64, Arc<Semaphore>>>,
    /// The sources whose site asked for fewer requests. One list for every account: the
    /// site sees them all come from this server.
    rests: StdMutex<HashMap<i64, Rest>>,
    starts: watch::Sender<u64>,
    /// Where Cloudflare's checks are sent to be passed; see `set_solver`.
    solver: StdMutex<Solver>,
    /// What sites are reached through; see `set_proxy`.
    proxy: StdMutex<Proxy>,
    /// The program that lends Java a display for the web view, where it needs one; or why there is no web view here.
    web_view: std::result::Result<Option<PathBuf>, &'static str>,
    /// A person's web view was closed: the browser is not needed on, and goes at the next quiet moment.
    browser_left: AtomicBool,
    /// The Java the host last ran on, kept while it sleeps. None: it has not run yet.
    java: StdMutex<Option<Java>>,
}

/// The Java the host runs on.
#[derive(Clone, PartialEq, Serialize)]
struct Java {
    version: String,
    /// Why it should be updated. None: it need not be.
    outdated: Option<String>,
}

impl Java {
    fn new(version: &str) -> Self {
        Self { version: version.to_owned(), outdated: outdated(version) }
    }
}

/// Why a Java of this version should be updated. None: it has the fixes, or its version cannot be read.
fn outdated(version: &str) -> Option<String> {
    let numbers = version.split(|c: char| !(c.is_ascii_digit() || c == '.')).next()?;
    let mut release = [0; 4];
    for (place, number) in release.iter_mut().zip(numbers.split('.')) {
        *place = number.parse().ok()?;
    }
    if release[0] > SAFE_JAVA[SAFE_JAVA.len() - 1][0] {
        return None;
    }
    match SAFE_JAVA.iter().find(|safe| safe[0] == release[0]) {
        Some(safe) if release >= *safe => None,
        Some(safe) => Some(format!("Java {version} has known security holes. Update it to {} or newer.", safe.map(|n| n.to_string()).join("."))),
        None => Some(format!("Java {version} no longer gets security fixes. Install Java 21 or 25 in its place.")),
    }
}

/// Whether sources can be given a web view here. Its browser hangs without a display,
/// so on a Linux machine that has none it needs `xvfb-run` to lend one, and stays off
/// without. The runtime has no web view for macOS.
fn web_view(wanted: bool) -> std::result::Result<Option<PathBuf>, &'static str> {
    if !wanted {
        return Err("The web view is not available here.");
    }
    if cfg!(target_os = "macos") {
        return Err("The web view is not available on macOS.");
    }
    if !cfg!(target_os = "linux") || std::env::var_os("DISPLAY").is_some_and(|display| !display.is_empty()) {
        return Ok(None);
    }
    let lender = std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|dir| dir.join("xvfb-run")).find(|file| file.is_file()));
    if lender.is_none() {
        tracing::info!("no display and no xvfb-run here: sources that open a web view will not work");
    }
    lender.map(Some).ok_or("The web view is not installed: use the “full” image, or install xvfb-run and the libraries Chromium needs.")
}

/// A FlareSolverr, or anything that answers like one: a browser the sources hand a
/// Cloudflare check to. Mango does not run one; it is told where one is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Solver {
    /// Its address, such as `http://localhost:8191`. Empty: there is none.
    pub url: String,
    /// How long it gets for one check.
    pub timeout_secs: u64,
}

impl Default for Solver {
    fn default() -> Self {
        Self { url: String::new(), timeout_secs: 60 }
    }
}

impl Solver {
    /// The setting it is kept under.
    pub const KEY: &'static str = "solver";

    /// The same, tidied, or an error when it could not work.
    pub fn checked(mut self) -> Result<Self> {
        self.url = self.url.trim().trim_end_matches('/').to_owned();
        if !self.url.is_empty() && !(self.url.starts_with("http://") || self.url.starts_with("https://")) {
            return Err(AppError::bad_request("The solver’s address starts with http:// or https://"));
        }
        self.timeout_secs = self.timeout_secs.clamp(5, 300);
        Ok(self)
    }
}

/// A proxy the sources reach sites through, for sites that turn away the address this
/// machine goes out from. Mango does not run one; it is told where one is.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Proxy {
    /// Its address, `http://` or `socks5://` with a host and a port. Empty: there is none.
    pub url: String,
    /// The sites sent through it, each with its subdomains. Empty: every site.
    pub sites: Vec<String>,
    /// The name and password it asks for, a `socks5://` one only. Empty: it asks for none.
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for Proxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Proxy").field("url", &self.url).field("sites", &self.sites).field("username", &self.username).finish_non_exhaustive()
    }
}

impl Proxy {
    /// The setting it is kept under.
    pub const KEY: &'static str = "proxy";

    /// What a reader of the setting is shown: whether there is a password, never the password.
    pub fn shown(&self) -> serde_json::Value {
        serde_json::json!({ "url": self.url, "sites": self.sites, "username": self.username, "hasPassword": !self.password.is_empty() })
    }

    /// The same, tidied, or an error when it could not work.
    pub fn checked(mut self) -> Result<Self> {
        self.url = self.url.trim().trim_end_matches('/').to_owned();
        self.username = self.username.trim().to_owned();
        if self.url.is_empty() {
            // No proxy, nothing to sign in to.
            self.username.clear();
            self.password.clear();
        } else {
            let bad = |why: &str| AppError::bad_request(format!("The proxy’s address {why}"));
            let url = reqwest::Url::parse(&self.url).map_err(|_| bad("is not an address"))?;
            if !matches!(url.scheme(), "http" | "socks5") {
                return Err(bad("starts with http:// or socks5://"));
            }
            if url.host_str().is_none_or(str::is_empty) || url.port_or_known_default().is_none() {
                return Err(bad("needs a host and a port, such as http://proxy:8888"));
            }
            if !url.username().is_empty() || url.password().is_some() {
                return Err(bad("has no name or password in it: they have their own fields"));
            }
            if !matches!(url.path(), "" | "/") || url.query().is_some() || url.fragment().is_some() {
                return Err(bad("is a host and a port, nothing after them"));
            }
            if !self.username.is_empty() || !self.password.is_empty() {
                if self.username.is_empty() {
                    return Err(AppError::bad_request("A password for the proxy needs a name with it"));
                }
                // The sources' network stack answers a password question from a SOCKS proxy
                // only; an HTTP proxy's goes unanswered.
                if url.scheme() != "socks5" {
                    return Err(AppError::bad_request("A name and password work with a socks5:// proxy only"));
                }
                // The most SOCKS carries for each.
                let fits = |s: &str| s.len() <= 255 && !s.chars().any(char::is_control);
                if !fits(&self.username) || !fits(&self.password) {
                    return Err(AppError::bad_request("The proxy’s name and password are one line of at most 255 bytes each"));
                }
            }
        }
        let mut sites = Vec::new();
        for site in &self.sites {
            let site = site.trim().to_lowercase();
            let site = site.split_once("://").map_or(site.as_str(), |(_, rest)| rest);
            let site = site.split(['/', '?', '#']).next().unwrap_or_default().trim_start_matches("*.").trim_end_matches('.');
            if site.is_empty() {
                continue;
            }
            if !site.contains('.') || !site.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
                return Err(AppError::bad_request(format!("{site} is not a site’s name, such as example.org")));
            }
            if !sites.iter().any(|s| s == site) {
                sites.push(site.to_owned());
            }
        }
        self.sites = sites;
        Ok(self)
    }
}

/// Marks a call in progress, so the idle check leaves the host alone.
struct Busy<'a>(&'a Host);

impl<'a> Busy<'a> {
    fn new(host: &'a Host) -> Self {
        host.in_flight.fetch_add(1, Ordering::SeqCst);
        host.touch();
        Busy(host)
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.touch();
        self.0.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Host {
    pub fn new(cfg: HostConfig, dir: PathBuf, data_dir: &Path) -> Result<Arc<Self>> {
        // Loopback only: a proxy from the environment must never see these calls.
        let http = reqwest::Client::builder().no_proxy().build().map_err(|e| AppError::internal(e.to_string()))?;
        let web_view = match cfg.runtime() {
            Runtime::Java => web_view(cfg.webview),
            Runtime::Native => Err("The web view needs Java, or the browser of another Mango."),
        };
        Ok(Arc::new(Self {
            dir,
            itself: std::env::current_exe().ok(),
            former: data_dir.join(Runtime::Java.folder()),
            data: data_dir.join(cfg.runtime().folder()),
            http,
            slot: Mutex::new(Slot { running: None, failures: 0, retry_at: None, last_ping: Instant::now(), missed_pings: 0, health: None }),
            in_flight: AtomicUsize::new(0),
            last_used: StdMutex::new(Instant::now()),
            caps: StdMutex::new(HashMap::new()),
            rests: StdMutex::default(),
            starts: watch::channel(0).0,
            solver: StdMutex::default(),
            proxy: StdMutex::default(),
            web_view,
            browser_left: AtomicBool::new(false),
            java: StdMutex::default(),
            cfg,
        }))
    }

    /// What runs the extensions here.
    pub fn runtime(&self) -> Runtime {
        self.cfg.runtime()
    }

    /// The files of the extensions the other runtime has here, by package. Mango keeps them,
    /// so that it can go back to that runtime, and sees from them who signed each.
    pub fn of_the_other(&self) -> HashMap<String, PathBuf> {
        self.files_of(self.cfg.runtime().other())
    }

    /// The same of the runtime in use, without starting it.
    pub fn of_this_one(&self) -> HashMap<String, PathBuf> {
        self.files_of(self.cfg.runtime())
    }

    fn files_of(&self, runtime: Runtime) -> HashMap<String, PathBuf> {
        let folder = self.data.with_file_name(runtime.folder());
        let (list, files, field) = match runtime {
            Runtime::Java => (folder.join("extensions").join("installed.json"), folder.join("extensions"), "jar"),
            Runtime::Native => (folder.join("installed.json"), folder.join("files"), "file"),
        };
        let list: HashMap<String, Value> = std::fs::read(list).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
        // One of them keeps whole paths, and the data folder may have moved since.
        let place = |entry: &Value| Some(files.join(Path::new(entry[field].as_str()?).file_name()?)).filter(|file| file.is_file());
        list.into_iter().filter_map(|(pkg, entry)| Some((pkg, place(&entry)?))).collect()
    }

    pub fn solver(&self) -> Solver {
        self.solver.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The host reads the solver when it starts, so a running one is stopped: the next call brings up one that knows.
    pub async fn set_solver(&self, solver: Solver) {
        let changed = std::mem::replace(&mut *self.solver.lock().unwrap_or_else(|e| e.into_inner()), solver.clone()) != solver;
        if changed {
            self.stop().await;
        }
    }

    /// Who sets the proxy here.
    pub fn proxy_setting(&self) -> ProxySetting {
        self.cfg.proxy_setting
    }

    pub fn proxy(&self) -> Proxy {
        self.proxy.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Like the solver, the proxy is read when the host starts.
    pub async fn set_proxy(&self, proxy: Proxy) {
        let changed = std::mem::replace(&mut *self.proxy.lock().unwrap_or_else(|e| e.into_inner()), proxy.clone()) != proxy;
        if changed {
            self.stop().await;
        }
    }

    /// The proxy the sources go through right now. Switched off, one set before stays saved but goes unused.
    pub fn proxy_in_use(&self) -> Proxy {
        if self.cfg.proxy_setting == ProxySetting::Off {
            return Proxy::default();
        }
        self.proxy()
    }

    /// Why this Mango cannot show a person a source's site in a web view. None: it can.
    pub fn no_web_view(&self) -> Option<&'static str> {
        if self.cfg.webview_url.is_some() {
            return None;
        }
        self.web_view.as_ref().err().copied()
    }

    /// A person's web view was closed. The browser holds some hundred megabytes until the host
    /// stops, so that is not put off as long as usual.
    pub fn leave_browser(&self) {
        self.browser_left.store(true, Ordering::SeqCst);
    }

    /// Says of a source's failure whether a web view may help, or why there is none to help.
    fn with_way_out(&self, source: Option<i64>, mut e: AppError) -> AppError {
        if source.is_none() || !problems::web_view_helps(&e) {
            return e;
        }
        match self.no_web_view() {
            None => e.web_view = source,
            Some(why) if e.code == "site_check" => e.message = format!("This site requires verification (Cloudflare). {why}"),
            Some(_) => {}
        }
        e
    }

    /// Counts host starts. Changes each time a fresh host comes up.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.starts.subscribe()
    }

    /// Sends one request to the host, starting it first when it is asleep, and reads its JSON answer.
    pub async fn call<T: DeserializeOwned>(&self, method: Method, path: &str, body: Option<&Value>, opts: Call) -> Result<T> {
        let _held = self.enter(opts.source).await?;
        let resting = opts.source.filter(|_| opts.rests);
        // Looked at once the call's turn has come: those waiting beside one that was turned
        // away would otherwise all still go to the site.
        if let Some(wait) = resting.and_then(|source| self.resting(source)) {
            return Err(asks_for_fewer(wait));
        }
        let answer = self.exchange(method, path, body, opts.timeout).await;
        if let Some(source) = resting {
            match &answer {
                // One that was let through before the site said so does not end the wait.
                Ok(_) => self.rests().retain(|id, rest| *id != source || rest.until > Instant::now()),
                Err(e) if problems::kind(e) == problems::BUSY => {
                    self.rest(source, e.retry_after);
                    return Err(asks_for_fewer(self.resting(source).unwrap_or_default()));
                }
                Err(_) => {}
            }
        }
        let response = answer.map_err(|e| self.with_way_out(opts.source, e))?;
        response.json().await.map_err(|e| AppError::new(502, "host_error", format!("Unreadable answer from the extension host: {e}")))
    }

    /// Like `call`, for the endpoint that answers with an image.
    pub async fn bytes(&self, path: &str, body: &Value, opts: Call) -> Result<Vec<u8>> {
        let _held = self.enter(opts.source).await?;
        let answer = self.exchange(Method::POST, path, Some(body), opts.timeout).await;
        Self::read(answer.map_err(|e| self.with_way_out(opts.source, e))?).await
    }

    /// Like `call`, for an answer passed on as it is.
    pub async fn raw(&self, method: Method, path: &str, body: Option<&Value>, timeout: Duration) -> Result<Vec<u8>> {
        let _held = self.enter(None).await?;
        Self::read(self.exchange(method, path, body, Some(timeout)).await?).await
    }

    async fn read(mut response: reqwest::Response) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| AppError::new(502, "source_error", format!("The image broke off: {e}")))? {
            if bytes.len() + chunk.len() > MAX_IMAGE {
                return Err(AppError::new(502, "source_error", "The image is too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    /// Takes a place under the source's cap and marks the host as in use, for as long as the result lives.
    async fn enter(&self, source: Option<i64>) -> Result<(Option<OwnedSemaphorePermit>, Busy<'_>)> {
        let permit = match source {
            Some(id) => Some(self.cap(id).acquire_owned().await.map_err(|_| AppError::internal("source limiter closed"))?),
            None => None,
        };
        Ok((permit, Busy::new(self)))
    }

    /// One request and its answer's head. An answer that is not a success comes back as the error it describes.
    async fn exchange(&self, method: Method, path: &str, body: Option<&Value>, timeout: Option<Duration>) -> Result<reqwest::Response> {
        let timeout = timeout.unwrap_or(Duration::from_secs(self.cfg.call_timeout_secs));
        let mut retried = false;
        loop {
            let (port, token) = self.ensure().await?;
            let mut request = self.http.request(method.clone(), format!("http://127.0.0.1:{port}{path}")).bearer_auth(&token).timeout(timeout);
            if let Some(body) = body {
                request = request.json(body);
            }
            match request.send().await {
                Ok(response) if response.status().is_success() => return Ok(response),
                Ok(response) => return Err(host_error(response).await),
                // Nothing was listening, so the request never ran: safe to start over once.
                Err(e) if e.is_connect() && !retried => {
                    retried = true;
                    self.discard(port).await;
                }
                Err(e) if e.is_timeout() => {
                    return Err(AppError::new(504, "host_timeout", "The extension host did not answer in time"));
                }
                Err(e) => return Err(AppError::new(502, "host_error", format!("Could not reach the extension host: {e}"))),
            }
        }
    }

    /// For the health endpoint. Never waits for a start in progress.
    pub fn status(&self) -> Value {
        let starts = *self.starts.borrow();
        let java = self.java.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Ok(slot) = self.slot.try_lock() else {
            return json!({ "state": "starting", "starts": starts, "runtime": self.cfg.runtime().as_str(), "java": java });
        };
        let state = match &slot.running {
            Some(_) => "running",
            None if self.cfg.runtime() == Runtime::Java && self.jars().is_none() => "missing",
            None if slot.retry_at.is_some_and(|at| at > Instant::now()) => "backoff",
            None => "asleep",
        };
        json!({
            "state": state,
            "starts": starts,
            "runtime": self.cfg.runtime().as_str(),
            "upSeconds": slot.running.as_ref().map(|r| r.since.elapsed().as_secs()),
            "health": slot.health,
            "java": java,
        })
    }

    /// Takes note of the Java the host came up on, and says once in the log when it is an old one.
    fn runs_on(&self, version: &str) {
        let java = Java::new(version);
        let before = self.java.lock().unwrap_or_else(|e| e.into_inner()).replace(java.clone());
        if let Some(why) = java.outdated.as_ref().filter(|_| before.as_ref() != Some(&java)) {
            tracing::warn!("{why} Mango runs extensions on it ({})", self.cfg.java);
        }
    }

    pub async fn stop(&self) {
        let mut slot = self.slot.lock().await;
        if let Some(running) = slot.running.take() {
            shut(running).await;
        }
        slot.health = None;
    }

    /// Runs for the life of the process: stops an idle host and replaces one that hangs.
    pub async fn monitor(self: Arc<Self>) {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        loop {
            tick.tick().await;
            let (port, token) = {
                let mut slot = self.slot.lock().await;
                let Some(running) = slot.running.as_mut() else { continue };
                let alive = matches!(running.child.try_wait(), Ok(None));
                let settled = running.since.elapsed() >= SETTLED;
                if !alive {
                    tracing::warn!("the extension host exited on its own");
                    slot.fell(!settled);
                    continue;
                }
                if settled {
                    slot.failures = 0;
                }
                let idle = self.last_used.lock().unwrap_or_else(|e| e.into_inner()).elapsed();
                let limit = match self.cfg.idle_secs {
                    secs if !self.browser_left.load(Ordering::SeqCst) => secs,
                    0 => BROWSER_LEFT_SECS,
                    secs => secs.min(BROWSER_LEFT_SECS),
                };
                if limit > 0 && idle >= Duration::from_secs(limit) && self.in_flight.load(Ordering::SeqCst) == 0 {
                    if let Some(running) = slot.running.take() {
                        shut(running).await;
                    }
                    slot.health = None;
                    tracing::info!("extension host stopped after {} s idle", idle.as_secs());
                    continue;
                }
                if slot.last_ping.elapsed() < PING_EVERY {
                    continue;
                }
                slot.last_ping = Instant::now();
                let Some(running) = slot.running.as_ref() else { continue };
                (running.port, running.token.clone())
            };

            let answer = self.http.get(format!("http://127.0.0.1:{port}/health")).bearer_auth(&token).timeout(PING_TIMEOUT).send().await;
            let health = match answer {
                Ok(response) if response.status().is_success() => response.json::<Value>().await.ok(),
                _ => None,
            };

            let mut slot = self.slot.lock().await;
            if !slot.running.as_ref().is_some_and(|r| r.port == port) {
                continue;
            }
            match health {
                Some(health) => {
                    slot.missed_pings = 0;
                    slot.health = Some(health);
                }
                None => {
                    slot.missed_pings += 1;
                    if slot.missed_pings >= 2 {
                        tracing::warn!("the extension host stopped answering; it will be restarted on the next call");
                        if let Some(running) = slot.running.take() {
                            shut(running).await;
                        }
                        slot.health = None;
                    }
                }
            }
        }
    }

    fn rests(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Rest>> {
        self.rests.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Leaves a source alone for a while: its site asked for fewer requests.
    pub(crate) fn rest(&self, source: i64, asked: Option<u64>) {
        let mut rests = self.rests();
        let rest = Rest::after(rests.get(&source), asked, Instant::now());
        rests.insert(source, rest);
    }

    /// How much longer a source is left alone. None: it is not.
    fn resting(&self, source: i64) -> Option<Duration> {
        self.rests().get(&source)?.until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero())
    }

    /// The sources left alone because their site asked for fewer requests, and for how much longer.
    pub fn at_rest(&self) -> Vec<(i64, Duration)> {
        let now = Instant::now();
        self.rests().iter().filter_map(|(source, rest)| Some((*source, rest.until.checked_duration_since(now)?))).collect()
    }

    fn touch(&self) {
        *self.last_used.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }

    fn cap(&self, source: i64) -> Arc<Semaphore> {
        let mut caps = self.caps.lock().unwrap_or_else(|e| e.into_inner());
        caps.entry(source).or_insert_with(|| Arc::new(Semaphore::new(self.cfg.per_source.max(1)))).clone()
    }

    fn jars(&self) -> Option<(PathBuf, PathBuf)> {
        let (host, runtime) = (self.dir.join("mango-host.jar"), self.dir.join("runtime.jar"));
        (host.is_file() && runtime.is_file()).then_some((host, runtime))
    }

    /// Port and token of a live host, starting one when needed.
    async fn ensure(&self) -> Result<(u16, String)> {
        let mut slot = self.slot.lock().await;
        if let Some(running) = slot.running.as_mut() {
            if matches!(running.child.try_wait(), Ok(None)) {
                return Ok((running.port, running.token.clone()));
            }
            let died_young = running.since.elapsed() < SETTLED;
            tracing::warn!("the extension host exited; starting it again");
            slot.fell(died_young);
        }
        // One crash is waited out here, so the caller only sees a slower answer. A host
        // that keeps failing is not hammered: callers are told when to come back.
        if let Some(wait) = slot.retry_at.and_then(|at| at.checked_duration_since(Instant::now())) {
            if wait > PATIENCE {
                return Err(AppError::new(503, "host_unavailable", format!("The extension host keeps failing. Trying again in {} s", wait.as_secs() + 1)));
            }
            tokio::time::sleep(wait).await;
        }
        match self.start().await {
            Ok(running) => {
                let live = (running.port, running.token.clone());
                slot.running = Some(running);
                // `failures` is cleared by the monitor once this host has stayed up: one that
                // starts fine and dies seconds later, over and over, must still back off.
                slot.retry_at = None;
                // The first ping comes early, so the health endpoint soon has the host's numbers.
                slot.last_ping = Instant::now().checked_sub(PING_EVERY - FIRST_PING).unwrap_or_else(Instant::now);
                slot.missed_pings = 0;
                self.starts.send_modify(|count| *count += 1);
                Ok(live)
            }
            Err(e) => {
                slot.failures += 1;
                slot.retry_at = Some(Instant::now() + backoff(slot.failures));
                Err(e)
            }
        }
    }

    async fn start(&self) -> Result<Running> {
        let failed = |why: String| AppError::new(503, "host_unavailable", why);
        let mut command = match self.cfg.runtime() {
            Runtime::Java => self.java_command()?,
            Runtime::Native => {
                let itself = self.itself.as_ref().ok_or_else(|| failed("Mango could not find its own program file".into()))?;
                let mut command = Command::new(itself);
                command.arg("extensions");
                command
            }
        };
        std::fs::create_dir_all(&self.data)?;
        let token = new_token()?;

        let started = Instant::now();
        let solver = self.solver();
        let proxy = self.proxy_in_use();
        let web_view = self.web_view.is_ok();
        self.browser_left.store(false, Ordering::SeqCst);
        // The host, the browser it may start and a lent display end together; see `end`.
        #[cfg(unix)]
        command.process_group(0);
        // Extensions run in the host, and Mango's own settings are none of theirs: the first
        // password, the token for the release list and the rest stay with Mango. What the host reads is set below.
        for name in own_settings(std::env::vars_os().map(|(name, _)| name)) {
            command.env_remove(name);
        }
        let mut child = command
            .env("MANGO_HOST_TOKEN", &token)
            .env("MANGO_HOST_PORT", "0")
            .env("MANGO_HOST_DATA", &self.data)
            .env("MANGO_HOST_FORMER", &self.former)
            .env("MANGO_HOST_IDLE_SECONDS", ORPHAN_SECS.to_string())
            .env("MANGO_HOST_CALL_TIMEOUT_SECONDS", self.cfg.source_timeout_secs.to_string())
            .env("MANGO_HOST_WATCH_STDIN", "1")
            .env("MANGO_HOST_WEBVIEW", if web_view { "1" } else { "0" })
            .env("MANGO_HOST_WEBVIEW_SESSIONS", self.cfg.webview_sessions.unwrap_or(1).to_string())
            .env("MANGO_HOST_WEBVIEW_SHARED", if self.cfg.webview_shared { "1" } else { "0" })
            // The browser looks for a desktop's message bus, and says so at length when there is none.
            .env("DBUS_SESSION_BUS_ADDRESS", std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_else(|_| "disabled:".into()))
            // The browser sets these two itself, to the same values. New ones make the C library move the
            // list of variables, and a thread of the browser that reads it just then takes the host down.
            .envs(web_view.then_some([("GDK_BACKEND", "x11"), ("FC_FONTATIONS", "1")]).into_iter().flatten())
            .env("MANGO_HOST_SOLVER_URL", &solver.url)
            .env("MANGO_HOST_SOLVER_TIMEOUT_SECONDS", solver.timeout_secs.to_string())
            .env("MANGO_HOST_PROXY_URL", &proxy.url)
            .env("MANGO_HOST_PROXY_SITES", proxy.sites.join(","))
            .env("MANGO_HOST_PROXY_USERNAME", &proxy.username)
            .env("MANGO_HOST_PROXY_PASSWORD", &proxy.password)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| match self.cfg.runtime() {
                Runtime::Java => failed(format!("Could not run Java ({}): {e}", self.cfg.java)),
                Runtime::Native => failed(format!("Could not start the extension host: {e}")),
            })?;

        // Both pipes are read for as long as the host lives, or it would block on a full one.
        let (ready, port) = oneshot::channel();
        if let Some(out) = child.stdout.take() {
            let mut ready = Some(ready);
            tokio::spawn(lines(out, move |line| match parse_ready(line) {
                Some(answer) => {
                    if let Some(ready) = ready.take() {
                        let _ = ready.send(answer);
                    }
                }
                None if noise(line) => tracing::debug!(target: "host", "{line}"),
                None => tracing::info!(target: "host", "{line}"),
            }));
        }
        if let Some(err) = child.stderr.take() {
            tokio::spawn(lines(err, |line| match noise(line) {
                true => tracing::debug!(target: "host", "{line}"),
                false => tracing::warn!(target: "host", "{line}"),
            }));
        }

        let limit = Duration::from_secs(self.cfg.start_timeout_secs);
        let Ready { port, java } = match tokio::time::timeout(limit, port).await {
            Ok(Ok(Ok(ready))) => ready,
            Ok(Ok(Err(why))) => {
                put_down(&mut child).await;
                return Err(failed(why));
            }
            Ok(Err(_)) => {
                put_down(&mut child).await;
                return Err(failed("The extension host exited while starting; see the log".into()));
            }
            Err(_) => {
                put_down(&mut child).await;
                return Err(failed(format!("The extension host was not ready after {} s", limit.as_secs())));
            }
        };
        tracing::info!("extension host ready in {} ms", started.elapsed().as_millis());
        if let Some(java) = java {
            self.runs_on(&java);
        }
        Ok(Running { stdin: child.stdin.take(), child, port, token, since: Instant::now() })
    }

    /// How the Java host is started, less what it is told through its environment.
    fn java_command(&self) -> Result<Command> {
        let (host_jar, runtime_jar) =
            self.jars().ok_or_else(|| AppError::new(503, "host_missing", format!("The extension host is not installed (looked in {})", self.dir.display())))?;
        let class_path = std::env::join_paths([&host_jar, &runtime_jar]).map_err(|e| AppError::new(503, "host_unavailable", e.to_string()))?;
        let mut command = match self.web_view.as_ref().ok().and_then(Option::as_ref) {
            Some(lender) => {
                let mut command = Command::new(lender);
                command.arg("-a").arg(&self.cfg.java);
                command
            }
            None => Command::new(&self.cfg.java),
        };
        command
            .args(&self.cfg.jvm_args)
            // The classes a run loaded are kept in an archive beside the host's data when it
            // stops, and mapped in at the next start: a host woken after idling is ready sooner.
            // Java checks the archive against the jars and makes it anew when they changed.
            .arg("-XX:+IgnoreUnrecognizedVMOptions")
            .arg("-XX:+AutoCreateSharedArchive")
            .arg(format!("-XX:SharedArchiveFile={}", self.data.join(CLASSES).display()))
            // It says at length which classes it leaves out, such as an extension's, which are signed.
            .arg("-Xlog:cds=off")
            .arg("-Xlog:cds+dynamic=off")
            // The fast path of Java's Base64 writes past its memory on some processors, in every
            // Java from before November 2026 (CVE-2026-114938), and sources decode what sites
            // send them. Mango's own `jvm_args` never reach it; other ones may.
            .arg("-XX:-UseBASE64Intrinsics")
            // Without the web view Java needs no display at all.
            .args(self.web_view.is_err().then_some("-Djava.awt.headless=true"))
            .arg(format!("-Duser.home={}", self.data.display()))
            .arg("-cp")
            .arg(class_path)
            .arg("mango.host.MainKt");
        Ok(command)
    }

    /// Drops a host that refused a connection, so the next `ensure` starts a new one.
    async fn discard(&self, port: u16) {
        let mut slot = self.slot.lock().await;
        if slot.running.as_ref().is_some_and(|r| r.port == port) {
            if let Some(running) = slot.running.take() {
                shut(running).await;
            }
            slot.health = None;
        }
    }
}

/// Stops a host: closes its stdin, which it takes as the order to exit, and kills it
/// if it has not gone after a grace period. The pipe matters where a kill falls
/// short: when `java` is a launcher, the kill ends the launcher and the JVM lives on,
/// holding the extension files open.
async fn shut(mut running: Running) {
    drop(running.stdin.take());
    if tokio::time::timeout(EXIT_GRACE, running.child.wait()).await.is_err() {
        tracing::warn!("the extension host did not exit when asked; killing it");
        put_down(&mut running.child).await;
    }
}

/// Kills a host with everything it started.
async fn put_down(child: &mut Child) {
    end(child);
    let _ = child.kill().await;
}

/// Kills everything the host started along with it: a web view's browser, a lent display.
/// They share the process group the host was given.
#[cfg(unix)]
fn end(child: &Child) {
    extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    const SIGKILL: i32 = 9;
    if let Some(pid) = child.id() {
        // SAFETY: a libc call that takes two numbers and touches no memory of ours.
        unsafe {
            kill(-(pid as i32), SIGKILL);
        }
    }
}

#[cfg(not(unix))]
fn end(_: &Child) {}

/// What the web view's browser writes about the desktop it does not find. Not worth a warning.
fn noise(line: &str) -> bool {
    line.starts_with('[') && line.contains(":ERROR:dbus/")
}

/// The error a failed host answer describes.
async fn host_error(response: reqwest::Response) -> AppError {
    let status = response.status().as_u16();
    let body: Value = response.json().await.unwrap_or(Value::Null);
    let code = body["error"]["code"].as_str().unwrap_or("host_error");
    let message = body["error"]["message"].as_str().unwrap_or("The extension host reported an error");
    // A 401 or 500 from the host is the core's fault or the host's bug, never the caller's.
    let status = if matches!(status, 401 | 500) { 502 } else { status };
    AppError { retry_after: body["error"]["retryAfter"].as_u64(), ..AppError::new(status, code, message) }
}

/// What a call gets while its source is left alone.
fn asks_for_fewer(wait: Duration) -> AppError {
    let secs = wait.as_secs_f32().ceil().max(1.0) as u64;
    let wait = match secs {
        1 => "a second".to_owned(),
        2..120 => format!("{secs} seconds"),
        _ => format!("{} minutes", secs.div_ceil(60)),
    };
    AppError { retry_after: Some(secs), ..AppError::new(429, "source_busy", format!("The site asks for fewer requests (HTTP 429). Try again in {wait}.")) }
}

fn backoff(failures: u32) -> Duration {
    (Duration::from_millis(500) * 2u32.saturating_pow(failures.saturating_sub(1).min(8))).min(MAX_BACKOFF)
}

fn new_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| AppError::internal(format!("no random numbers: {e}")))?;
    Ok(hex::encode(bytes))
}

/// What a host says of itself once it listens.
#[derive(Debug, PartialEq)]
struct Ready {
    port: u16,
    /// The version of the Java it runs on.
    java: Option<String>,
}

/// The line the host prints once it listens: `MANGO_HOST_READY port=<n> protocol=<n> java=<version>`.
fn parse_ready(line: &str) -> Option<std::result::Result<Ready, String>> {
    let rest = line.strip_prefix("MANGO_HOST_READY ")?;
    let text = |name: &str| rest.split_whitespace().find_map(|part| part.strip_prefix(name));
    let field = |name: &str| text(name)?.parse::<u32>().ok();
    Some(match (field("port="), field("protocol=")) {
        (Some(port), Some(PROTOCOL)) if (1..=65535).contains(&port) => Ok(Ready { port: port as u16, java: text("java=").map(str::to_owned) }),
        (_, Some(other)) if other != PROTOCOL => Err(format!("The extension host speaks protocol {other}; this Mango needs protocol {PROTOCOL}")),
        _ => Err("The extension host sent an unreadable ready line".into()),
    })
}

/// Feeds a pipe to `each` line by line until it closes. Bytes that are not UTF-8 are replaced, not fatal.
async fn lines<R: AsyncRead + Unpin>(stream: R, mut each: impl FnMut(&str)) {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => each(String::from_utf8_lossy(&line).trim_end()),
        }
    }
}

/// Which of `names` are Mango's own settings, kept from the host. MANGO_RUNTIME_VERSION is
/// the image's, and the host tells it.
fn own_settings(names: impl Iterator<Item = OsString>) -> Vec<OsString> {
    names.filter(|name| name.to_str().is_some_and(|name| name.starts_with("MANGO_") && name != "MANGO_RUNTIME_VERSION")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_not_given_mangos_settings() {
        let names = ["MANGO_PASSWORD", "MANGO_RELEASES_TOKEN", "MANGO_HOST_TOKEN", "MANGO_RUNTIME_VERSION", "PATH", "JAVA_HOME", "TZ", "mango_password"];
        let kept_from_host = own_settings(names.iter().map(OsString::from));
        assert_eq!(kept_from_host, ["MANGO_PASSWORD", "MANGO_RELEASES_TOKEN", "MANGO_HOST_TOKEN"].map(OsString::from));
    }

    #[test]
    fn an_old_java_is_told_from_one_with_the_fixes() {
        for version in ["21.0.13.1", "21.0.13.1+2-LTS", "21.0.14", "25.0.5.1", "25.1", "27.0.1.1", "28", "29-ea", "", "unknown"] {
            assert_eq!(outdated(version), None, "{version}");
        }
        for (version, instead) in [("21", "21.0.13.1"), ("21.0.13", "21.0.13.1"), ("21.0.13.0.3", "21.0.13.1"), ("25.0.5", "25.0.5.1"), ("27-ea", "27.0.1.1")] {
            assert!(outdated(version).is_some_and(|why| why.contains(&format!("Update it to {instead} or newer"))), "{version}");
        }
        for version in ["22.0.2", "23", "24.0.1", "26.0.2.1"] {
            assert!(outdated(version).is_some_and(|why| why.contains("no longer gets security fixes")), "{version}");
        }
    }

    /// A stand-in for Java that writes down what it was started with.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_host_starts_without_javas_faulty_base64() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mango-java-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for jar in ["mango-host.jar", "runtime.jar"] {
            std::fs::write(dir.join(jar), "").unwrap();
        }
        let (java, seen) = (dir.join("java"), dir.join("seen"));
        let script =
            format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\necho 'MANGO_HOST_READY port=1 protocol={PROTOCOL} java=24.0.1'\ncat > /dev/null\n", seen.display());
        std::fs::write(&java, script).unwrap();
        std::fs::set_permissions(&java, std::fs::Permissions::from_mode(0o755)).unwrap();

        // Someone's own flags come first, so the last word is Mango's.
        let own = vec!["-XX:+UseBASE64Intrinsics".to_owned()];
        let cfg = HostConfig { java: java.display().to_string(), jvm_args: own, webview: false, ..HostConfig::default() };
        let host = Host::new(cfg, dir.clone(), &dir).unwrap();
        assert!(host.status()["java"].is_null(), "no Java has run yet");
        let mut running = host.start().await.unwrap();
        let flags: Vec<String> = std::fs::read_to_string(&seen).unwrap().lines().filter(|flag| flag.contains("BASE64")).map(str::to_owned).collect();
        assert_eq!(flags, ["-XX:+UseBASE64Intrinsics", "-XX:-UseBASE64Intrinsics"]);
        let status = host.status();
        assert_eq!(status["java"]["version"], "24.0.1");
        assert!(status["java"]["outdated"].as_str().is_some_and(|why| why.contains("no longer gets security fixes")));
        put_down(&mut running.child).await;
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ready_line() {
        assert_eq!(parse_ready("MANGO_HOST_READY port=41233 protocol=8 java=21.0.13.1"), Some(Ok(Ready { port: 41233, java: Some("21.0.13.1".into()) })));
        assert_eq!(parse_ready("MANGO_HOST_READY port=41233 protocol=8"), Some(Ok(Ready { port: 41233, java: None })));
        assert!(matches!(parse_ready("MANGO_HOST_READY port=41233 protocol=1"), Some(Err(why)) if why.contains("protocol 1")));
        assert!(matches!(parse_ready("MANGO_HOST_READY port=0 protocol=8"), Some(Err(_))));
        assert_eq!(parse_ready("some log line"), None);
    }

    #[test]
    fn proxy_is_checked_and_tidied() {
        let proxy = |url: &str, sites: &[&str]| Proxy { url: url.into(), sites: sites.iter().map(|s| s.to_string()).collect(), ..Proxy::default() }.checked();
        let tidy = proxy(" http://proxy.example:8888/ ", &["https://Example.org/path", "*.cdn.example.net", "example.org", " "]).unwrap();
        assert_eq!(tidy.url, "http://proxy.example:8888");
        assert_eq!(tidy.sites, ["example.org", "cdn.example.net"]);
        assert!(proxy("socks5://10.0.0.2:1080", &[]).is_ok());
        assert!(proxy("", &[]).is_ok());
        for wrong in ["ftp://proxy:21", "socks5://proxy", "http://user:pass@proxy:8888", "http://proxy:8888/path", "proxy:8888", "http://:8888"] {
            assert!(proxy(wrong, &[]).is_err(), "{wrong} was taken");
        }
        assert!(proxy("", &["localhost"]).is_err());
        assert!(proxy("", &["exa mple.org"]).is_err());

        let signed = |url: &str, username: &str, password: &str| {
            Proxy { url: url.into(), username: username.into(), password: password.into(), ..Proxy::default() }.checked()
        };
        let kept = signed("socks5://proxy.example:1080", " name ", "secret").unwrap();
        assert_eq!((kept.username.as_str(), kept.password.as_str()), ("name", "secret"));
        assert!(signed("http://proxy.example:8888", "name", "secret").is_err(), "an HTTP proxy cannot be signed in to");
        assert!(signed("socks5://proxy.example:1080", "", "secret").is_err(), "a password needs a name");
        assert!(signed("socks5://proxy.example:1080", "name", &"x".repeat(256)).is_err());
        assert!(signed("socks5://proxy.example:1080", "na\nme", "secret").is_err());
        let none = signed("", "name", "secret").unwrap();
        assert!(none.username.is_empty() && none.password.is_empty(), "no proxy keeps no password");
        assert!(!format!("{kept:?}").contains("secret"));
        assert_eq!(kept.shown()["hasPassword"], true);
        assert!(!kept.shown().to_string().contains("secret"));
    }

    #[test]
    fn a_site_that_asks_for_fewer_requests_is_left_alone() {
        let start = Instant::now();
        let secs = |rest: &Rest, from: Instant| rest.until.duration_since(from).as_secs();
        let first = Rest::after(None, None, start);
        assert_eq!((secs(&first, start), first.times), (30, 1));
        // Another call that was already on its way does not count again.
        let beside = Rest::after(Some(&first), None, start + Duration::from_secs(1));
        assert_eq!((secs(&beside, start), beside.times), (31, 1));
        // Asked again once the wait was over, and turned away again: longer each time.
        let (mut rest, mut waits) = (first, Vec::new());
        for _ in 0..5 {
            let at = rest.until;
            rest = Rest::after(Some(&rest), None, at);
            waits.push(secs(&rest, at));
        }
        assert_eq!(waits, [60, 120, 300, 300, 300]);
        // What the site says goes first, within reason, and never shortens a wait going on.
        assert_eq!(secs(&Rest::after(None, Some(90), start), start), 90);
        assert_eq!(secs(&Rest::after(None, Some(864_000), start), start), 3600);
        let long = Rest::after(None, Some(90), start);
        assert_eq!(secs(&Rest::after(Some(&long), Some(5), start), start), 90);
        // Long ago is forgotten.
        let later = rest.until + RESTED;
        assert_eq!(secs(&Rest::after(Some(&rest), None, later), later), 30);

        let told = asks_for_fewer(Duration::from_millis(29_500));
        assert_eq!((told.status.as_u16(), problems::kind(&told), told.retry_after), (429, problems::BUSY, Some(30)));
        assert!(told.message.ends_with("Try again in 30 seconds."), "{}", told.message);
        assert!(asks_for_fewer(Duration::from_secs(600)).message.ends_with("Try again in 10 minutes."));
    }

    #[test]
    fn backoff_grows_and_stops() {
        assert_eq!(backoff(1), Duration::from_millis(500));
        assert_eq!(backoff(3), Duration::from_secs(2));
        assert_eq!(backoff(40), MAX_BACKOFF);
    }

    #[test]
    fn a_host_that_dies_young_is_waited_for() {
        let mut slot = Slot { running: None, failures: 0, retry_at: None, last_ping: Instant::now(), missed_pings: 0, health: None };
        slot.fell(false);
        assert!(slot.failures == 0 && slot.retry_at.is_none(), "one that ran for long starts again at once");
        slot.fell(true);
        slot.fell(true);
        assert!(slot.failures == 2 && slot.retry_at.is_some_and(|at| at > Instant::now()));
    }
}
