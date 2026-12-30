//! Covers and pages. They are fetched through the extension host, so each source's
//! own headers and cookies apply, and then kept on disk.
//!
//! `<data>/cache` holds pages and the covers of titles that were only browsed; it is
//! swept to stay under a size cap, oldest use first. `<data>/covers` holds the covers
//! of library titles and is never swept, so the library paints with the host stopped.

use crate::{
    db::Db,
    downloads::saved_at,
    error::{AppError, Result},
    host::{Call, Host},
    local::{self, Local},
    problems,
    titles::{fnv, wire_chapter, WirePage, CUSTOM_COVER},
};
use axum::body::Bytes;
use reqwest::Method;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering},
        Arc, Mutex as StdMutex,
    },
    time::{Duration, Instant, SystemTime},
};
use tokio::sync::{Mutex, Notify, OwnedMutexGuard};

/// How long a chapter's page list is trusted. Sources sign page addresses that expire.
const LIST_TTL: Duration = Duration::from_secs(600);
/// A failed page asks for a new list only when the one at hand is at least this old.
const LIST_RETRY_AGE: Duration = Duration::from_secs(30);
const SWEEP_EVERY: Duration = Duration::from_secs(600);
/// A JPEG cover bigger than this is made smaller before it is kept or sent. Some sources
/// hand out the scan itself, tens of megabytes, for a picture shown a few hundred pixels wide.
const SHRINK_FROM: usize = 256 << 10;
/// The smallest a shrunk cover may come out, in pixels. Decoding only scales by halves,
/// so it lands between this and twice it.
const COVER_BOX: (u16, u16) = (600, 900);
/// A progressive JPEG is held whole while it is decoded, about 7 bytes a pixel, so a
/// bigger one is left as it came.
const PROGRESSIVE_MAX_PIXELS: u32 = 16_000_000;
/// The box a cover's small copy fits in, for grids and lists: twice the widest card, so
/// it stays sharp on a phone's screen.
const SMALL_BOX: (u32, u32) = (360, 540);
/// The box a page fits in for a reader saving data: a phone's width, twice over for its
/// sharp screen, and any length, as a webtoon strip runs long.
const SAVER_BOX: (u32, u32) = (1080, 65_535);
/// How fine a lighter page is: lower is smaller and blurrier.
const SAVER_QUALITY: u8 = 70;
/// Kept in place of a lighter page that would come out no smaller: the page itself is sent.
const SAME_PAGE: &[u8] = b"=";
/// A PNG or WebP bigger than this is not decoded whole for a small copy.
const SMALL_MAX_PIXELS: u64 = 40_000_000;
/// Covers are shrunk one at a time in the whole process, so a page of them cannot add up.
static SHRINKING: StdMutex<()> = StdMutex::new(());
/// A cached file used again within this long keeps the time it had. The sweep only has to
/// tell the old from the new, and a page turned is then not also a write to the disk.
const TOUCH_AFTER: Duration = Duration::from_secs(3600);
/// How many downloaded chapters keep their page names in memory.
const ARCHIVES_KEPT: usize = 32;
/// The largest cover that can be set by hand.
pub const MAX_COVER: usize = 8 << 20;
/// How many pages past the furthest one a reader asked for are fetched from the source
/// before they are asked for, so turning a page does not wait on the source.
const AHEAD_PAGES: i64 = 12;
/// How many of those are fetched for a chapter just opened. One more follows for each page
/// the reader moves on, up to AHEAD_PAGES, so a chapter opened and left costs the source
/// a few pages rather than a dozen.
const AHEAD_FIRST: i64 = 2;
/// How many of those pages are fetched at once, to go easy on the source.
const AHEAD_AT_ONCE: usize = 2;
/// How many chapters of an account are fetched ahead at once: the one being read and the
/// next, whose first pages the reader asks for near the end.
const AHEAD_CHAPTERS: usize = 2;
/// A chapter with no page asked for in this long is no longer fetched ahead.
const AHEAD_IDLE: Duration = Duration::from_secs(120);

/// How old a cover's file is before `tidy_covers` may take it.
const COVER_SETTLED: Duration = Duration::from_secs(24 * 3600);

/// A picture, shared rather than copied between the cache, the disk and the answer.
pub struct Image {
    pub bytes: Bytes,
    pub content_type: &'static str,
}

impl Image {
    /// Accepts only what is recognizably an image, so a source cannot hand the browser a page of its own.
    fn checked(bytes: impl Into<Bytes>) -> Result<Self> {
        let bytes = bytes.into();
        match sniff(&bytes) {
            Some(content_type) => Ok(Self { bytes, content_type }),
            None => Err(AppError::new(502, "source_error", "The source did not send an image")),
        }
    }
}

/// The page names of the CBZ files read lately, in reading order, so that turning a page
/// does not list and sort a whole archive again. Known by path and the file's time.
#[derive(Clone, Default)]
struct Archives(Arc<StdMutex<HashMap<PathBuf, (SystemTime, Arc<Vec<String>>)>>>);

impl Archives {
    fn names(&self, path: &Path, modified: SystemTime, list: impl FnOnce() -> Vec<String>) -> Arc<Vec<String>> {
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, names)) = held.get(path) {
            if *at == modified {
                return names.clone();
            }
        }
        let mut names: Vec<String> = list().into_iter().filter(|name| !name.ends_with('/') && !name.eq_ignore_ascii_case("ComicInfo.xml")).collect();
        names.sort_by(|a, b| local::natural_cmp(a, b));
        let names = Arc::new(names);
        if held.len() >= ARCHIVES_KEPT {
            held.clear();
        }
        held.insert(path.to_owned(), (modified, names.clone()));
        names
    }
}

/// Where a chapter's pages come from.
enum Kept {
    /// A CBZ, or a folder of pages, under the downloads folder.
    File(PathBuf),
    /// The local source's folder: the title's and the chapter's names in it.
    Local { title: String, chapter: String },
    /// The source, through the extension host.
    Remote,
}

struct PageList {
    fetched: Instant,
    source: i64,
    pages: Arc<Vec<WirePage>>,
}

/// A chapter's page list as it is kept beside its pages, for when its source cannot be asked.
#[derive(Serialize, Deserialize)]
struct OldList<'a> {
    /// The source's own key for the chapter, so a list is never taken for another chapter's.
    chapter: Cow<'a, str>,
    pages: Cow<'a, [WirePage]>,
}

/// One lock per key, so two requests for the same file fetch it once.
#[derive(Clone, Default)]
struct KeyedLock(Arc<StdMutex<HashMap<String, Arc<Mutex<()>>>>>);

impl KeyedLock {
    async fn lock(&self, key: String) -> OwnedMutexGuard<()> {
        let lock = {
            let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
            map.retain(|_, lock| Arc::strong_count(lock) > 1);
            map.entry(key).or_default().clone()
        };
        lock.lock_owned().await
    }
}

/// The page cache's cap. It is one budget for the whole server, not one per account:
/// every account's cache folder is swept together, least recently used first, so many
/// accounts never take more than the cap between them.
pub struct CacheBudget {
    max_bytes: u64,
    dirs: StdMutex<Vec<PathBuf>>,
    /// Bytes put in any cache since the last sweep, and the call for an early one.
    written: AtomicU64,
    early: Notify,
}

impl CacheBudget {
    pub fn new(cache_mb: u64) -> Arc<Self> {
        Arc::new(Self { max_bytes: cache_mb.saturating_mul(1 << 20), dirs: StdMutex::default(), written: AtomicU64::new(0), early: Notify::new() })
    }

    fn join(&self, dir: PathBuf) {
        let mut dirs = self.dirs.lock().unwrap_or_else(|e| e.into_inner());
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }

    fn leave(&self, dir: &Path) {
        self.dirs.lock().unwrap_or_else(|e| e.into_inner()).retain(|known| known != dir);
    }

