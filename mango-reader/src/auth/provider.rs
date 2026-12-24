//! Signing in with an account elsewhere, over OpenID Connect: the authorization code flow
//! with PKCE.
//!
//! The provider is whoever runs the server's to name, in the settings file or the
//! environment; no account can point Mango at one. An account is joined to a person there
//! only by its own signed-in holder, or when it is made for them: never because a name or
//! an email address matches, which a stranger at the provider could choose.
//!
//! Nothing is kept here while someone is away at the provider. What their return needs is
//! sealed into a cookie of the browser that left, and derived from it.

use super::*;
use crate::{config::OidcConfig, net, opds::percent};
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use reqwest::Url;
use std::time::{Duration, Instant};

/// How long someone may take at the provider.
const AWAY_SECS: i64 = 900;
/// How long the provider's own description of itself is kept.
const DESCRIPTION_HOLDS: Duration = Duration::from_secs(3600);
const MAX_ANSWER: usize = 1 << 20;
/// A clock here that is a little ahead of the provider's.
const CLOCK_SECS: i64 = 60;

/// What the provider says about itself, the parts used here.
#[derive(Clone, Deserialize)]
struct Description {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    /// How a client may show its secret. Left out, it is Basic.
    token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

pub struct Provider {
    config: OidcConfig,
    client: reqwest::Client,
    known: Mutex<Option<(Description, Instant)>>,
}

#[derive(Deserialize)]
struct Tokens {
    id_token: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Several(Vec<String>),
}

/// What an ID token says.
#[derive(Deserialize)]
struct Claims {
    iss: String,
    sub: String,
    aud: Audience,
    azp: Option<String>,
    exp: f64,
    nonce: Option<String>,
    preferred_username: Option<String>,
    name: Option<String>,
    email: Option<String>,
}

impl Claims {
    /// What to call this person: as they sign in there, if the provider says.
    fn called(&self) -> String {
        let local = self.email.as_deref().and_then(|email| email.split('@').next());
        let names = [self.preferred_username.as_deref(), self.name.as_deref(), local];
        let plain = |name: &str| name.chars().filter(|c| *c != ':' && !c.is_control()).take(MAX_NAME).collect::<String>().trim().to_owned();
        names.into_iter().flatten().map(plain).find(|name| !name.is_empty()).unwrap_or_else(|| "reader".into())
    }
}

fn failed(why: impl std::fmt::Display) -> AppError {
    AppError::new(502, "provider_failed", format!("The sign-in provider did not answer as it should: {why}"))
}

fn expired() -> AppError {
    AppError::new(409, "provider_expired", "That sign-in is too old, or began in another browser. Start again.")
}

impl Provider {
    pub fn new(config: OidcConfig) -> Result<Self> {
        if config.issuer.starts_with("http://") {
            tracing::warn!("the sign-in provider is reached over plain HTTP: whoever is on the way can sign in as anyone");
        }
        // An answer that points elsewhere is not followed: the client's secret would go along.
        let client = reqwest::Client::builder().timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none()).build();
        Ok(Self { config, client: client.map_err(|e| AppError::internal(net::told(&e)))?, known: Mutex::new(None) })
    }

    pub fn name(&self) -> &str {
        &self.config.name
    }

