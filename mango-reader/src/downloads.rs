//! The download queue. A chapter is fetched page by page and saved as one CBZ at
//! `<data>/downloads/<source>/<title>/<chapter>.cbz`, with a `ComicInfo.xml` inside,
//! or, when the owner picked folders, as `<chapter>/` holding the pages and the
//! `ComicInfo.xml`. The queue lives in the database, so it survives a restart.

use crate::{
    db::{now, Db},
    error::{AppError, Result},
    images::Images,
    library::FOLLOWED,
    problems,
    room::Room,
    settings,
    titles::{head_of, id_list, listed_chapters, members},
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex as StdMutex},
    time::Duration,
};
use tokio::sync::Notify;

pub const PAUSED: &str = "downloads.paused";
/// Set while the queue waits for the reader's word, having run out of room (`room.rs`): the
/// bytes that were missing. Making room does not start it again by itself: what is deleted to
/// read something else would be filled at once by a long queue from before.
pub const FOR_ROOM: &str = "downloads.forRoom";
pub const DELETE_READ: &str = "downloads.deleteAfterReading";
/// How a chapter is saved: `cbz` (the default), or `folder`, a folder of its pages.
pub const FORMAT: &str = "downloads.format";
/// How many pages of a chapter are fetched side by side, 1 to 6. A source that turns away
/// quick readers wants 1; a fast one and a slow connection, more.
pub const PAGES_AT_ONCE: &str = "downloads.pagesAtOnce";
const DEFAULT_PAGES_AT_ONCE: i64 = 2;
/// Tries a chapter gets before it is parked as failed.
const TRIES: i64 = 5;
/// Seconds to wait before the next try, by how many have failed so far.
const WAITS: [i64; 4] = [30, 120, 600, 1800];
/// Chapters of one source that fail one after another before its others are held back.
const OUTAGE: usize = 3;
/// Seconds a source that is down is left alone, by how often it was found down.
const HOLDS: [i64; 4] = [600, 1800, 7200, 21_600];
/// How often a chapter given up on is queued again because its source answers.
const REVIVALS: i64 = 3;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Queued {
    pub chapter_id: i64,
    pub chapter_name: String,
    pub manga_id: i64,
    pub title: String,
    /// queued, downloading or failed.
    pub state: String,
    pub done: i64,
    pub total: Option<i64>,
    pub attempts: i64,
    pub retry_at: Option<i64>,
    pub error: Option<String>,
    /// Its source is down: nothing of it is fetched before `retry_at`.
    pub source_down: bool,
}

#[derive(Serialize)]
pub struct QueueView {
    pub paused: bool,
    /// Why nothing is fetched although chapters wait: the disk is nearly full.
    pub stopped: Option<String>,
    /// The queue waits for room: the reader's storage is used up, or the next chapter does not fit.
    pub held: bool,
    /// There is room again, and the queue waits to be told to go on (`POST /api/downloads/resume`).
    pub asks: bool,
    /// About how many of the chapters waiting there is room for, when not for all of them.
    pub fits: Option<i64>,
    pub queue: Vec<Queued>,
}

/// A title outside the library that still has chapters saved.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Orphan {
    pub manga_id: i64,
    pub title: String,
    pub source_name: Option<String>,
    pub chapters: i64,
    pub bytes: u64,
}

/// The saved chapters already read: how many, and what their files take.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReadFiles {
    pub chapters: i64,
    pub bytes: u64,
}

/// A chapter picked from the queue, with what its file name and ComicInfo need.
struct Job {
    chapter: i64,
    source_id: i64,
    attempts: i64,
    source: String,
    title: String,
    name: String,
    number: f64,
    scanlator: Option<String>,
    author: Option<String>,
    artist: Option<String>,
    genre: Option<String>,
    summary: Option<String>,
    lang: Option<String>,
}

/// A source whose chapters fail one after another by no fault of their own.
#[derive(Default)]
struct Outage {
    /// The chapters that failed since the source last sent one.
    failing: HashSet<i64>,
    /// Left alone until then. 0: not held.
    until: i64,
    /// How often in a row it was held.
    times: usize,
}

impl Outage {
    /// Counts a chapter that failed, and holds the source once enough of them did.
    fn count(&mut self, chapter: i64, at: i64) {
        self.failing.insert(chapter);
        if self.failing.len() >= OUTAGE || self.times > 0 {
            self.until = at + HOLDS[self.times.min(HOLDS.len() - 1)];
            self.times += 1;
        }
    }
}

#[derive(Clone)]
pub struct Downloads {
    db: Db,
    images: Images,
    dir: PathBuf,
    data_dir: PathBuf,
    /// A chapter is not fetched while the disk has less than this free, in bytes. 0: always.
    keep_free: u64,
    /// What the reader's files may still take, where whoever runs this Mango says.
    room: Room,
    wake: Arc<Notify>,
    /// The chapter being fetched: its id, pages done, pages in all.
    progress: Arc<StdMutex<Option<(i64, i64, i64)>>>,
    /// The sources in trouble, by id.
    outages: Arc<StdMutex<HashMap<i64, Outage>>>,
}

impl Downloads {
    pub fn new(db: Db, images: Images, data_dir: &Path, keep_free_mb: u64, room: Room) -> Self {
        Self {
            db,
            images,
            dir: data_dir.join("downloads"),
            data_dir: data_dir.to_owned(),
            keep_free: keep_free_mb << 20,
            room,
            wake: Arc::default(),
            progress: Arc::default(),
            outages: Arc::default(),
        }
    }

    /// The folder chapters are saved in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Adds chapters to the end of the queue. Ones already saved or queued are skipped.
    pub async fn enqueue(&self, chapters: Vec<i64>) -> Result<usize> {
        let added = self.db.call(move |conn| add(conn, &chapters)).await?;
        self.wake.notify_one();
        Ok(added)
    }

    /// Queues the unread chapters of these titles, oldest first.
    pub async fn enqueue_unread(&self, titles: Vec<i64>) -> Result<usize> {
        let added = self
            .db
            .call(move |conn| {
                let chapters = unread_of(conn, &titles)?;
                add(conn, &chapters)
            })
            .await?;
        self.wake.notify_one();
        Ok(added)
    }

    pub async fn list(&self) -> Result<QueueView> {
        let held_back = self.held_back();
        let mut view = self.db.call(move |conn| read_queue(conn, &held_back)).await?;
        let waiting = view.queue.iter().filter(|q| q.state != "failed").count() as i64;
        let missing = self.db.call(|conn| Ok(settings::get::<u64>(conn, FOR_ROOM))).await?;
        // Nothing waits, nothing is measured.
        let look = if waiting > 0 { self.room.look(false).await } else { None };
        view.held = self.room.told_full() || look.is_some_and(|look| missing.is_some_and(|missing| look.left < missing));
        view.asks = missing.is_some() && waiting > 0 && !view.held;
        view.stopped = if waiting > 0 { self.short_of_disk() } else { None };
        view.fits = match look {
            Some(look) => Some((look.left / look.chapter(self.saved().await?)) as i64).filter(|fits| *fits < waiting),
            None => None,
        };
        let live = *self.progress.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((chapter, done, total)) = live {
            if let Some(entry) = view.queue.iter_mut().find(|q| q.chapter_id == chapter) {
                entry.done = done;
                entry.total = Some(total);
            }
        }
        Ok(view)
    }