    /// Keeps every cache together under the cap: every ten minutes, and sooner when much
    /// was put in. Never returns.
    pub async fn sweep_forever(self: Arc<Self>) {
        loop {
            self.written.store(0, Ordering::Relaxed);
            let (dirs, max) = (self.dirs.lock().unwrap_or_else(|e| e.into_inner()).clone(), self.max_bytes);
            let _ = tokio::task::spawn_blocking(move || sweep_all(&dirs, max)).await;
            tokio::select! {
                _ = tokio::time::sleep(SWEEP_EVERY) => {}
                _ = self.early.notified() => {}
            }
        }
    }
}

#[derive(Clone)]
pub struct Images {
    db: Db,
    host: Arc<Host>,
    local: Local,
    cache: PathBuf,
    covers: PathBuf,
    downloads: PathBuf,
    budget: Arc<CacheBudget>,
    lists: Arc<StdMutex<HashMap<i64, PageList>>>,
    locks: KeyedLock,
    archives: Archives,
    ahead: Arc<StdMutex<HashMap<i64, Arc<Ahead>>>>,
}

/// A chapter whose pages are being fetched ahead of the reader.
struct Ahead {
    /// The page the reader started from.
    first: i64,
    /// The furthest page asked for.
    reached: AtomicI64,
    /// Whether the reader asks for lighter pages, which are then made ahead too.
    light: AtomicBool,
    /// When a page was last asked for.
    touched: StdMutex<Instant>,
    /// Set when the chapter is no longer to be fetched ahead.
    stop: AtomicBool,
    moved: Notify,
}

impl Ahead {
    fn touched(&self) -> Instant {
        *self.touched.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The last page to fetch now: a few past the furthest one asked for, more the further
    /// the reader has come.
    fn until(&self) -> i64 {
        let reached = self.reached.load(Ordering::Relaxed);
        reached + ahead_of(self.first, reached)
    }
}

/// How many pages to fetch past `reached` for a reader who started at `first`.
fn ahead_of(first: i64, reached: i64) -> i64 {
    (AHEAD_FIRST + (reached - first).max(0)).min(AHEAD_PAGES)
}

impl Images {
    pub fn new(db: Db, host: Arc<Host>, local: Local, data_dir: &Path, budget: Arc<CacheBudget>) -> Self {
        let cache = data_dir.join("cache");
        budget.join(cache.clone());
        Self {
            db,
            host,
            local,
            cache,
            covers: data_dir.join("covers"),
            downloads: data_dir.join("downloads"),
            budget,
            lists: Arc::default(),
            locks: KeyedLock::default(),
            archives: Archives::default(),
            ahead: Arc::default(),
        }
    }

