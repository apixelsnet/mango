//! The extension host without Java: `mango extensions`.
//!
//! Runs Mihon-compatible extensions in a Rust interpreter, the package `mango-ext-runtime`,
//! and answers the same calls over loopback HTTP as the Java host does. The contract is
//! `mango-extension-host/protocol/openapi.yaml`. It is a process of its own: an extension is
//! other people's code, and what goes wrong in it does not take Mango along. The core starts
//! it, tells it all it needs through its environment, and stops it; see `host.rs`.

mod copies;
mod former;
mod outside;

use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path as Part, Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Router,
};
use copies::{Copies, Copy, Lost, MEMORY};
use mango_ext_runtime::{meter, Chapter, Error, Filter, Kind, Page, Setting, Source, Title, Titles};
use outside::{Way, Wishes, BANNED_SAYS, CHECK_SAYS, STILL_BANNED_SAYS, UNSEEN_SAYS, UNSOLVED_SAYS};
use reqwest::Url;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, Mutex, MutexGuard, RwLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Mutex as Turn, RwLock as Together};

const PROTOCOL: &str = "8";
/// The largest picture passed on, in bytes. The core reads no more than this either.
const MAX_IMAGE: usize = 64 << 20;
/// The largest request. An extension's file comes in one, as text.
const MAX_BODY: usize = 128 << 20;
/// What all extensions together may hold in memory before the call that wants more is ended.
const ALL_MEMORY: usize = MEMORY + (96 << 20);
/// What those at rest may hold: one that works then has all it may have.
const AT_REST: usize = ALL_MEMORY - MEMORY;
/// How long a call waits for the memory of others before it is tried again.
const ROOM_WAIT: Duration = Duration::from_millis(300);
/// How long a page that needs the memory for itself waits for the others to finish.
const ALONE_WAIT: Duration = Duration::from_secs(15);
/// How many extensions stay open while they have nothing to do.
const OPEN: usize = 24;
const TIDY_EVERY: Duration = Duration::from_secs(5);

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

/// None: there is no such file, or what is in it makes no sense, which is said.
fn read_json<T: DeserializeOwned>(file: &Path) -> Option<T> {
    let text = std::fs::read(file).ok()?;
    serde_json::from_slice(&text).inspect_err(|why| eprintln!("{} cannot be read, and is made anew: {why}", file.display())).ok()
}

/// Written beside its place and moved over it, so a stop or a full disk half way leaves the old one.
fn write_json<T: Serialize + ?Sized>(file: &Path, what: &T) -> std::io::Result<()> {
    write(file, &serde_json::to_vec(what)?)
}

fn write(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut part = file.as_os_str().to_owned();
    part.push(".part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, file)
}

/// What a call answers in place of what was asked.
#[derive(Debug)]
pub struct Problem {
    status: u16,
    code: &'static str,
    message: String,
    /// Seconds the site asked to be left alone for, when it said.
    retry_after: Option<u64>,
    /// There was not enough memory for it.
    memory: bool,
}

impl Problem {
    fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self { status, code, message: message.into(), retry_after: None, memory: false }
    }

    fn bad(what: &str) -> Self {
        Self::new(400, "bad_request", format!("Missing or invalid field: {what}"))
    }

    fn source(message: impl Into<String>) -> Self {
        Self::new(502, "source_error", message)
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let mut error = json!({ "code": self.code, "message": self.message });
        if let Some(wait) = self.retry_after {
            error["retryAfter"] = wait.into();
        }
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        answer(status, &json!({ "error": error }))
    }
}

type Answer = Result<Response, Problem>;

fn answer<T: Serialize + ?Sized>(status: StatusCode, what: &T) -> Response {
    match serde_json::to_vec(what) {
        Ok(bytes) => (status, [(header::CONTENT_TYPE, "application/json; charset=utf-8")], bytes).into_response(),
        Err(why) => (StatusCode::INTERNAL_SERVER_ERROR, why.to_string()).into_response(),
    }
}

fn fine<T: Serialize + ?Sized>(what: &T) -> Answer {
    Ok(answer(StatusCode::OK, what))
}

// ---------- what goes over the wire ----------

/// An installed extension, as the list on the disk has it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Installed {
    pkg: String,
    /// The name of its file, in the folder of all of them.
    file: String,
    name: String,
    version_name: String,
    version_code: i64,
    lib: String,
    content_warning: i32,
    sources: Vec<WireSource>,
}

impl Installed {
    /// As the core is told of it.
    fn told(&self) -> Value {
        let mut told = serde_json::to_value(self).unwrap_or_default();
        if let Some(told) = told.as_object_mut() {
            told.remove("file");
        }
        told
    }