    /// The chapters waiting, and about how many of them there is room for, when not for all.
    pub async fn fits(&self) -> Result<(i64, Option<i64>)> {
        let waiting = self.db.call(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM downloads WHERE state != 'failed'", [], |r| r.get::<_, i64>(0))?)).await?;
        let Some(look) = self.room.look(false).await else { return Ok((waiting, None)) };
        let fits = (look.left / look.chapter(self.saved().await?)) as i64;
        Ok((waiting, Some(fits).filter(|fits| *fits < waiting)))
    }

    /// How many chapters this account has saved.
    async fn saved(&self) -> Result<i64> {
        self.db.call(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM chapters WHERE download_path IS NOT NULL", [], |r| r.get(0))?)).await
    }

    /// What to say when the disk has too little free to go on. A disk that fills up takes the
    /// database's next write with it.
    fn short_of_disk(&self) -> Option<String> {
        let short = self.keep_free > 0 && free_space(&self.data_dir).is_some_and(|free| free < self.keep_free);
        short.then(|| format!("Less than {} MB is free on the disk. Delete some downloads to make room.", self.keep_free >> 20))
    }

    /// Stops the queue until the reader has made room, `missing` bytes of it, and says to go on.
    async fn wait_for_room(&self, missing: u64) -> Result<()> {
        self.db.call(move |conn| settings::set(conn, FOR_ROOM, &missing.into())).await
    }

    /// The storage is said to be full. That is told from outside and can be out for a moment, so
    /// the queue is stopped for good only when the files measured here say so too.
    async fn told_full(&self) -> Result<()> {
        let stops = self
            .db
            .call(|conn| {
                let queued = conn.query_row("SELECT 1 FROM downloads WHERE state = 'queued' LIMIT 1", [], |_| Ok(())).optional()?.is_some();
                Ok(queued && settings::get::<u64>(conn, FOR_ROOM).is_none())
            })
            .await?;
        if !stops {
            return Ok(());
        }
        let Some(look) = self.room.look(true).await else { return Ok(()) };
        let chapter = look.chapter(self.saved().await?);
        if look.left < chapter {
            self.wait_for_room(chapter).await?;
        }
        Ok(())
    }

    /// Takes one chapter out of the queue, or with None all of them. A fetch in progress stops at its next page.
    pub async fn cancel(&self, chapter: Option<i64>) -> Result<()> {
        self.db
            .call(move |conn| {
                match chapter {
                    Some(id) => conn.execute("DELETE FROM downloads WHERE chapter_id = ?1", [id])?,
                    None => conn.execute("DELETE FROM downloads", [])?,
                };
                Ok(())
            })
            .await
    }

    /// The sources left alone for now, and until when.
    fn held_back(&self) -> HashMap<i64, i64> {
        let at = now();
        // A site that asks for fewer requests is not asked for the next chapter either, so that
        // the wait uses up no chapter's tries.
        let mut held: HashMap<i64, i64> = self.images.at_rest().into_iter().map(|(source, left)| (source, at + left.as_secs() as i64 + 1)).collect();
        for (source, outage) in self.outages.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(_, outage)| outage.until > at) {
            let until = held.entry(*source).or_default();
            *until = outage.until.max(*until);
        }
        held
    }

    /// Tries every source again at once: someone asked.
    fn forget_outages(&self) {
        self.outages.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Called when a title's source answers: the chapters of that source given up on while
    /// it was down are queued again, a few times at most.
    pub async fn source_answered(&self, manga: i64) {
        let revived = self
            .db
            .call(move |conn| {
                let source: Option<i64> = conn.query_row("SELECT source_id FROM manga WHERE id = ?1", [manga], |r| r.get(0)).optional()?;
                let Some(source) = source else { return Ok((0, 0)) };
                Ok((source, revive(conn, source)?))
            })
            .await;
        if let Ok((source, revived)) = revived {
            let held = self.outages.lock().unwrap_or_else(|e| e.into_inner()).remove(&source).is_some_and(|outage| outage.until > 0);
            if held || revived > 0 {
                self.wake.notify_one();
            }
        }
    }

    /// Gives every parked chapter a fresh set of tries. Answers how many there were.
    pub async fn retry_all(&self) -> Result<usize> {
        let again = self
            .db
            .call(|conn| {
                let failed =
                    conn.execute("UPDATE downloads SET state = 'queued', attempts = 0, retry_at = NULL, error = NULL, kind = NULL WHERE state = 'failed'", [])?;
                // The ones waiting for their next try need not wait either.
                conn.execute("UPDATE downloads SET retry_at = NULL WHERE state = 'queued'", [])?;
                Ok(failed)
            })
            .await?;
        self.forget_outages();
        self.wake.notify_one();
        Ok(again)
    }

    /// Titles that are not followed any more and still have chapters saved, with what their files take.
    pub async fn orphans(&self) -> Result<Vec<Orphan>> {
        let rows = self.db.call(|conn| orphaned(conn)).await?;
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || {
            rows.into_iter()
                .map(|(manga_id, title, source_name, files)| {
                    let bytes = taken(&dir, &files);
                    Orphan { manga_id, title, source_name, chapters: files.len() as i64, bytes }
                })
                .collect()
        })
        .await
        .map_err(|e| AppError::internal(e.to_string()))
    }

    /// Deletes the saved chapters of every title `orphans` lists. Their chapters and progress stay.
    pub async fn delete_orphans(&self) -> Result<usize> {
        let chapters = self
            .db
            .call(|conn| {
                let mut stmt = conn.prepare(&format!(
                    "SELECT c.id FROM chapters c JOIN manga m ON m.id = c.manga_id WHERE c.download_path IS NOT NULL AND m.barred = 0 AND NOT {FOLLOWED}"
                ))?;
                let ids = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
                Ok(ids)
            })
            .await?;
        for chapter in &chapters {
            self.delete(*chapter).await?;
        }
        Ok(chapters.len())
    }

    /// Deletes the covers nothing shows any more; see `Images::tidy_covers`.
    pub async fn tidy_covers(&self) -> Result<usize> {
        self.images.tidy_covers().await
    }

    /// The saved chapters already read, with what their files take.
    pub async fn read_files(&self) -> Result<ReadFiles> {
        let files = self.db.call(|conn| saved_read(conn)).await?;
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || {
            let bytes = taken(&dir, files.iter().map(|(_, file)| file));
            ReadFiles { chapters: files.len() as i64, bytes }
        })
        .await
        .map_err(|e| AppError::internal(e.to_string()))
    }

    /// Deletes the files of every chapter already read. The chapters and their progress stay.
    pub async fn delete_read(&self) -> Result<usize> {
        let files = self.db.call(|conn| saved_read(conn)).await?;
        for (chapter, _) in &files {
            self.delete(*chapter).await?;
        }
        Ok(files.len())
    }

    /// Deletes the files of a title's chapters, or of these ones of it.
    pub async fn delete_of(&self, manga: i64, chapters: Option<Vec<i64>>) -> Result<usize> {
        let saved = self.db.call(move |conn| saved_of(conn, manga, chapters.as_deref())).await?;
        for chapter in &saved {
            self.delete(*chapter).await?;
        }
        Ok(saved.len())
    }

    /// Gives a parked chapter a fresh set of tries.
    pub async fn retry(&self, chapter: i64) -> Result<()> {
        self.db
            .call(move |conn| {
                conn.execute(
                    "UPDATE downloads SET state = 'queued', attempts = 0, retry_at = NULL, error = NULL, kind = NULL WHERE chapter_id = ?1 AND state != 'downloading'",
                    [chapter],
                )?;
                Ok(())
            })
            .await?;
        self.forget_outages();
        self.wake.notify_one();
        Ok(())
    }