    /// A title's cover, or with `small` its small copy for grids and lists. The small copy
    /// is made once and kept beside the cover; when one cannot be made, the cover comes.
    pub async fn cover(&self, manga: i64, small: bool) -> Result<Image> {
        let row = self
            .db
            .call(move |conn| {
                Ok(conn
                    .query_row("SELECT source_id, thumbnail_url, in_library, url FROM manga WHERE id = ?1", [manga], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, bool>(2)?, r.get::<_, String>(3)?))
                    })
                    .optional()?)
            })
            .await?;
        let Some((source, Some(url), in_library, key)) = row else {
            return Err(AppError::not_found("This title has no cover"));
        };
        // A cover set by hand is kept in the covers folder, for a local title as for any other.
        if let Some(mark) = url.strip_prefix(CUSTOM_COVER) {
            let path = self.custom_cover(manga, mark);
            let copy = small_copy(&path);
            if small {
                if let Some(bytes) = read(copy.clone()).await {
                    return Image::checked(bytes);
                }
            }
            let image = Image::checked(read(path).await.ok_or_else(|| AppError::not_found("This title’s own cover is gone"))?)?;
            return Ok(if small { self.make_small(image, copy, false).await } else { image });
        }
        // A local title's cover is read from its folder each time; there is nothing to fetch or
        // keep. Its small copy is known by what the cover holds.
        if source == local::SOURCE {
            let local = self.local.clone();
            let image = Image::checked(local::blocking(move || local.cover(&key)).await?)?;
            if !small {
                return Ok(image);
            }
            let copy = self.cache.join("covers").join(format!("local-{}-small", hex::encode(&Sha256::digest(&image.bytes)[..8])));
            if let Some(bytes) = read(copy.clone()).await {
                return Image::checked(bytes);
            }
            return Ok(self.make_small(image, copy, true).await);
        }
        let name = format!("{manga}-{:08x}", fnv(&url));
        let kept = self.kept_cover(manga, &url);
        let cached = self.cache.join("covers").join(&name);
        let copy = small_copy(if in_library { &kept } else { &cached });
        if small {
            if let Some(bytes) = read(copy.clone()).await {
                return Image::checked(bytes);
            }
        }
        let image = match read(kept.clone()).await {
            Some(bytes) => Image::checked(bytes)?,
            None => {
                let _once = self.locks.lock(format!("cover:{name}")).await;
                // Whoever held the lock before may have kept it by now.
                let held = match read(kept.clone()).await {
                    Some(bytes) => Some(bytes),
                    None => read(cached.clone()).await,
                };
                let (bytes, fetched) = match held {
                    Some(bytes) => (bytes, false),
                    None => {
                        let opts = Call { source: Some(source), ..Call::default() };
                        (self.host.bytes(&format!("/sources/{source}/image"), &json!({ "cover": url }), opts).await?, true)
                    }
                };
                let mut image = Image::checked(bytes)?;
                if fetched || in_library {
                    let bytes = Vec::from(std::mem::take(&mut image.bytes));
                    image = Image::checked(tokio::task::spawn_blocking(move || shrink(bytes)).await.map_err(|_| AppError::internal("Could not read the cover"))?)?;
                }
                if in_library {
                    write(kept, image.bytes.clone()).await;
                } else if fetched {
                    self.stash(cached, image.bytes.clone()).await;
                }
                image
            }
        };
        Ok(if small { self.make_small(image, copy, !in_library).await } else { image })
    }

    /// Makes a cover's small copy and keeps it at `copy`, which the sweep may take when
    /// `swept`. A cover that cannot be made smaller is answered as it is.
    async fn make_small(&self, image: Image, copy: PathBuf, swept: bool) -> Image {
        let bytes = image.bytes.clone();
        let Some(made) = tokio::task::spawn_blocking(move || small(&bytes)).await.ok().flatten() else {
            return image;
        };
        let made = Bytes::from(made);
        if swept {
            self.stash(copy, made.clone()).await;
        } else {
            write(copy, made.clone()).await;
        }
        Image { bytes: made, content_type: "image/jpeg" }
    }

    /// Puts a file in the cache. One bigger than an eighth of the cap is only passed on,
    /// as it would push out most of the rest. A tenth of the cap put in since the last
    /// sweep calls the next one early, so a fast browse cannot run far past the cap.
    async fn stash(&self, path: PathBuf, bytes: Bytes) {
        let size = bytes.len() as u64;
        let budget = &self.budget;
        if size > budget.max_bytes / 8 {
            return;
        }
        write(path, bytes).await;
        if budget.written.fetch_add(size, Ordering::Relaxed) + size > budget.max_bytes / 10 {
            budget.early.notify_one();
        }
    }

    /// Where a library title's cover is kept once it was shown.
    fn kept_cover(&self, manga: i64, url: &str) -> PathBuf {
        self.covers.join(format!("{manga}-{:08x}", fnv(url)))
    }

    /// A cover given by hand. The mark is made here and is hexadecimal; anything else in its
    /// place names no file, so it cannot lead out of the folder.
    fn custom_cover(&self, manga: i64, mark: &str) -> PathBuf {
        let mark = if mark.bytes().all(|b| b.is_ascii_hexdigit()) { mark } else { "none" };
        self.covers.join(format!("{manga}-custom-{mark}"))
    }

    /// The file of a library title's cover, by the address the title carries.
    pub fn cover_file(&self, manga: i64, url: &str) -> PathBuf {
        match url.strip_prefix(CUSTOM_COVER) {
            Some(mark) => self.custom_cover(manga, mark),
            None => self.kept_cover(manga, url),
        }
    }

    /// Deletes the covers nothing shows any more: of titles that are gone, and those a source
    /// has since given another address. One written lately stays, as its title may not name
    /// it yet. Answers how many files went.
    pub async fn tidy_covers(&self) -> Result<usize> {
        let titles: HashMap<i64, String> = self
            .db
            .call(|conn| {
                let mut stmt = conn.prepare("SELECT id, thumbnail_url FROM manga WHERE thumbnail_url IS NOT NULL")?;
                let titles = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
                Ok(titles)
            })
            .await?;
        let images = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut gone = 0;
            for entry in fs::read_dir(&images.covers).into_iter().flatten().flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                let Some(title) = name.split('-').next().and_then(|id| id.parse::<i64>().ok()) else { continue };
                let shown = titles.get(&title).map(|url| images.cover_file(title, url));
                let own = |file: &Path| file.file_name().and_then(|file| file.to_str()) == Some(name);
                if shown.is_some_and(|file| own(&file) || own(&small_copy(&file))) {
                    continue;
                }
                let old = entry.metadata().and_then(|meta| meta.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > COVER_SETTLED));
                if old && fs::remove_file(entry.path()).is_ok() {
                    gone += 1;
                }
            }
            gone
        })
        .await
        .map_err(|e| AppError::internal(e.to_string()))
    }

    /// Copies a title's cover set by hand to another title, for a title moved to another
    /// source. The one there, if any, stays until the other's is taken up.
    pub async fn copy_cover(&self, from: i64, to: i64, mark: &str) -> Result<()> {
        let (source, target) = (self.custom_cover(from, mark), self.custom_cover(to, mark));
        tokio::task::spawn_blocking(move || fs::copy(source, target))
            .await
            .map_err(|e| AppError::internal(e.to_string()))?
            .map_err(|e| AppError::internal(format!("Could not copy the cover: {e}")))?;
        Ok(())
    }

    /// Keeps a cover given by hand, made smaller when it is a big JPEG, in place of any
    /// given before. Answers the mark that names it, for `Titles::set_cover`.
    pub async fn save_cover(&self, manga: i64, bytes: Vec<u8>) -> Result<String> {
        if bytes.len() > MAX_COVER {
            return Err(AppError::new(413, "too_large", "A cover may be 8 MB at most"));
        }
        if sniff(&bytes).is_none() {
            return Err(AppError::bad_request("That is not a picture Mango can show"));
        }
        let small = tokio::task::spawn_blocking(move || shrink(bytes)).await.map_err(|_| AppError::internal("Could not read the cover"))?;
        let mark = hex::encode(&Sha256::digest(&small)[..8]);
        let (dir, path) = (self.covers.clone(), self.custom_cover(manga, &mark));
        let keep = path.file_name().map(|name| name.to_owned());
        write(path, Bytes::from(small)).await;
        let _ = tokio::task::spawn_blocking(move || {
            let older = format!("{manga}-custom-");
            for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
                let name = entry.file_name();
                if name.to_str().is_some_and(|text| text.starts_with(&older)) && Some(&name) != keep.as_ref() {
                    let _ = fs::remove_file(entry.path());
                }
            }
        })
        .await;
        Ok(mark)
    }

    /// How many pages a chapter has. Known chapters answer from the database; others ask the source.
    pub async fn page_count(&self, chapter: i64) -> Result<i64> {
        let known = self
            .db
            .call(move |conn| Ok(conn.query_row("SELECT page_count FROM chapters WHERE id = ?1", [chapter], |r| r.get::<_, Option<i64>>(0)).optional()?))
            .await?
            .ok_or_else(|| AppError::new(404, "unknown_chapter", "No such chapter"))?;
        if let Some(count) = known {
            return Ok(count);
        }
        let Kept::Local { title, chapter: name } = self.kept(chapter).await? else {
            return Ok(self.page_list(chapter, false).await?.1.len() as i64);
        };
        let local = self.local.clone();
        let count = local::blocking(move || local.page_count(&title, &name)).await?;
        self.db
            .call(move |conn| {
                conn.execute("UPDATE chapters SET page_count = ?2 WHERE id = ?1", params![chapter, count])?;
                Ok(())
            })
            .await?;
        Ok(count)
    }

    /// Lets go of what is kept of a chapter's pages: the pictures, the list of them and their
    /// number. They are fetched again from the source the next time they are wanted, for a
    /// source that fixed a page. A downloaded or local chapter is its file, and is refused.
    pub async fn forget_pages(&self, chapter: i64) -> Result<()> {
        if !matches!(self.kept(chapter).await?, Kept::Remote) {
            return Err(AppError::new(409, "kept_on_disk", "This chapter is read from a file on disk. Delete the saved file to fetch its pages again."));
        }
        self.stop_ahead(chapter);
        self.lists.lock().unwrap_or_else(|e| e.into_inner()).remove(&chapter);
        let dir = self.cache.join("pages").join(chapter.to_string());
        let _ = tokio::task::spawn_blocking(move || fs::remove_dir_all(dir)).await;
        self.db
            .call(move |conn| {
                conn.execute("UPDATE chapters SET page_count = NULL WHERE id = ?1", [chapter])?;
                Ok(())
            })
            .await
    }

    /// A page made lighter, for a reader who asked to save data, kept beside the page. The
    /// page itself when it would not come out smaller.
    pub async fn lighter_page(&self, chapter: i64, index: i64) -> Result<Image> {
        let file = self.cache.join("pages").join(chapter.to_string()).join(format!("{index}.light"));
        if let Some(bytes) = read(file.clone()).await {
            if bytes == SAME_PAGE {
                return self.page(chapter, index).await;
            }
            return Image::checked(bytes);
        }
        let page = self.page(chapter, index).await?;
        let bytes = page.bytes.clone();
        let Some(made) = tokio::task::spawn_blocking(move || lighter(&bytes)).await.ok().flatten() else {
            // Remembered, so the page is not decoded and made again each time it is asked for.
            self.stash(file, Bytes::from_static(SAME_PAGE)).await;
            return Ok(page);
        };
        let made = Bytes::from(made);
        self.stash(file, made.clone()).await;
        Ok(Image { bytes: made, content_type: "image/jpeg" })
    }

    pub async fn page(&self, chapter: i64, index: i64) -> Result<Image> {
        if index < 0 {
            return Err(AppError::not_found("No such page"));
        }
        let file = self.cache.join("pages").join(chapter.to_string()).join(index.to_string());
        if let Some(bytes) = read(file.clone()).await {
            return Image::checked(bytes);
        }
        match self.kept(chapter).await? {
            // A downloaded chapter is read from its file. The source is never asked.
            Kept::File(saved) => {
                let archives = self.archives.clone();
                let bytes = tokio::task::spawn_blocking(move || {
                    if saved.is_dir() {
                        read_folder(&saved, index as usize, &archives)
                    } else {
                        read_cbz(&saved, index as usize, &archives)
                    }
                })
                .await
                .ok()
                .flatten();
                return Image::checked(bytes.ok_or_else(|| AppError::not_found("No such page in the downloaded chapter"))?);
            }
            Kept::Local { title, chapter: name } => {
                let local = self.local.clone();
                return Image::checked(local::blocking(move || local.page(&title, &name, index as usize)).await?);
            }
            Kept::Remote => {}
        }
        let _once = self.locks.lock(format!("page:{chapter}:{index}")).await;
        if let Some(bytes) = read(file.clone()).await {
            return Image::checked(bytes);
        }

        let mut retry = false;
        loop {
            let (source, pages, fresh) = self.page_list(chapter, retry).await?;
            let page = pages.get(index as usize).ok_or_else(|| AppError::not_found("No such page"))?;
            let opts = Call { source: Some(source), ..Call::default() };
            let fetched = self.host.bytes(&format!("/sources/{source}/image"), &json!({ "page": page }), opts).await.and_then(Image::checked);
            match fetched {
                Ok(image) => {
                    self.stash(file, image.bytes.clone()).await;
                    return Ok(image);
                }
                // The addresses in an old list may have run out; ask for new ones once. Not when
                // the site asks for fewer requests: new addresses would not change that.
                Err(e) if !fresh && !retry && problems::kind(&e) != problems::BUSY => retry = true,
                Err(e) => return Err(e),
            }
        }
    }

    /// Tells that a reader asked for a page, so the pages after it are fetched from the
    /// source before they are asked for. A chapter read from a file needs none of this and
    /// is left alone. Only readers call this: downloads and packing fetch every page anyway.
    pub fn reading(&self, chapter: i64, index: i64, light: bool) {
        if index < 0 {
            return;
        }
        let mut ahead = self.ahead.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(known) = ahead.get(&chapter) {
            known.reached.fetch_max(index, Ordering::Relaxed);
            if light {
                known.light.store(true, Ordering::Relaxed);
            }
            *known.touched.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
            known.moved.notify_one();
            return;
        }
        // The chapter touched longest ago makes room.
        while ahead.len() >= AHEAD_CHAPTERS {
            let Some(oldest) = ahead.iter().min_by_key(|(_, known)| known.touched()).map(|(id, _)| *id) else { break };
            if let Some(gone) = ahead.remove(&oldest) {
                gone.stop.store(true, Ordering::Relaxed);
                gone.moved.notify_one();
            }
        }
        let known = Arc::new(Ahead {
            first: index,
            reached: AtomicI64::new(index),
            light: AtomicBool::new(light),
            touched: StdMutex::new(Instant::now()),
            stop: AtomicBool::new(false),
            moved: Notify::new(),
        });
        ahead.insert(chapter, known.clone());
        let images = self.clone();
        tokio::spawn(async move {
            images.fetch_ahead(chapter, &known).await;
            let mut ahead = images.ahead.lock().unwrap_or_else(|e| e.into_inner());
            if ahead.get(&chapter).is_some_and(|held| Arc::ptr_eq(held, &known)) {
                ahead.remove(&chapter);
            }
        });
    }

    /// Fetches a chapter's pages into the cache, a few past the furthest one asked for,
    /// until the chapter ends, goes idle, is let go of or a page fails. A page the reader
    /// asks for while it is being fetched here waits for it rather than fetching it twice.
    async fn fetch_ahead(&self, chapter: i64, known: &Ahead) {
        if !matches!(self.kept(chapter).await, Ok(Kept::Remote)) {
            return;
        }
        let Ok(count) = self.page_count(chapter).await else { return };
        let mut next = known.reached.load(Ordering::Relaxed) + 1;
        let mut fetching = tokio::task::JoinSet::new();
        loop {
            if known.stop.load(Ordering::Relaxed) {
                break;
            }
            next = next.max(known.reached.load(Ordering::Relaxed) + 1);
            while fetching.len() < AHEAD_AT_ONCE && next < count && next <= known.until() {
                let (images, index, light) = (self.clone(), next, known.light.load(Ordering::Relaxed));
                fetching.spawn(async move {
                    if light {
                        images.lighter_page(chapter, index).await.is_ok()
                    } else {
                        images.page(chapter, index).await.is_ok()
                    }
                });
                next += 1;
            }
            if fetching.is_empty() && next >= count {
                break;
            }
            let idle_at = known.touched() + AHEAD_IDLE;
            tokio::select! {
                Some(done) = fetching.join_next() => {
                    // A source that fails a page is left alone; the reader's own ask shows why.
                    if !matches!(done, Ok(true)) {
                        break;
                    }
                }
                _ = known.moved.notified() => {}
                _ = tokio::time::sleep_until(idle_at.into()) => {
                    if known.touched().elapsed() >= AHEAD_IDLE {
                        break;
                    }
                }
            }
        }
        // Pages already on their way are let finish: one cut short would be fetched for nothing.
        while fetching.join_next().await.is_some() {}
    }

    /// Stops fetching a chapter ahead.
    fn stop_ahead(&self, chapter: i64) {
        if let Some(gone) = self.ahead.lock().unwrap_or_else(|e| e.into_inner()).remove(&chapter) {
            gone.stop.store(true, Ordering::Relaxed);
            gone.moved.notify_one();
        }
    }

    /// Held while a chapter is packed for a reading app. A packed chapter sits in memory
    /// whole, so an account packs one at a time.
    pub async fn packing(&self) -> OwnedMutexGuard<()> {
        self.locks.lock("pack".into()).await
    }

    /// The downloaded chapter's CBZ, when it has one. A chapter saved as a folder has none.
    pub async fn saved(&self, chapter: i64) -> Result<Option<PathBuf>> {
        Ok(match self.kept(chapter).await? {
            Kept::File(file) if file.is_file() => Some(file),
            _ => None,
        })
    }

    /// Where a chapter's pages are when they are not in the cache.
    async fn kept(&self, chapter: i64) -> Result<Kept> {
        let row: Option<(Option<String>, i64, String, String)> = self
            .db
            .call(move |conn| {
                Ok(conn
                    .query_row(
                        "SELECT c.download_path, m.source_id, m.url, c.url FROM chapters c JOIN manga m ON m.id = c.manga_id WHERE c.id = ?1",
                        [chapter],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .optional()?)
            })
            .await?;
        Ok(match row {
            // A path that leads out of the downloads folder is no saved chapter.
            Some((Some(path), ..)) => saved_at(&self.downloads, &path).map_or(Kept::Remote, Kept::File),
            Some((None, local::SOURCE, title, chapter)) => Kept::Local { title, chapter },
            _ => Kept::Remote,
        })
    }

    /// The sources left alone because their site asked for fewer requests, and for how much longer.
    pub fn at_rest(&self) -> Vec<(i64, Duration)> {
        self.host.at_rest()
    }

    /// Where the last page list of a chapter is kept, with its pages and for as long as they are.
    fn old_list(&self, chapter: i64) -> PathBuf {
        self.cache.join("pages").join(chapter.to_string()).join("list.json")
    }

    /// The pages of a chapter, with the source to ask for them. The flag tells whether the list was fetched just now.
    async fn page_list(&self, chapter: i64, renew: bool) -> Result<(i64, Arc<Vec<WirePage>>, bool)> {
        let usable = |list: &PageList| list.fetched.elapsed() < if renew { LIST_RETRY_AGE } else { LIST_TTL };
        let held = |this: &Self| {
            let lists = this.lists.lock().unwrap_or_else(|e| e.into_inner());
            lists.get(&chapter).filter(|list| usable(list)).map(|list| (list.source, list.pages.clone(), false))
        };
        if let Some(hit) = held(self) {
            return Ok(hit);
        }
        let _once = self.locks.lock(format!("list:{chapter}")).await;
        if let Some(hit) = held(self) {
            return Ok(hit);
        }

        #[derive(Deserialize)]
        struct Pages {
            pages: Vec<WirePage>,
        }
        let (source, wire) = self.db.call(move |conn| wire_chapter(conn, chapter)).await?;
        let opts = Call { source: Some(source), rests: true, ..Call::default() };
        let got: Pages = match self.host.call(Method::POST, &format!("/sources/{source}/pages"), Some(&json!({ "chapter": wire })), opts).await {
            // The pictures are mostly somewhere else than the list, and the addresses in the
            // last one often still work: a chapter opened before can then be read on.
            Err(e) if !renew && problems::kind(&e) == problems::BUSY => {
                let old = read(self.old_list(chapter)).await.and_then(|bytes| serde_json::from_slice::<OldList>(&bytes).ok());
                let Some(old) = old.filter(|old| old.chapter == wire.url) else { return Err(e) };
                return Ok((source, Arc::new(old.pages.into_owned()), false));
            }
            got => got?,
        };
        if got.pages.is_empty() {
            return Err(AppError::new(502, "source_error", "The source lists no pages for this chapter"));
        }
        let count = got.pages.len() as i64;
        self.db
            .call(move |conn| {
                conn.execute("UPDATE chapters SET page_count = ?2 WHERE id = ?1", params![chapter, count])?;
                Ok(())
            })
            .await?;
        if let Ok(kept) = serde_json::to_vec(&OldList { chapter: wire.url.as_str().into(), pages: got.pages.as_slice().into() }) {
            self.stash(self.old_list(chapter), kept.into()).await;
        }
        let pages = Arc::new(got.pages);
        let mut lists = self.lists.lock().unwrap_or_else(|e| e.into_inner());
        lists.retain(|_, list| list.fetched.elapsed() < LIST_TTL);
        lists.insert(chapter, PageList { fetched: Instant::now(), source, pages: pages.clone() });
        Ok((source, pages, true))
    }

    /// What this account's page cache takes, in bytes.
    pub async fn cache_size(&self) -> u64 {
        let dir = self.cache.clone();
        tokio::task::spawn_blocking(move || sweep(&dir, u64::MAX)).await.unwrap_or(0)
    }

    /// Empties this account's page cache. Covers, downloads and local titles stay; pages are
    /// fetched again when read. Answers how many bytes went.
    pub async fn clear_cache(&self) -> u64 {
        let dir = self.cache.clone();
        tokio::task::spawn_blocking(move || {
            let before = sweep(&dir, u64::MAX);
            before.saturating_sub(sweep(&dir, 0))
        })
        .await
        .unwrap_or(0)
    }

    /// Takes this account's cache out of the shared budget, for an account being removed.
    pub fn leave_budget(&self) {
        self.budget.leave(&self.cache);
    }
}