    async fn answer<T: serde::de::DeserializeOwned>(&self, request: reqwest::RequestBuilder) -> Result<T> {
        let mut response = request.send().await.map_err(|e| failed(net::told(&e)))?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| failed(net::told(&e)))? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_ANSWER {
                return Err(failed("the answer is too long"));
            }
        }
        if !response.status().is_success() {
            // An error's name and words, as OAuth sends them, say what to set right; never the whole answer.
            #[derive(Deserialize, Default)]
            #[serde(default)]
            struct Why {
                error: String,
                error_description: String,
            }
            let why: Why = serde_json::from_slice(&body).unwrap_or_default();
            return Err(failed(format!("{} {} {}", response.status(), why.error, why.error_description).trim()));
        }
        serde_json::from_slice(&body).map_err(failed)
    }

    async fn description(&self) -> Result<Description> {
        if let Some((known, since)) = locked(&self.known).as_ref() {
            if since.elapsed() < DESCRIPTION_HOLDS {
                return Ok(known.clone());
            }
        }
        let issuer = self.config.issuer.trim_end_matches('/');
        let found: Description = self.answer(self.client.get(format!("{issuer}/.well-known/openid-configuration"))).await?;
        if found.issuer.trim_end_matches('/') != issuer {
            return Err(failed(format!("it calls itself {}, not {issuer}", found.issuer)));
        }
        // The ID token is trusted for having come over HTTPS from here.
        let fits = |address: &str| Url::parse(address).is_ok_and(|url| url.scheme() == "https" || (url.scheme() == "http" && issuer.starts_with("http://")));
        if !fits(&found.authorization_endpoint) || !fits(&found.token_endpoint) {
            return Err(failed("its addresses are not HTTPS"));
        }
        *locked(&self.known) = Some((found.clone(), Instant::now()));
        Ok(found)
    }

    /// Trades the code the browser brought back for who it stands for.
    async fn person(&self, code: &str, redirect: &str, verifier: &str, nonce: &str) -> Result<Claims> {
        let known = self.description().await?;
        let (id, secret) = (self.config.client_id.as_str(), self.config.client_secret.as_deref());
        let mut form = vec![("grant_type", "authorization_code"), ("code", code), ("redirect_uri", redirect), ("code_verifier", verifier)];
        let methods = known.token_endpoint_auth_methods_supported.as_deref();
        let basic = methods.is_none_or(|methods| methods.iter().any(|method| method == "client_secret_basic"));
        let mut request = self.client.post(&known.token_endpoint);
        match secret {
            Some(secret) if basic => request = request.basic_auth(percent(id), Some(percent(secret))),
            Some(secret) => form.extend([("client_id", id), ("client_secret", secret)]),
            None => form.push(("client_id", id)),
        }
        let tokens: Tokens = self.answer(request.form(&form)).await?;
        read_token(&tokens.id_token, &known.issuer, id, nonce, db::now())
    }
}

/// Reads an ID token that came straight from the provider. The connection vouches for it in
/// place of its signature (OpenID Connect Core, 3.1.3.7, point 6); what it says is checked all the same.
fn read_token(token: &str, issuer: &str, client: &str, nonce: &str, now: i64) -> Result<Claims> {
    let payload = token.split('.').nth(1).and_then(|part| B64.decode(part.trim_end_matches('=')).ok()).ok_or_else(|| failed("its token cannot be read"))?;
    let claims: Claims = serde_json::from_slice(&payload).map_err(|_| failed("its token cannot be read"))?;
    let ours = match &claims.aud {
        Audience::One(one) => one == client,
        Audience::Several(several) => several.iter().any(|one| one == client) && (several.len() == 1 || claims.azp.is_some()),
    };
    let wrong = match () {
        _ if claims.iss != issuer => "its token is another provider's",
        _ if !ours || claims.azp.as_deref().is_some_and(|azp| azp != client) => "its token is for another app",
        _ if claims.exp < (now - CLOCK_SECS) as f64 => "its token has run out",
        _ if claims.nonce.as_deref() != Some(nonce) => "its token is for another sign-in",
        _ if claims.sub.is_empty() || claims.sub.len() > 255 => "its token names nobody",
        _ => return Ok(claims),
    };
    Err(failed(wrong))
}

/// What the browser that left for the provider holds on to: the account being joined, or 0
/// when signing in, Mango's address in that browser, and the seal on both.
struct Trip {
    user: i64,
    base: String,
    text: String,
}

impl Trip {
    fn about(user: i64, base: &str) -> String {
        format!("provider:{user}:{base}")
    }
}

impl Auth {
    fn provider(&self) -> Result<&Provider> {
        self.provider.as_ref().filter(|_| self.on).ok_or_else(|| AppError::not_found("This Mango has no sign-in provider"))
    }

    fn trip_cookie(&self) -> String {
        format!("{}_away", self.cookie)
    }