    pub async fn set_paused(&self, paused: bool) -> Result<()> {
        self.db
            .call(move |conn| {
                if !paused {
                    conn.execute("DELETE FROM settings WHERE key = ?1", [FOR_ROOM])?;
                }
                settings::set(conn, PAUSED, &paused.into())
            })
            .await?;
        self.wake.notify_one();
        Ok(())
    }

    /// Puts the queue in the order given. Chapters left out keep their order, after the others.
    pub async fn reorder(&self, chapters: Vec<i64>) -> Result<()> {
        self.db
            .call(move |conn| {
                let tx = conn.transaction()?;
                tx.execute("UPDATE downloads SET position = position + ?1", [chapters.len() as i64 + 1_000_000_000])?;
                for (position, id) in chapters.iter().enumerate() {
                    tx.execute("UPDATE downloads SET position = ?2 WHERE chapter_id = ?1", params![id, position as i64])?;
                }
                tx.commit()?;
                Ok(())
            })
            .await
    }

    /// Deletes a chapter's file. The chapter and its progress stay.
    pub async fn delete(&self, chapter: i64) -> Result<()> {
        let path = self
            .db
            .call(move |conn| {
                let path: Option<String> = conn.query_row("SELECT download_path FROM chapters WHERE id = ?1", [chapter], |r| r.get(0)).optional()?.flatten();
                conn.execute("UPDATE chapters SET download_path = NULL WHERE id = ?1", [chapter])?;
                Ok(path)
            })
            .await?;
        if let Some(file) = path.and_then(|relative| saved_at(&self.dir, &relative)) {
            let _ = tokio::task::spawn_blocking(move || {
                remove(&file);
                // The title's folder and the source's go too, when this was the last file in them.
                for folder in file.ancestors().skip(1).take(2) {
                    let _ = fs::remove_dir(folder);
                }
            })
            .await;
            self.room.changed();
        }
        Ok(())
    }

    /// Called when a chapter is finished in the reader: deletes its file if the owner asked for that.
    pub async fn finished_reading(&self, chapter: i64) {
        let wanted = self.db.call(|conn| Ok(settings::get::<bool>(conn, DELETE_READ).unwrap_or(false))).await.unwrap_or(false);
        if wanted {
            if let Err(e) = self.delete(chapter).await {
                tracing::warn!("could not delete the file of a chapter that was read: {e}");
            }
        }
    }

    /// Works through the queue, one chapter at a time. Never returns.
    pub async fn run(self) {
        // Whatever was being fetched when Mango stopped starts over.
        let _ = self
            .db
            .call(|conn| {
                conn.execute("UPDATE downloads SET state = 'queued' WHERE state = 'downloading'", [])?;
                Ok(())
            })
            .await;
        // Files that got their chapter's id only because something else sat at the plain name
        // take the plain name back, so nothing has to be fetched again.
        let dir = self.dir.clone();
        match self.db.call(move |conn| tidy_names(conn, &dir)).await {
            Ok(0) => {}
            Ok(renamed) => tracing::info!("saved chapter files given their plain names back: {renamed}"),
            Err(e) => tracing::warn!("could not tidy the names of saved chapters: {e}"),
        }
        // What a full disk had stopped before the restart is looked at again.
        let mut was_short = true;
        loop {
            // A disk with too little free stops the whole queue. No chapter is tried, so none
            // runs out of tries, and it goes on by itself when there is room.
            let short = self.short_of_disk();
            if short.is_some() || was_short {
                was_short = short.is_some();
                if let Err(e) = self.db.call(move |conn| note_disk(conn, short.as_deref())).await {
                    tracing::warn!("could not note that the disk is full: {e}");
                }
            }
            if was_short {
                let _ = tokio::time::timeout(Duration::from_secs(30), self.wake.notified()).await;
                continue;
            }
            // Held: nothing is handed out, and the queue stays as it is until the hold goes.
            if self.room.told_full() {
                if let Err(e) = self.told_full().await {
                    tracing::warn!("could not hold the download queue: {e}");
                }
                let _ = tokio::time::timeout(Duration::from_secs(30), self.wake.notified()).await;
                continue;
            }
            let held_back = self.held_back();
            let Ok(Some(job)) = self.db.call(move |conn| next_job(conn, &held_back)).await else {
                // Nothing due. Wait for a nudge, and look again before long in case a retry has come due.
                let _ = tokio::time::timeout(Duration::from_secs(30), self.wake.notified()).await;
                continue;
            };
            let outcome = self.save(&job).await;
            *self.progress.lock().unwrap_or_else(|e| e.into_inner()) = None;
            if let Err(e) = &outcome {
                tracing::warn!("download of {} / {} failed: {e}", job.title, job.name);
            }
            let (chapter, attempts, source) = (job.chapter, job.attempts, job.source_id);
            match &outcome {
                Ok(Some(_)) => {
                    self.outages.lock().unwrap_or_else(|e| e.into_inner()).remove(&source);
                    let _ = self.db.call(move |conn| revive(conn, source)).await;
                }
                Err(e) if problems::outage(problems::kind(e)) => {
                    self.outages.lock().unwrap_or_else(|e| e.into_inner()).entry(source).or_default().count(chapter, now());
                }
                _ => {}
            }
            if let Err(e) = self.db.call(move |conn| record(conn, chapter, attempts, outcome)).await {
                tracing::warn!("could not record a download: {e}");
            }
        }
    }

    /// Fetches a chapter and writes its CBZ. None when it was canceled or paused part way.
    async fn save(&self, job: &Job) -> Result<Option<(String, i64)>> {
        // Short of the reader's storage, not past it: when it is told that it is full, minutes later,
        // a quick source has long gone on.
        let look = self.room.look(true).await;
        if let Some(look) = look {
            let chapter = look.chapter(self.saved().await?);
            if look.left < chapter {
                self.wait_for_room(chapter).await?;
                return Ok(None);
            }
        }
        let total = self.images.page_count(job.chapter).await?;
        let folder = self.db.call(|conn| Ok(settings::get::<String>(conn, FORMAT).is_some_and(|format| format == "folder"))).await?;
        let relative = self.place(job, folder).await?;
        let file = self.dir.join(&relative);
        // Not `with_extension`: a chapter folder's name can hold a dot of its own.
        let mut part = file.clone().into_os_string();
        part.push(".part");
        let part = PathBuf::from(part);
        // What a stop part way left behind.
        remove(&part);
        let outcome = self.write(job, total, &part, folder, look.map(|look| look.left)).await;
        if !matches!(outcome, Ok(true)) {
            remove(&part);
            return outcome.map(|_| None);
        }
        // Whatever is left at this name belongs to no other chapter (see `place`), so it goes.
        // A folder is not renamed over another, nor a file over a folder.
        remove(&file);
        fs::rename(&part, &file)?;
        Ok(Some((relative.to_string_lossy().replace('\\', "/"), total)))
    }