/// A big JPEG cover decoded at a fraction of its size and saved again. Anything else,
/// or anything that goes wrong, comes back as it was.
fn shrink(bytes: Vec<u8>) -> Vec<u8> {
    if bytes.len() < SHRINK_FROM || sniff(&bytes) != Some("image/jpeg") {
        return bytes;
    }
    let smaller = (|| {
        let _one = SHRINKING.lock().unwrap_or_else(|e| e.into_inner());
        let mut decoder = jpeg_decoder::Decoder::new(bytes.as_slice());
        decoder.read_info().ok()?;
        let info = decoder.info()?;
        if info.coding_process == jpeg_decoder::CodingProcess::DctProgressive && u32::from(info.width) * u32::from(info.height) > PROGRESSIVE_MAX_PIXELS {
            return None;
        }
        // The browser turns the picture by its EXIF orientation; a new file would lose it.
        if decoder.exif_data().is_some_and(turned) {
            return None;
        }
        let (width, height) = decoder.scale(COVER_BOX.0, COVER_BOX.1).ok()?;
        if (width, height) == (info.width, info.height) {
            return None;
        }
        let pixels = decoder.decode().ok()?;
        let color = match decoder.info()?.pixel_format {
            jpeg_decoder::PixelFormat::RGB24 => jpeg_encoder::ColorType::Rgb,
            jpeg_decoder::PixelFormat::L8 => jpeg_encoder::ColorType::Luma,
            _ => return None,
        };
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, 85).encode(&pixels, width, height, color).ok()?;
        Some(out)
    })();
    match smaller {
        Some(out) if out.len() < bytes.len() => out,
        _ => bytes,
    }
}

