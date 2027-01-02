//! A source's site opened in a browser on this server, and shown to a person: to pass a check
//! that stops the source, or to sign in there.
//!
//! The browser is the extension host's. It runs in this Mango's own host or, where one is
//! named (`MANGO_WEBVIEW_URL`), in that of another Mango started with `mango web-view`: a
//! browser takes more memory and room than a small Mango has, and one is enough for many. Both
//! speak the same, so what is here does not care which. The source always lives in this
//! Mango's host: the page's address and cookies are asked of it, and what the page brought
//! back is handed to it.

use crate::{
    auth,
    config::{Config, Runtime},
    error::{AppError, Result},
    host::{Call, Host, Proxy},
};
use axum::{
    body::{to_bytes, Body},
    extract::{Query, Request, State},
    http::{header, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

/// Longer than the host waits for something new to show.
const PATIENCE: Duration = Duration::from_secs(45);
/// The largest answer or request passed on.
const MOST: usize = 16 << 20;
/// How many web views a Mango that serves others shows at once, unless it is told.
const SESSIONS: usize = 3;
const TOKEN_LEN: usize = 16;

/// Another Mango's web view.
struct Far {
    url: String,
    token: String,
    http: reqwest::Client,
}

/// One that is open.
#[derive(Clone)]
struct Open {
    account: i64,
    source: i64,
    /// Whether what a passed check gave has been handed to the source.
    handed: bool,
}

pub struct WebViews {
    host: Arc<Host>,
    far: Option<Far>,
    open: Mutex<HashMap<String, Open>>,
}

/// The size of the screen the page is shown on.
#[derive(Deserialize)]
#[serde(default)]
pub struct Size {
    width: u32,
    height: u32,
    scale: f64,
}

impl Default for Size {
    fn default() -> Self {
        Self { width: 1000, height: 700, scale: 1.0 }
    }
}

/// What the host says of a page beside its picture, as far as Mango itself reads it.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Head {
    passed: bool,
}

/// The answer of the host starts with the length of its JSON in four bytes; the picture follows.
fn head(news: &[u8]) -> Option<Head> {
    let (length, rest) = news.split_first_chunk::<4>()?;
    serde_json::from_slice(rest.get(..u32::from_be_bytes(*length) as usize)?).ok()
}

impl WebViews {
    pub fn new(host: Arc<Host>, cfg: &Config) -> std::result::Result<Arc<Self>, String> {
        let far = match &cfg.host.webview_url {
            None => None,
            Some(url) => {
                let token = cfg.host.webview_token.clone().ok_or("MANGO_WEBVIEW_URL needs MANGO_WEBVIEW_TOKEN, the token that Mango was given")?;
                let http = reqwest::Client::builder().no_proxy().timeout(PATIENCE).build().map_err(|e| e.to_string())?;
                Some(Far { url: url.trim_end_matches('/').to_owned(), token, http })
            }
        };
        Ok(Arc::new(Self { host, far, open: Mutex::default() }))
    }

    fn views(&self) -> std::sync::MutexGuard<'_, HashMap<String, Open>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sends one call to the browser, wherever it runs, and reads the answer whole.
    async fn browser(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Vec<u8>> {
        let Some(far) = &self.far else {
            return self.host.raw(method, path, body, PATIENCE).await;
        };
        let mut request = far.http.request(method, format!("{}{path}", far.url)).bearer_auth(&far.token);
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await.map_err(|e| {
            tracing::warn!("the web view at MANGO_WEBVIEW_URL did not answer: {e}");
            AppError::new(503, "web_view_away", "The web view does not answer. Try again in a few minutes.")
        })?;
        if response.status().is_success() {
            return Ok(response.bytes().await.map_err(|e| AppError::new(502, "web_view_away", format!("The web view broke off: {e}")))?.to_vec());
        }
        let status = response.status().as_u16();
        let said: Value = response.json().await.unwrap_or(Value::Null);
        let (code, message) = (said["error"]["code"].as_str().unwrap_or("web_view_away"), said["error"]["message"].as_str().unwrap_or("The web view failed"));
        // Never passed on as it is: it would sign the reader out.
        Err(AppError::new(if status == 401 { 502 } else { status }, code, message))
    }

    async fn ask(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Value> {
        let answer = self.browser(method, path, body).await?;
        serde_json::from_slice(&answer).map_err(|e| AppError::new(502, "host_error", format!("Unreadable answer from the web view: {e}")))
    }

    /// Opens a source's site. An account has one web view: the one before it is closed.
    pub async fn open(&self, account: i64, source: i64, size: Size) -> Result<String> {
        let before: Vec<String> = self.views().iter().filter(|(_, open)| open.account == account).map(|(id, _)| id.clone()).collect();
        for id in before {
            let _ = self.close(account, &id).await;
        }
        let mut page: Value = self.host.call(Method::GET, &format!("/sources/{source}/web-view"), None, Call { source: Some(source), ..Call::default() }).await?;
        page["width"] = size.width.into();
        page["height"] = size.height.into();
        page["scale"] = size.scale.into();
        // The page goes out the way the source does: a check is passed for one address.
        let proxy: Proxy = self.host.proxy_in_use();
        if !proxy.url.is_empty() {
            page["proxy"] = serde_json::to_value(&proxy).map_err(|e| AppError::internal(e.to_string()))?;
        }
        let made = self.ask(Method::POST, "/web-views", Some(&page)).await?;
        let id = made["id"].as_str().filter(|id| known(id)).ok_or_else(|| AppError::new(502, "host_error", "The web view did not open"))?.to_owned();
        self.views().insert(id.clone(), Open { account, source, handed: false });
        Ok(id)
    }

    /// The view `id`, if it is this account's.
    fn of(&self, account: i64, id: &str) -> Result<Open> {
        self.views().get(id).filter(|open| open.account == account).cloned().ok_or_else(closed)
    }

    /// What is new on the page since picture `after` and news `seen`; waits for it a while. What
    /// a passed check gave reaches the source before the reader hears that it was passed. True:
    /// that happened just now.
    pub async fn news(&self, account: i64, id: &str, after: u64, seen: u64) -> Result<(Vec<u8>, Option<i64>)> {
        let open = self.of(account, id)?;
        let news = match self.browser(Method::GET, &format!("/web-views/{id}?after={after}&seen={seen}"), None).await {
            Err(e) if e.code == "web_view_closed" || e.code == "not_found" => {
                self.views().remove(id);
                return Err(closed());
            }
            answer => answer?,
        };
        let mut passed = None;
        if !open.handed && head(&news).is_some_and(|head| head.passed) {
            self.hand_over(id, open.source).await?;
            passed = Some(open.source);
            if let Some(open) = self.views().get_mut(id) {
                open.handed = true;
            }
        }
        Ok((news, passed))
    }

    async fn hand_over(&self, id: &str, source: i64) -> Result<()> {
        let brought = self.ask(Method::GET, &format!("/web-views/{id}/cookies"), None).await?;
        let _: Value =
            self.host.call(Method::POST, &format!("/sources/{source}/web-view"), Some(&brought), Call { source: Some(source), ..Call::default() }).await?;
        Ok(())
    }

    /// Passes on what the reader did: `[{type, x, y, …}]`.
    pub async fn does(&self, account: i64, id: &str, events: &Value) -> Result<()> {
        self.of(account, id)?;
        self.ask(Method::POST, &format!("/web-views/{id}"), Some(&json!({ "events": events }))).await?;
        Ok(())
    }

    /// Closes one. The source gets the site's cookies first, a sign-in made there among them.
    pub async fn close(&self, account: i64, id: &str) -> Result<i64> {
        let open = self.of(account, id)?;
        let handed = self.hand_over(id, open.source).await;
        self.views().remove(id);
        let shut = self.browser(Method::DELETE, &format!("/web-views/{id}"), None).await;
        if self.far.is_none() {
            self.host.leave_browser();
        }
        match (handed, shut) {
            // It was gone already, with nothing left to hand over.
            (Err(e), _) | (_, Err(e)) if e.code == "web_view_closed" => Ok(open.source),
            (Err(e), _) => Err(e),
            _ => Ok(open.source),
        }
    }
}

fn closed() -> AppError {
    AppError::new(404, "web_view_closed", "The web view was closed. Open it again.")
}

/// The name of a web view is made by the host, and goes into the addresses asked of it.
fn known(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

// ---------- for other Mangos ----------

#[derive(Deserialize)]
struct Asked {
    challenge: String,
}

struct Service {
    host: Arc<Host>,
    /// The hash of the token: comparing hashes tells nothing of the token by how long it takes.
    token: [u8; 32],
}

/// `mango web-view`: nothing but the browser, for Mangos that name this one. No library, no
/// accounts. The host starts with the first page and stops soon after the last.
pub async fn serve(mut cfg: Config, instance: String, shutdown: impl std::future::Future<Output = ()> + Send + 'static) -> std::result::Result<(), String> {
    let token =
        cfg.host.webview_token.take().ok_or(format!("MANGO_WEBVIEW_TOKEN must be set, to {TOKEN_LEN} characters or more: whoever has it uses this browser"))?;
    cfg.host.webview = true;
    // The browser is the Java host's.
    if cfg.light() {
        return Err("the browser comes with the Java host, which the light build leaves out: use the full image, or the build with Java".into());
    }
    cfg.host.runtime = Some(Runtime::Java);
    cfg.host.webview_shared = true;
    cfg.host.webview_sessions = Some(cfg.host.webview_sessions.unwrap_or(SESSIONS));
    let host = Host::new(cfg.host.clone(), cfg.host_dir(), &cfg.data_dir).map_err(|e| e.to_string())?;
    if let Some(why) = host.no_web_view() {
        return Err(why.into());
    }
    tokio::spawn(host.clone().monitor());
    let listener = tokio::net::TcpListener::bind(&cfg.listen).await.map_err(|e| format!("cannot listen on {}: {e}", cfg.listen))?;
    tracing::info!("the web view of other Mangos on http://{}", cfg.listen);
    let service = Arc::new(Service { host: host.clone(), token: Sha256::digest(token.as_bytes()).into() });
    let app = Router::new()
        .route("/web-views", post(pass_on))
        .route("/web-views/{id}", get(pass_on).post(pass_on).delete(pass_on))
        .route("/web-views/{id}/cookies", get(pass_on))
        .layer(middleware::from_fn_with_state(service.clone(), with_token))
        .route("/health", get(|| async { Json(json!({ "ok": true })) }))
        // Where `mango health` asks a Mango to show that it is the one that runs on its data folder.
        .route("/api/auth", get(|Query(asked): Query<Asked>| async move { Json(vouch(&instance, &asked.challenge)) }))
        .with_state(service);
    let served = axum::serve(listener, app).with_graceful_shutdown(shutdown).await;
    host.stop().await;
    served.map_err(|e| e.to_string())
}

/// What `mango health` wants to hear: only the one that wrote `instance` down can say it.
fn vouch(instance: &str, challenge: &str) -> Value {
    let fits = challenge.len() == 32 && challenge.bytes().all(|b| b.is_ascii_hexdigit());
    json!({ "proof": fits.then(|| auth::answer_to(instance, challenge)) })
}

async fn with_token(State(service): State<Arc<Service>>, request: Request, next: Next) -> Response {
    let given = request.headers().get(header::AUTHORIZATION).and_then(|value| value.to_str().ok()).and_then(|value| value.strip_prefix("Bearer "));
    if given.is_none_or(|given| <[u8; 32]>::from(Sha256::digest(given.as_bytes())) != service.token) {
        return AppError::new(401, "unauthorized", "MANGO_WEBVIEW_TOKEN is not this web view’s").into_response();
    }
    next.run(request).await
}

/// Hands a call to the host as it came, and its answer back.
async fn pass_on(State(service): State<Arc<Service>>, request: Request) -> Result<Response> {
    let (head, body) = request.into_parts();
    let bytes = to_bytes(body, MOST).await.map_err(|_| AppError::bad_request("The request is too large"))?;
    let body: Option<Value> = if bytes.is_empty() { None } else { Some(serde_json::from_slice(&bytes).map_err(|_| AppError::bad_request("Not JSON"))?) };
    let path = head.uri.path_and_query().map_or("/", |path| path.as_str());
    let answer = service.host.raw(head.method.clone(), path, body.as_ref(), PATIENCE).await?;
    if head.method == Method::DELETE {
        service.host.leave_browser();
    }
    Ok((StatusCode::OK, [(header::CONTENT_TYPE, "application/octet-stream")], Body::from(answer)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_of_an_answer_is_read() {
        let news = |json: &str, picture: &[u8]| [&(json.len() as u32).to_be_bytes()[..], json.as_bytes(), picture].concat();
        assert!(head(&news(r#"{"passed":true,"at":3}"#, b"\xff\xd8")).unwrap().passed);
        assert!(!head(&news(r#"{"at":3}"#, b"")).unwrap().passed);
        // One that broke off says nothing.
        assert!(head(&news(r#"{"passed":true}"#, b"")[..9]).is_none());
        assert!(head(b"\0\0").is_none());
        assert!(head(&[0xff; 12]).is_none());
    }

    #[test]
    fn the_health_check_hears_from_the_right_one() {
        let challenge = "0123456789abcdef0123456789abcdef";
        assert_eq!(vouch("mine", challenge)["proof"], auth::answer_to("mine", challenge));
        assert_ne!(vouch("mine", challenge), vouch("another", challenge));
        assert_eq!(vouch("mine", "anything else")["proof"], Value::Null);
    }

    #[test]
    fn only_the_hosts_names_go_into_an_address() {
        assert!(known("5ea48eefe1a5f1f14571790b7c4bb1e5"));
        for wrong in ["", "../health", "a/b", "a?b", &"a".repeat(65)] {
            assert!(!known(wrong), "{wrong} was taken");
        }
    }
}