    fn has(&self, source: i64) -> bool {
        self.sources.iter().any(|known| known.id == source.to_string())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireSource {
    /// A 64-bit number, as text.
    id: String,
    name: String,
    lang: String,
    base_url: String,
    supports_latest: bool,
}

impl From<&Source> for WireSource {
    fn from(source: &Source) -> Self {
        Self {
            id: source.id.to_string(),
            name: source.name.clone(),
            lang: source.lang.clone(),
            base_url: source.base_url.clone(),
            supports_latest: source.supports_latest,
        }
    }
}

fn filled(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

/// A source's own notes on a title or a chapter: an object here, text to the extension.
fn notes(memo: Option<String>) -> Value {
    memo.and_then(|text| serde_json::from_str(&text).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

fn noted(memo: Value) -> Option<String> {
    memo.as_object().filter(|notes| !notes.is_empty()).map(|_| memo.to_string())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireTitle {
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    genre: Option<String>,
    #[serde(default)]
    status: i32,
    #[serde(default)]
    thumbnail_url: Option<String>,
    #[serde(default)]
    update_strategy: Option<String>,
    #[serde(default)]
    initialized: bool,
    #[serde(default)]
    memo: Value,
}

impl From<Title> for WireTitle {
    fn from(title: Title) -> Self {
        Self {
            url: title.url,
            title: title.title,
            artist: filled(title.artist),
            author: filled(title.author),
            description: filled(title.description),
            genre: filled(title.genre),
            status: title.status,
            thumbnail_url: filled(title.thumbnail_url),
            update_strategy: Some(filled(title.update_strategy).unwrap_or_else(|| "ALWAYS_UPDATE".into())),
            initialized: false,
            memo: notes(title.memo),
        }
    }
}

impl From<WireTitle> for Title {
    fn from(wire: WireTitle) -> Self {
        Self {
            url: wire.url,
            title: wire.title,
            artist: wire.artist.unwrap_or_default(),
            author: wire.author.unwrap_or_default(),
            description: wire.description.unwrap_or_default(),
            genre: wire.genre.unwrap_or_default(),
            status: wire.status,
            thumbnail_url: wire.thumbnail_url.unwrap_or_default(),
            update_strategy: wire.update_strategy.unwrap_or_else(|| "ALWAYS_UPDATE".into()),
            memo: noted(wire.memo),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WireTitles {
    mangas: Vec<WireTitle>,
    has_next_page: bool,
}

impl From<Titles> for WireTitles {
    fn from(found: Titles) -> Self {
        Self { mangas: found.titles.into_iter().map(WireTitle::from).collect(), has_next_page: found.more }
    }
}

fn unknown_number() -> f32 {
    -1.0
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireChapter {
    url: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    date_upload: i64,
    #[serde(default = "unknown_number")]
    chapter_number: f32,
    #[serde(default)]
    scanlator: Option<String>,
    #[serde(default)]
    memo: Value,
}

impl From<Chapter> for WireChapter {
    fn from(chapter: Chapter) -> Self {
        Self {
            url: chapter.url,
            name: chapter.name,
            date_upload: chapter.date_upload,
            chapter_number: chapter.chapter_number,
            scanlator: filled(chapter.scanlator),
            memo: notes(chapter.memo),
        }
    }
}

impl From<WireChapter> for Chapter {
    fn from(wire: WireChapter) -> Self {
        Self {
            url: wire.url,
            name: wire.name,
            date_upload: wire.date_upload,
            chapter_number: wire.chapter_number,
            scanlator: wire.scanlator.unwrap_or_default(),
            memo: noted(wire.memo),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WirePage {
    #[serde(default)]
    index: i32,
    #[serde(default)]
    url: String,
    #[serde(default)]
    image_url: Option<String>,
}

impl From<Page> for WirePage {
    fn from(page: Page) -> Self {
        Self { index: page.index, url: page.url, image_url: filled(page.image_url) }
    }
}

impl From<WirePage> for Page {
    fn from(wire: WirePage) -> Self {
        Self { index: wire.index, name: String::new(), url: wire.url, image_url: wire.image_url.unwrap_or_default() }
    }
}

/// One thing a source lets its user set, as the page that shows them reads it.
fn setting_json(setting: &Setting) -> Value {
    let mut told = json!({
        "position": setting.position,
        "key": setting.key,
        "title": setting.title,
        "summary": setting.summary,
        "enabled": setting.enabled,
        "visible": setting.visible,
        "type": setting.kind,
    });
    match setting.kind.as_str() {
        "switch" | "text" => told["value"] = setting.value.clone(),
        "list" | "multi" => {
            told["value"] = setting.value.clone();
            told["entries"] = json!(setting.entries);
            told["entryValues"] = json!(setting.entry_values);
        }
        _ => {}
    }
    if setting.kind == "text" {
        told["dialogTitle"] = json!(setting.dialog_title);
        told["dialogMessage"] = json!(setting.dialog_message);
    }
    told
}

/// A filter as the reader is shown it. Its place in the list names it.
fn filter_json(filter: &Filter) -> Value {
    let kind = match filter.kind.as_str() {
        known @ ("select" | "text" | "checkbox" | "tristate" | "sort" | "group" | "separator") => known,
        _ => "header",
    };
    let mut told = json!({ "name": filter.name, "type": kind });
    match kind {
        "group" => told["filters"] = filter.children.iter().map(filter_json).collect(),
        "select" | "sort" => {
            told["state"] = filter.state.clone();
            told["values"] = json!(filter.options);
        }
        "text" | "checkbox" | "tristate" => told["state"] = filter.state.clone(),
        _ => {}
    }
    told
}

/// Sets the filters a search names, `[{position, state}]`, on the list the source has made.
/// A group's state is such a list again, for the filters inside it.
fn apply(filters: &mut [Filter], changes: &[Value]) -> Result<(), Problem> {
    for change in changes {
        let change = change.as_object().ok_or_else(|| Problem::bad("filters"))?;
        let at = change.get("position").and_then(Value::as_i64).unwrap_or(-1);
        let found = usize::try_from(at).ok().and_then(|at| filters.get_mut(at));
        let filter = found.ok_or_else(|| Problem::bad(&format!("filters: nothing at {at}, read the filters again")))?;
        let given = change.get("state").unwrap_or(&Value::Null);
        let within = |most: usize| given.as_u64().filter(|index| (*index as usize) < most).map(Value::from);
        let state = match filter.kind.as_str() {
            "select" => within(filter.options.len()),
            "tristate" => within(3),
            "text" => given.as_str().map(Value::from),
            "checkbox" => given.as_bool().map(Value::from),
            "sort" if given.is_null() => Some(Value::Null),
            "sort" => given["index"].as_u64().filter(|index| (*index as usize) < filter.options.len()).map(|index| {
                let ascending = given["ascending"].as_bool().unwrap_or(false);
                json!({ "index": index, "ascending": ascending })
            }),
            "group" => match given.as_array() {
                Some(inner) => {
                    apply(&mut filter.children, inner)?;
                    continue;
                }
                None => None,
            },
            _ => None,
        };
        let wrong = || Problem::bad(&format!("filters: the state for \"{}\" at {at} is not one it takes, read the filters again", filter.name));
        filter.state = state.ok_or_else(wrong)?;
    }
    Ok(())
}

// ---------- the extensions ----------

/// One that is installed, and its copies.
#[derive(Clone)]
struct Held {
    entry: Arc<Installed>,
    copies: Copies,
}

struct Extensions {
    folder: PathBuf,
    /// The Java host's folder, whose settings are taken over.
    former: Option<PathBuf>,
    way: Arc<Way>,
    limit: Duration,
    installed: RwLock<BTreeMap<String, Held>>,
    /// Installs and removals run one at a time.
    changes: Turn<()>,
    /// Sources with a page that did not fit in memory beside others. Theirs go one after another.
    large: Mutex<HashSet<i64>>,
    large_page: Turn<()>,
    /// Pages are fetched side by side; one that needs the memory for itself holds all of it.
    pages_together: Together<()>,
    /// Which copy made a source's last page list: some keep what its pages need to themselves.
    lists: Mutex<std::collections::HashMap<i64, usize>>,
    token: [u8; 32],
    asked: Mutex<Instant>,
}

/// What an answer's trouble is called after: the source, and what was asked of it.
struct Asked {
    source: i64,
    what: String,
    since: Instant,
}

impl Extensions {
    fn list_file(&self) -> PathBuf {
        self.folder.join("installed.json")
    }

    fn copies(&self, pkg: &str, file: &str) -> Copies {
        Copies::new(pkg, self.folder.join("files").join(file), &self.folder.join("settings"), self.way.clone(), self.limit)
    }

    fn all(&self) -> std::sync::RwLockReadGuard<'_, BTreeMap<String, Held>> {
        self.installed.read().unwrap_or_else(|e| e.into_inner())
    }

    fn hold(&self, entry: Installed, copies: Copies) -> Option<Held> {
        let pkg = entry.pkg.clone();
        self.installed.write().unwrap_or_else(|e| e.into_inner()).insert(pkg, Held { entry: Arc::new(entry), copies })
    }

    fn save_list(&self) -> Result<(), Problem> {
        let list: BTreeMap<String, Installed> = self.all().iter().map(|(pkg, held)| (pkg.clone(), (*held.entry).clone())).collect();
        write_json(&self.list_file(), &list).map_err(|e| Problem::new(500, "internal", format!("the list of extensions could not be written down: {e}")))
    }

    /// Reads which extensions are installed. A list that cannot be read is made again from
    /// the files: they were checked when they were installed, and say what is in them.
    async fn recall(&self) {
        let files = self.folder.join("files");
        let there = |name: &str| plain_name(name) && files.join(name).is_file();
        let unread = self.list_file().is_file();
        match read_json::<BTreeMap<String, Installed>>(&self.list_file()) {
            Some(list) => {
                for entry in list.into_values().filter(|entry| valid_pkg(&entry.pkg) && there(&entry.file)) {
                    let copies = self.copies(&entry.pkg, &entry.file);
                    self.hold(entry, copies);
                }
            }
            None if unread => {
                let mut found: Vec<(SystemTime, String)> = std::fs::read_dir(&files)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.file_name().into_string().ok()?)))
                    .filter(|(_, name)| name.ends_with(".apk"))
                    .collect();
                found.sort();
                for (_, name) in found {
                    match self.look_at(&name, None).await {
                        Ok((entry, copies)) => drop(self.hold(entry, copies)),
                        Err(why) => eprintln!("{name} is left out: {}", why.message),
                    }
                }
                if let Err(why) = self.save_list() {
                    eprintln!("{}", why.message);
                }
            }
            None => {}
        }
        // Files no installed extension owns: an install that was cut short leaves one.
        let owned: HashSet<String> = self.all().values().map(|held| held.entry.file.clone()).collect();
        for entry in std::fs::read_dir(&files).into_iter().flatten().flatten() {
            if entry.file_name().to_str().is_none_or(|name| !owned.contains(name)) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// Opens a file of the folder and gives what it says of itself, with the copy that did.
    /// `asked` is the extension it has to be.
    async fn look_at(&self, file: &str, asked: Option<&str>) -> Result<(Installed, Copies), Problem> {
        let refused = |why: String| Problem::new(422, "bad_extension", why);
        // Its settings are kept under its name, which only the file itself tells.
        let pkg = match asked {
            Some(pkg) => pkg.to_owned(),
            None => opened(self.copies("unnamed", file).run(|copy| Ok(copy.extension.info().package_id.clone())).await)?,
        };
        if !valid_pkg(&pkg) {
            return Err(refused("Unsafe package name".into()));
        }
        let copies = self.copies(&pkg, file);
        let look = || copies.run(|copy| Ok((copy.extension.info().clone(), copy.sources.clone())));
        let (mut info, mut sources) = opened(look().await)?;
        if info.package_id != pkg {
            return Err(refused(format!("The file is {}, not the extension that was asked for", info.package_id)));
        }
        // How many sources it has may be a setting itself, so what is taken over may bring more.
        for _ in 0..3 {
            let ids: Vec<i64> = sources.iter().map(|source| source.id).collect();
            if !self.former.as_ref().is_some_and(|former| copies.take_over(former, &ids)) {
                break;
            }
            copies.close();
            (info, sources) = opened(look().await)?;
        }
        let entry = Installed {
            file: file.to_owned(),
            name: filled(info.name).unwrap_or_else(|| pkg.clone()),
            version_name: info.version_name,
            version_code: info.version_code,
            lib: info.extension_lib,
            content_warning: info.content_warning,
            sources: sources.iter().map(WireSource::from).collect(),
            pkg,
        };
        Ok((entry, copies))
    }

    async fn install(&self, body: &Value) -> Result<Value, Problem> {
        use base64::Engine;
        let _one_at_a_time = self.changes.lock().await;
        let text = |key: &str| body[key].as_str();
        let expected = text("sha256").ok_or_else(|| Problem::bad("sha256"))?.to_ascii_lowercase();
        // The core hands over the file it has just checked; a URL is downloaded here instead.
        let bytes = match (text("jar"), text("url")) {
            (Some(given), _) => base64::engine::general_purpose::STANDARD.decode(given).map_err(|_| Problem::bad("jar is not base64"))?,
            (None, Some(url)) if url.split('?').next().is_some_and(|path| path.ends_with(".apk")) => download(url).await?,
            (None, Some(_)) => return Err(Problem::new(501, "jar_not_supported", "This host installs .apk extensions only")),
            (None, None) => return Err(Problem::bad("jar or url")),
        };
        if hex::encode(Sha256::digest(&bytes)) != expected {
            return Err(Problem::new(422, "sha256_mismatch", "The extension file does not match the expected sha256"));
        }
        let asked = text("pkg").filter(|pkg| valid_pkg(pkg));
        let listed = body["versionCode"].as_i64().or_else(|| text("versionCode")?.parse().ok());

        // A file name of its own each time, so that the old file is there until the new one is in its place.
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let file = format!("{}-{now}.apk", asked.unwrap_or("extension"));
        let path = self.folder.join("files").join(&file);
        write(&path, &bytes).map_err(|e| Problem::new(500, "internal", format!("the extension could not be written down: {e}")))?;
        drop(bytes);
        let looked = self.look_at(&file, asked).await.and_then(|(entry, copies)| {
            // An older version would bring back what an update had put right.
            if listed.is_some_and(|listed| entry.version_code < listed) {
                return Err(Problem::new(422, "bad_extension", "The file is an older version than the store lists"));
            }
            Ok((entry, copies))
        });
        let (entry, copies) = match looked {
            Ok(found) => found,
            Err(why) => {
                let _ = std::fs::remove_file(&path);
                return Err(why);
            }
        };
        let told = entry.told();
        let before = self.hold(entry, copies);
        self.save_list()?;
        if let Some(before) = before {
            before.copies.close();
            let _ = std::fs::remove_file(self.folder.join("files").join(&before.entry.file));
        }
        Ok(told)
    }

    async fn remove(&self, pkg: &str) -> Result<(), Problem> {
        let _one_at_a_time = self.changes.lock().await;
        let Some(gone) = self.installed.write().unwrap_or_else(|e| e.into_inner()).remove(pkg) else { return Ok(()) };
        gone.copies.close();
        self.save_list()?;
        let _ = std::fs::remove_file(self.folder.join("files").join(&gone.entry.file));
        Ok(())
    }

    fn of_source(&self, source: i64) -> Result<Held, Problem> {
        let none = || Problem::new(404, "unknown_source", format!("No installed extension provides source {source}"));
        self.all().values().find(|held| held.entry.has(source)).cloned().ok_or_else(none)
    }

    /// Asks something of a source, and says what went wrong in words for the reader. The log
    /// names the source and what was asked, so that failures can be told apart.
    async fn ask<T: Send + 'static>(
        &self,
        source: i64,
        what: impl Into<String>,
        work: impl FnOnce(&Copy) -> Result<T, Error> + Clone + Send + 'static,
    ) -> Result<T, Problem> {
        self.ask_one(source, what, work).await.map(|(_, found)| found)
    }

    async fn ask_one<T: Send + 'static>(
        &self,
        source: i64,
        what: impl Into<String>,
        work: impl FnOnce(&Copy) -> Result<T, Error> + Clone + Send + 'static,
    ) -> Result<(usize, T), Problem> {
        let asked = Asked { source, what: what.into(), since: Instant::now() };
        let held = self.of_source(source)?;
        self.make_room(AT_REST);
        let again = work.clone();
        let (mut number, mut outcome) = held.copies.run(move |copy| copy.source(source).and_then(|_| work(copy))).await;
        // Others were at work too, and there was not enough for all of them.
        if matches!(&outcome, Ok(Err(why)) if why.kind == Kind::Memory) {
            self.make_room(0);
            tokio::time::sleep(ROOM_WAIT).await;
            (number, outcome) = held.copies.run(move |copy| copy.source(source).and_then(|_| again(copy))).await;
        }
        self.outcome(&held, &asked, outcome).map(|found| (number, found))
    }

    /// Closes extensions that have nothing to do, those unused for longest first, until all
    /// together hold no more than `most`.
    fn make_room(&self, most: usize) {
        let mut over = meter::used().saturating_sub(most);
        if over == 0 {
            return;
        }
        let all: Vec<Held> = self.all().values().cloned().collect();
        let mut resting: Vec<(Instant, Held)> = all.into_iter().filter_map(|held| Some((held.copies.resting_since()?, held))).collect();
        resting.sort_by_key(|(used, _)| *used);
        for (_, held) in resting {
            over = over.saturating_sub(held.copies.holds());
            held.copies.close();
            if over == 0 {
                break;
            }
        }
    }

    fn outcome<T>(&self, held: &Held, asked: &Asked, outcome: Result<Result<T, Error>, Lost>) -> Result<T, Problem> {
        let named = held.entry.sources.iter().find(|known| known.id == asked.source.to_string());
        let log = |why: &str| {
            let (name, lang) = named.map_or(("?", "?"), |source| (&source.name, &source.lang));
            eprintln!("a source failed: {name} ({lang}, {}), {}: {why}", asked.source, asked.what);
        };
        match outcome {
            Ok(Ok(found)) => Ok(found),
            Ok(Err(why)) => {
                if !matches!(why.kind, Kind::Time | Kind::NotFound | Kind::Asked) {
                    log(&why.message);
                }
                let wait =
                    why.status.filter(|status| matches!(status, 429 | 503)).and(named).and_then(|source| self.way.asked_to_wait(&source.base_url, asked.since));
                Err(Problem { retry_after: wait, ..told(why) })
            }
            Err(Lost::Late) => {
                log("it did not stop at its time limit, and is left behind");
                Err(Problem::new(504, "timeout", "The source did not answer in time"))
            }
            Err(Lost::Broken) => {
                log("it ended the thread it ran on");
                Err(Problem::source("This source stopped unexpectedly"))
            }
        }
    }

    /// Fetches a page. A source that puts a page's parts in order holds it unpacked, a few
    /// times over: a long strip takes 100 MB and more, and four at once may not fit. One that
    /// failed for that is fetched again when the others are done.
    async fn page(&self, source: i64, page: Page) -> Result<(Option<String>, Vec<u8>), Problem> {
        let alone = held(&self.large).contains(&source);
        let first = {
            let _in_turn = if alone { Some(self.large_page.lock().await) } else { None };
            let _together = self.pages_together.read().await;
            self.fetch_page(source, page.clone()).await
        };
        match first {
            Err(why) if why.memory => {}
            done => return done,
        }
        held(&self.large).insert(source);
        self.make_room(0);
        // A page that hangs must not keep this one, and all behind it, waiting for long.
        let _all_of_it = tokio::time::timeout(ALONE_WAIT, self.pages_together.write()).await.ok();
        self.fetch_page(source, page).await
    }

    async fn fetch_page(&self, source: i64, page: Page) -> Result<(Option<String>, Vec<u8>), Problem> {
        let fetch = |page: Page| {
            move |copy: &Copy| {
                copy.source(source)?;
                let picture = copy.extension.picture(source, &page)?;
                // It is freed on another thread, and no longer the extension's to hold.
                meter::handed_on(picture.bytes.capacity());
                Ok((picture.content_type, picture.bytes))
            }
        };
        let asked = Asked { source, what: format!("page {}", page.index + 1), since: Instant::now() };
        let held_one = self.of_source(source)?;
        self.make_room(AT_REST);
        let (number, mut outcome) = held_one.copies.run(fetch(page.clone())).await;
        // What a page needs may be known only to the copy that made the list, such as the key
        // it is unlocked with. A phone has one copy, so extensions count on that.
        let of_its_own = |why: &Error| why.kind == Kind::Thrown && why.status.is_none() && why.network.is_none();
        let maker = held(&self.lists).get(&source).copied().filter(|maker| *maker != number);
        if let (Ok(Err(why)), Some(maker)) = (&outcome, maker) {
            if of_its_own(why) {
                outcome = held_one.copies.run_on(maker, fetch(page)).await;
            }
        }
        self.outcome(&held_one, &asked, outcome)
    }

    /// Closes what is not in use, writes down what changed, and never returns.
    async fn look_after(self: Arc<Self>) {
        loop {
            tokio::time::sleep(TIDY_EVERY).await;
            self.way.save();
            let all: Vec<Held> = self.all().values().cloned().collect();
            all.iter().for_each(|held| held.copies.tidy());
            let mut open: Vec<(Instant, &Held)> = all.iter().filter_map(|held| Some((held.copies.resting_since()?, held))).collect();
            open.sort_by_key(|(used, _)| *used);
            for (_, held) in open.iter().take(open.len().saturating_sub(OPEN)) {
                held.copies.close();
            }
            if copies::CLEARED.swap(false, Ordering::SeqCst) {
                give_back();
            }
        }
    }
}

/// Hands freed memory back to the system, which glibc keeps to itself otherwise.
fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: a libc call that takes a number and gives back free pages only.
        unsafe {
            libc::malloc_trim(0);
        }
    }
}

/// What came of opening a file, for whoever wants it installed.
fn opened<T>((_, outcome): (usize, Result<Result<T, Error>, Lost>)) -> Result<T, Problem> {
    match outcome {
        Ok(Ok(found)) => Ok(found),
        Ok(Err(why)) => Err(Problem::new(422, "bad_extension", format!("This extension could not be opened: {}", why.said.unwrap_or(why.message)))),
        Err(Lost::Late) => Err(Problem::new(504, "timeout", "The extension did not open in time")),
        Err(Lost::Broken) => Err(Problem::new(422, "bad_extension", "This extension could not be opened")),
    }
}

fn valid_pkg(pkg: &str) -> bool {
    !pkg.is_empty() && pkg.len() < 200 && pkg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
}

/// Whether a name is a file's alone, without a way to another folder in it.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':'])
}

async fn download(url: &str) -> Result<Vec<u8>, Problem> {
    let failed = |why: String| Problem::new(502, "download_failed", why);
    let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(120)).build().map_err(|e| failed(e.to_string()))?;
    let answer = client.get(url).send().await.map_err(|e| failed(crate::net::told(&e)))?;
    if !answer.status().is_success() {
        return Err(failed(format!("HTTP {} for the extension file", answer.status().as_u16())));
    }
    Ok(answer.bytes().await.map_err(|e| failed(crate::net::told(&e)))?.to_vec())
}

/// A failure in words for the reader.
fn told(why: Error) -> Problem {
    const CHECKS: [(&str, &str); 5] = [
        (CHECK_SAYS, "site_check"),
        (BANNED_SAYS, "site_refuses"),
        (STILL_BANNED_SAYS, "site_refuses"),
        (UNSEEN_SAYS, "source_error"),
        (UNSOLVED_SAYS, "source_error"),
    ];
    let short = why.class.as_deref().map(|class| class.rsplit(['.', '$']).next().unwrap_or(class).to_owned());
    let said = why.said.clone().or_else(|| short.clone()).unwrap_or_else(|| why.message.clone());
    match why.kind {
        Kind::Time => return Problem::new(504, "timeout", "The source did not answer in time"),
        Kind::Memory => return Problem { memory: true, ..Problem::source("This needs more memory than the extension host has.") },
        Kind::NotFound => return Problem::new(404, "unknown_source", why.message),
        Kind::Asked => return Problem::new(400, "bad_request", why.message),
        Kind::Load => return Problem::new(422, "bad_extension", format!("This extension could not be opened: {said}")),
        _ => {}
    }
    if let Some((text, code)) = CHECKS.iter().find(|(text, _)| why.message.contains(text)) {
        return Problem::new(502, code, *text);
    }
    if ["there is no web view here", "WebView create failed: not provided"].iter().any(|text| why.message.contains(text)) {
        return Problem::source("This source needs the web view, which is not there without Java.");
    }
    // Java's own names for code that is not there.
    const LACKS: [&str; 6] = ["NoSuchMethodError", "NoSuchFieldError", "NoClassDefFoundError", "AbstractMethodError", "UnsatisfiedLinkError", "LinkageError"];
    let lacks = short.as_deref().is_some_and(|class| LACKS.contains(&class));
    if (lacks && why.status.is_none()) || why.kind != Kind::Thrown {
        return Problem::new(501, "needs_optional_module", format!("This source needs something Mango cannot do without Java: {said}"));
    }
    match why.status {
        Some(status) => Problem::source(format!("The site answered HTTP {status}")),
        None => Problem::source(said),
    }
}

// ---------- HTTP ----------

type App = State<Arc<Extensions>>;

fn parse(body: &[u8]) -> Result<Value, Problem> {
    if body.trim_ascii().is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    serde_json::from_slice(body).ok().filter(Value::is_object).ok_or_else(|| Problem::bad("body is not a JSON object"))
}

/// A field that has to be there, read as what it is.
fn field<T: DeserializeOwned>(body: &mut Value, name: &str) -> Result<T, Problem> {
    let given = body.get_mut(name).map(Value::take).filter(Value::is_object).ok_or_else(|| Problem::bad(name))?;
    serde_json::from_value(given).map_err(|_| Problem::bad(name))
}

fn source_id(text: &str) -> Result<i64, Problem> {
    text.parse().map_err(|_| Problem::new(404, "unknown_source", "Bad source id"))
}

fn rss_mb() -> i64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find(|line| line.starts_with("VmRSS"));
    line.and_then(|line| line.split_whitespace().nth(1)?.parse::<i64>().ok()).map_or(-1, |kb| kb / 1024)
}

async fn health(State(host): App) -> Answer {
    let all = host.all();
    let open = all.values().filter(|held| held.copies.is_open());
    let (extensions, sources) = open.fold((0, 0), |(extensions, sources), held| (extensions + 1, sources + held.entry.sources.len()));
    fine(&json!({
        "protocol": 8,
        "host": env!("MANGO_VERSION"),
        "runtime": format!("mango-ext-runtime {}", mango_ext_runtime::VERSION),
        "installedExtensions": all.len(),
        "loadedExtensions": extensions,
        "loadedSources": sources,
        "rssMb": rss_mb(),
    }))
}

async fn list(State(host): App) -> Answer {
    let all: Vec<Value> = host.all().values().map(|held| held.entry.told()).collect();
    fine(&json!({ "extensions": all }))
}

async fn install(State(host): App, body: Bytes) -> Answer {
    let asked = parse(&body)?;
    drop(body);
    fine(&host.install(&asked).await?)
}

async fn remove(State(host): App, Part(pkg): Part<String>) -> Answer {
    host.remove(&pkg).await?;
    fine(&json!({ "removed": true }))
}

async fn nothing() -> Problem {
    Problem::new(404, "not_found", "No such endpoint")
}

async fn no_web_view() -> Problem {
    Problem::new(501, "no_web_view", "The web view is not there without Java")
}

async fn read(State(host): App, Part((id, action)): Part<(String, String)>) -> Answer {
    let id = source_id(&id)?;
    match action.as_str() {
        "filters" => {
            let filters = host.ask(id, "filters", move |copy| copy.extension.filters(id)).await?;
            fine(&json!({ "filters": filters.iter().map(filter_json).collect::<Vec<_>>() }))
        }
        "preferences" => preferences(&host, id).await,
        "web-view" => {
            let source = host.ask(id, "its site", move |copy| copy.source(id).cloned()).await?;
            fine(&host.way.opening(&source)?)
        }
        _ => Err(nothing().await),
    }
}

async fn preferences(host: &Extensions, id: i64) -> Answer {
    let settings = host.ask(id, "preferences", move |copy| copy.extension.settings(id)).await?;
    fine(&json!({ "preferences": settings.iter().map(setting_json).collect::<Vec<_>>() }))
}

async fn change(State(host): App, Part((id, action)): Part<(String, String)>, body: Bytes) -> Answer {
    if action != "preferences" {
        return Err(nothing().await);
    }
    let (id, body) = (source_id(&id)?, parse(&body)?);
    let held = host.of_source(id)?;
    let changed = host.ask(id, "a preference", move |copy| {
        let settings = copy.extension.settings(id)?;
        let at = body["position"].as_u64().unwrap_or(u64::MAX);
        let Some(setting) = settings.iter().find(|setting| setting.position as u64 == at) else { return Ok(Err(Problem::bad("position"))) };
        // The list is made anew for each call, and a source may make it differently the second time.
        if setting.key.as_deref() != body["key"].as_str() {
            return Ok(Err(Problem::bad("key: the preferences changed, read them again")));
        }
        if !setting.enabled {
            return Ok(Err(Problem::bad("position: this preference is switched off")));
        }
        let given = &body["value"];
        let fits = match setting.kind.as_str() {
            "switch" => given.is_boolean(),
            "list" | "text" => given.is_string(),
            "multi" => given.as_array().is_some_and(|all| all.iter().all(Value::is_string)),
            _ => return Ok(Err(Problem::bad("position: nothing to set there"))),
        };
        if !fits {
            return Ok(Err(Problem::bad("value")));
        }
        // As on a phone: the source hears of the change first and may refuse it.
        copy.extension.change_setting(id, setting, given).map(Ok)
    });
    changed.await??;
    // Sources read their settings when they are made, so they are made anew at the next call.
    held.copies.close();
    preferences(&host, id).await
}

async fn ask(State(host): App, Part((id, action)): Part<(String, String)>, body: Bytes) -> Answer {
    let id = source_id(&id)?;
    let mut body = parse(&body)?;
    let page = body["page"].as_u64().unwrap_or(1) as u32;
    match action.as_str() {
        "popular" => {
            let found = host.ask(id, format!("popular titles, page {page}"), move |copy| copy.extension.popular(id, page)).await?;
            fine(&WireTitles::from(found))
        }
        "latest" => {
            let found = host.ask(id, format!("latest titles, page {page}"), move |copy| copy.extension.latest(id, page)).await?;
            fine(&WireTitles::from(found))
        }
        "search" => {
            let changes = match body.get_mut("filters").map(Value::take) {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(changes)) => changes,
                Some(_) => return Err(Problem::bad("filters")),
            };
            let query = body["query"].as_str().unwrap_or_default().to_owned();
            let found = host.ask(id, format!("a search, page {page}"), move |copy| {
                // As on a phone: a search carries the source's own list, changed or not.
                let mut filters = Vec::new();
                if !changes.is_empty() {
                    filters = copy.extension.filters(id)?;
                    if let Err(why) = apply(&mut filters, &changes) {
                        return Ok(Err(why));
                    }
                }
                copy.extension.search(id, page, &query, &filters).map(Ok)
            });
            fine(&WireTitles::from(found.await??))
        }
        "manga" => {
            let title: WireTitle = field(&mut body, "manga")?;
            let (details, chapters) = (body["fetchDetails"].as_bool().unwrap_or(true), body["fetchChapters"].as_bool().unwrap_or(true));
            let known = match body.get_mut("chapters").map(Value::take) {
                Some(known @ Value::Array(_)) => serde_json::from_value::<Vec<WireChapter>>(known).map_err(|_| Problem::bad("chapters"))?,
                _ => Vec::new(),
            };
            let what = format!("title {}", title.url);
            let (title, known): (Title, Vec<Chapter>) = (title.into(), known.into_iter().map(Chapter::from).collect());
            let found = host.ask(id, what, move |copy| {
                let (title, chapters) = copy.extension.update(id, &title, &known, details, chapters)?;
                // The title's page on the source's site, which only the source knows how to make.
                let address = copy.extension.address(id, &title).ok().and_then(filled);
                Ok((title, chapters, address))
            });
            let (title, chapters, address) = found.await?;
            #[derive(Serialize)]
            #[serde(rename_all = "camelCase")]
            struct Update {
                manga: WireTitle,
                chapters: Vec<WireChapter>,
                web_url: Option<String>,
            }
            let manga = WireTitle { initialized: true, ..title.into() };
            fine(&Update { manga, chapters: chapters.into_iter().map(WireChapter::from).collect(), web_url: address })
        }
        "pages" => {
            let chapter: WireChapter = field(&mut body, "chapter")?;
            let (what, chapter) = (format!("page list of {}", chapter.url), Chapter::from(chapter));
            let (number, pages) = host.ask_one(id, what, move |copy| copy.extension.pages(id, &chapter)).await?;
            held(&host.lists).insert(id, number);
            fine(&json!({ "pages": pages.into_iter().map(WirePage::from).collect::<Vec<_>>() }))
        }
        "image" => {
            let (kind, bytes) = match body["cover"].as_str() {
                Some(cover) => self::cover(&host, id, cover.to_owned()).await?,
                None => host.page(id, field::<WirePage>(&mut body, "page").map_err(|_| Problem::bad("page or cover"))?.into()).await?,
            };
            if bytes.is_empty() {
                return Err(Problem::source("The source sent an empty picture"));
            }
            if bytes.len() > MAX_IMAGE {
                return Err(Problem::source("The picture is larger than Mango reads"));
            }
            let kind = kind.and_then(|kind| HeaderValue::from_str(&kind).ok()).unwrap_or(HeaderValue::from_static("application/octet-stream"));
            Ok(([(header::CONTENT_TYPE, kind)], Body::from(bytes)).into_response())
        }
        "web-view" => {
            let source = host.ask(id, "its site", move |copy| copy.source(id).cloned()).await?;
            host.way.hand_over(&source, &body)?;
            fine(&json!({ "ok": true }))
        }
        _ => Err(nothing().await),
    }
}

/// A cover is not a page: sources that build page requests their own way cannot make one from
/// it. It is fetched the plain way, with the source's client and headers.
async fn cover(host: &Extensions, id: i64, address: String) -> Result<(Option<String>, Vec<u8>), Problem> {
    let since = Instant::now();
    let site = Url::parse(&address).ok().map(|url| url.origin().ascii_serialization());
    let found = host.ask(id, "a cover", move |copy| {
        let found = copy.extension.cover(id, &address);
        match found {
            Ok(picture) => {
                meter::handed_on(picture.bytes.capacity());
                Ok(Ok((picture.content_type, picture.bytes)))
            }
            Err(why) => match why.status {
                Some(status) => Ok(Err(status)),
                None => Err(why),
            },
        }
    });
    found.await?.map_err(|status| {
        let wait = site.filter(|_| matches!(status, 429 | 503)).and_then(|site| host.way.asked_to_wait(&site, since));
        Problem { retry_after: wait, ..Problem::source(format!("HTTP {status} for the cover")) }
    })
}

/// Lets in who has the token, notes that someone asked, and marks every answer with the protocol.
async fn let_in(State(host): App, request: Request, next: Next) -> Response {
    *held(&host.asked) = Instant::now();
    let given = request.headers().get(header::AUTHORIZATION).and_then(|value| value.to_str().ok()).and_then(|value| value.strip_prefix("Bearer "));
    // Compared as digests, so that how long it takes says nothing about the token.
    let mut answer = match given {
        Some(given) if <[u8; 32]>::from(Sha256::digest(given)) == host.token => next.run(request).await,
        _ => Problem::new(401, "unauthorized", "Missing or wrong token").into_response(),
    };
    answer.headers_mut().insert("X-Mango-Protocol", HeaderValue::from_static(PROTOCOL));
    answer
}

fn router(host: Arc<Extensions>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/extensions", get(list))
        .route("/extensions/install", post(install))
        .route("/extensions/{pkg}", delete(remove))
        .route("/sources/{id}/{action}", get(read).post(ask).put(change))
        .route("/web-views", post(no_web_view))
        .route("/web-views/{*rest}", get(no_web_view).post(no_web_view).delete(no_web_view))
        .fallback(nothing)
        .method_not_allowed_fallback(nothing)
        .layer(middleware::from_fn_with_state(host.clone(), let_in))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(host)
}

/// Runs until the core lets go of it.
pub async fn serve() -> Result<(), String> {
    let var = |name: &str| std::env::var(name).ok().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
    let number = |name: &str| var(name).and_then(|value| value.parse::<u64>().ok());
    let token = var("MANGO_HOST_TOKEN").filter(|token| token.len() >= 16).ok_or("MANGO_HOST_TOKEN must be set to at least 16 characters")?;
    let folder = PathBuf::from(var("MANGO_HOST_DATA").ok_or("MANGO_HOST_DATA must name a folder")?);
    for inner in ["files", "settings"] {
        std::fs::create_dir_all(folder.join(inner)).map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
    }
    // Sign-ins and cookies are in there.
    crate::db::owner_only(&folder);
    meter::set_limit(ALL_MEMORY);

    let wishes = Wishes {
        solver_url: var("MANGO_HOST_SOLVER_URL").unwrap_or_default(),
        solver_secs: number("MANGO_HOST_SOLVER_TIMEOUT_SECONDS").unwrap_or(60),
        proxy_url: var("MANGO_HOST_PROXY_URL").unwrap_or_default(),
        proxy_sites: var("MANGO_HOST_PROXY_SITES").unwrap_or_default().split(',').map(|site| site.trim().to_lowercase()).filter(|site| !site.is_empty()).collect(),
        proxy_username: var("MANGO_HOST_PROXY_USERNAME").unwrap_or_default(),
        proxy_password: std::env::var("MANGO_HOST_PROXY_PASSWORD").unwrap_or_default(),
    };
    let former = var("MANGO_HOST_FORMER").map(PathBuf::from).filter(|folder| folder.is_dir());
    let (kept, before) = (folder.clone(), former.clone());
    // Its network part waits for answers itself, and may not be made among tasks that do not.
    let way = tokio::task::spawn_blocking(move || Way::new(wishes, &kept, before.as_deref())).await.map_err(|e| e.to_string())??;
    let host = Arc::new(Extensions {
        folder,
        former,
        way: Arc::new(way),
        limit: Duration::from_secs(number("MANGO_HOST_CALL_TIMEOUT_SECONDS").unwrap_or(60).max(1)),
        installed: RwLock::default(),
        changes: Turn::default(),
        large: Mutex::default(),
        large_page: Turn::default(),
        pages_together: Together::default(),
        lists: Mutex::default(),
        token: Sha256::digest(&token).into(),
        asked: Mutex::new(Instant::now()),
    });
    host.recall().await;

    let port = number("MANGO_HOST_PORT").and_then(|port| u16::try_from(port).ok()).unwrap_or(0);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.map_err(|e| format!("cannot listen: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    tokio::spawn(host.clone().look_after());
    let idle = number("MANGO_HOST_IDLE_SECONDS").unwrap_or(0);
    let watched = std::env::var("MANGO_HOST_WATCH_STDIN").is_ok_and(|value| value == "1");
    let over = ended(host.clone(), idle, watched);

    // The core waits for this line.
    println!("MANGO_HOST_READY port={port} protocol={PROTOCOL}");
    let _ = std::io::stdout().flush();

    tokio::select! {
        served = async { axum::serve(listener, router(host.clone())).await } => served.map_err(|e| e.to_string())?,
        () = over => {}
    }
    host.way.save();
    // Calls may still wait for a site. The core is done with them, and nothing is half written.
    std::process::exit(0);
}

/// Resolves when the core lets go: it holds a pipe to this program's input, which closes when
/// the core stops or dies. And when nobody asked for anything in `idle` seconds.
async fn ended(host: Arc<Extensions>, idle: u64, watched: bool) {
    let (closed, wait) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || {
        let mut sink = [0u8; 64];
        while watched && matches!(std::io::stdin().read(&mut sink), Ok(read) if read > 0) {}
        if watched {
            drop(closed);
        } else {
            // Kept, so that the other end waits on.
            std::mem::forget(closed);
        }
    });
    let quiet = async {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if idle > 0 && held(&host.asked).elapsed() > Duration::from_secs(idle) {
                return;
            }
        }
    };
    tokio::select! {
        _ = wait => {}
        () = quiet => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of a test's own, empty.
    pub fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("mango-extensions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn filters() -> Vec<Filter> {
        let one = |kind: &str, name: &str, state: Value, options: &[&str]| Filter {
            kind: kind.into(),
            name: name.into(),
            state,
            options: options.iter().map(|option| option.to_string()).collect(),
            children: Vec::new(),
        };
        let group = Filter {
            children: vec![one("checkbox", "Action", json!(false), &[]), one("tristate", "Drama", json!(0), &[])],
            ..one("group", "Genre", Value::Null, &[])
        };
        vec![one("select", "Type", json!(0), &["Any", "Manga"]), group, one("sort", "Order", Value::Null, &["Name", "Date"]), one("plain", "A note", json!(0), &[])]
    }

    #[test]
    fn a_search_changes_the_filters_it_names_and_no_others() {
        let mut list = filters();
        let changes = json!([
            { "position": 0, "state": 1 },
            { "position": 1, "state": [{ "position": 1, "state": 2 }] },
            { "position": 2, "state": { "index": 1, "ascending": true } },
        ]);
        apply(&mut list, changes.as_array().unwrap()).unwrap();
        assert_eq!((&list[0].state, &list[1].children[0].state, &list[1].children[1].state), (&json!(1), &json!(false), &json!(2)));
        assert_eq!(list[2].state, json!({ "index": 1, "ascending": true }));

        let refused = |change: Value| apply(&mut filters(), &[change]).unwrap_err().message;
        assert_eq!(refused(json!({ "position": 9, "state": 1 })), "Missing or invalid field: filters: nothing at 9, read the filters again");
        for wrong in [
            json!({ "position": 0, "state": 2 }),
            json!({ "position": 0, "state": "1" }),
            json!({ "position": 1, "state": 1 }),
            json!({ "position": 3, "state": 1 }),
        ] {
            assert!(refused(wrong.clone()).contains("is not one it takes"), "{wrong}");
        }
        assert_eq!(filter_json(&list[3])["type"], "header");
    }

    #[test]
    fn titles_and_chapters_keep_what_the_source_noted() {
        let wire: WireTitle = serde_json::from_value(json!({ "url": "/a", "memo": { "key": "x" } })).unwrap();
        let title = Title::from(wire);
        assert_eq!((title.memo.as_deref(), title.update_strategy.as_str()), (Some(r#"{"key":"x"}"#), "ALWAYS_UPDATE"));
        let back = serde_json::to_value(WireTitle::from(title)).unwrap();
        assert_eq!((&back["memo"], &back["artist"]), (&json!({ "key": "x" }), &Value::Null));

        let wire: WireChapter = serde_json::from_value(json!({ "url": "/a/1", "memo": {} })).unwrap();
        let chapter = Chapter { chapter_number: 10.1, ..wire.into() };
        assert_eq!(chapter.memo, None);
        // A number keeps the digits the source gave it: chapters are told apart by them.
        let text = serde_json::to_string(&WireChapter::from(chapter)).unwrap();
        assert!(text.contains(r#""chapterNumber":10.1,"#), "{text}");
    }

    #[test]
    fn a_failure_is_told_as_what_it_was() {
        let thrown = |class: &str, said: &str, status| Error {
            class: Some(class.into()),
            said: Some(said.into()),
            status,
            ..Error::new(Kind::Thrown, format!("{class}: {said}"))
        };
        let told = |why| {
            let problem = told(why);
            (problem.status, problem.code, problem.message)
        };
        assert_eq!(told(thrown("java.lang.Exception", "HTTP error 404", Some(404))), (502, "source_error", "The site answered HTTP 404".into()));
        assert_eq!(told(thrown("java.io.IOException", CHECK_SAYS, None)), (502, "site_check", CHECK_SAYS.into()));
        assert_eq!(told(thrown("java.io.IOException", BANNED_SAYS, None)).1, "site_refuses");
        assert_eq!(told(thrown("java.lang.Exception", "Log in first", None)).2, "Log in first");
        assert_eq!(told(thrown("java.lang.NoSuchMethodError", "a.b.c", None)).1, "needs_optional_module");
        let no_view = told(thrown("java.io.IOException", "WebView create failed: not provided by the host", None));
        assert!(no_view.2.contains("needs the web view"), "{}", no_view.2);
        assert_eq!(told(Error::new(Kind::Time, "")).0, 504);
        assert_eq!(told(Error::new(Kind::Runtime, "not there")).1, "needs_optional_module");
        let nameless = Error { said: None, ..thrown("java.util.NoSuchElementException", "", None) };
        assert_eq!(told(nameless), (502, "source_error", "NoSuchElementException".into()));
    }

    #[test]
    fn a_name_cannot_lead_out_of_its_folder() {
        for bad in ["", "..", "../a", "a/b", "a\\b", "c:a"] {
            assert!(!plain_name(bad), "{bad}");
        }
        assert!(plain_name("org.example.one-12.apk"));
        assert!(valid_pkg("org.example.one") && !valid_pkg("org/../one") && !valid_pkg(""));
    }
}