/// Whether EXIF data says the picture is to be shown turned or mirrored.
fn turned(exif: &[u8]) -> bool {
    let tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
    let big = match tiff.get(..2) {
        Some(b"MM") => true,
        Some(b"II") => false,
        _ => return false,
    };
    let u16_at = |at: usize| tiff.get(at..at + 2).map(|b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
    let u32_at =
        |at: usize| tiff.get(at..at + 4).map(|b| if big { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) });
    let Some(ifd) = u32_at(4).map(|at| at as usize) else { return false };
    let count = u16_at(ifd).unwrap_or(0) as usize;
    (0..count).map(|i| ifd + 2 + i * 12).any(|entry| u16_at(entry) == Some(0x0112) && u16_at(entry + 8).is_some_and(|value| value > 1))
}

/// Where a cover's small copy is kept: beside it, under its name and `-small`.
fn small_copy(cover: &Path) -> PathBuf {
    let name = cover.file_name().and_then(|name| name.to_str()).unwrap_or("cover");
    cover.with_file_name(format!("{name}-small"))
}

/// A cover made to fit `SMALL_BOX`, as a JPEG. None when it fits already, when it is of a
/// kind that is not read here (GIF, AVIF and the like), see-through, turned by its EXIF
/// data or broken, and when the copy would come out no smaller than the cover.
fn small(bytes: &[u8]) -> Option<Vec<u8>> {
    let _one = SHRINKING.lock().unwrap_or_else(|e| e.into_inner());
    let (pixels, width, height, channels) = match sniff(bytes)? {
        "image/jpeg" => decode_jpeg(bytes, SMALL_BOX, true)?,
        "image/png" => decode_png(bytes, SMALL_BOX, true)?,
        "image/webp" => decode_webp(bytes, SMALL_BOX, true)?,
        _ => return None,
    };
    let to = fit((width, height), SMALL_BOX)?;
    if pixels.len() < width as usize * height as usize * channels {
        return None;
    }
    let pixels = resize(&pixels, (width, height), channels, to);
    let color = if channels == 1 { jpeg_encoder::ColorType::Luma } else { jpeg_encoder::ColorType::Rgb };
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 82).encode(&pixels, to.0 as u16, to.1 as u16, color).ok()?;
    (out.len() < bytes.len()).then_some(out)
}

/// A page made lighter for a reader saving data: no wider than `SAVER_BOX` allows, as a JPEG
/// of middling quality. None when that comes out no smaller, or the page is not one of the
/// kinds Mango decodes (an animation, a picture that is see-through).
fn lighter(bytes: &[u8]) -> Option<Vec<u8>> {
    let _one = SHRINKING.lock().unwrap_or_else(|e| e.into_inner());
    let (pixels, width, height, channels) = match sniff(bytes)? {
        "image/jpeg" => decode_jpeg(bytes, SAVER_BOX, false)?,
        "image/png" => decode_png(bytes, SAVER_BOX, false)?,
        "image/webp" => decode_webp(bytes, SAVER_BOX, false)?,
        _ => return None,
    };
    if pixels.len() < width as usize * height as usize * channels {
        return None;
    }
    let to = fit((width, height), SAVER_BOX).unwrap_or((width, height));
    let pixels = if to == (width, height) { pixels } else { resize(&pixels, (width, height), channels, to) };
    let color = if channels == 1 { jpeg_encoder::ColorType::Luma } else { jpeg_encoder::ColorType::Rgb };
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, SAVER_QUALITY).encode(&pixels, u16::try_from(to.0).ok()?, u16::try_from(to.1).ok()?, color).ok()?;
    // Worth it only when it saves a tenth or more.
    (out.len() * 10 < bytes.len() * 9).then_some(out)
}

/// The size a picture of `size` comes out at inside `bounds`, keeping its shape. None when it fits already.
fn fit(size: (u32, u32), bounds: (u32, u32)) -> Option<(u32, u32)> {
    if size.0 == 0 || size.1 == 0 || (size.0 <= bounds.0 && size.1 <= bounds.1) {
        return None;
    }
    let scale = (bounds.0 as f64 / size.0 as f64).min(bounds.1 as f64 / size.1 as f64);
    Some((((size.0 as f64 * scale).round() as u32).max(1), ((size.1 as f64 * scale).round() as u32).max(1)))
}

/// Pixels, width, height and channels per pixel (1 or 3), decoded at the smallest scale
/// that still covers the small copy's box.
type Decoded = (Vec<u8>, u32, u32, usize);

fn decode_jpeg(bytes: &[u8], bounds: (u32, u32), shrinks: bool) -> Option<Decoded> {
    let mut decoder = jpeg_decoder::Decoder::new(bytes);
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    if info.coding_process == jpeg_decoder::CodingProcess::DctProgressive && u32::from(info.width) * u32::from(info.height) > PROGRESSIVE_MAX_PIXELS {
        return None;
    }
    if decoder.exif_data().is_some_and(turned) {
        return None;
    }
    if shrinks {
        fit((info.width.into(), info.height.into()), bounds)?;
    }
    let (width, height) = decoder.scale(bounds.0.min(65_535) as u16, bounds.1.min(65_535) as u16).ok()?;
    let pixels = decoder.decode().ok()?;
    let channels = match decoder.info()?.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => 3,
        jpeg_decoder::PixelFormat::L8 => 1,
        _ => return None,
    };
    Some((pixels, width.into(), height.into(), channels))
}