    /// Writes the pages and the ComicInfo into `part`: a CBZ, or a folder when `folder`.
    /// False when the chapter stopped being wanted, or takes more than the `left` bytes there are.
    async fn write(&self, job: &Job, total: i64, part: &Path, folder: bool, left: Option<u64>) -> Result<bool> {
        let blocking = |e: tokio::task::JoinError| AppError::internal(e.to_string());
        if let Some(parent) = part.parent() {
            fs::create_dir_all(parent)?;
        }
        let sink = if folder {
            fs::create_dir_all(part)?;
            Sink::Folder(part.to_owned())
        } else {
            Sink::Zip(Arc::new(StdMutex::new(zip::ZipWriter::new(fs::File::create(part)?))))
        };

        // A few pages are fetched at a time (`PAGES_AT_ONCE`) and written in order, so memory
        // holds that many pages at most.
        let at_once = self.db.call(|conn| Ok(settings::get::<i64>(conn, PAGES_AT_ONCE).unwrap_or(DEFAULT_PAGES_AT_ONCE))).await?.clamp(1, 6);
        let (mut next, mut bytes) = (0, 0);
        while next < total {
            if !self.wanted(job.chapter).await {
                return Ok(false);
            }
            let mut fetching = tokio::task::JoinSet::new();
            for index in next..(next + at_once).min(total) {
                let (images, chapter) = (self.images.clone(), job.chapter);
                fetching.spawn(async move { (index, images.page(chapter, index).await) });
            }
            let mut pages = fetching.join_all().await;
            pages.sort_by_key(|(index, _)| *index);
            let pages = pages.into_iter().map(|(_, page)| page).collect::<Result<Vec<_>>>()?;
            let (writer, from) = (sink.clone(), next);
            next += pages.len() as i64;
            bytes += pages.iter().map(|page| page.bytes.len() as u64).sum::<u64>();
            if left.is_some_and(|left| bytes > left) {
                // What the whole chapter comes to, by the pages so far.
                self.wait_for_room(bytes / next.max(1) as u64 * total as u64).await?;
                return Ok(false);
            }
            tokio::task::spawn_blocking(move || -> Result<()> {
                for (offset, page) in pages.iter().enumerate() {
                    writer.add(&format!("{:03}.{}", from + offset as i64 + 1, extension(page.content_type)), &page.bytes)?;
                }
                Ok(())
            })
            .await
            .map_err(blocking)??;
            *self.progress.lock().unwrap_or_else(|e| e.into_inner()) = Some((job.chapter, next, total));
        }

        let info = comic_info(job, total);
        tokio::task::spawn_blocking(move || -> Result<()> {
            sink.add("ComicInfo.xml", info.as_bytes())?;
            sink.finish()
        })
        .await
        .map_err(blocking)??;
        Ok(true)
    }

    /// Is this chapter still to be fetched? Not when it was canceled, or the queue was paused.
    async fn wanted(&self, chapter: i64) -> bool {
        self.db
            .call(move |conn| {
                let queued = conn.query_row("SELECT 1 FROM downloads WHERE chapter_id = ?1", [chapter], |_| Ok(())).optional()?.is_some();
                Ok(queued && !settings::get::<bool>(conn, PAUSED).unwrap_or(false))
            })
            .await
            .unwrap_or(false)
    }

    /// Where a chapter's file, or its folder when `as_folder`, goes, relative to the downloads folder.
    async fn place(&self, job: &Job, as_folder: bool) -> Result<PathBuf> {
        let folder = Path::new(&clean(&job.source)).join(clean(&job.title));
        let name = match job.scanlator.as_deref().filter(|s| !s.is_empty()) {
            Some(scanlator) => clean(&format!("{} [{scanlator}]", job.name)),
            None => clean(&job.name),
        };
        let end = if as_folder { "" } else { ".cbz" };
        let path = folder.join(format!("{name}{end}"));
        // Two chapters of one title can share a name; the second gets its id added. A file
        // that only sits there, left by an earlier database or copied back in by a sync, does
        // not count: the chapter takes the plain name and replaces it.
        let (key, chapter) = (path.to_string_lossy().replace('\\', "/"), job.chapter);
        if self.db.call(move |conn| owned_elsewhere(conn, &key, chapter)).await? {
            return Ok(folder.join(format!("{name} ({chapter}){end}")));
        }
        Ok(path)
    }
}

/// Where a chapter's pages are written while it is fetched.
#[derive(Clone)]
enum Sink {
    Zip(Arc<StdMutex<zip::ZipWriter<fs::File>>>),
    Folder(PathBuf),
}

impl Sink {
    fn add(&self, name: &str, bytes: &[u8]) -> Result<()> {
        match self {
            Sink::Zip(writer) => {
                let mut zip = writer.lock().unwrap_or_else(|e| e.into_inner());
                zip.start_file(name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored))?;
                zip.write_all(bytes)?;
            }
            Sink::Folder(dir) => {
                let mut file = fs::File::create(dir.join(name))?;
                file.write_all(bytes)?;
                file.sync_all()?;
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<()> {
        if let Sink::Zip(writer) = self {
            let zip = Arc::try_unwrap(writer).ok().and_then(|lock| lock.into_inner().ok()).ok_or_else(|| AppError::internal("the archive is still in use"))?;
            zip.finish()?.sync_all()?;
        }
        Ok(())
    }
}

/// Removes a saved chapter, whether a file or a folder of pages. Gone already is fine.
fn remove(path: &Path) {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => {
            let _ = fs::remove_dir_all(path);
        }
        Ok(_) => {
            let _ = fs::remove_file(path);
        }
        Err(_) => {}
    }
}

/// What a saved chapter takes on the disk: its file, or the pages in its folder.
pub(crate) fn size_of(path: &Path) -> Option<u64> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_dir() {
        return Some(meta.len());
    }
    Some(fs::read_dir(path).ok()?.flatten().filter_map(|entry| entry.metadata().ok()).filter(|meta| meta.is_file()).map(|meta| meta.len()).sum())
}

/// A path kept in the database, held to the downloads folder: no `..`, no root.
fn inside(relative: &str) -> bool {
    !relative.is_empty() && Path::new(relative).components().all(|part| matches!(part, std::path::Component::Normal(_)))
}

/// Where a saved chapter is, by its path in the database. None for a path that leads out of
/// the downloads folder: what is there is not read, counted, exported or deleted.
pub(crate) fn saved_at(downloads: &Path, relative: &str) -> Option<PathBuf> {
    inside(relative).then(|| downloads.join(relative))
}

/// What saved chapters take on the disk, by their paths in the database.
fn taken<'a>(downloads: &Path, files: impl IntoIterator<Item = &'a String>) -> u64 {
    files.into_iter().filter_map(|file| saved_at(downloads, file)).filter_map(|file| size_of(&file)).sum()
}

fn add(conn: &mut Connection, chapters: &[i64]) -> Result<usize> {
    let tx = conn.transaction()?;
    // With nothing left of the queue that ran out of room, what is asked for now is just fetched.
    tx.execute("DELETE FROM settings WHERE key = ?1 AND NOT EXISTS (SELECT 1 FROM downloads WHERE state != 'failed')", [FOR_ROOM])?;
    let mut added = 0;
    for chapter in chapters {
        added += tx.execute(
            "INSERT OR IGNORE INTO downloads (chapter_id, position, added_at)
             SELECT c.id, (SELECT COALESCE(MAX(position), 0) + 1 FROM downloads), ?2 FROM chapters c JOIN manga m ON m.id = c.manga_id
             WHERE c.id = ?1 AND c.download_path IS NULL AND m.source_id != ?3",
            // A local title is a file here already.
            params![chapter, now(), crate::local::SOURCE],
        )?;
    }
    tx.commit()?;
    Ok(added)
}