    fn trip(&self, headers: &HeaderMap) -> Option<Trip> {
        let text = self.cookie_in(headers, &self.trip_cookie())?;
        let mut parts = text.splitn(3, '.');
        let (user, base, ticket) = (parts.next()?.parse().ok()?, String::from_utf8(B64.decode(parts.next()?).ok()?).ok()?, parts.next()?);
        self.holds(&Trip::about(user, &base), ticket, AWAY_SECS).then_some(Trip { user, base, text })
    }

    /// Where to send the browser, and the cookie it takes along. With `join`, coming back
    /// joins the signed-in account to whoever signed in there; that takes the password.
    async fn leave(&self, from: IpAddr, headers: &HeaderMap, asked: Leave) -> Result<(String, HeaderValue)> {
        let provider = self.provider()?;
        if !self.has_password() {
            return Err(setup_required());
        }
        let user = match asked.join {
            true => {
                let who = self.session(headers).ok_or_else(signed_out)?;
                self.confirm_password(from, &who, asked.password).await?;
                who.id
            }
            false => 0,
        };
        // A proxy may serve Mango under a path of its own, which only the browser knows.
        let folder = asked.folder.trim_matches('/');
        if folder.len() > 200 || !folder.bytes().all(|c| c.is_ascii_alphanumeric() || b"/-_.~".contains(&c)) {
            return Err(AppError::bad_request("Mango's address has a character in its path that the provider would not send back"));
        }
        let base = format!("{}{}{folder}", origin(headers)?, if folder.is_empty() { "" } else { "/" });
        let known = provider.description().await?;
        let trip = format!("{user}.{}.{}", B64.encode(&base), self.ticket(&Trip::about(user, &base))?);
        let mut url = Url::parse(&known.authorization_endpoint).map_err(failed)?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &provider.config.client_id)
            .append_pair("redirect_uri", &redirect(&base))
            .append_pair("scope", "openid profile email")
            .append_pair("state", &self.derived("state", &trip))
            .append_pair("nonce", &self.derived("nonce", &trip))
            .append_pair("code_challenge", &B64.encode(Sha256::digest(self.derived("verifier", &trip))))
            .append_pair("code_challenge_method", "S256");
        Ok((url.into(), self.cookie_line(&self.trip_cookie(), &trip, AWAY_SECS, headers)))
    }

    /// The browser is back. Answers whose session to start; nobody's when an account was joined.
    async fn back(&self, server: &Spaces, headers: &HeaderMap, asked: Back) -> Result<Option<i64>> {
        let provider = self.provider()?;
        let trip = self.trip(headers).ok_or_else(expired)?;
        if !asked.state.is_some_and(|state| state == self.derived("state", &trip.text)) {
            return Err(expired());
        }
        let Some(code) = asked.code else {
            let why = asked.error.unwrap_or_default();
            return Err(AppError::new(403, "provider_refused", format!("The sign-in provider said no: {}", why.chars().take(80).collect::<String>())));
        };
        let person = provider.person(&code, &redirect(&trip.base), &self.derived("verifier", &trip.text), &self.derived("nonce", &trip.text)).await?;
        if trip.user != 0 {
            // Still the same reader: a browser that changed hands on the way joins nothing.
            if self.session(headers).map(|who| who.id) != Some(trip.user) {
                return Err(expired());
            }
            self.join_person(trip.user, &person).await?;
            return Ok(None);
        }
        let (issuer, subject) = (person.iss.clone(), person.sub.clone());
        let find = "SELECT user_id FROM identities WHERE issuer = ?1 AND subject = ?2";
        let found = self.db.call(move |conn| Ok(conn.query_row(find, params![issuer, subject], |r| r.get(0)).optional()?)).await?;
        match found {
            Some(user) => Ok(Some(user)),
            None if provider.config.signup => {
                let account = self.add_person(&person).await?;
                if let Err(why) = server.create(account) {
                    let _ = self.remove(account).await;
                    return Err(why);
                }
                Ok(Some(account))
            }
            None => Err(AppError::new(403, "provider_unknown", "No account here is connected to that sign-in")),
        }
    }

    async fn join_person(&self, user: i64, person: &Claims) -> Result<()> {
        let (issuer, subject, name) = (person.iss.clone(), person.sub.clone(), person.called());
        self.db
            .call(move |conn| {
                conn.execute(
                    "INSERT INTO identities (user_id, issuer, subject, name, created_at) VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(user_id) DO UPDATE SET issuer = excluded.issuer, subject = excluded.subject, name = excluded.name, created_at = excluded.created_at",
                    params![user, issuer, subject, name, db::now()],
                )
                .map_err(|e| match e.sqlite_error_code() {
                    Some(rusqlite::ErrorCode::ConstraintViolation) => AppError::new(409, "provider_taken", "Another account here is connected to that sign-in"),
                    _ => e.into(),
                })?;
                Ok(())
            })
            .await
    }

    /// Makes a reader's account, without a password, for someone the provider let in.
    async fn add_person(&self, person: &Claims) -> Result<i64> {
        let (issuer, subject, name) = (person.iss.clone(), person.sub.clone(), person.called());
        let id = self
            .db
            .call(move |conn| {
                let tx = conn.transaction()?;
                // A name that is taken gets a number; it opens nothing of its first holder's.
                let mut free = name.clone();
                for n in 2.. {
                    if !tx.prepare("SELECT 1 FROM users WHERE name = ?1")?.exists([&free])? {
                        break;
                    }
                    free = format!("{} {n}", name.chars().take(MAX_NAME - 8).collect::<String>().trim_end());
                }
                let id = insert_account(&tx, &free, None, false)?;
                tx.execute(
                    "INSERT INTO identities (user_id, issuer, subject, name, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![id, issuer, subject, name, db::now()],
                )?;
                tx.commit()?;
                Ok(id)
            })
            .await?;
        self.reload().await?;
        Ok(id)
    }

    async fn joined(&self, headers: &HeaderMap) -> Result<Option<String>> {
        let who = self.session(headers).ok_or_else(signed_out)?;
        self.db.call(move |conn| Ok(conn.query_row("SELECT name FROM identities WHERE user_id = ?1", [who.id], |r| r.get(0)).optional()?)).await
    }

    async fn part(&self, from: IpAddr, headers: &HeaderMap, password: String) -> Result<()> {
        let who = self.session(headers).ok_or_else(signed_out)?;
        self.confirm_password(from, &who, password).await?;
        self.db
            .call(move |conn| {
                let tx = conn.transaction()?;
                tx.execute("DELETE FROM identities WHERE user_id = ?1", [who.id])?;
                still_opens(&tx, who.id, true)?;
                tx.commit()?;
                Ok(())
            })
            .await
    }
}