fn decode_png(bytes: &[u8], bounds: (u32, u32), shrinks: bool) -> Option<Decoded> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = (reader.info().width, reader.info().height);
    if u64::from(width) * u64::from(height) > SMALL_MAX_PIXELS {
        return None;
    }
    if shrinks {
        fit((width, height), bounds)?;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(frame.buffer_size());
    let channels = match frame.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let (pixels, channels) = opaque(pixels, channels)?;
    Some((pixels, width, height, channels))
}

fn decode_webp(bytes: &[u8], bounds: (u32, u32), shrinks: bool) -> Option<Decoded> {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    if decoder.is_animated() {
        return None;
    }
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > SMALL_MAX_PIXELS {
        return None;
    }
    if shrinks {
        fit((width, height), bounds)?;
    }
    let mut pixels = vec![0; decoder.output_buffer_size()?];
    decoder.read_image(&mut pixels).ok()?;
    let (pixels, channels) = opaque(pixels, if decoder.has_alpha() { 4 } else { 3 })?;
    Some((pixels, width, height, channels))
}

/// Pixels without their alpha, when every one is opaque. A see-through cover is left as it
/// is: the printed stand-in shows through it, and a JPEG has no way to keep that.
fn opaque(pixels: Vec<u8>, channels: usize) -> Option<(Vec<u8>, usize)> {
    match channels {
        1 | 3 => Some((pixels, channels)),
        2 | 4 => {
            let color = channels - 1;
            if pixels.chunks_exact(channels).any(|pixel| pixel[color] != 255) {
                return None;
            }
            Some((pixels.chunks_exact(channels).flat_map(|pixel| &pixel[..color]).copied().collect(), color))
        }
        _ => None,
    }
}

/// Pixels scaled down from `from` to `to`, each one the average of the part it covers:
/// across each row first, then down each column.
fn resize(pixels: &[u8], from: (u32, u32), channels: usize, to: (u32, u32)) -> Vec<u8> {
    // For each pixel of the copy, the first pixel it takes from and how much of each.
    let spans = |from: u32, to: u32| -> Vec<(usize, Vec<f32>)> {
        let step = from as f32 / to as f32;
        (0..to)
            .map(|i| {
                let (start, end) = (i as f32 * step, (i + 1) as f32 * step);
                let first = start.floor() as usize;
                let last = (end.ceil() as usize).min(from as usize);
                (first, (first..last).map(|x| (((x + 1) as f32).min(end) - (x as f32).max(start)) / step).collect())
            })
            .collect()
    };
    let (width, height, wide) = (from.0 as usize, from.1 as usize, to.0 as usize * channels);
    let across = spans(from.0, to.0);
    let mut rows = vec![0f32; wide * height];
    for (y, out) in rows.chunks_exact_mut(wide).enumerate() {
        let row = &pixels[y * width * channels..(y + 1) * width * channels];
        for (x, (first, weights)) in across.iter().enumerate() {
            for (i, weight) in weights.iter().enumerate() {
                for c in 0..channels {
                    out[x * channels + c] += f32::from(row[(first + i) * channels + c]) * weight;
                }
            }
        }
    }
    let mut out = vec![0u8; wide * to.1 as usize];
    for (y, (first, weights)) in spans(from.1, to.1).iter().enumerate() {
        for x in 0..wide {
            let sum: f32 = weights.iter().enumerate().map(|(i, weight)| rows[(first + i) * wide + x] * weight).sum();
            out[y * wide + x] = sum.round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// One page out of a CBZ. Pages are its entries in name order; ComicInfo.xml is not one.
fn read_cbz(path: &Path, index: usize, archives: &Archives) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    let modified = file.metadata().and_then(|meta| meta.modified()).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let names = archives.names(path, modified, || archive.file_names().filter_map(|name| name.ok()).map(Cow::into_owned).collect());
    let mut bytes = Vec::new();
    archive.by_name(names.get(index)?).ok()?.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// One page out of a chapter saved as a folder. Pages are its files in name order; ComicInfo.xml is not one.
fn read_folder(path: &Path, index: usize, archives: &Archives) -> Option<Vec<u8>> {
    let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok()?;
    let names = archives.names(path, modified, || {
        fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.'))
            .collect()
    });
    fs::read(path.join(names.get(index)?)).ok()
}

/// Reads a cached file. One not used for a while is marked as used now, which is what the sweep goes by.
async fn read(path: PathBuf) -> Option<Vec<u8>> {
    tokio::task::spawn_blocking(move || {
        let bytes = fs::read(&path).ok().filter(|bytes| !bytes.is_empty())?;
        let stale = fs::metadata(&path).and_then(|meta| meta.modified()).map_or(true, |at| at.elapsed().is_ok_and(|age| age > TOUCH_AFTER));
        if stale {
            if let Ok(file) = fs::OpenOptions::new().write(true).open(&path) {
                let _ = file.set_modified(SystemTime::now());
            }
        }
        Some(bytes)
    })
    .await
    .ok()
    .flatten()
}

/// Writes a file whole or not at all. A failure only costs a refetch, so it is logged and dropped.
async fn write(path: PathBuf, bytes: Bytes) {
    let outcome = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let part = path.with_extension(format!("part{:08x}", fnv(&format!("{:?}", Instant::now()))));
        fs::write(&part, bytes)?;
        fs::rename(&part, &path).inspect_err(|_| {
            let _ = fs::remove_file(&part);
        })
    })
    .await;
    if let Ok(Err(e)) = outcome {
        tracing::warn!("could not cache an image: {e}");
    }
}

/// Deletes the least recently used files until the folder is a tenth under `max`.
fn sweep(dir: &Path, max: u64) -> u64 {
    sweep_all(std::slice::from_ref(&dir.to_path_buf()), max)
}

/// Deletes the least recently used files across all `dirs` until together they are a
/// tenth under `max`. Answers what they hold after.
fn sweep_all(dirs: &[PathBuf], max: u64) -> u64 {
    fn walk(dir: &Path, files: &mut Vec<(SystemTime, u64, PathBuf)>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                walk(&entry.path(), files);
                let _ = fs::remove_dir(entry.path()); // only succeeds when it is empty
            } else {
                files.push((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len(), entry.path()));
            }
        }
    }
    let mut files = Vec::new();
    for dir in dirs {
        walk(dir, &mut files);
    }
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    if total <= max {
        return total;
    }
    files.sort();
    let goal = max / 10 * 9;
    for (_, size, path) in files {
        if total <= goal {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total -= size;
        }
    }
    total
}