/// The unread chapters of these titles that are not saved, oldest first. A title takes in
/// the titles merged into it, and leaves out the uploads it does not prefer.
fn unread_of(conn: &Connection, titles: &[i64]) -> Result<Vec<i64>> {
    let mut chapters = Vec::new();
    let mut seen = Vec::new();
    for title in titles {
        let Ok(head) = head_of(conn, *title) else { continue };
        if seen.contains(&head) {
            continue;
        }
        seen.push(head);
        let listed = listed_chapters(conn, head)?;
        chapters.extend(listed.iter().rev().filter(|c| !c.read && !c.downloaded && !c.duplicate).map(|c| c.id));
    }
    Ok(chapters)
}

/// Titles not followed that have saved chapters: `(id, title, source, the files)`.
fn orphaned(conn: &Connection) -> Result<Vec<(i64, String, Option<String>, Vec<String>)>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT m.id, m.title, s.name, c.download_path FROM chapters c JOIN manga m ON m.id = c.manga_id LEFT JOIN sources s ON s.id = m.source_id
         WHERE c.download_path IS NOT NULL AND m.barred = 0 AND NOT {FOLLOWED} ORDER BY m.title COLLATE NOCASE, m.id"
    ))?;
    let mut found: Vec<(i64, String, Option<String>, Vec<String>)> = Vec::new();
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let (id, file): (i64, String) = (r.get(0)?, r.get(3)?);
        match found.last_mut() {
            Some(last) if last.0 == id => last.3.push(file),
            _ => found.push((id, r.get(1)?, r.get(2)?, vec![file])),
        }
    }
    Ok(found)
}

/// The saved chapters of a title and of those merged into it, out of `only` when it is given.
fn saved_of(conn: &Connection, manga: i64, only: Option<&[i64]>) -> Result<Vec<i64>> {
    let mut stmt =
        conn.prepare(&format!("SELECT id FROM chapters WHERE manga_id IN ({}) AND download_path IS NOT NULL ORDER BY id", id_list(&members(conn, manga)?)))?;
    let saved = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
    Ok(saved.into_iter().filter(|id| only.is_none_or(|only| only.contains(id))).collect())
}

/// Every saved chapter already read, with its file. Those past the account's limits are left out.
fn saved_read(conn: &Connection) -> Result<Vec<(i64, String)>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.download_path FROM chapters c JOIN manga m ON m.id = c.manga_id
         WHERE c.download_path IS NOT NULL AND c.read AND m.barred = 0 ORDER BY c.id",
    )?;
    let files = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(files)
}