fn redirect(base: &str) -> String {
    format!("{base}/api/auth/provider/back")
}

#[derive(Default, Deserialize)]
pub struct Leave {
    #[serde(default)]
    join: bool,
    #[serde(default)]
    password: String,
    /// The path Mango's page is at.
    #[serde(default)]
    folder: String,
}

#[derive(Deserialize)]
pub struct Back {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

pub async fn status(State(server): State<Spaces>, headers: HeaderMap) -> Result<Json<serde_json::Value>> {
    Ok(Json(json!({ "joined": server.auth.joined(&headers).await? })))
}

pub async fn leave(State(server): State<Spaces>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(body): Json<Leave>) -> Result<Response> {
    let (url, cookie) = server.auth.leave(server.auth.caller(peer.ip(), &headers), &headers, body).await?;
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({ "url": url }))).into_response())
}

pub async fn part(
    State(server): State<Spaces>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Typed>,
) -> Result<Json<serde_json::Value>> {
    server.auth.part(server.auth.caller(peer.ip(), &headers), &headers, body.password).await?;
    Ok(Json(json!({ "ok": true })))
}

/// Where the provider sends the browser back to. A page is being opened, so whatever
/// happened is told by where it goes next.
pub async fn back(State(server): State<Spaces>, Query(asked): Query<Back>, headers: HeaderMap) -> Response {
    let auth = &server.auth;
    let done = match auth.back(&server, &headers, asked).await {
        Ok(Some(user)) => auth.start_session(user, agent(&headers)).await.map(Some),
        Ok(None) => Ok(None),
        Err(why) => Err(why),
    };
    // Up from this address to Mango's page, wherever a proxy put the two.
    let to = match &done {
        Ok(Some(_)) => "../../../".to_owned(),
        Ok(None) => "../../../#/settings/account".to_owned(),
        Err(why) => {
            tracing::warn!("a sign-in through the provider did not work: {}", why.message);
            let code = if why.code.starts_with("provider_") { why.code.as_str() } else { "provider_failed" };
            // Whoever is signed in was connecting their account: the page they left tells them.
            format!("../../../?signin={code}{}", if auth.session(&headers).is_some() { "#/settings/account" } else { "" })
        }
    };
    let mut response = axum::http::StatusCode::SEE_OTHER.into_response();
    let out = response.headers_mut();
    out.insert(header::LOCATION, HeaderValue::from_str(&to).unwrap_or_else(|_| HeaderValue::from_static("../../../")));
    out.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    out.append(header::SET_COOKIE, auth.cookie_line(&auth.trip_cookie(), "", 0, &headers));
    if let Ok(Some(token)) = done {
        out.append(header::SET_COOKIE, auth.cookie_for(&token, &headers));
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(claims: serde_json::Value) -> String {
        format!("e30.{}.", B64.encode(claims.to_string()))
    }

    #[test]
    fn a_token_must_be_for_this_sign_in() {
        let good = json!({ "iss": "https://id.example.org", "sub": "42", "aud": "mango", "exp": 1000, "nonce": "n", "preferred_username": "ada" });
        let read = |change: &[(&str, serde_json::Value)], now: i64| {
            let mut claims = good.clone();
            for (key, value) in change {
                claims[*key] = value.clone();
            }
            read_token(&token(claims), "https://id.example.org", "mango", "n", now)
        };
        assert_eq!(read(&[], 1000).unwrap().called(), "ada");
        assert!(read(&[("aud", json!(["mango"]))], 1000).is_ok());
        assert!(read(&[("aud", json!(["other", "mango"])), ("azp", json!("mango"))], 1000).is_ok());
        for (key, value) in [
            ("iss", json!("https://id.example.net")),
            ("aud", json!("other")),
            ("aud", json!(["other", "mango"])),
            ("azp", json!("other")),
            ("nonce", json!("m")),
            ("nonce", json!(null)),
            ("sub", json!("")),
        ] {
            assert!(read(&[(key, value.clone())], 1000).is_err(), "{key}: {value}");
        }
        assert!(read(&[], 1000 + CLOCK_SECS + 1).is_err(), "one that ran out");
        assert!(read_token("not a token", "https://id.example.org", "mango", "n", 0).is_err());
    }

    #[test]
    fn a_person_is_called_what_a_name_here_may_be() {
        let called = |claims: serde_json::Value| {
            let mut all = json!({ "iss": "", "sub": "", "aud": "", "exp": 0 });
            all.as_object_mut().unwrap().extend(claims.as_object().unwrap().clone());
            serde_json::from_value::<Claims>(all).unwrap().called()
        };
        assert_eq!(called(json!({ "preferred_username": " : ", "name": "Ada: L" })), "Ada L");
        assert_eq!(called(json!({ "email": "ada@example.org" })), "ada");
        assert_eq!(called(json!({})), "reader");
        assert!(clean_name(&called(json!({ "name": "x".repeat(200) }))).is_ok());
    }

    async fn opened(signup: bool) -> (Arc<Auth>, HeaderMap, IpAddr) {
        let oidc = OidcConfig { issuer: "https://id.example.org".into(), client_id: "mango".into(), name: "Example".into(), signup, client_secret: None };
        let front = Front { oidc: Some(oidc), ..Front::default() };
        let auth = Auth::open(Db::open(std::path::Path::new(":memory:")).unwrap(), true, 8787, Some("correct horse".into()), front).await.unwrap();
        *locked(&auth.provider.as_ref().unwrap().known) = Some((
            Description {
                issuer: "https://id.example.org".into(),
                authorization_endpoint: "https://id.example.org/auth?a=1".into(),
                token_endpoint: "https://id.example.org/token".into(),
                token_endpoint_auth_methods_supported: None,
            },
            Instant::now(),
        ));
        let headers = [(header::ORIGIN, "https://mango.example.org".parse().unwrap())].into_iter().collect();
        (auth, headers, "203.0.113.9".parse().unwrap())
    }

    #[tokio::test]
    async fn only_the_browser_that_left_comes_back() {
        let (auth, mut headers, from) = opened(false).await;
        let (url, cookie) = auth.leave(from, &headers, Leave::default()).await.unwrap();
        let asked: HashMap<String, String> = Url::parse(&url).unwrap().query_pairs().into_owned().collect();
        assert_eq!((asked["a"].as_str(), asked["redirect_uri"].as_str()), ("1", "https://mango.example.org/api/auth/provider/back"));
        assert!(auth.trip(&headers).is_none(), "without its cookie");

        let line = cookie.to_str().unwrap().split(';').next().unwrap().to_owned();
        headers.insert(header::COOKIE, line.parse().unwrap());
        let trip = auth.trip(&headers).unwrap();
        assert_eq!(asked["state"], auth.derived("state", &trip.text));
        assert_eq!(asked["code_challenge"], B64.encode(Sha256::digest(auth.derived("verifier", &trip.text))));
        assert_ne!(asked["nonce"], asked["state"]);
        // Another account's number in it breaks the seal.
        headers.insert(header::COOKIE, line.replace("=0.", "=1.").parse().unwrap());
        assert!(auth.trip(&headers).is_none());
        let (url, _) = auth.leave(from, &headers, Leave { folder: "/manga/".into(), ..Leave::default() }).await.unwrap();
        assert!(url.contains("redirect_uri=https%3A%2F%2Fmango.example.org%2Fmanga%2Fapi%2Fauth%2Fprovider%2Fback"), "{url}");
        assert_eq!(auth.leave(from, &headers, Leave { folder: "/a?b".into(), ..Leave::default() }).await.unwrap_err().status, 400);
        let join = Leave { join: true, password: "correct horse".into(), ..Leave::default() };
        assert_eq!(auth.leave(from, &headers, join).await.unwrap_err().code, "signed_out", "joining is for an account's holder");
    }

    fn person(sub: &str, name: &str) -> Claims {
        serde_json::from_value(json!({ "iss": "https://id.example.org", "sub": sub, "aud": "mango", "exp": 0, "preferred_username": name })).unwrap()
    }

    #[tokio::test]
    async fn a_name_that_matches_opens_nothing() {
        let (auth, _, from) = opened(true).await;
        let id = auth.add_person(&person("1", "Owner")).await.unwrap();
        let account = auth.account(id).unwrap();
        assert_eq!((account.name.as_str(), account.admin, account.has_password), ("Owner 2", false, false));
        assert_eq!(auth.login(from, "Owner 2", String::new(), "", String::new()).await.unwrap_err().code, "wrong_password", "no password is not an empty one");
        assert_eq!(auth.join_person(OWNER, &person("1", "Owner")).await.unwrap_err().code, "provider_taken");

        // Its holder may leave the provider only once there is another way in.
        let session = auth.start_session(id, String::new()).await.unwrap();
        let headers: HeaderMap = [(header::COOKIE, format!("mango_8787={session}").parse().unwrap())].into_iter().collect();
        assert_eq!(auth.joined(&headers).await.unwrap().as_deref(), Some("Owner"));
        assert_eq!(auth.part(from, &headers, String::new()).await.unwrap_err().code, "last_way_in");
        auth.change(from, &headers, String::new(), "a new password".into()).await.unwrap();
        assert_eq!(auth.part(from, &headers, "wrong".into()).await.unwrap_err().code, "wrong_password", "now that there is one, it is asked for");
        auth.part(from, &headers, "a new password".into()).await.unwrap();
        assert!(auth.joined(&headers).await.unwrap().is_none());
    }
}