/// The image type of a file, by its first bytes. SVG is left out on purpose: it can carry script.
pub fn sniff(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', ..] => Some("image/avif"),
        [0xFF, 0x0A, ..] | [0, 0, 0, 0x0C, b'J', b'X', b'L', b' ', ..] => Some("image/jxl"),
        [b'B', b'M', ..] => Some("image/bmp"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chapter_just_opened_is_fetched_only_a_little_ahead() {
        assert_eq!(ahead_of(0, 0), AHEAD_FIRST, "opened: a couple of pages");
        assert_eq!(ahead_of(0, 2), AHEAD_FIRST + 2, "one more for each page the reader moved on");
        assert_eq!(ahead_of(0, 40), AHEAD_PAGES, "never more than the most");
        assert_eq!(ahead_of(10, 10), AHEAD_FIRST, "counted from where the reader started");
        assert_eq!(ahead_of(10, 4), AHEAD_FIRST, "going back does not shrink it below the start");
        // Three pages read and the chapter left: pages 0 to 6 fetched, not 0 to 14.
        assert_eq!(2 + ahead_of(0, 2), 6);
    }

    #[test]
    fn knows_images_from_other_things() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0, 0]), Some("image/jpeg"));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n"), Some("image/png"));
        assert_eq!(sniff(b"RIFF\x24\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff(b"\0\0\0\x1cftypavif"), Some("image/avif"));
        assert_eq!(sniff(b"<!doctype html><script>"), None);
        assert_eq!(sniff(b"<svg xmlns='http://www.w3.org/2000/svg'>"), None);
        assert!(Image::checked(b"<html>blocked</html>".to_vec()).is_err());
    }

    #[test]
    fn big_covers_come_back_smaller() {
        let (width, height) = (2400u16, 3600u16);
        let mut seed = 1u32;
        let pixels: Vec<u8> = (0..width as usize * height as usize * 3)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (seed >> 24) as u8
            })
            .collect();
        let mut big = Vec::new();
        jpeg_encoder::Encoder::new(&mut big, 95).encode(&pixels, width, height, jpeg_encoder::ColorType::Rgb).unwrap();
        assert!(big.len() > SHRINK_FROM);
        let small = shrink(big.clone());
        assert!(small.len() < big.len() / 4, "{} from {}", small.len(), big.len());
        let mut decoder = jpeg_decoder::Decoder::new(small.as_slice());
        decoder.read_info().unwrap();
        let info = decoder.info().unwrap();
        assert!((COVER_BOX.0..COVER_BOX.0 * 2).contains(&info.width) && (COVER_BOX.1..COVER_BOX.1 * 2).contains(&info.height));

        let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &vec![0u8; SHRINK_FROM]].concat();
        assert_eq!(shrink(png.clone()), png, "only JPEGs are shrunk");
        assert_eq!(shrink(b"\xFF\xD8\xFFnot really".to_vec()), b"\xFF\xD8\xFFnot really", "a broken one is left alone");
    }

    #[test]
    fn small_copies_fit_the_box() {
        let jpeg = |width: u16, height: u16| {
            let pixels: Vec<u8> = (0..u32::from(width) * u32::from(height)).flat_map(|i| [(i % 251) as u8, (i % 13) as u8 * 19, 90]).collect();
            let mut out = Vec::new();
            jpeg_encoder::Encoder::new(&mut out, 95).encode(&pixels, width, height, jpeg_encoder::ColorType::Rgb).unwrap();
            out
        };
        let made = small(&jpeg(1200, 1800)).expect("a big JPEG gets a small copy");
        let mut decoder = jpeg_decoder::Decoder::new(made.as_slice());
        decoder.read_info().unwrap();
        let info = decoder.info().unwrap();
        assert_eq!((info.width, info.height), (360, 540));
        assert_eq!(small(&jpeg(300, 450)), None, "one that fits already is left alone");

        let png = |pixels: &[u8], width: u32, height: u32, color: png::ColorType| {
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(color);
            // Stored, not deflated: the encoder squeezes this repeating pattern below the
            // size of its JPEG copy, and a big PNG is what is being tested.
            encoder.set_compression(png::Compression::NoCompression);
            encoder.write_header().unwrap().write_image_data(pixels).unwrap();
            out
        };
        let wide: Vec<u8> = (0..1000 * 500).flat_map(|i| [(i % 7) as u8 * 30, 200, (i % 255) as u8]).collect();
        let made = small(&png(&wide, 1000, 500, png::ColorType::Rgb)).expect("a big PNG gets a small copy");
        assert_eq!(sniff(&made), Some("image/jpeg"));
        let mut decoder = jpeg_decoder::Decoder::new(made.as_slice());
        decoder.read_info().unwrap();
        assert_eq!((decoder.info().unwrap().width, decoder.info().unwrap().height), (360, 180), "a wide one keeps its shape");
        let clear = vec![0u8; 800 * 1200 * 4];
        assert_eq!(small(&png(&clear, 800, 1200, png::ColorType::Rgba)), None, "a see-through one is left alone");
        assert_eq!(small(b"GIF89a not decoded here"), None);
    }

    #[test]
    fn lighter_pages_are_narrower_and_smaller() {
        let jpeg = |width: u16, height: u16| {
            let pixels: Vec<u8> = (0..u32::from(width) * u32::from(height)).flat_map(|i| [(i % 251) as u8, (i % 13) as u8 * 19, 90]).collect();
            let mut out = Vec::new();
            jpeg_encoder::Encoder::new(&mut out, 95).encode(&pixels, width, height, jpeg_encoder::ColorType::Rgb).unwrap();
            out
        };
        let big = jpeg(2000, 3000);
        let light = lighter(&big).expect("a big page comes out lighter");
        assert!(light.len() < big.len());
        let mut decoder = jpeg_decoder::Decoder::new(light.as_slice());
        decoder.read_info().unwrap();
        let info = decoder.info().unwrap();
        assert_eq!((info.width, info.height), (1080, 1620), "as wide as the box, the same shape");
        assert_eq!(lighter(b"not a picture"), None);
    }

    #[test]
    fn resizing_averages_what_it_covers() {
        let flat = vec![77u8; 30 * 20 * 3];
        assert!(resize(&flat, (30, 20), 3, (7, 5)).iter().all(|&value| value == 77));
        let stripes: Vec<u8> = (0..4 * 2).map(|i| if i % 2 == 0 { 0 } else { 200 }).collect();
        assert_eq!(resize(&stripes, (4, 2), 1, (2, 1)), [100, 100]);
        assert_eq!(fit((1000, 3000), (360, 540)), Some((180, 540)));
        assert_eq!(fit((360, 540), (360, 540)), None);
    }

    #[test]
    fn reads_the_exif_orientation() {
        let exif = |big: bool, value: u16| {
            let (order, two, four): (&[u8], fn(u16) -> [u8; 2], fn(u32) -> [u8; 4]) =
                if big { (b"MM", u16::to_be_bytes, u32::to_be_bytes) } else { (b"II", u16::to_le_bytes, u32::to_le_bytes) };
            [b"Exif\0\0".as_slice(), order, &two(42), &four(8), &two(1), &two(0x0112), &two(3), &four(1), &two(value), &[0, 0]].concat()
        };
        assert!(turned(&exif(true, 6)) && turned(&exif(false, 3)));
        assert!(!turned(&exif(true, 1)) && !turned(&exif(false, 1)));
        assert!(!turned(b"Exif\0\0junk"));
    }

    #[test]
    fn a_used_file_is_touched_only_when_old() {
        let file = std::env::temp_dir().join(format!("mango-touch-{:08x}", fnv(&format!("{:?}", Instant::now()))));
        fs::write(&file, b"page").unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let recent = SystemTime::now() - Duration::from_secs(60);
        fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(recent).unwrap();
        assert_eq!(runtime.block_on(read(file.clone())).as_deref(), Some(b"page".as_slice()));
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), recent, "used lately: left as it was");
        let old = SystemTime::now() - TOUCH_AFTER * 2;
        fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(old).unwrap();
        runtime.block_on(read(file.clone()));
        assert!(fs::metadata(&file).unwrap().modified().unwrap() > old + TOUCH_AFTER, "used after long: now");
        fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_cbz_is_listed_once() {
        let file = std::env::temp_dir().join(format!("mango-cbz-{:08x}.cbz", fnv(&format!("{:?}", Instant::now()))));
        let mut zip = zip::ZipWriter::new(fs::File::create(&file).unwrap());
        for (name, body) in [("002.png", "two"), ("ComicInfo.xml", "info"), ("001.png", "one")] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let archives = Archives::default();
        assert_eq!(read_cbz(&file, 0, &archives).as_deref(), Some(b"one".as_slice()));
        assert_eq!(read_cbz(&file, 1, &archives).as_deref(), Some(b"two".as_slice()));
        assert_eq!(read_cbz(&file, 2, &archives), None, "ComicInfo.xml is no page");
        assert_eq!(archives.0.lock().unwrap().len(), 1);
        fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_folder_reads_like_a_cbz() {
        let dir = std::env::temp_dir().join(format!("mango-folder-{:08x}", fnv(&format!("{:?}", Instant::now()))));
        fs::create_dir_all(&dir).unwrap();
        for (name, body) in [("002.png", "two"), ("ComicInfo.xml", "info"), ("001.png", "one"), (".DS_Store", "junk")] {
            fs::write(dir.join(name), body).unwrap();
        }
        let archives = Archives::default();
        assert_eq!(read_folder(&dir, 0, &archives).as_deref(), Some(b"one".as_slice()));
        assert_eq!(read_folder(&dir, 1, &archives).as_deref(), Some(b"two".as_slice()));
        assert_eq!(read_folder(&dir, 2, &archives), None, "ComicInfo.xml and hidden files are no pages");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sweep_drops_the_oldest_first() {
        let dir = std::env::temp_dir().join(format!("mango-sweep-{:08x}", fnv(&format!("{:?}", Instant::now()))));
        fs::create_dir_all(dir.join("pages/1")).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        for (name, age) in [("pages/1/0", Some(old)), ("pages/1/1", None), ("cover", None)] {
            let path = dir.join(name);
            fs::write(&path, vec![0u8; 400]).unwrap();
            if let Some(time) = age {
                fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(time).unwrap();
            }
        }
        assert_eq!(sweep(&dir, 2000), 1200, "under the cap nothing goes");
        assert_eq!(sweep(&dir, 1000), 800);
        assert!(!dir.join("pages/1/0").exists() && dir.join("pages/1/1").exists() && dir.join("cover").exists());
        assert_eq!(sweep(&dir, 0), 0, "a cap of nothing empties it");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn accounts_share_one_cap() {
        let root = std::env::temp_dir().join(format!("mango-budget-{:08x}", fnv(&format!("{:?}", Instant::now()))));
        let (one, two) = (root.join("1/cache"), root.join("2/cache"));
        let old = SystemTime::now() - Duration::from_secs(3600);
        for (dir, age) in [(&one, None), (&two, Some(old))] {
            fs::create_dir_all(dir).unwrap();
            let path = dir.join("page");
            fs::write(&path, vec![0u8; 600]).unwrap();
            if let Some(time) = age {
                fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(time).unwrap();
            }
        }
        // Each is under the cap alone; together they are not, and the older account's page goes.
        assert_eq!(sweep_all(&[one.clone(), two.clone()], 1000), 600);
        assert!(one.join("page").exists() && !two.join("page").exists());
        let budget = CacheBudget::new(1);
        budget.join(one.clone());
        budget.join(one.clone());
        budget.join(two.clone());
        budget.leave(&two);
        assert_eq!(*budget.dirs.lock().unwrap(), [one]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_thousand_pages_stay_in_order() {
        let names = vec!["1000.jpg".to_owned(), "101.jpg".into(), "100.jpg".into(), "ComicInfo.xml".into(), "999.jpg".into()];
        let listed = Archives::default().names(Path::new("x.cbz"), SystemTime::now(), || names);
        assert_eq!(*listed, ["100.jpg", "101.jpg", "999.jpg", "1000.jpg"]);
    }

    #[tokio::test]
    async fn a_saved_chapter_is_in_the_downloads_folder() {
        let dir = std::env::temp_dir().join(format!("mango-saved-{:08x}", fnv(&format!("{:?}", Instant::now()))));
        let saved = dir.join("downloads").join("S").join("1.cbz");
        fs::create_dir_all(saved.parent().unwrap()).unwrap();
        fs::write(&saved, b"a chapter").unwrap();
        let outside = dir.join("mango.db");
        fs::write(&outside, b"not a chapter").unwrap();
        let whole = outside.to_str().unwrap().to_owned();
        let db = Db::open(Path::new(":memory:")).unwrap();
        db.now(move |conn| {
            conn.execute("INSERT INTO manga (id, source_id, url, title, in_library) VALUES (1, 7, '/a', 'Alpha', 1)", [])?;
            for (id, path) in [(1, "S/1.cbz"), (2, "../mango.db"), (3, whole.as_str())] {
                conn.execute(
                    "INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at, download_path) VALUES (?1, 1, ?1, 'Ch', ?1, 0, ?2)",
                    params![id, path],
                )?;
            }
            Ok(())
        })
        .unwrap();
        let host = Host::new(crate::config::HostConfig::default(), dir.clone(), &dir).unwrap();
        let images = Images::new(db, host, Local::new(dir.join("local")), &dir, CacheBudget::new(1));
        assert_eq!(images.saved(1).await.unwrap(), Some(saved));
        assert_eq!(images.saved(2).await.unwrap(), None, "nothing beside the folder");
        assert_eq!(images.saved(3).await.unwrap(), None, "nothing elsewhere on the disk");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_chapter_opened_before_is_read_on_while_its_source_rests() {
        let dir = std::env::temp_dir().join(format!("mango-rest-{:08x}", fnv(&format!("{:?}", Instant::now()))));
        let db = Db::open(Path::new(":memory:")).unwrap();
        db.now(|conn| {
            conn.execute_batch(
                "INSERT INTO manga (id, source_id, url, title, in_library) VALUES (1, 7, '/a', 'Alpha', 1);
                 INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at) VALUES (1, 1, '/a/1', 'One', 1, 0), (2, 1, '/a/2', 'Two', 2, 0)",
            )?;
            Ok(())
        })
        .unwrap();
        let host = Host::new(crate::config::HostConfig::default(), dir.clone(), &dir).unwrap();
        let images = Images::new(db, host.clone(), Local::new(dir.join("local")), &dir, CacheBudget::new(1));
        let page: WirePage = serde_json::from_value(json!({ "index": 0, "url": "", "imageUrl": "https://example.org/1.jpg" })).unwrap();
        for chapter in [1, 2] {
            // The second one's list is another chapter's: the number was given to a new chapter since.
            let kept = serde_json::to_vec(&OldList { chapter: "/a/1".into(), pages: vec![page.clone()].into() }).unwrap();
            fs::create_dir_all(images.old_list(chapter).parent().unwrap()).unwrap();
            fs::write(images.old_list(chapter), kept).unwrap();
        }
        host.rest(7, Some(60));
        assert_eq!(images.at_rest().iter().map(|(source, _)| *source).collect::<Vec<_>>(), [7]);

        let (source, pages, fresh) = images.page_list(1, false).await.unwrap();
        assert_eq!((source, pages.len(), fresh), (7, 1, false), "the list kept from last time");
        assert_eq!(serde_json::to_value(&pages[0]).unwrap()["imageUrl"], "https://example.org/1.jpg");
        for refused in [images.page_list(1, true).await, images.page_list(2, false).await] {
            let refused = refused.err().unwrap();
            assert_eq!(problems::kind(&refused), problems::BUSY, "asked for anew, or never opened: told to wait");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn covers_nothing_shows_are_let_go() {
        let dir = std::env::temp_dir().join(format!("mango-covers-{:08x}", fnv(&format!("{:?}", Instant::now()))));
        let covers = dir.join("covers");
        fs::create_dir_all(&covers).unwrap();
        let db = Db::open(Path::new(":memory:")).unwrap();
        db.now(|conn| {
            conn.execute_batch(
                "INSERT INTO manga (id, source_id, url, title, in_library, thumbnail_url) VALUES
                     (1, 7, '/a', 'Alpha', 1, 'https://example.org/new.jpg'), (2, 7, '/b', 'Beta', 1, 'custom:abcd')",
            )?;
            Ok(())
        })
        .unwrap();
        let host = Host::new(crate::config::HostConfig::default(), dir.clone(), &dir).unwrap();
        let images = Images::new(db, host, Local::new(dir.join("local")), &dir, CacheBudget::new(1));
        let file = |id: i64, url: &str| images.cover_file(id, url).file_name().unwrap().to_str().unwrap().to_owned();
        let (new, old) = (file(1, "https://example.org/new.jpg"), file(1, "https://example.org/old.jpg"));
        let kept = [new.clone(), format!("{new}-small"), "2-custom-abcd".into(), "notes.txt".into()];
        let gone = [old.clone(), format!("{old}-small"), "2-custom-ffff".into(), "9-00000000".into()];
        let long_ago = SystemTime::now() - Duration::from_secs(3 * 24 * 3600);
        for name in kept.iter().chain(&gone) {
            fs::write(covers.join(name), b"x").unwrap();
            fs::OpenOptions::new().write(true).open(covers.join(name)).unwrap().set_modified(long_ago).unwrap();
        }
        fs::write(covers.join("1-11111111"), b"x").unwrap();
        assert_eq!(images.tidy_covers().await.unwrap(), 4);
        assert!(kept.iter().all(|name| covers.join(name).exists()) && !gone.iter().any(|name| covers.join(name).exists()));
        assert!(covers.join("1-11111111").exists(), "one written just now may not be named yet");
        assert_eq!(images.custom_cover(1, "../../mango.db").parent(), Some(covers.as_path()), "a mark leads nowhere else");
        fs::remove_dir_all(&dir).unwrap();
    }
}