/// `held_back` are the sources left alone for now, and until when.
fn read_queue(conn: &Connection, held_back: &HashMap<i64, i64>) -> Result<QueueView> {
    let mut stmt = conn.prepare(
        "SELECT d.chapter_id, c.name, m.id, m.title, d.state, c.page_count, d.attempts, d.retry_at, d.error, m.source_id
         FROM downloads d JOIN chapters c ON c.id = d.chapter_id JOIN manga m ON m.id = c.manga_id
         ORDER BY d.state != 'downloading', d.position, d.chapter_id",
    )?;
    let queue = stmt
        .query_map([], |r| {
            let (state, retry_at): (String, Option<i64>) = (r.get(4)?, r.get(7)?);
            let until = held_back.get(&r.get(9)?).filter(|_| state == "queued").copied();
            Ok(Queued {
                chapter_id: r.get(0)?,
                chapter_name: r.get(1)?,
                manga_id: r.get(2)?,
                title: r.get(3)?,
                state,
                done: 0,
                total: r.get(5)?,
                attempts: r.get(6)?,
                retry_at: retry_at.max(until),
                error: r.get(8)?,
                source_down: until.is_some(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(QueueView { paused: settings::get::<bool>(conn, PAUSED).unwrap_or(false), stopped: None, held: false, asks: false, fits: None, queue })
}

/// The next chapter that is due, marked as being fetched. None while paused or out of room, or when nothing is due.
fn next_job(conn: &Connection, held_back: &HashMap<i64, i64>) -> Result<Option<Job>> {
    if settings::get::<bool>(conn, PAUSED).unwrap_or(false) || settings::get::<u64>(conn, FOR_ROOM).is_some() {
        return Ok(None);
    }
    let job = conn
        .query_row(
            &format!(
                "SELECT d.chapter_id, d.attempts, COALESCE(s.name, 'Unknown source'), m.title, c.name, c.chapter_number, c.scanlator,
                    m.author, m.artist, m.genre, m.description, s.lang, m.source_id
             FROM downloads d JOIN chapters c ON c.id = d.chapter_id JOIN manga m ON m.id = c.manga_id
             LEFT JOIN sources s ON s.id = m.source_id
             WHERE d.state = 'queued' AND (d.retry_at IS NULL OR d.retry_at <= ?1) AND m.source_id NOT IN ({})
             ORDER BY d.position, d.chapter_id LIMIT 1",
                crate::titles::id_list(&held_back.keys().copied().collect::<Vec<_>>())
            ),
            [now()],
            |r| {
                Ok(Job {
                    chapter: r.get(0)?,
                    attempts: r.get(1)?,
                    source: r.get(2)?,
                    title: r.get(3)?,
                    name: r.get(4)?,
                    number: r.get(5)?,
                    scanlator: r.get(6)?,
                    author: r.get(7)?,
                    artist: r.get(8)?,
                    genre: r.get(9)?,
                    summary: r.get(10)?,
                    lang: r.get(11)?,
                    source_id: r.get(12)?,
                })
            },
        )
        .optional()?;
    if let Some(job) = &job {
        conn.execute("UPDATE downloads SET state = 'downloading' WHERE chapter_id = ?1", [job.chapter])?;
    }
    Ok(job)
}

/// Is `path` some other chapter's saved file? Case is ignored, as Windows and macOS ignore it.
fn owned_elsewhere(conn: &Connection, path: &str, chapter: i64) -> Result<bool> {
    let found =
        conn.query_row("SELECT 1 FROM chapters WHERE download_path = ?1 COLLATE NOCASE AND id != ?2 LIMIT 1", params![path, chapter], |_| Ok(())).optional()?;
    Ok(found.is_some())
}

/// Renames each saved file named `<chapter> (<its id>)` to `<chapter>`, where no other chapter
/// owns that name. What sits there unowned is replaced. How many were renamed.
fn tidy_names(conn: &Connection, dir: &Path) -> Result<usize> {
    let mut stmt = conn.prepare("SELECT id, download_path FROM chapters WHERE download_path LIKE '% (' || id || ')%'")?;
    let saved = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut renamed = 0;
    for (chapter, path) in saved {
        let (stem, end) = match path.strip_suffix(".cbz") {
            Some(stem) => (stem, ".cbz"),
            None => (path.as_str(), ""),
        };
        let Some(plain) = stem.strip_suffix(&format!(" ({chapter})")).map(|stem| format!("{stem}{end}")) else {
            continue;
        };
        if !inside(&path) || !inside(&plain) || owned_elsewhere(conn, &plain, chapter)? {
            continue;
        }
        let (from, to) = (dir.join(&path), dir.join(&plain));
        if fs::symlink_metadata(&from).is_err() {
            continue;
        }
        remove(&to);
        if let Err(e) = fs::rename(&from, &to) {
            tracing::warn!("could not rename {path}: {e}");
            continue;
        }
        if let Err(e) = conn.execute("UPDATE chapters SET download_path = ?2 WHERE id = ?1", params![chapter, plain]) {
            let _ = fs::rename(&to, &from);
            return Err(e.into());
        }
        renamed += 1;
    }
    Ok(renamed)
}

/// Writes down how a fetch ended: saved, put back, or failed with a later try or none.
fn record(conn: &Connection, chapter: i64, attempts: i64, outcome: Result<Option<(String, i64)>>) -> Result<()> {
    match outcome {
        Ok(Some((path, pages))) => {
            conn.execute("UPDATE chapters SET download_path = ?2, page_count = ?3 WHERE id = ?1", params![chapter, path, pages])?;
            conn.execute("DELETE FROM downloads WHERE chapter_id = ?1", [chapter])?;
        }
        Ok(None) => {
            conn.execute("UPDATE downloads SET state = 'queued' WHERE chapter_id = ?1", [chapter])?;
        }
        Err(e) => {
            let tried = attempts + 1;
            let (state, retry_at) = match WAITS.get(tried as usize - 1) {
                Some(wait) if tried < TRIES => ("queued", Some(now() + wait)),
                _ => ("failed", None),
            };
            conn.execute(
                "UPDATE downloads SET state = ?2, attempts = ?3, retry_at = ?4, error = ?5, kind = ?6 WHERE chapter_id = ?1",
                params![chapter, state, tried, retry_at, e.message, problems::kind(&e)],
            )?;
        }
    }
    Ok(())
}

/// Writes on the queue's first chapter that the disk is full, which is where `problems` looks,
/// or with None takes that away again: chapters given up on over it get their tries back.
fn note_disk(conn: &Connection, why: Option<&str>) -> Result<()> {
    match why {
        Some(why) => conn.execute(
            "UPDATE downloads SET error = ?1, kind = ?2 WHERE NOT EXISTS (SELECT 1 FROM downloads WHERE kind = ?2)
                 AND chapter_id = (SELECT chapter_id FROM downloads WHERE state = 'queued' ORDER BY position, chapter_id LIMIT 1)",
            params![why, problems::DISK],
        )?,
        None => conn.execute(
            "UPDATE downloads SET state = CASE state WHEN 'failed' THEN 'queued' ELSE state END, attempts = 0, retry_at = NULL, error = NULL, kind = NULL WHERE kind = ?1",
            [problems::DISK],
        )?,
    };
    Ok(())
}

/// Queues again the chapters of a source that were given up on while it was down.
fn revive(conn: &Connection, source: i64) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE downloads SET state = 'queued', attempts = 0, retry_at = NULL, error = NULL, kind = NULL, revived = revived + 1
         WHERE state = 'failed' AND revived < ?2 AND kind IN ('down', 'blocked', 'busy', 'slow')
           AND chapter_id IN (SELECT c.id FROM chapters c JOIN manga m ON m.id = c.manga_id WHERE m.source_id = ?1)",
        params![source, REVIVALS],
    )?)
}

/// Bytes the disk that holds `dir` has free for Mango. None where that is not known.
#[cfg(unix)]
fn free_space(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: statvfs fills the struct it is given, which is plain numbers, and reads a
    // path that lives until it returns.
    let mut seen: libc::statvfs = unsafe { std::mem::zeroed() };
    let done = unsafe { libc::statvfs(path.as_ptr(), &mut seen) };
    #[allow(clippy::unnecessary_cast)]
    (done == 0).then(|| seen.f_bavail as u64 * seen.f_frsize as u64)
}

#[cfg(not(unix))]
fn free_space(_: &Path) -> Option<u64> {
    None
}

/// A name that is safe as a file or folder on Linux, macOS and Windows.
pub(crate) fn clean(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    let safe: String = safe.trim().trim_end_matches('.').trim().chars().take(120).collect();
    // Windows keeps these for devices, with or without an ending after them.
    let stem = safe.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let port = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).is_some_and(|n| n.len() == 1 && ("1"..="9").contains(&n));
    let reserved = port || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL");
    match safe.as_str() {
        "" | "." | ".." => "_".into(),
        _ if reserved => format!("_{safe}"),
        _ => safe.trim_end().to_owned(),
    }
}

pub(crate) fn extension(content_type: &str) -> &'static str {
    match content_type {
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/jxl" => "jxl",
        "image/bmp" => "bmp",
        _ => "jpg",
    }
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The ComicInfo.xml other readers look for inside a CBZ.
fn comic_info(job: &Job, pages: i64) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ComicInfo>\n");
    let mut field = |tag: &str, value: Option<&str>| {
        if let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) {
            xml.push_str(&format!("  <{tag}>{}</{tag}>\n", escape(value)));
        }
    };
    let number = (job.number >= 0.0).then(|| job.number.to_string());
    field("Title", Some(&job.name));
    field("Series", Some(&job.title));
    field("Number", number.as_deref());
    field("Summary", job.summary.as_deref());
    field("Writer", job.author.as_deref());
    field("Penciller", job.artist.as_deref());
    field("Genre", job.genre.as_deref());
    field("Translator", job.scanlator.as_deref());
    field("LanguageISO", job.lang.as_deref().filter(|lang| !matches!(*lang, "all" | "other")));
    field("PageCount", Some(&pages.to_string()));
    field("Notes", Some("Saved by Mango"));
    xml.push_str("</ComicInfo>\n");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        conn.execute("INSERT INTO manga (id, source_id, url, title, in_library) VALUES (1, 7, '/a', 'Alpha: A/B?', 1)", []).unwrap();
        // Listed newest first: 12 is the oldest chapter.
        for (id, order, read) in [(10, 0, 0), (11, 1, 1), (12, 2, 0)] {
            conn.execute(
                "INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at, read) VALUES (?1, 1, ?1, 'Ch ' || ?1, ?2, 0, ?3)",
                params![id, order, read],
            )
            .unwrap();
        }
        conn
    }

    fn states(conn: &Connection) -> Vec<(i64, String, i64)> {
        read_queue(conn, &HashMap::new()).unwrap().queue.into_iter().map(|q| (q.chapter_id, q.state, q.attempts)).collect()
    }

    #[test]
    fn queue_from_add_to_saved() {
        let mut conn = database();
        let unread = unread_of(&conn, &[1]).unwrap();
        assert_eq!(unread, [12, 10], "unread chapters, oldest first");
        assert_eq!(add(&mut conn, &unread).unwrap(), 2);
        assert_eq!(add(&mut conn, &[12, 999]).unwrap(), 0, "queued and unknown chapters are skipped");

        let job = next_job(&conn, &HashMap::new()).unwrap().unwrap();
        assert_eq!((job.chapter, job.source.as_str()), (12, "Unknown source"));
        assert_eq!(states(&conn)[0], (12, "downloading".into(), 0));
        assert_eq!(next_job(&conn, &HashMap::new()).unwrap().unwrap().chapter, 10, "the one being fetched is not handed out twice");

        // A failure waits before its next try; five in a row park the chapter.
        record(&conn, 12, 0, Err(AppError::new(502, "source_error", "boom"))).unwrap();
        let queue = read_queue(&conn, &HashMap::new()).unwrap().queue;
        let failed = queue.iter().find(|q| q.chapter_id == 12).unwrap();
        assert_eq!((failed.state.as_str(), failed.attempts, failed.error.as_deref()), ("queued", 1, Some("boom")));
        assert!(failed.retry_at.unwrap() > now());
        record(&conn, 12, 4, Err(AppError::internal("still boom"))).unwrap();
        assert!(states(&conn).contains(&(12, "failed".into(), 5)));

        record(&conn, 10, 0, Ok(None)).unwrap();
        assert!(states(&conn).contains(&(10, "queued".into(), 0)), "a canceled fetch goes back in line");
        record(&conn, 10, 0, Ok(Some(("Src/Alpha/Ch 10.cbz".into(), 30)))).unwrap();
        let saved: (Option<String>, Option<i64>) =
            conn.query_row("SELECT download_path, page_count FROM chapters WHERE id = 10", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(saved, (Some("Src/Alpha/Ch 10.cbz".into()), Some(30)));
        assert_eq!(states(&conn).len(), 1, "a saved chapter leaves the queue");
        assert_eq!(add(&mut conn, &[10]).unwrap(), 0, "and is not queued again");
    }

    #[test]
    fn files_of_titles_left_behind() {
        let conn = database();
        conn.execute_batch(
            "INSERT INTO manga (id, source_id, url, title, in_library) VALUES (2, 7, '/b', 'Beta', 0), (3, 7, '/c', 'Merged', 0);
             UPDATE manga SET merged_into = 1 WHERE id = 3;
             INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at, download_path) VALUES
                 (20, 2, 'a', 'One', 1, 0, 'S/Beta/One.cbz'), (21, 2, 'b', 'Two', 0, 0, 'S/Beta/Two.cbz'), (30, 3, 'c', 'Kept', 0, 0, 'S/M/K.cbz'),
                 (31, 3, 'd', 'Unsaved', 1, 0, NULL);
             UPDATE chapters SET download_path = 'S/Alpha/10.cbz' WHERE id = 10;",
        )
        .unwrap();
        assert_eq!(orphaned(&conn).unwrap(), [(2, "Beta".to_owned(), None, vec!["S/Beta/One.cbz".to_owned(), "S/Beta/Two.cbz".to_owned()])]);
        assert_eq!(unread_of(&conn, &[1, 3]).unwrap(), [31, 12], "a merged title's chapters come with its head, once");
    }

    #[test]
    fn a_queue_out_of_room_waits_for_a_word() {
        let mut conn = database();
        add(&mut conn, &[10, 11]).unwrap();
        settings::set(&conn, FOR_ROOM, &4096.into()).unwrap();
        assert!(next_job(&conn, &HashMap::new()).unwrap().is_none(), "nothing is handed out");
        add(&mut conn, &[12]).unwrap();
        assert!(next_job(&conn, &HashMap::new()).unwrap().is_none(), "one more does not start the old ones");
        conn.execute("DELETE FROM downloads WHERE chapter_id != 10", []).unwrap();
        conn.execute("UPDATE downloads SET state = 'failed'", []).unwrap();
        add(&mut conn, &[12]).unwrap();
        assert_eq!(next_job(&conn, &HashMap::new()).unwrap().unwrap().chapter, 12, "with the old ones gone, a new one is fetched");
    }

    #[test]
    fn files_of_chapters_already_read() {
        let conn = database();
        assert_eq!(saved_read(&conn).unwrap(), []);
        conn.execute_batch("UPDATE chapters SET download_path = 'S/Alpha/' || id || '.cbz' WHERE id IN (10, 11)").unwrap();
        assert_eq!(saved_read(&conn).unwrap(), [(11, "S/Alpha/11.cbz".to_owned())], "only the read one, not the unread or the unsaved");
    }

    #[test]
    fn a_name_is_taken_only_by_another_chapter() {
        let conn = database();
        assert!(!owned_elsewhere(&conn, "S/Alpha/Ch 1.cbz", 10).unwrap(), "a file no chapter owns leaves the name plain");
        conn.execute("UPDATE chapters SET download_path = 'S/Alpha/Ch 1.cbz' WHERE id = 11", []).unwrap();
        assert!(owned_elsewhere(&conn, "S/Alpha/Ch 1.cbz", 10).unwrap());
        assert!(owned_elsewhere(&conn, "s/alpha/ch 1.CBZ", 10).unwrap(), "case is ignored");
        assert!(!owned_elsewhere(&conn, "S/Alpha/Ch 1.cbz", 11).unwrap(), "a chapter does not crowd itself out");
    }

    #[test]
    fn names_with_an_id_are_tidied() {
        let conn = database();
        let dir = std::env::temp_dir().join(format!("mango-tidy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("S/Alpha/Ch 3 (12)")).unwrap();
        fs::write(dir.join("S/Alpha/Ch 1 (10).cbz"), b"mine").unwrap();
        fs::write(dir.join("S/Alpha/Ch 1.cbz"), b"stale").unwrap();
        fs::write(dir.join("S/Alpha/Ch 2 (11).cbz"), b"second").unwrap();
        conn.execute_batch(
            "UPDATE chapters SET download_path = 'S/Alpha/Ch 1 (10).cbz' WHERE id = 10;
             UPDATE chapters SET download_path = 'S/Alpha/Ch 2 (11).cbz' WHERE id = 11;
             UPDATE chapters SET download_path = 'S/Alpha/Ch 3 (12)' WHERE id = 12;",
        )
        .unwrap();
        assert_eq!(tidy_names(&conn, &dir).unwrap(), 3);
        let path = |id: i64| conn.query_row("SELECT download_path FROM chapters WHERE id = ?1", [id], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(path(10), "S/Alpha/Ch 1.cbz");
        assert_eq!(fs::read(dir.join("S/Alpha/Ch 1.cbz")).unwrap(), b"mine", "an unowned file at the plain name is replaced");
        assert_eq!(path(12), "S/Alpha/Ch 3", "a folder too");
        assert!(dir.join("S/Alpha/Ch 3").is_dir());

        // A name another chapter owns stays taken.
        fs::write(dir.join("S/Alpha/Ch 1 (11).cbz"), b"other").unwrap();
        conn.execute("UPDATE chapters SET download_path = 'S/Alpha/Ch 1 (11).cbz' WHERE id = 11", []).unwrap();
        assert_eq!(tidy_names(&conn, &dir).unwrap(), 0);
        assert_eq!(path(11), "S/Alpha/Ch 1 (11).cbz");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_source_that_is_down_is_left_alone() {
        let mut conn = database();
        add(&mut conn, &[10, 11, 12]).unwrap();
        // One chapter that fails, however often, holds nothing back; three do, longer each time.
        let mut outage = Outage::default();
        outage.count(10, 100);
        outage.count(10, 200);
        outage.count(11, 300);
        assert_eq!(outage.until, 0);
        outage.count(12, 400);
        assert_eq!(outage.until, 400 + HOLDS[0]);
        outage.count(12, 2000);
        assert_eq!(outage.until, 2000 + HOLDS[1]);

        let held = HashMap::from([(7, now() + 600)]);
        assert!(next_job(&conn, &held).unwrap().is_none(), "nothing of that source is handed out");
        let queue = read_queue(&conn, &held).unwrap().queue;
        assert!(queue.iter().all(|q| q.source_down && q.retry_at == held.get(&7).copied()));
        assert!(next_job(&conn, &HashMap::from([(8, now() + 600)])).unwrap().is_some(), "another source goes on");
    }

    #[test]
    fn chapters_given_up_on_come_back_with_their_source() {
        let mut conn = database();
        add(&mut conn, &[10, 11, 12]).unwrap();
        record(&conn, 10, TRIES - 1, Err(AppError::new(502, "source_error", "The site answered HTTP 503"))).unwrap();
        record(&conn, 11, TRIES - 1, Err(AppError::new(502, "source_error", "The site answered HTTP 404"))).unwrap();
        assert_eq!(revive(&conn, 8).unwrap(), 0, "another source's answer says nothing");
        assert_eq!(revive(&conn, 7).unwrap(), 1, "a page that is gone stays given up on");
        for _ in 0..5 {
            conn.execute("UPDATE downloads SET state = 'failed', kind = 'down' WHERE chapter_id = 10", []).unwrap();
            revive(&conn, 7).unwrap();
        }
        let revived: i64 = conn.query_row("SELECT revived FROM downloads WHERE chapter_id = 10", [], |r| r.get(0)).unwrap();
        assert_eq!(revived, REVIVALS, "not for ever");
    }

    #[test]
    fn pause_holds_the_queue() {
        let mut conn = database();
        add(&mut conn, &[10]).unwrap();
        settings::set(&conn, PAUSED, &true.into()).unwrap();
        assert!(next_job(&conn, &HashMap::new()).unwrap().is_none());
        assert!(read_queue(&conn, &HashMap::new()).unwrap().paused);
        settings::set(&conn, PAUSED, &false.into()).unwrap();
        assert!(next_job(&conn, &HashMap::new()).unwrap().is_some());
    }

    #[test]
    fn names_and_comic_info() {
        assert_eq!(clean("Alpha: A/B?"), "Alpha_ A_B_");
        assert_eq!(clean("  dots... "), "dots");
        assert_eq!(clean(".."), "_");
        assert_eq!(clean("nul"), "_nul");
        assert_eq!(clean(&"x".repeat(300)).len(), 120);

        let job = Job {
            source_id: 7,
            chapter: 1,
            attempts: 0,
            source: "Src".into(),
            title: "Tom & Jerry <3".into(),
            name: "Ch \"1\"".into(),
            number: 1.5,
            scanlator: Some(String::new()),
            author: Some("A".into()),
            artist: None,
            genre: None,
            summary: None,
            lang: Some("all".into()),
        };
        let xml = comic_info(&job, 12);
        assert!(xml.contains("<Series>Tom &amp; Jerry &lt;3</Series>"));
        assert!(xml.contains("<Title>Ch &quot;1&quot;</Title>"));
        assert!(xml.contains("<Number>1.5</Number>") && xml.contains("<PageCount>12</PageCount>"));
        assert!(!xml.contains("Translator") && !xml.contains("LanguageISO"), "empty fields are left out");
    }

    #[test]
    fn folder_chapters() {
        let dir = std::env::temp_dir().join(format!("mango-folder-{}", std::process::id()));
        let chapter = dir.join("Ch. 2.part");
        fs::create_dir_all(&chapter).unwrap();
        let sink = Sink::Folder(chapter.clone());
        sink.add("001.png", b"one").unwrap();
        sink.add("ComicInfo.xml", b"<ComicInfo/>").unwrap();
        sink.finish().unwrap();
        assert_eq!(fs::read(chapter.join("001.png")).unwrap(), b"one");
        assert_eq!(size_of(&chapter), Some(3 + 12), "a folder takes what its files take");
        assert_eq!(size_of(&chapter.join("001.png")), Some(3));
        remove(&chapter);
        assert!(!chapter.exists());
        remove(&chapter);

        assert!(inside("Src/Title/Ch 1") && inside("Src/Title/Ch 1.cbz"));
        assert!(!inside("") && !inside("../x") && !inside("Src/../../x") && !inside("/etc"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_files_in_the_downloads_folder_are_counted() {
        let dir = std::env::temp_dir().join(format!("mango-taken-{}", std::process::id()));
        let downloads = dir.join("downloads");
        fs::create_dir_all(downloads.join("S")).unwrap();
        fs::write(downloads.join("S/1.cbz"), b"four").unwrap();
        fs::write(dir.join("mango.db"), b"not a chapter").unwrap();
        let whole = dir.join("mango.db").to_str().unwrap().to_owned();
        assert_eq!(taken(&downloads, &["S/1.cbz".into(), "../mango.db".into(), whole.clone(), "S/gone.cbz".into()]), 4);
        assert_eq!(saved_at(&downloads, "S/1.cbz"), Some(downloads.join("S/1.cbz")));
        assert_eq!((saved_at(&downloads, "../mango.db"), saved_at(&downloads, &whole)), (None, None));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_full_disk_costs_no_tries() {
        let mut conn = database();
        add(&mut conn, &[12, 10]).unwrap();
        for _ in 0..3 {
            note_disk(&conn, Some("Less than 500 MB is free")).unwrap();
        }
        let errors =
            |conn: &Connection| read_queue(conn, &HashMap::new()).unwrap().queue.into_iter().map(|q| (q.chapter_id, q.attempts, q.error)).collect::<Vec<_>>();
        assert_eq!(errors(&conn), [(12, 0, Some("Less than 500 MB is free".into())), (10, 0, None)], "said once, on the first");
        // One given up on over it, by a Mango from before, comes back too.
        conn.execute("UPDATE downloads SET state = 'failed', attempts = 5, kind = 'disk' WHERE chapter_id = 10", []).unwrap();
        note_disk(&conn, None).unwrap();
        assert_eq!(states(&conn), [(12, "queued".into(), 0), (10, "queued".into(), 0)]);
        assert!(errors(&conn).iter().all(|(.., error)| error.is_none()));
    }

    #[test]
    fn files_deleted_are_the_titles_own() {
        let conn = database();
        // Title 2 is read as a source of title 1; title 3 is another one.
        conn.execute_batch(
            "INSERT INTO manga (id, source_id, url, title, in_library, merged_into) VALUES (2, 8, '/b', 'Alpha', 0, 1), (3, 8, '/c', 'Other', 1, NULL);
             INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at, download_path) VALUES
                 (20, 2, '/b/1', 'One', 0, 0, 'b.cbz'), (30, 3, '/c/1', 'One', 0, 0, 'c.cbz');
             UPDATE chapters SET download_path = id || '.cbz' WHERE id IN (10, 11);",
        )
        .unwrap();
        assert_eq!(saved_of(&conn, 1, None).unwrap(), [10, 11, 20], "with the source merged in, without the chapter not saved");
        assert_eq!(saved_of(&conn, 1, Some(&[11, 12, 20, 30])).unwrap(), [11, 20], "never another title's");
        assert_eq!(saved_of(&conn, 1, Some(&[])).unwrap(), Vec::<i64>::new());
    }

    #[test]
    fn what_is_not_downloads_to_touch() {
        let mut conn = database();
        conn.execute_batch(
            "INSERT INTO manga (id, source_id, url, title, in_library) VALUES (2, 0, 'Local', 'Local', 1), (3, 8, '/c', 'Past the limits', 0);
             UPDATE manga SET barred = 2 WHERE id = 3;
             INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at, read, download_path) VALUES
                 (20, 2, 'Local/1.cbz', 'One', 0, 0, 0, NULL), (30, 3, '/c/1', 'One', 0, 0, 1, 'c.cbz');
             UPDATE chapters SET download_path = 'a.cbz' WHERE id = 11;",
        )
        .unwrap();
        assert_eq!(add(&mut conn, &[20]).unwrap(), 0, "a local chapter is a file already");
        assert_eq!(saved_read(&conn).unwrap(), [(11, "a.cbz".to_owned())], "what the account may not see is not counted or deleted");
    }

    #[test]
    fn names_windows_keeps_for_devices() {
        for (name, safe) in [("COM1", "_COM1"), ("lpt9", "_lpt9"), ("Con. Artist", "_Con. Artist"), ("COM10", "COM10"), ("Comet", "Comet"), ("COM0", "COM0")] {
            assert_eq!(clean(name), safe);
        }
    }
}
