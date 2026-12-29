//! Titles and chapters: what browsing finds, the title page, reading progress.
//!
//! Every title a source shows is stored, in the library or not, so it has an id to
//! open, a cover to cache and a place for its chapters.

use crate::{
    db::{now, Db},
    error::{AppError, Result},
    gaps::{self, Gap, Removed},
    host::{Call, Host},
    local::{self, Local},
    migrate::{key, Key},
    problems::{self, Trouble},
    settings,
};
use reqwest::Method;
use rusqlite::{params, types::Value as Sql, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub const READER_MODES: [&str; 5] = ["ltr", "rtl", "vertical", "webtoon", "sideways"];
/// The detail fields that can be edited by hand. An edited one is locked: a refresh from
/// the source leaves it as it is.
pub const LOCKABLE: [&str; 7] = ["title", "author", "artist", "description", "genre", "status", "cover"];
/// A cover set by hand is named in `thumbnail_url` by this, then a mark of its file.
pub const CUSTOM_COVER: &str = "custom:";

/// A cover's address as a source or a backup gives it. None for an empty one, and for one
/// that would name a file of Mango's own.
pub(crate) fn outside_cover(url: Option<&str>) -> Option<&str> {
    url.filter(|url| !url.is_empty() && !url.starts_with(CUSTOM_COVER))
}
/// Reading a chapter to its end marks its other uploads read too.
pub const MARK_DUPLICATES: &str = "chapters.markDuplicates";
/// Pages a reading app streams over OPDS move the chapter's place on. On unless set false.
pub const OPDS_PROGRESS: &str = "opds.progress";
/// The most scanlation groups a title keeps an order for.
const MAX_GROUPS: usize = 100;
pub const READER_FITS: [&str; 4] = ["width", "height", "screen", "original"];
/// The most a title's own reader settings may weigh, as JSON text.
const MAX_READER_PREFS: usize = 4 * 1024;

const CHAPTER_COLUMNS: &str =
    "id, name, chapter_number, scanlator, date_upload, fetched_at, read, last_page_read, page_count, download_path IS NOT NULL, bookmark, manga_id";

const DAY_MS: i64 = 86_400_000;
/// The longest a title is taken to wait between two chapters, in days.
pub const MAX_RELEASE_DAYS: i64 = 28;

// ---------- protocol v1 shapes ----------

fn always_update() -> String {
    "ALWAYS_UPDATE".into()
}

fn empty_object() -> Value {
    json!({})
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WireManga {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub genre: Option<String>,
    #[serde(default)]
    pub status: i64,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default = "always_update")]
    pub update_strategy: String,
    #[serde(default)]
    pub initialized: bool,
    #[serde(default = "empty_object")]
    pub memo: Value,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WireChapter {
    pub url: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub date_upload: i64,
    #[serde(default = "unknown_number")]
    pub chapter_number: f64,
    #[serde(default)]
    pub scanlator: Option<String>,
    #[serde(default = "empty_object")]
    pub memo: Value,
}

fn unknown_number() -> f64 {
    -1.0
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WirePage {
    pub index: i64,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub image_url: Option<String>,
}

// ---------- what the API answers ----------

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: i64,
    pub source_id: String,
    pub title: String,
    pub cover: Option<String>,
    pub in_library: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub items: Vec<Card>,
    pub has_next_page: bool,
}

#[derive(Serialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChapterView {
    pub id: i64,
    pub name: String,
    /// -1 when neither the source nor the name gives one.
    pub number: f64,
    pub scanlator: Option<String>,
    /// Epoch milliseconds, 0 when unknown.
    pub date_upload: i64,
    pub fetched_at: i64,
    pub read: bool,
    pub last_page_read: i64,
    pub page_count: Option<i64>,
    pub downloaded: bool,
    pub bookmark: bool,
    /// The title it belongs to: the one shown, or one merged into it.
    pub manga_id: i64,
    /// The volume its name gives, as "Vol.2 Ch. 10" gives 2.
    pub volume: Option<f64>,
    /// The title shows one upload per chapter, and prefers another upload of this one.
    pub duplicate: bool,
    /// Which chapter it is an upload of, as `apart` tells: the same for each upload of one chapter.
    #[serde(skip)]
    pub chapter: usize,
}

/// One of the titles a title is read from: itself, or one merged into it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: i64,
    pub title: String,
    pub source_id: String,
    pub source_name: Option<String>,
    pub source_lang: Option<String>,
}

/// A page kept with a note.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PageMark {
    pub chapter_id: i64,
    pub chapter_name: String,
    /// From 0, as the reader counts.
    pub page: i64,
    pub note: String,
    pub created_at: i64,
}

/// A library title that goes by the same name as another, from another source.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Namesake {
    pub id: i64,
    pub title: String,
    pub cover: Option<String>,
    pub source_name: Option<String>,
}

/// Detail fields changed by hand. Each one given is locked; an empty text clears it.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Edit {
    pub title: Option<String>,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub description: Option<String>,
    pub genres: Option<Vec<String>>,
    pub status: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleView {
    pub id: i64,
    pub source_id: String,
    /// None when the extension that provides the source is not installed.
    pub source_name: Option<String>,
    pub source_lang: Option<String>,
    pub web_url: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub status: i64,
    pub cover: Option<String>,
    pub in_library: bool,
    pub added_at: Option<i64>,
    pub initialized: bool,
    pub reader_mode: Option<String>,
    pub reader_fit: Option<String>,
    pub auto_download: bool,
    pub chapters_at: Option<i64>,
    /// How many days usually pass between two chapters, when the source's dates say.
    pub release_days: Option<i64>,
    /// The library categories it is in.
    pub categories: Vec<i64>,
    /// The detail fields edited by hand, which a refresh leaves alone.
    pub locked: Vec<String>,
    /// Scanlation groups in the order wanted. Groups not named come after them.
    pub scanlators: Vec<String>,
    /// Only the preferred upload of each chapter shows; the others are marked `duplicate`.
    pub dedupe: bool,
    /// Reading stays with one group, passing over the chapters it has not uploaded.
    pub group_only: bool,
    /// The title this one was merged into, when it was.
    pub merged_into: Option<i64>,
    /// This title and the titles merged into it, in their order.
    pub members: Vec<Member>,
    /// Why the last library update could not check it, when it could not.
    pub trouble: Option<Trouble>,
    /// The reader's own note and rating, from 1 to 10.
    pub note: Option<String>,
    pub rating: Option<i64>,
    /// The chapter numbers its list passes over.
    pub gaps: Vec<Gap>,
    /// The chapters its sources stopped listing lately, for a title in the library.
    pub removed: Option<Removed>,
    /// How reading goes through it.
    pub reading: Reading,
    /// In the source's order: the first is usually the newest. With titles merged in, by number.
    pub chapters: Vec<ChapterView>,
}

#[derive(Serialize)]
pub struct ChapterName {
    pub id: i64,
    pub name: String,
}

/// What the reader needs to open a chapter, all from the database.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReaderView {
    pub chapter: ChapterView,
    pub manga_id: i64,
    pub title: String,
    /// What sort of series it looks like: manga, manhwa, manhua or comic.
    pub kind: &'static str,
    pub reader_mode: Option<String>,
    pub reader_fit: Option<String>,
    /// The other reader settings the title keeps for itself, shaped by the UI.
    pub reader_prefs: Option<Value>,
    pub in_library: bool,
    /// The chapter read before this one, and the one read after it.
    pub prev: Option<i64>,
    pub next: Option<i64>,
    /// The chapters missing between this one and the next.
    pub skipped: Option<Gap>,
    /// The chapters read after this one, in turn, as many as may be downloaded ahead.
    pub ahead: Vec<i64>,
    /// The scanlation group reading follows, empty for uploads that name none. The reader hands
    /// it on to the chapter it opens next, so reading goes back to it after another group filled in.
    pub group: String,
    /// The chapters reading goes through, newest first: the uploads the title prefers.
    pub chapters: Vec<ChapterName>,
    /// The pages of this chapter kept with a note.
    pub marks: Vec<PageMark>,
}

pub enum Browse {
    Popular,
    Latest,
    Search,
}

impl Browse {
    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "popular" => Some(Self::Popular),
            "latest" => Some(Self::Latest),
            "search" => Some(Self::Search),
            _ => None,
        }
    }

    fn path(&self) -> &'static str {
        match self {
            Self::Popular => "popular",
            Self::Latest => "latest",
            Self::Search => "search",
        }
    }
}

#[derive(Clone)]
pub struct Titles {
    db: Db,
    host: Arc<Host>,
    local: Local,
}

impl Titles {
    pub fn new(db: Db, host: Arc<Host>, local: Local) -> Self {
        Self { db, host, local }
    }

    /// One page of a source's popular, latest or search list. The titles are stored on the way.
    /// `filters` are the changes a search makes to the source's own list; only a search reads them.
    pub async fn browse(&self, source: i64, kind: Browse, page: i64, query: &str, filters: &[Value]) -> Result<Listing> {
        if source == local::SOURCE {
            let (local, latest, query) = (self.local.clone(), matches!(kind, Browse::Latest), query.to_owned());
            let (mangas, has_next_page) = local::blocking(move || local.browse(latest, &query, page)).await?;
            let items = self.db.call(move |conn| save_listing(conn, source, &mangas)).await?;
            return Ok(Listing { items, has_next_page });
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Found {
            mangas: Vec<WireManga>,
            #[serde(default)]
            has_next_page: bool,
        }
        let body = json!({ "page": page.max(1), "query": query, "filters": filters });
        let opts = Call { source: Some(source), ..Call::default() };
        let found: Found = self.host.call(Method::POST, &format!("/sources/{source}/{}", kind.path()), Some(&body), opts).await?;
        let has_next_page = found.has_next_page;
        let items = self.db.call(move |conn| save_listing(conn, source, &found.mangas)).await?;
        Ok(Listing { items, has_next_page })
    }

    /// What a source's search can be narrowed by, as the host lists it. The source makes
    /// the list anew each time, so nothing here is any account's own.
    pub async fn filters(&self, source: i64) -> Result<Value> {
        if source == local::SOURCE {
            return Ok(json!({ "filters": [] }));
        }
        let opts = Call { source: Some(source), ..Call::default() };
        self.host.call(Method::GET, &format!("/sources/{source}/filters"), None, opts).await
    }

    /// A title and its chapters, from the database.
    pub async fn get(&self, id: i64) -> Result<TitleView> {
        self.db
            .call(move |conn| {
                conn.execute("UPDATE manga SET seen_at = ?2 WHERE id = ?1", params![id, now()])?;
                read_title(conn, id)
            })
            .await
    }

    /// Lets go of titles nobody needs any more; see `prune`. Answers how many went.
    pub async fn prune(&self) -> Result<usize> {
        self.db.call(|conn| prune(conn, now())).await
    }

    /// Fetches details and chapters from the source, then answers like `get`. The sources
    /// merged into the title are asked as well. One of those that fails is noted, as an update
    /// notes it, and does not keep the others' chapters from showing.
    pub async fn refresh(&self, id: i64) -> Result<TitleView> {
        let parts = self.db.call(move |conn| members(conn, id)).await?;
        let mut asked = tokio::task::JoinSet::new();
        for part in parts {
            let titles = self.clone();
            asked.spawn(async move { (part, titles.fetch(part, true, true).await) });
        }
        let mut own = Ok(());
        while let Some(done) = asked.join_next().await {
            let (part, outcome) = done.map_err(|e| AppError::internal(e.to_string()))?;
            match outcome {
                // It answers again: what the last update could not do is over.
                Ok(_) => {
                    self.db.call(move |conn| Ok(conn.execute("DELETE FROM update_errors WHERE manga_id = ?1", [part])?)).await?;
                }
                Err(e) if part == id => own = Err(e),
                Err(e) => self.db.call(move |conn| crate::problems::failed(conn, part, &e, now())).await?,
            }
        }
        own?;
        self.get(id).await
    }

    /// Asks the source for a title's details, its chapters, or both, and stores the answer.
    pub async fn fetch(&self, id: i64, details: bool, chapters: bool) -> Result<Found> {
        #[derive(Deserialize)]
        struct Update {
            manga: WireManga,
            #[serde(default)]
            chapters: Vec<WireChapter>,
            /// The title's page on the source's site, as the source makes it.
            #[serde(default, rename = "webUrl")]
            web_url: Option<String>,
        }
        let (source, manga, known) = self
            .db
            .call(move |conn| {
                let (source, manga) = wire_manga(conn, id)?;
                Ok((source, manga, wire_chapters(conn, id)?))
            })
            .await?;
        if source == local::SOURCE {
            let local = self.local.clone();
            let (found, listed) = local::blocking(move || local.details(&manga.url)).await?;
            return self
                .db
                .call(move |conn| {
                    let added = apply_update(conn, id, &found, &listed, details, chapters)?;
                    news(conn, id, added)
                })
                .await;
        }
        let body = json!({ "manga": manga, "chapters": known, "fetchDetails": details, "fetchChapters": chapters });
        let opts = Call { source: Some(source), ..Call::default() };
        let update: Update = self.host.call(Method::POST, &format!("/sources/{source}/manga"), Some(&body), opts).await?;
        self.db
            .call(move |conn| {
                if let Some(own) = update.web_url.filter(|own| own.starts_with("https://") || own.starts_with("http://")) {
                    conn.execute("UPDATE manga SET web_url = ?1 WHERE id = ?2", params![own, id])?;
                }
                let added = apply_update(conn, id, &update.manga, &update.chapters, details, chapters)?;
                news(conn, id, added)
            })
            .await
    }

    pub async fn set_library(&self, id: i64, in_library: bool) -> Result<()> {
        self.change(move |conn| {
            if !in_library {
                conn.execute("DELETE FROM manga_categories WHERE manga_id = ?1", [id])?;
            }
            Ok(conn.execute(
                "UPDATE manga SET added_at = CASE WHEN NOT ?2 THEN NULL WHEN in_library THEN added_at ELSE ?3 END, in_library = ?2 WHERE id = ?1",
                params![id, in_library, now()],
            )?)
        })
        .await
    }

    /// Remembers how this title is read. An empty or missing value goes back to the default.
    pub async fn set_reader(&self, id: i64, mode: Option<String>, fit: Option<String>, prefs: Option<Value>) -> Result<()> {
        let mode = mode.filter(|m| !m.is_empty());
        let fit = fit.filter(|f| !f.is_empty());
        if mode.as_deref().is_some_and(|m| !READER_MODES.contains(&m)) || fit.as_deref().is_some_and(|f| !READER_FITS.contains(&f)) {
            return Err(AppError::bad_request("Unknown reader mode or fit"));
        }
        let prefs = stored_prefs(prefs)?;
        self.change(move |conn| {
            Ok(conn.execute("UPDATE manga SET reader_mode = ?2, reader_fit = ?3, reader_prefs = ?4 WHERE id = ?1", params![id, mode, fit, prefs])?)
        })
        .await
    }

    /// Whether new chapters of this title are downloaded as updates find them.
    pub async fn set_auto_download(&self, id: i64, on: bool) -> Result<()> {
        self.change(move |conn| Ok(conn.execute("UPDATE manga SET auto_download = ?2 WHERE id = ?1", params![id, on])?)).await
    }

    /// Bookmarks chapters of a title, or takes their bookmarks away. Without ids, all of them.
    /// The chapters of titles merged into it count as its own.
    pub async fn bookmark(&self, manga: i64, chapters: Option<Vec<i64>>, on: bool) -> Result<()> {
        self.db
            .call(move |conn| {
                let Some(only) = among(&chapters) else { return Ok(()) };
                let list = id_list(&members(conn, manga)?);
                conn.execute(&format!("UPDATE chapters SET bookmark = ?1 WHERE manga_id IN ({list}){only}"), params![on])?;
                Ok(())
            })
            .await
    }

    /// Marks chapters of a title read or unread. Without ids, all of them.
    pub async fn mark(&self, manga: i64, chapters: Option<Vec<i64>>, read: bool) -> Result<()> {
        self.db
            .call(move |conn| {
                let Some(only) = among(&chapters) else { return Ok(()) };
                let list = id_list(&members(conn, manga)?);
                conn.execute(
                    &format!(
                        // A chapter read already keeps when it was read: "mark all read" on a title read
                        // over two years does not make it all read today in the statistics.
                        "UPDATE chapters SET read = ?1, last_page_read = 0, read_at = CASE WHEN ?1 THEN ?2 ELSE read_at END
                         WHERE manga_id IN ({list}){only} AND (NOT ?1 OR read = 0)"
                    ),
                    params![read, now()],
                )?;
                Ok(())
            })
            .await
    }

    /// Changes detail fields by hand, and locks them against refreshes from the source.
    pub async fn edit(&self, id: i64, edit: Edit) -> Result<()> {
        self.change(move |conn| edit_details(conn, id, &edit)).await
    }

    /// Lets every detail field follow the source again. The next refresh fills them in.
    pub async fn unlock(&self, id: i64) -> Result<()> {
        self.change(move |conn| Ok(conn.execute("UPDATE manga SET locked = NULL WHERE id = ?1", [id])?)).await
    }

    /// Shows a cover Mango keeps, named by `mark`, in place of the source's, and locks it.
    pub async fn set_cover(&self, id: i64, mark: String) -> Result<()> {
        self.change(move |conn| {
            let locked = with_locks(conn, id, &["cover"])?;
            Ok(conn.execute("UPDATE manga SET thumbnail_url = ?2, locked = ?3 WHERE id = ?1", params![id, format!("{CUSTOM_COVER}{mark}"), locked])?)
        })
        .await
    }

    /// Keeps the reader's own note on a title, empty for none, and rating of it.
    pub async fn set_note(&self, id: i64, note: String, rating: Option<i64>) -> Result<()> {
        let note = note.trim().to_owned();
        if note.chars().count() > MAX_NOTE {
            return Err(AppError::bad_request(format!("A note has {MAX_NOTE} characters at most")));
        }
        if rating.is_some_and(|rating| !(1..=10).contains(&rating)) {
            return Err(AppError::bad_request("A rating is from 1 to 10"));
        }
        let note = (!note.is_empty()).then_some(note);
        self.change(move |conn| Ok(conn.execute("UPDATE manga SET note = ?2, rating = ?3 WHERE id = ?1", params![id, note, rating])?)).await
    }

    /// Says that the chapters `from` to `to` are not missing, or takes that back.
    pub async fn hide_gap(&self, id: i64, from: i64, to: i64, hidden: bool) -> Result<()> {
        if from < 0 || to < from {
            return Err(AppError::bad_request("Not a range of chapters"));
        }
        self.db.call(move |conn| gaps::hide(conn, head_of(conn, id)?, from, to, hidden)).await
    }

    /// Puts away the note of the chapters the source removed. Ones removed later are told of again.
    pub async fn removed_seen(&self, id: i64) -> Result<()> {
        self.change(move |conn| Ok(conn.execute("UPDATE manga SET removed_seen = ?2 WHERE id = ?1", params![id, now()])?)).await
    }

    /// The order a title's scanlation groups are wanted in, whether only the preferred upload
    /// of each chapter shows, and whether reading stays with one group (`only`).
    pub async fn set_scanlators(&self, id: i64, order: Vec<String>, dedupe: bool, only: bool) -> Result<()> {
        let mut groups: Vec<String> = Vec::new();
        for group in order.iter().map(|group| group.trim()).filter(|group| !group.is_empty()) {
            if group.chars().count() > 200 {
                return Err(AppError::bad_request("A group’s name is too long"));
            }
            if !groups.iter().any(|known| known == group) {
                groups.push(group.to_owned());
            }
        }
        if groups.len() > MAX_GROUPS {
            return Err(AppError::bad_request(format!("A title keeps an order for {MAX_GROUPS} groups at most")));
        }
        let kept = (!groups.is_empty()).then(|| json!(groups).to_string());
        self.change(move |conn| Ok(conn.execute("UPDATE manga SET scanlators = ?2, dedupe = ?3, group_only = ?4 WHERE id = ?1", params![id, kept, dedupe, only])?))
            .await
    }

    /// Merges `other` into `head`: its chapters show, update and are read under `head`.
    pub async fn merge(&self, head: i64, other: i64) -> Result<()> {
        self.db.call(move |conn| merge(conn, head, other)).await
    }

    /// Takes a merged title out of `head` again. It is not in the library on its own after.
    pub async fn unmerge(&self, head: i64, other: i64) -> Result<()> {
        self.change(move |conn| {
            Ok(conn.execute("UPDATE manga SET merged_into = NULL, merged_at = NULL, added_at = NULL WHERE id = ?2 AND merged_into = ?1", [head, other])?)
        })
        .await
    }

    /// Library titles that go by the same name as this one: most likely the same series.
    pub async fn namesakes(&self, id: i64) -> Result<Vec<Namesake>> {
        self.db.call(move |conn| namesakes(conn, id)).await
    }

    /// Keeps a page with a note, or with None lets go of it.
    pub async fn mark_page(&self, chapter: i64, page: i64, note: Option<String>) -> Result<()> {
        if page < 0 {
            return Err(AppError::not_found("No such page"));
        }
        let note = note.map(|note| note.trim().to_owned());
        if note.as_ref().is_some_and(|note| note.chars().count() > 2000) {
            return Err(AppError::bad_request("A note has 2000 characters at most"));
        }
        self.db
            .call(move |conn| {
                let known = conn.query_row("SELECT 1 FROM chapters WHERE id = ?1", [chapter], |_| Ok(())).optional()?;
                known.ok_or_else(|| AppError::new(404, "unknown_chapter", "No such chapter"))?;
                match note {
                    Some(note) => conn.execute(
                        "INSERT INTO page_marks (chapter_id, page, note, created_at) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(chapter_id, page) DO UPDATE SET note = excluded.note",
                        params![chapter, page, note, now()],
                    )?,
                    None => conn.execute("DELETE FROM page_marks WHERE chapter_id = ?1 AND page = ?2", [chapter, page])?,
                };
                Ok(())
            })
            .await
    }

    /// The pages kept in a title's chapters, the latest kept first.
    pub async fn page_marks(&self, manga: i64) -> Result<Vec<PageMark>> {
        self.db
            .call(move |conn| {
                let list = id_list(&members(conn, manga)?);
                page_marks(conn, &format!("c.manga_id IN ({list})"))
            })
            .await
    }

    /// `group` is the scanlation group reading followed from the chapter before, if any.
    pub async fn reader(&self, chapter: i64, group: Option<String>) -> Result<ReaderView> {
        self.db.call(move |conn| read_reader(conn, chapter, group)).await
    }

    /// Saves where the reader is. `read` set marks the chapter finished or not; left out, it keeps its state.
    pub async fn progress(&self, chapter: i64, page: i64, read: Option<bool>) -> Result<()> {
        self.change(move |conn| save_place(conn, chapter, page, read)).await
    }

    /// A page a reading app fetched over OPDS-PSE, which has no other way to tell what was
    /// read. The chapter's place moves on when the page is further on, and its last page
    /// marks it read. A chapter read already is left as it is, as is everything when the
    /// option is off. Answers whether this finished the chapter.
    pub async fn streamed(&self, chapter: i64, page: i64) -> Result<bool> {
        self.db.call(move |conn| streamed_page(conn, chapter, page)).await
    }

    /// Runs an update that must hit exactly one row.
    async fn change<F>(&self, update: F) -> Result<()>
    where
        F: FnOnce(&mut Connection) -> Result<usize> + Send + 'static,
    {
        match self.db.call(update).await? {
            0 => Err(AppError::not_found("No such title or chapter")),
            _ => Ok(()),
        }
    }
}

// ---------- helpers ----------

/// Address of a title's cover. It changes with the source's image, so it can be cached for good.
pub fn cover_url(id: i64, thumbnail: Option<&str>) -> Option<String> {
    thumbnail.filter(|t| !t.is_empty()).map(|t| format!("api/manga/{id}/cover?v={:08x}", fnv(t)))
}

pub fn fnv(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193))
}

fn no_title() -> AppError {
    AppError::new(404, "unknown_title", "No such title")
}

fn json_column(r: &Row, index: usize) -> rusqlite::Result<Value> {
    let text: String = r.get(index)?;
    Ok(serde_json::from_str(&text).unwrap_or_else(|_| json!({})))
}

/// A title's page on the source's site: as the source made it, or else put together from
/// the title's key, when that is an address or a path.
fn web_url(own: Option<String>, base: Option<String>, url: &str) -> Option<String> {
    let web = |address: &str| address.starts_with("http://") || address.starts_with("https://");
    if let Some(own) = own.filter(|own| web(own)) {
        return Some(own);
    }
    if web(url) {
        return Some(url.to_owned());
    }
    let base = base.filter(|b| web(b))?;
    url.starts_with('/').then(|| format!("{}{url}", base.trim_end_matches('/')))
}

/// A chapter number read from its name, for sources that give none: "Vol.2 Ch. 10.5 - Rain" is 10.5.
fn number_from_name(name: &str) -> f64 {
    fn leading(text: &str) -> Option<f64> {
        let end = text.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(text.len());
        text[..end].trim_end_matches('.').parse().ok()
    }
    let lower = name.to_lowercase();
    for mark in ["chapter", "ch.", "ch ", "episode", "ep.", "ep ", "#"] {
        if let Some(number) = lower.find(mark).and_then(|at| leading(lower[at + mark.len()..].trim_start())) {
            return number;
        }
    }
    // Otherwise the first number that is not a volume or a season.
    let mut rest = lower.as_str();
    while let Some(at) = rest.find(|c: char| c.is_ascii_digit()) {
        let before = rest[..at].trim_end();
        let volume = ["vol.", "vol", "volume", "season"].iter().any(|word| before.ends_with(word));
        let end = rest[at..].find(|c: char| !(c.is_ascii_digit() || c == '.')).map_or(rest.len(), |len| at + len);
        match leading(&rest[at..]) {
            Some(number) if !volume => return number,
            _ => rest = &rest[end..],
        }
    }
    -1.0
}

/// The volume a chapter's name gives: "Vol.2 Ch. 10" is in volume 2.
fn volume_from_name(name: &str) -> Option<f64> {
    let lower = name.to_lowercase();
    ["volume", "vol.", "vol "].iter().find_map(|mark| {
        let rest = lower[lower.find(mark)? + mark.len()..].trim_start();
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
        rest[..end].trim_end_matches('.').parse().ok()
    })
}

/// What keeps a statement to the chapters named: nothing for all of them, None when none is named.
fn among(chapters: &Option<Vec<i64>>) -> Option<String> {
    match chapters {
        Some(ids) if ids.is_empty() => None,
        Some(ids) => Some(format!(" AND id IN ({})", id_list(ids))),
        None => Some(String::new()),
    }
}

/// Numbers only, so the list can go into a statement as it is.
pub(crate) fn id_list(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

/// The title a title shows under: the one it was merged into, or itself.
pub(crate) fn head_of(conn: &Connection, id: i64) -> Result<i64> {
    conn.query_row("SELECT COALESCE(merged_into, id) FROM manga WHERE id = ?1", [id], |r| r.get(0)).optional()?.ok_or_else(no_title)
}

/// A title, then the titles merged into it in the order they came.
pub(crate) fn members(conn: &Connection, head: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare_cached("SELECT id FROM manga WHERE merged_into = ?1 AND barred = 0 ORDER BY merged_at, id")?;
    let mut ids = vec![head];
    for id in stmt.query_map([head], |r| r.get(0))? {
        ids.push(id?);
    }
    Ok(ids)
}

/// A JSON list of names, as `locked` and `scanlators` keep them.
fn names(text: Option<String>) -> Vec<String> {
    text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// A title's locked fields with `more` added, in the order `LOCKABLE` gives, as stored.
fn with_locks(conn: &Connection, id: i64, more: &[&str]) -> Result<String> {
    let held = names(conn.query_row("SELECT locked FROM manga WHERE id = ?1", [id], |r| r.get(0)).optional()?.flatten());
    let locked: Vec<&str> = LOCKABLE.into_iter().filter(|field| more.contains(field) || held.iter().any(|kept| kept == field)).collect();
    Ok(json!(locked).to_string())
}

/// Writes the fields an edit gives. Answers how many titles changed: 0 for none by that id.
fn edit_details(conn: &mut Connection, id: i64, edit: &Edit) -> Result<usize> {
    fn text(value: &str, most: usize, what: &str) -> Result<Option<String>> {
        let value = value.trim();
        if value.chars().count() > most {
            return Err(AppError::bad_request(format!("The {what} is too long")));
        }
        Ok((!value.is_empty()).then(|| value.to_owned()))
    }
    // (the field as it is locked, its column, the value)
    let mut changes: Vec<(&str, &str, Sql)> = Vec::new();
    if let Some(title) = &edit.title {
        let title = text(title, 300, "name")?.ok_or_else(|| AppError::bad_request("A title needs a name"))?;
        changes.push(("title", "title", title.into()));
    }
    for (field, value) in [("author", &edit.author), ("artist", &edit.artist)] {
        if let Some(value) = value {
            changes.push((field, field, text(value, 300, field)?.into()));
        }
    }
    if let Some(description) = &edit.description {
        changes.push(("description", "description", text(description, 20_000, "description")?.into()));
    }
    if let Some(genres) = &edit.genres {
        let genres: Vec<&str> = genres.iter().map(|genre| genre.trim()).filter(|genre| !genre.is_empty()).collect();
        if genres.len() > 60 || genres.iter().any(|genre| genre.chars().count() > 60 || genre.contains(',')) {
            return Err(AppError::bad_request("Up to 60 genres, each of up to 60 characters and without commas"));
        }
        changes.push(("genre", "genre", (!genres.is_empty()).then(|| genres.join(", ")).into()));
    }
    if let Some(status) = edit.status {
        if !(0..=6).contains(&status) {
            return Err(AppError::bad_request("Not a status"));
        }
        changes.push(("status", "status", status.into()));
    }
    if changes.is_empty() {
        return Err(AppError::bad_request("Say what to change"));
    }
    let tx = conn.transaction()?;
    if tx.query_row("SELECT 1 FROM manga WHERE id = ?1", [id], |_| Ok(())).optional()?.is_none() {
        return Ok(0);
    }
    for (_, column, value) in &changes {
        tx.execute(&format!("UPDATE manga SET {column} = ?2 WHERE id = ?1"), params![id, value])?;
    }
    let locked = with_locks(&tx, id, &changes.iter().map(|(field, ..)| *field).collect::<Vec<_>>())?;
    tx.execute("UPDATE manga SET locked = ?2 WHERE id = ?1", params![id, locked])?;
    tx.commit()?;
    Ok(1)
}

/// One upload, as far as it takes to tell which chapter it is of.
pub(crate) struct Upload<'a> {
    /// The title it belongs to, which is on one source.
    pub manga: i64,
    pub group: &'a str,
    pub number: f64,
    pub name: &'a str,
}

/// Which chapter each of a title's uploads is of: a number that the uploads of one chapter share.
/// They go from the newest to the oldest, as sources list them.
///
/// Uploads are of one chapter when its number is the same or, with none, its name. They are not
/// when they name different volumes, or when one group has both on one source: there the numbers
/// start over, and taking a new season for the old one would hide its chapters.
pub(crate) fn apart(uploads: &[Upload]) -> Vec<usize> {
    let mut alike: HashMap<Key, Vec<usize>> = HashMap::new();
    for (at, upload) in uploads.iter().enumerate().rev() {
        alike.entry(key(upload.number, upload.name)).or_default().push(at);
    }
    let mut chapters: Vec<usize> = (0..uploads.len()).collect();
    for alike in alike.into_values().filter(|alike| alike.len() > 1) {
        let volumes: Vec<Option<u64>> = alike.iter().map(|&at| volume_from_name(uploads[at].name).map(f64::to_bits)).collect();
        let several = volumes.iter().flatten().collect::<HashSet<_>>().len() > 1;
        let mut times: HashMap<(Option<u64>, i64, &str), usize> = HashMap::new();
        let mut first: HashMap<(Option<u64>, usize), usize> = HashMap::new();
        for (at, volume) in alike.into_iter().zip(volumes) {
            let volume = volume.filter(|_| several);
            let time = times.entry((volume, uploads[at].manga, uploads[at].group)).or_default();
            chapters[at] = *first.entry((volume, *time)).or_insert(at);
            *time += 1;
        }
    }
    chapters
}

/// Every upload of a chapter but one is marked a duplicate. The one kept is the one read, or else
/// begun or bookmarked: a chapter that was read does not come back as unread in another upload.
/// Then the one from the earliest of `members`, from the group earliest in `groups`, saved here,
/// from the group that is being read, and from the group with the most uploads, so that a title
/// nobody began shows one group's as far as they go.
fn prefer(chapters: &mut [ChapterView], members: &[i64], groups: &[String], reading: Option<&str>) {
    // How many uploads each group has and, for two with as many, which is listed first.
    let mut share: HashMap<String, (Reverse<usize>, usize)> = HashMap::new();
    for (at, chapter) in chapters.iter().enumerate() {
        share.entry(group_of(chapter).to_owned()).or_insert((Reverse(0), at)).0 .0 += 1;
    }
    let rank = |chapter: &ChapterView| {
        let begun = if chapter.read { 0 } else { 2 - i32::from(chapter.last_page_read > 0 || chapter.bookmark) };
        let source = members.iter().position(|id| *id == chapter.manga_id).unwrap_or(usize::MAX);
        let group = group_of(chapter);
        (begun, source, wanted(groups, group), !chapter.downloaded, reading != Some(group), share[group])
    };
    let mut best: HashMap<usize, usize> = HashMap::new();
    for (at, chapter) in chapters.iter().enumerate() {
        if best.get(&chapter.chapter).is_none_or(|&kept| rank(chapter) < rank(&chapters[kept])) {
            best.insert(chapter.chapter, at);
        }
    }
    for (at, chapter) in chapters.iter_mut().enumerate() {
        chapter.duplicate = best.get(&chapter.chapter) != Some(&at);
    }
}

/// Merges `other` into `head`, with the titles merged into `other` before.
fn merge(conn: &mut Connection, head: i64, other: i64) -> Result<()> {
    let head = head_of(conn, head)?;
    head_of(conn, other)?;
    if head == other {
        return Err(AppError::bad_request("A title cannot be merged into itself"));
    }
    let tx = conn.transaction()?;
    let now = now();
    tx.execute("UPDATE manga SET merged_into = ?1 WHERE merged_into = ?2", [head, other])?;
    // It leaves the library as a title of its own. What it had found before is not news under `head`.
    tx.execute("UPDATE manga SET merged_into = ?1, merged_at = ?2, in_library = 0, added_at = ?2 WHERE id = ?3", params![head, now, other])?;
    tx.execute("DELETE FROM manga_categories WHERE manga_id = ?1", [other])?;
    // Trackers are told of what is read of `head`: its links are the ones that count. One it
    // has a link of its own for stays behind.
    tx.execute(
        "INSERT OR IGNORE INTO tracks (manga_id, tracker, library_id, media_id, url, title, last_chapter_read, total_chapters, score, status, started_at, finished_at)
         SELECT ?1, tracker, library_id, media_id, url, title, last_chapter_read, total_chapters, score, status, started_at, finished_at FROM tracks WHERE manga_id = ?2",
        [head, other],
    )?;
    tx.execute(
        "DELETE FROM tracks WHERE manga_id = ?2 AND EXISTS (SELECT 1 FROM tracks own
             WHERE own.manga_id = ?1 AND own.tracker = tracks.tracker AND own.media_id = tracks.media_id AND own.library_id = tracks.library_id)",
        [head, other],
    )?;
    tx.commit()?;
    Ok(())
}

/// A name with only its letters and digits, in lower case: "Solo Leveling!" and "solo leveling" are one.
fn plain_name(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn namesakes(conn: &Connection, id: i64) -> Result<Vec<Namesake>> {
    let name: String = conn.query_row("SELECT title FROM manga WHERE id = ?1", [id], |r| r.get(0)).optional()?.ok_or_else(no_title)?;
    let wanted = plain_name(&name);
    let mut stmt = conn.prepare(
        "SELECT m.id, m.title, m.thumbnail_url, s.name FROM manga m LEFT JOIN sources s ON s.id = m.source_id
         WHERE m.in_library = 1 AND m.id != ?1 ORDER BY m.title COLLATE NOCASE",
    )?;
    let found = stmt
        .query_map([id], |r| {
            let (id, thumbnail): (i64, Option<String>) = (r.get(0)?, r.get(2)?);
            Ok(Namesake { id, title: r.get(1)?, cover: cover_url(id, thumbnail.as_deref()), source_name: r.get(3)? })
        })?
        .filter(|found| found.as_ref().map_or(true, |found| plain_name(&found.title) == wanted))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(found)
}

/// Kept pages, the latest kept first, of the chapters `which` picks out by `c`.
fn page_marks(conn: &Connection, which: &str) -> Result<Vec<PageMark>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT p.chapter_id, c.name, p.page, p.note, p.created_at FROM page_marks p JOIN chapters c ON c.id = p.chapter_id
         WHERE {which} ORDER BY p.created_at DESC, p.page"
    ))?;
    let marks = stmt
        .query_map([], |r| Ok(PageMark { chapter_id: r.get(0)?, chapter_name: r.get(1)?, page: r.get(2)?, note: r.get(3)?, created_at: r.get(4)? }))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(marks)
}

/// Keeps where a chapter is read to, and with `read` whether it is finished. Answers how
/// many chapters that was: none when there is no such chapter.
fn save_place(conn: &Connection, chapter: i64, page: i64, read: Option<bool>) -> Result<usize> {
    let changed =
        conn.execute("UPDATE chapters SET last_page_read = ?2, read = COALESCE(?3, read), read_at = ?4 WHERE id = ?1", params![chapter, page.max(0), read, now()])?;
    crate::library::remember(conn, chapter)?;
    if read == Some(true) && settings::get::<bool>(conn, MARK_DUPLICATES).unwrap_or(false) {
        read_duplicates(conn, chapter)?;
    }
    Ok(changed)
}

fn streamed_page(conn: &Connection, chapter: i64, page: i64) -> Result<bool> {
    if !settings::get::<bool>(conn, OPDS_PROGRESS).unwrap_or(true) {
        return Ok(false);
    }
    let row = conn
        .query_row("SELECT read, last_page_read, page_count FROM chapters WHERE id = ?1", [chapter], |r| {
            Ok((r.get::<_, bool>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?))
        })
        .optional()?;
    let Some((false, kept, count)) = row else { return Ok(false) };
    let finished = count.is_some_and(|count| count > 0 && page + 1 >= count);
    if !finished && page <= kept {
        return Ok(false);
    }
    save_place(conn, chapter, page, finished.then_some(true))?;
    Ok(finished)
}

/// Marks the other uploads of a chapter read along with it: the same number, from any of
/// the title's groups or the titles merged into it.
fn read_duplicates(conn: &Connection, chapter: i64) -> Result<()> {
    let owner = conn.query_row("SELECT manga_id FROM chapters WHERE id = ?1 AND chapter_number >= 0", [chapter], |r| r.get::<_, i64>(0)).optional()?;
    let Some(owner) = owner else { return Ok(()) };
    let listed = read_chapters(conn, &members(conn, head_of(conn, owner)?)?)?;
    let Some(read) = listed.iter().find(|c| c.id == chapter) else { return Ok(()) };
    let others: Vec<i64> = listed.iter().filter(|c| c.chapter == read.chapter && !c.read).map(|c| c.id).collect();
    conn.execute(&format!("UPDATE chapters SET read = 1, last_page_read = 0, read_at = ?1 WHERE id IN ({})", id_list(&others)), [now()])?;
    Ok(())
}

/// How a title gets its chapters, read from the days they came out on, counted from the
/// epoch: the usual number of days between two, and the day of the latest. The middle one
/// of the last few gaps, so one long break or one double release does not sway it.
/// None when fewer than three days are known: too little to tell.
pub(crate) fn rhythm(mut days: Vec<i64>) -> Option<(i64, i64)> {
    days.sort_unstable_by(|a, b| b.cmp(a));
    days.dedup();
    days.truncate(10);
    if days.len() < 3 {
        return None;
    }
    let mut gaps: Vec<i64> = days.windows(2).map(|pair| pair[0] - pair[1]).collect();
    gaps.sort_unstable();
    Some((gaps[(gaps.len() - 1) / 2].clamp(1, MAX_RELEASE_DAYS), days[0]))
}

fn chapter_row(r: &Row) -> rusqlite::Result<ChapterView> {
    let name: String = r.get(1)?;
    Ok(ChapterView {
        id: r.get(0)?,
        volume: volume_from_name(&name),
        name,
        number: r.get(2)?,
        scanlator: r.get(3)?,
        date_upload: r.get(4)?,
        fetched_at: r.get(5)?,
        read: r.get(6)?,
        last_page_read: r.get(7)?,
        page_count: r.get(8)?,
        downloaded: r.get(9)?,
        bookmark: r.get(10)?,
        manga_id: r.get(11)?,
        duplicate: false,
        chapter: 0,
    })
}

/// Stores one page of browse results and answers with their cards.
/// A title already opened keeps its own name and state; a new one is created.
fn save_listing(conn: &mut Connection, source: i64, mangas: &[WireManga]) -> Result<Vec<Card>> {
    let tx = conn.transaction()?;
    let seen = now();
    let mut cards: Vec<Card> = Vec::with_capacity(mangas.len());
    {
        let mut upsert = tx.prepare(
            "INSERT INTO manga (source_id, url, title, artist, author, description, genre, status, thumbnail_url, update_strategy, memo, seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(source_id, url) DO UPDATE SET
                 seen_at = excluded.seen_at,
                 title = CASE WHEN manga.initialized OR excluded.title = '' OR manga.locked LIKE '%\"title\"%' THEN manga.title ELSE excluded.title END,
                 thumbnail_url = CASE WHEN manga.locked LIKE '%\"cover\"%' THEN manga.thumbnail_url
                                      ELSE COALESCE(excluded.thumbnail_url, manga.thumbnail_url) END,
                 memo = CASE WHEN manga.initialized THEN manga.memo ELSE excluded.memo END
             RETURNING id, title, thumbnail_url, in_library",
        )?;
        for manga in mangas.iter().filter(|m| !m.url.is_empty()) {
            let card = upsert.query_row(
                params![
                    source,
                    manga.url,
                    manga.title,
                    manga.artist,
                    manga.author,
                    manga.description,
                    manga.genre,
                    manga.status,
                    outside_cover(manga.thumbnail_url.as_deref()),
                    manga.update_strategy,
                    manga.memo.to_string(),
                    seen
                ],
                |r| {
                    let id: i64 = r.get(0)?;
                    let thumbnail: Option<String> = r.get(2)?;
                    Ok(Card { id, source_id: source.to_string(), title: r.get(1)?, cover: cover_url(id, thumbnail.as_deref()), in_library: r.get(3)? })
                },
            )?;
            if !cards.iter().any(|seen| seen.id == card.id) {
                cards.push(card);
            }
        }
    }
    tx.commit()?;
    Ok(cards)
}

fn wire_manga(conn: &Connection, id: i64) -> Result<(i64, WireManga)> {
    conn.query_row(
        "SELECT source_id, url, title, artist, author, description, genre, status, thumbnail_url, update_strategy, initialized, memo
         FROM manga WHERE id = ?1",
        [id],
        |r| {
            Ok((
                r.get(0)?,
                WireManga {
                    url: r.get(1)?,
                    title: r.get(2)?,
                    artist: r.get(3)?,
                    author: r.get(4)?,
                    description: r.get(5)?,
                    genre: r.get(6)?,
                    status: r.get(7)?,
                    thumbnail_url: r.get(8)?,
                    update_strategy: r.get(9)?,
                    initialized: r.get(10)?,
                    memo: json_column(r, 11)?,
                },
            ))
        },
    )
    .optional()?
    .ok_or_else(no_title)
}

fn wire_chapters(conn: &Connection, manga: i64) -> Result<Vec<WireChapter>> {
    let mut stmt = conn.prepare("SELECT url, name, date_upload, chapter_number, scanlator, memo FROM chapters WHERE manga_id = ?1 ORDER BY source_order")?;
    let chapters = stmt
        .query_map([manga], |r| {
            Ok(WireChapter { url: r.get(0)?, name: r.get(1)?, date_upload: r.get(2)?, chapter_number: r.get(3)?, scanlator: r.get(4)?, memo: json_column(r, 5)? })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(chapters)
}

/// A chapter as the source knows it, with the source to ask. Used to fetch its pages.
pub(crate) fn wire_chapter(conn: &Connection, chapter: i64) -> Result<(i64, WireChapter)> {
    conn.query_row(
        "SELECT m.source_id, c.url, c.name, c.date_upload, c.chapter_number, c.scanlator, c.memo
         FROM chapters c JOIN manga m ON m.id = c.manga_id WHERE c.id = ?1",
        [chapter],
        |r| {
            Ok((
                r.get(0)?,
                WireChapter { url: r.get(1)?, name: r.get(2)?, date_upload: r.get(3)?, chapter_number: r.get(4)?, scanlator: r.get(5)?, memo: json_column(r, 6)? },
            ))
        },
    )
    .optional()?
    .ok_or_else(|| AppError::new(404, "unknown_chapter", "No such chapter"))
}

/// The chapters of these titles. One title's go in its source's order; several titles'
/// go by number, newest first, and a chapter of an earlier title before the same of a later one.
fn read_chapters(conn: &Connection, titles: &[i64]) -> Result<Vec<ChapterView>> {
    let mut stmt = conn.prepare(&format!("SELECT {CHAPTER_COLUMNS} FROM chapters WHERE manga_id IN ({}) ORDER BY source_order", id_list(titles)))?;
    let mut chapters = stmt.query_map([], chapter_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    if titles.len() > 1 {
        let rank = |chapter: &ChapterView| titles.iter().position(|id| *id == chapter.manga_id);
        chapters.sort_by(|a, b| b.number.total_cmp(&a.number).then_with(|| rank(a).cmp(&rank(b))));
    }
    tell_apart(&mut chapters);
    Ok(chapters)
}

/// Notes with each upload which chapter it is of.
fn tell_apart(chapters: &mut [ChapterView]) {
    let of = apart(&chapters.iter().map(|c| Upload { manga: c.manga_id, group: group_of(c), number: c.number, name: &c.name }).collect::<Vec<_>>());
    for (chapter, of) in chapters.iter_mut().zip(of) {
        chapter.chapter = of;
    }
}

/// What a title keeps about its scanlation groups.
struct Groups {
    /// The groups wanted, the first one first.
    order: Vec<String>,
    /// One upload per chapter is shown.
    one: bool,
    /// Reading stays with one group, and passes over what it has not uploaded.
    only: bool,
}

fn groups_of(conn: &Connection, head: i64) -> Result<Groups> {
    let row = |r: &Row| Ok(Groups { order: names(r.get(0)?), one: r.get(1)?, only: r.get(2)? });
    Ok(conn.query_row("SELECT scanlators, dedupe, group_only FROM manga WHERE id = ?1", [head], row)?)
}

/// Every chapter a title is read from, its own and those of the titles merged into it, with
/// the uploads it does not prefer marked when it shows one upload per chapter.
pub(crate) fn listed_chapters(conn: &Connection, head: i64) -> Result<Vec<ChapterView>> {
    let groups = groups_of(conn, head)?;
    if groups.one {
        return preferred(conn, head, &groups);
    }
    read_chapters(conn, &members(conn, head)?)
}

/// The same, with those uploads marked whether the title shows them or not.
fn preferred(conn: &Connection, head: i64, groups: &Groups) -> Result<Vec<ChapterView>> {
    let titles = members(conn, head)?;
    let mut chapters = read_chapters(conn, &titles)?;
    let reading = place(conn, head, &chapters, groups.only)?.group.map(str::to_owned);
    prefer(&mut chapters, &titles, &groups.order, reading.as_deref());
    Ok(chapters)
}

pub(crate) fn read_title(conn: &Connection, id: i64) -> Result<TitleView> {
    let mut title = conn
        .query_row(
            "SELECT m.id, m.source_id, s.name, s.lang, s.base_url, m.url, m.title, m.artist, m.author, m.description, m.genre,
                    m.status, m.thumbnail_url, m.in_library, m.added_at, m.initialized, m.reader_mode, m.reader_fit,
                    m.auto_download, m.chapters_at, m.locked, m.scanlators, m.dedupe, m.merged_into, m.web_url, m.group_only, m.note, m.rating
             FROM manga m LEFT JOIN sources s ON s.id = m.source_id WHERE m.id = ?1",
            [id],
            |r| {
                let url: String = r.get(5)?;
                let genre: Option<String> = r.get(10)?;
                let thumbnail: Option<String> = r.get(12)?;
                Ok(TitleView {
                    id,
                    source_id: r.get::<_, i64>(1)?.to_string(),
                    source_name: r.get(2)?,
                    source_lang: r.get(3)?,
                    web_url: web_url(r.get(24)?, r.get(4)?, &url),
                    title: r.get(6)?,
                    artist: r.get(7)?,
                    author: r.get(8)?,
                    description: r.get(9)?,
                    genres: genre_list(genre.as_deref()),
                    status: r.get(11)?,
                    cover: cover_url(id, thumbnail.as_deref()),
                    in_library: r.get(13)?,
                    added_at: r.get(14)?,
                    initialized: r.get(15)?,
                    reader_mode: r.get(16)?,
                    reader_fit: r.get(17)?,
                    auto_download: r.get(18)?,
                    chapters_at: r.get(19)?,
                    release_days: None,
                    categories: Vec::new(),
                    locked: names(r.get(20)?),
                    scanlators: names(r.get(21)?),
                    dedupe: r.get(22)?,
                    group_only: r.get(25)?,
                    merged_into: r.get(23)?,
                    members: Vec::new(),
                    trouble: None,
                    note: r.get(26)?,
                    rating: r.get(27)?,
                    gaps: Vec::new(),
                    removed: None,
                    reading: Reading::default(),
                    chapters: Vec::new(),
                })
            },
        )
        .optional()?
        .ok_or_else(no_title)?;
    title.categories = {
        let mut stmt = conn.prepare("SELECT category_id FROM manga_categories WHERE manga_id = ?1")?;
        let ids = stmt.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
        ids
    };
    title.members = {
        let mut stmt = conn.prepare_cached("SELECT m.title, m.source_id, s.name, s.lang FROM manga m LEFT JOIN sources s ON s.id = m.source_id WHERE m.id = ?1")?;
        let mut found = Vec::new();
        for member in members(conn, id)? {
            found.push(stmt.query_row([member], |r| {
                Ok(Member { id: member, title: r.get(0)?, source_id: r.get::<_, i64>(1)?.to_string(), source_name: r.get(2)?, source_lang: r.get(3)? })
            })?);
        }
        found
    };
    title.trouble = problems::of_title(conn, id)?;
    title.chapters = listed_chapters(conn, id)?;
    title.gaps = gaps::of_title(conn, id, &title.chapters)?;
    title.reading = reading(conn, id, &title.chapters)?;
    if title.in_library {
        title.removed = gaps::removed(conn, id, &title.members, &title.chapters)?;
    }
    let days = title.chapters.iter().filter(|c| c.date_upload > 0).map(|c| c.date_upload / DAY_MS).collect();
    title.release_days = rhythm(days).map(|(every, _)| every);
    Ok(title)
}

/// A title's genres, each once. Some sources name one twice, as a genre and as a tag
/// (MangaLib does), and the title page lists them keyed by name.
fn genre_list(genre: Option<&str>) -> Vec<String> {
    let mut genres: Vec<String> = Vec::new();
    for one in genre.iter().flat_map(|g| g.split(',')).map(str::trim).filter(|g| !g.is_empty()) {
        if !genres.iter().any(|seen| seen == one) {
            genres.push(one.to_owned());
        }
    }
    genres
}

/// What sort of series a title is. The reader lays each sort out its own way until the
/// title is told otherwise. Tags speak first, then the source's name, then its language.
fn kind_of(genre: Option<&str>, source: Option<&str>, lang: Option<&str>) -> &'static str {
    let tags: Vec<String> = genre.iter().flat_map(|g| g.split(',')).map(|tag| tag.trim().to_lowercase()).collect();
    let tagged = |words: &[&str]| tags.iter().any(|tag| words.contains(&tag.as_str()));
    let source = source.unwrap_or_default().to_lowercase();
    if tagged(&["manhwa", "webtoon", "webtoons", "long strip", "korean"]) {
        "manhwa"
    } else if tagged(&["manhua", "chinese"]) {
        "manhua"
    } else if tagged(&["comic", "comics", "western"]) {
        "comic"
    } else if tagged(&["manga", "japanese"]) {
        "manga"
    } else if source.contains("manhwa") || source.contains("toon") {
        "manhwa"
    } else if source.contains("manhua") {
        "manhua"
    } else {
        match lang.unwrap_or_default() {
            "ko" => "manhwa",
            lang if lang.starts_with("zh") => "manhua",
            _ => "manga",
        }
    }
}

/// A title's own reader settings as they are stored: an object, or nothing when it is empty.
fn stored_prefs(prefs: Option<Value>) -> Result<Option<String>> {
    match prefs {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(map)) if map.is_empty() => Ok(None),
        Some(value @ Value::Object(_)) => {
            let text = value.to_string();
            if text.len() > MAX_READER_PREFS {
                return Err(AppError::bad_request("Too many reader settings"));
            }
            Ok(Some(text))
        }
        Some(_) => Err(AppError::bad_request("Reader settings must be an object")),
    }
}

/// A chapter as the reader opens it. Everything about how it is read comes from the title
/// it shows under, which for a chapter of a merged title is the one it was merged into.
/// `group` is the scanlation group reading followed into it, when the reader hands one on.
fn read_reader(conn: &Connection, chapter: i64, group: Option<String>) -> Result<ReaderView> {
    let unknown = || AppError::new(404, "unknown_chapter", "No such chapter");
    let owner: i64 = conn.query_row("SELECT manga_id FROM chapters WHERE id = ?1", [chapter], |r| r.get(0)).optional()?.ok_or_else(unknown)?;
    let manga_id = head_of(conn, owner)?;
    let (title, reader_mode, reader_fit, prefs, kind, in_library) = conn.query_row(
        "SELECT m.title, m.reader_mode, m.reader_fit, m.reader_prefs, m.genre, s.name, s.lang, m.in_library
         FROM manga m LEFT JOIN sources s ON s.id = m.source_id WHERE m.id = ?1",
        [manga_id],
        |r| {
            let (genre, source, lang): (Option<String>, Option<String>, Option<String>) = (r.get(4)?, r.get(5)?, r.get(6)?);
            let kind = kind_of(genre.as_deref(), source.as_deref(), lang.as_deref());
            Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get::<_, Option<String>>(3)?, kind, r.get::<_, bool>(7)?))
        },
    )?;
    let reader_prefs = prefs.and_then(|text| serde_json::from_str(&text).ok());

    let Groups { order, only, .. } = groups_of(conn, manga_id)?;
    let listed = listed_chapters(conn, manga_id)?;
    let view = listed.iter().find(|c| c.id == chapter).cloned().ok_or_else(unknown)?;
    // The group reading follows: the one handed on from the chapter read before, which may have
    // filled in for it, else the open chapter's own.
    let group = group.filter(|wanted| listed.iter().any(|c| group_of(c) == wanted)).unwrap_or_else(|| group_of(&view).to_owned());
    let (next, prev) = (follow(&listed, &view, &group, only, &order, true), follow(&listed, &view, &group, only, &order, false));
    let skipped = match next.and_then(|id| listed.iter().find(|c| c.id == id)) {
        Some(after) => gaps::between(&gaps::of_title(conn, manga_id, &listed)?, view.number, after.number),
        None => None,
    };
    // The chapters reading goes on to, in turn, for downloading ahead: the group's, as the
    // reader will open them, not every upload listed after this one.
    let mut ahead = Vec::new();
    let mut from = next;
    while let Some(id) = from.filter(|_| ahead.len() < MOST_AHEAD) {
        ahead.push(id);
        from = listed.iter().find(|c| c.id == id).and_then(|c| follow(&listed, c, &group, only, &order, true));
    }
    // With one upload per chapter, the list shows the one open and those reading goes on to in
    // place of the uploads the title prefers.
    let mut shown: HashMap<usize, i64> = HashMap::new();
    if listed.iter().any(|c| c.duplicate) {
        for id in std::iter::once(chapter).chain(prev).chain(ahead.iter().copied()) {
            shown.extend(listed.iter().find(|c| c.id == id).map(|c| (c.chapter, id)));
        }
    }
    let in_list = |c: &ChapterView| shown.get(&c.chapter).map_or(!c.duplicate, |id| *id == c.id);
    let chapters: Vec<ChapterName> = listed.into_iter().filter(in_list).map(|c| ChapterName { id: c.id, name: c.name }).collect();
    let marks = page_marks(conn, &format!("p.chapter_id = {chapter}"))?;
    Ok(ReaderView { chapter: view, manga_id, title, kind, reader_mode, reader_fit, reader_prefs, in_library, prev, next, skipped, ahead, group, chapters, marks })
}

/// The longest note on a title, in characters.
pub(crate) const MAX_NOTE: usize = 10_000;

/// The most chapters downloaded ahead of the one open.
const MOST_AHEAD: usize = 10;

/// How many of the chapters opened last tell which group reading follows.
const LOOKS_BACK: usize = 20;

/// The most chapters ahead that are looked at to choose which group fills in for another.
const GAP_SEEN: usize = 100;

/// The scanlation group of an upload, empty when the source names none.
pub(crate) fn group_of(chapter: &ChapterView) -> &str {
    chapter.scanlator.as_deref().map_or("", str::trim)
}

/// The chapters these uploads are of, each once and in the order they come, with every upload of it.
fn by_chapter<'a>(uploads: impl Iterator<Item = &'a ChapterView>) -> Vec<Vec<&'a ChapterView>> {
    let mut chapters: Vec<Vec<&ChapterView>> = Vec::new();
    let mut seen: HashMap<usize, usize> = HashMap::new();
    for upload in uploads {
        let at = *seen.entry(upload.chapter).or_insert(chapters.len());
        if at == chapters.len() {
            chapters.push(Vec::new());
        }
        chapters[at].push(upload);
    }
    chapters
}

/// `group`'s upload of a chapter, from the source of `open` first.
fn upload_of(uploads: &[&ChapterView], open: &ChapterView, group: &str) -> Option<i64> {
    uploads.iter().filter(|c| group_of(c) == group).min_by_key(|c| c.manga_id != open.manga_id).map(|c| c.id)
}

/// Where a group stands in the title's order of groups. Those not named come last.
fn wanted(order: &[String], group: &str) -> usize {
    order.iter().position(|name| name == group).unwrap_or(order.len())
}

/// The chapter read after the open one, or before it with `ahead` false, when reading follows
/// `group`. Which chapter comes next is the list's order, past the open chapter's other uploads.
/// With `only`, a chapter `group` has not uploaded is passed over.
fn follow(listed: &[ChapterView], open: &ChapterView, group: &str, only: bool, order: &[String], ahead: bool) -> Option<i64> {
    let at = listed.iter().position(|c| c.id == open.id)?;
    // Sources list the newest first, so reading goes up the list.
    let way: Vec<&ChapterView> = if ahead { listed[..at].iter().rev().collect() } else { listed[at + 1..].iter().collect() };
    let chapters = by_chapter(way.into_iter().filter(|c| c.chapter != open.chapter));
    if only {
        return chapters.iter().find_map(|uploads| upload_of(uploads, open, group));
    }
    upload_read(&chapters, open, group, order, ahead)
}

/// Which upload of the first of `chapters` is read when reading follows `group` from `open`: the
/// group's own, from the open chapter's source first.
///
/// A chapter it has not uploaded another group fills in: the first in the title's order of groups.
/// With no order kept, the one that goes on longest through the chapters `group` lacks before it
/// is back, then the one already being read, the one with most of those chapters, the open
/// chapter's source, the upload the title shows, and the list's order, which `chapters` go against
/// when they go `ahead`.
fn upload_read(chapters: &[Vec<&ChapterView>], open: &ChapterView, group: &str, order: &[String], ahead: bool) -> Option<i64> {
    let uploads = chapters.first()?;
    if let Some(id) = upload_of(uploads, open, group) {
        return Some(id);
    }
    let gap: Vec<&Vec<&ChapterView>> = chapters.iter().take(GAP_SEEN).take_while(|uploads| upload_of(uploads, open, group).is_none()).collect();
    let has = |uploads: &[&ChapterView], name: &str| uploads.iter().any(|c| group_of(c) == name);
    let rank = |(at, c): &(usize, &&ChapterView)| {
        let name = group_of(c);
        let run = gap.iter().take_while(|uploads| has(uploads, name)).count();
        let across = gap.iter().filter(|uploads| has(uploads, name)).count();
        let listed_at = if ahead { uploads.len() - at } else { *at };
        (wanted(order, name), Reverse(run), name != group_of(open), Reverse(across), c.manga_id != open.manga_id, c.duplicate, listed_at)
    };
    uploads.iter().enumerate().min_by_key(rank).map(|(_, c)| c.id)
}

/// How reading goes through a title. Resume on its page and in the library go by it.
#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Reading {
    /// The chapter last opened in the reader.
    pub opened: Option<i64>,
    /// The scanlation group followed, empty when its uploads name none. None when nothing was read yet.
    pub group: Option<String>,
    /// The chapters in reading order, the oldest first, each with all its uploads: the one to read, then the others.
    pub way: Vec<Vec<i64>>,
}

impl Reading {
    /// Where reading goes on: the chapter last opened while it is unfinished, else the first after
    /// it of which no upload is read, else the first such one of all. The title page does the same
    /// for itself (`resume` in Title.svelte), as it shows what is marked before it is sent.
    pub(crate) fn next<'a>(&self, listed: &'a [ChapterView]) -> Option<&'a ChapterView> {
        let by_id = |id: i64| listed.iter().find(|c| c.id == id);
        if let Some(open) = self.opened.and_then(by_id).filter(|c| !c.read) {
            return Some(open);
        }
        let read: HashSet<i64> = listed.iter().filter(|c| c.read).map(|c| c.id).collect();
        let after = self.opened.and_then(|id| self.way.iter().position(|uploads| uploads.contains(&id))).map_or(0, |at| at + 1);
        let (before, after) = self.way.split_at(after);
        let next = after.iter().chain(before).find(|uploads| !uploads.iter().any(|id| read.contains(id)))?;
        by_id(*next.first()?)
    }
}

/// Where reading a title has come to.
struct Place<'a> {
    /// The chapter last opened in the reader.
    opened: Option<&'a ChapterView>,
    /// The same or, with nothing opened, the furthest chapter marked read.
    from: Option<&'a ChapterView>,
    /// The scanlation group followed from there.
    group: Option<&'a str>,
}

fn place<'a>(conn: &Connection, head: i64, listed: &'a [ChapterView], only: bool) -> Result<Place<'a>> {
    let parts = id_list(&members(conn, head)?);
    let mut stmt = conn.prepare(&format!("SELECT chapter_id FROM history WHERE manga_id IN ({parts}) ORDER BY read_at DESC LIMIT {LOOKS_BACK}"))?;
    let last = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
    let opened: Vec<&ChapterView> = last.iter().filter_map(|id| listed.iter().find(|c| c.id == *id)).collect();
    let from = opened.first().copied().or_else(|| listed.iter().filter(|c| c.read).min_by_key(|c| c.duplicate));
    let group = from.map(|from| if only { group_of(from) } else { followed(listed, &opened).unwrap_or(group_of(from)) });
    Ok(Place { opened: opened.first().copied(), from, group })
}

/// How reading goes through the title `head`, of which `listed` are the chapters.
pub(crate) fn reading(conn: &Connection, head: i64, listed: &[ChapterView]) -> Result<Reading> {
    let Groups { order, only, .. } = groups_of(conn, head)?;
    let Place { opened, from, group } = place(conn, head, listed, only)?;
    let chapters = by_chapter(listed.iter().rev());
    let upload = |at: usize| match (from, group) {
        (Some(open), Some(group)) if only => upload_of(&chapters[at], open, group),
        (Some(open), Some(group)) => upload_read(&chapters[at..], open, group, &order, true),
        // Nothing read yet: the upload the title shows.
        _ => chapters[at].iter().min_by_key(|c| (c.duplicate, wanted(&order, group_of(c)))).map(|c| c.id),
    };
    let way = chapters
        .iter()
        .enumerate()
        .filter_map(|(at, uploads)| {
            let first = upload(at)?;
            Some(std::iter::once(first).chain(uploads.iter().map(|c| c.id).filter(|&id| id != first)).collect())
        })
        .collect();
    Ok(Reading { opened: opened.map(|c| c.id), group: group.map(str::to_owned), way })
}

/// The group reading follows after the chapters `opened`, the last one first. An upload of another
/// group fills in when the group followed has none of that chapter; when it has, reading went over
/// to the other one.
fn followed<'a>(listed: &[ChapterView], opened: &[&'a ChapterView]) -> Option<&'a str> {
    let mut opened = opened.iter().rev();
    let mut group = group_of(opened.next()?);
    for chapter in opened {
        if listed.iter().any(|c| group_of(c) == group && c.chapter == chapter.chapter) {
            group = group_of(chapter);
        }
    }
    Some(group)
}

/// Stores what a source answered about a title. Returns the ids of chapters that are new,
/// which is none on the first fetch: a title's whole back catalog is not news.
pub(crate) fn apply_update(
    conn: &mut Connection,
    id: i64,
    manga: &WireManga,
    chapters: &[WireChapter],
    with_details: bool,
    with_chapters: bool,
) -> Result<Vec<i64>> {
    let tx = conn.transaction()?;
    let now = now();
    let mut added = Vec::new();
    if with_details {
        // What was edited by hand stays as it was edited.
        let locked = names(tx.query_row("SELECT locked FROM manga WHERE id = ?1", [id], |r| r.get(0)).optional()?.flatten());
        let kept = |field: &str| locked.iter().any(|held| held == field);
        tx.execute(
            "UPDATE manga SET title = CASE WHEN ?2 = '' OR ?12 THEN title ELSE ?2 END, artist = CASE WHEN ?13 THEN artist ELSE ?3 END,
                 author = CASE WHEN ?14 THEN author ELSE ?4 END, description = CASE WHEN ?15 THEN description ELSE ?5 END,
                 genre = CASE WHEN ?16 THEN genre ELSE ?6 END, status = CASE WHEN ?17 THEN status ELSE ?7 END,
                 thumbnail_url = CASE WHEN ?18 THEN thumbnail_url ELSE COALESCE(?8, thumbnail_url) END, update_strategy = ?9,
                 initialized = 1, memo = ?10, details_at = ?11
             WHERE id = ?1",
            params![
                id,
                manga.title,
                manga.artist,
                manga.author,
                manga.description,
                manga.genre,
                manga.status,
                outside_cover(manga.thumbnail_url.as_deref()),
                manga.update_strategy,
                manga.memo.to_string(),
                now,
                kept("title"),
                kept("artist"),
                kept("author"),
                kept("description"),
                kept("genre"),
                kept("status"),
                kept("cover")
            ],
        )?;
    }
    if with_chapters {
        let mut known: HashMap<String, i64> = {
            let mut stmt = tx.prepare("SELECT url, id FROM chapters WHERE manga_id = ?1")?;
            let known = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
            known
        };
        let first_fetch = known.is_empty();
        // Half or more of what was listed left in one answer: the source moved the title.
        let moved = {
            let listed: HashSet<&str> = chapters.iter().map(|c| c.url.as_str()).collect();
            known.keys().filter(|url| !listed.contains(url.as_str())).count()
        };
        let swapped = moved >= 2 && moved * 2 >= known.len();
        // An empty answer for a title that had chapters is the source failing, not a deletion:
        // what is here stays, and whoever asked is told.
        if chapters.is_empty() && !first_fetch {
            tx.commit()?;
            return Err(AppError::new(502, "no_chapters", "The source lists no chapters for this title any more. The ones Mango knew were kept."));
        }
        if !chapters.is_empty() {
            tx.execute("DELETE FROM chapters_left WHERE manga_id = ?1 AND left_at < ?2", params![id, now - LEFT_KEPT_FOR])?;
            // A chapter the source lists under a new address is the one it had under the old:
            // the row takes the new address and keeps everything hung on it.
            if !first_fetch {
                for (url, existing) in readdressed(&tx, id, &known, chapters)? {
                    tx.execute("UPDATE chapters SET url = ?2 WHERE id = ?1", params![existing, url])?;
                    known.retain(|_, row| *row != existing);
                    known.insert(url, existing);
                }
            }
            // What is read of the chapters still leaving goes to those arriving in their place.
            let leaving = Leaving::of(&tx, &known, chapters, swapped)?;
            for (order, chapter) in chapters.iter().enumerate().filter(|(_, c)| !c.url.is_empty()) {
                let number = if chapter.chapter_number >= 0.0 { chapter.chapter_number } else { number_from_name(&chapter.name) };
                let memo = chapter.memo.to_string();
                match known.remove(&chapter.url) {
                    Some(existing) => {
                        tx.execute(
                            "UPDATE chapters SET name = ?2, date_upload = CASE WHEN ?3 > 0 THEN ?3 ELSE date_upload END,
                                 chapter_number = ?4, scanlator = ?5, memo = ?6, source_order = ?7
                             WHERE id = ?1",
                            params![existing, chapter.name, chapter.date_upload, number, chapter.scanlator, memo, order as i64],
                        )?;
                    }
                    None => {
                        // On the first fetch a chapter counts as seen when it was published, not today.
                        let seen = match (first_fetch, chapter.date_upload > 0) {
                            (false, _) => now,
                            (true, true) => (chapter.date_upload / 1000).min(now),
                            (true, false) => 0,
                        };
                        let inserted = tx.execute(
                            "INSERT OR IGNORE INTO chapters (manga_id, url, name, date_upload, chapter_number, scanlator, memo, source_order, fetched_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                            params![id, chapter.url, chapter.name, chapter.date_upload, number, chapter.scanlator, memo, order as i64, seen],
                        )?;
                        if inserted == 1 {
                            let row = tx.last_insert_rowid();
                            // A chapter that left under another address in this answer, or that the
                            // source left out of an earlier answer, comes back as it was.
                            let back = leaving.same(&tx, row, number, &chapter.name)?
                                || came_back(&tx, id, row, number, &chapter.name, chapter.scanlator.as_deref())?
                                || leaving.behind(&tx, row, number)?;
                            if !back && !first_fetch {
                                added.push(row);
                            }
                        }
                    }
                }
            }
            // What the source no longer lists goes, unless it is on disk. What was read of it is
            // remembered, for a source that leaves chapters out of one answer and not the next.
            for gone in known.values() {
                remember_left(&tx, id, *gone, now)?;
                tx.execute("DELETE FROM chapters WHERE id = ?1 AND download_path IS NULL", [gone])?;
            }
            if !known.is_empty() {
                place_kept(&tx, id, &known.values().copied().collect::<Vec<_>>())?;
            }
        }
        tx.execute("UPDATE manga SET chapters_at = ?2 WHERE id = ?1", params![id, now])?;
    }
    tx.commit()?;
    Ok(added)
}

/// What a look at a title's source brought.
#[derive(Default, Debug, PartialEq)]
pub struct Found {
    /// The chapters to tell of.
    pub news: Vec<i64>,
    /// The uploads to save, for a title whose new chapters are downloaded.
    pub save: Vec<i64>,
}

/// Sorts out the uploads just `added` to a title. With one upload per chapter, one of a chapter
/// that was here already is no news, and is saved only when the title's order of groups puts it
/// before the one that was. Which ones are no news is kept with them for the list of updates.
fn news(conn: &Connection, id: i64, added: Vec<i64>) -> Result<Found> {
    if added.is_empty() {
        return Ok(Found::default());
    }
    let head = head_of(conn, id)?;
    let groups = groups_of(conn, head)?;
    let listed = preferred(conn, head, &groups)?;
    let is_new = |c: &&ChapterView| added.contains(&c.id);
    let known: HashSet<usize> = listed.iter().filter(|c| !is_new(c)).map(|c| c.chapter).collect();
    let again: Vec<i64> = listed.iter().filter(is_new).filter(|c| c.duplicate || known.contains(&c.chapter)).map(|c| c.id).collect();
    conn.execute(&format!("UPDATE chapters SET again = 1 WHERE id IN ({})", id_list(&again)), [])?;
    if !groups.one {
        return Ok(Found { news: added.clone(), save: added });
    }
    let news: Vec<i64> = added.iter().copied().filter(|id| !again.contains(id)).collect();
    if groups.order.is_empty() {
        return Ok(Found { save: news.clone(), news });
    }
    let hidden: HashSet<i64> = listed.iter().filter(|c| c.duplicate).map(|c| c.id).collect();
    Ok(Found { news, save: added.into_iter().filter(|id| !hidden.contains(id)).collect() })
}

/// Puts the chapters a source no longer lists, kept because they are on disk, back among the
/// ones it does: each before the first with a lower number, as the list goes from the newest
/// down. One without a number stays where it was. Left alone they would keep the place they
/// had when they were last listed, and move up the list with every new chapter.
fn place_kept(tx: &Connection, manga: i64, kept: &[i64]) -> Result<()> {
    let mut stmt = tx.prepare("SELECT id, chapter_number, source_order FROM chapters WHERE manga_id = ?1 ORDER BY source_order, id")?;
    let rows = stmt.query_map([manga], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<Vec<(i64, f64, i64)>>>()?;
    let (mut left, mut order): (Vec<_>, Vec<_>) = rows.into_iter().partition(|(id, ..)| kept.contains(id));
    if left.is_empty() {
        return Ok(());
    }
    left.sort_by(|a, b| b.1.total_cmp(&a.1));
    for chapter in left {
        let at = match chapter.1 >= 0.0 {
            true => order.iter().position(|(_, number, _)| (0.0..chapter.1).contains(number)).unwrap_or(order.len()),
            false => (chapter.2.max(0) as usize).min(order.len()),
        };
        order.insert(at, chapter);
    }
    let mut place = tx.prepare("UPDATE chapters SET source_order = ?2 WHERE id = ?1 AND source_order != ?2")?;
    for (at, (chapter, ..)) in order.iter().enumerate() {
        place.execute([*chapter, at as i64])?;
    }
    Ok(())
}

/// How long a title shown while browsing, and nothing more, is kept: 90 days.
const UNSEEN_KEPT_FOR: i64 = 90 * 24 * 3600;

/// Deletes the titles that were only ever shown: every title a source lists while browsing
/// is stored, and nothing else ever removed one. A title goes when it is not in the library,
/// was not shown or opened for 90 days, and holds nothing of the reader's: no chapter read,
/// begun, bookmarked or on disk, no history, notes, categories, tracker links, edits, reader
/// settings or merges. Its chapters go with it. Then SQLite is let tidy its statistics, and
/// the file is packed when more than a quarter of it is empty. Answers how many titles went.
pub(crate) fn prune(conn: &mut Connection, now: i64) -> Result<usize> {
    let gone = conn.execute(
        "DELETE FROM manga WHERE in_library = 0 AND COALESCE(seen_at, details_at, chapters_at, 0) < ?1
             AND locked IS NULL AND reader_mode IS NULL AND reader_fit IS NULL AND reader_prefs IS NULL AND scanlators IS NULL
             AND auto_download = 0 AND merged_into IS NULL AND barred = 0 AND note IS NULL AND rating IS NULL
             AND NOT EXISTS (SELECT 1 FROM manga other WHERE other.merged_into = manga.id)
             AND NOT EXISTS (SELECT 1 FROM chapters c WHERE c.manga_id = manga.id
                 AND (c.read OR c.last_page_read > 0 OR c.bookmark OR c.download_path IS NOT NULL
                      OR EXISTS (SELECT 1 FROM page_marks p WHERE p.chapter_id = c.id)))
             AND NOT EXISTS (SELECT 1 FROM history h WHERE h.manga_id = manga.id)
             AND NOT EXISTS (SELECT 1 FROM manga_categories mc WHERE mc.manga_id = manga.id)
             AND NOT EXISTS (SELECT 1 FROM tracks t WHERE t.manga_id = manga.id)",
        [now - UNSEEN_KEPT_FOR],
    )?;
    conn.execute_batch("PRAGMA optimize;")?;
    let (pages, free): (i64, i64) = (conn.query_row("PRAGMA page_count", [], |r| r.get(0))?, conn.query_row("PRAGMA freelist_count", [], |r| r.get(0))?);
    if free > 1000 && free * 4 > pages {
        conn.execute_batch("VACUUM;")?;
    }
    Ok(gone)
}

/// How long a chapter a source stopped listing is remembered: 90 days.
const LEFT_KEPT_FOR: i64 = 90 * 24 * 3600;

/// A chapter's place among the chapters a source stopped listing: its number to the
/// hundredth or, with none, its name; and its scanlation group.
pub(crate) fn left_key(number: f64, name: &str, scanlator: Option<&str>) -> (String, String) {
    let at = match crate::migrate::key(number, name) {
        crate::migrate::Key::Number(n) => format!("n{n}"),
        crate::migrate::Key::Name(name) => format!("s{name}"),
    };
    (at, scanlator.unwrap_or("").trim().to_lowercase())
}

/// Notes what was read of a chapter about to be deleted because its source no longer lists it.
/// A chapter kept on disk is not deleted, so not noted.
fn remember_left(tx: &Connection, manga: i64, chapter: i64, now: i64) -> Result<()> {
    type Row = (f64, String, Option<String>, i64, i64, i64, Option<i64>, i64);
    let row: Option<Row> = tx
        .query_row(
            "SELECT chapter_number, name, scanlator, read, last_page_read, bookmark, read_at, fetched_at
             FROM chapters WHERE id = ?1 AND download_path IS NULL",
            [chapter],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
        )
        .optional()?;
    let Some((number, name, scanlator, read, page, bookmark, read_at, fetched_at)) = row else { return Ok(()) };
    let (at, grp) = left_key(number, &name, scanlator.as_deref());
    tx.execute(
        "INSERT INTO chapters_left (manga_id, at, grp, read, last_page_read, bookmark, read_at, fetched_at, left_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![manga, at, grp, read, page, bookmark, read_at, fetched_at, now],
    )?;
    Ok(())
}

/// Gives a chapter just added what was read of it when its source listed it before, and
/// answers whether it had been listed: a chapter that comes back is not news.
fn came_back(tx: &Connection, manga: i64, chapter: i64, number: f64, name: &str, scanlator: Option<&str>) -> Result<bool> {
    let (at, grp) = left_key(number, name, scanlator);
    let found: Option<(i64, i64, i64, i64, Option<i64>, i64)> = tx
        .query_row(
            "SELECT rowid, read, last_page_read, bookmark, read_at, fetched_at FROM chapters_left
             WHERE manga_id = ?1 AND at = ?2 AND grp = ?3 ORDER BY left_at DESC LIMIT 1",
            params![manga, at, grp],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((memory, read, page, bookmark, read_at, fetched_at)) = found else { return Ok(false) };
    tx.execute(
        "UPDATE chapters SET read = ?2, last_page_read = ?3, bookmark = ?4, read_at = ?5, fetched_at = ?6 WHERE id = ?1",
        params![chapter, read, page, bookmark, read_at, fetched_at],
    )?;
    tx.execute("DELETE FROM chapters_left WHERE rowid = ?1", [memory])?;
    Ok(true)
}

/// What was read of one chapter, or of several uploads of it, that leaves in an answer.
#[derive(Default)]
struct Kept {
    read: bool,
    page: i64,
    bookmark: bool,
    read_at: Option<i64>,
    fetched_at: Option<i64>,
}

/// The chapters that leave in one answer and could not be matched one to one with a chapter
/// that arrives (`readdressed`): when the group's name changed, or a number is listed twice.
/// A chapter arriving with the same number (or, with none, name) takes what was read of them,
/// and is not news. When the source moved the title (`swapped`), a chapter arriving with a
/// number at or below the highest that left is not news either, and one at or below the
/// highest read is read, as when a title moves to another source (`migrate`).
struct Leaving {
    by_key: HashMap<crate::migrate::Key, Kept>,
    swapped: bool,
    /// The highest number that left, and the highest that was read: hundredths, as `Key`.
    last: Option<i64>,
    furthest: Option<i64>,
    /// The earliest any of them was first seen.
    first_seen: Option<i64>,
}

impl Leaving {
    fn of(tx: &Connection, known: &HashMap<String, i64>, chapters: &[WireChapter], swapped: bool) -> Result<Self> {
        use crate::migrate::{key, Key};
        let mut leaving = Leaving { by_key: HashMap::new(), swapped, last: None, furthest: None, first_seen: None };
        let listed: HashSet<&str> = chapters.iter().map(|c| c.url.as_str()).collect();
        let mut stmt = tx.prepare("SELECT chapter_number, name, read, last_page_read, bookmark, read_at, fetched_at FROM chapters WHERE id = ?1")?;
        for (_, id) in known.iter().filter(|(url, _)| !listed.contains(url.as_str())) {
            type Row = (f64, String, bool, i64, bool, Option<i64>, i64);
            let row: Option<Row> = stmt.query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))).optional()?;
            let Some((number, name, read, page, bookmark, read_at, fetched_at)) = row else { continue };
            let at = key(number, &name);
            if let Key::Number(n) = at {
                leaving.last = leaving.last.max(Some(n));
                if read {
                    leaving.furthest = leaving.furthest.max(Some(n));
                }
            }
            leaving.first_seen = Some(leaving.first_seen.map_or(fetched_at, |seen| seen.min(fetched_at)));
            let kept = leaving.by_key.entry(at).or_default();
            kept.read |= read;
            kept.page = kept.page.max(page);
            kept.bookmark |= bookmark;
            kept.read_at = kept.read_at.max(read_at);
            kept.fetched_at = Some(kept.fetched_at.map_or(fetched_at, |seen| seen.min(fetched_at)));
        }
        Ok(leaving)
    }

    /// Gives a chapter just added what was read of the chapters with its number that left.
    fn same(&self, tx: &Connection, chapter: i64, number: f64, name: &str) -> Result<bool> {
        let Some(kept) = self.by_key.get(&crate::migrate::key(number, name)) else { return Ok(false) };
        tx.execute(
            "UPDATE chapters SET read = ?2, last_page_read = ?3, bookmark = ?4, read_at = ?5, fetched_at = COALESCE(?6, fetched_at) WHERE id = ?1",
            params![chapter, kept.read, if kept.read { 0 } else { kept.page }, kept.bookmark, kept.read_at, kept.fetched_at],
        )?;
        Ok(true)
    }

    /// After a move, a chapter just added that comes before the last one that left was
    /// listed before under another number: not news, and read when reading had gone past it.
    fn behind(&self, tx: &Connection, chapter: i64, number: f64) -> Result<bool> {
        let (Some(last), Some(first_seen)) = (self.last, self.first_seen) else { return Ok(false) };
        let crate::migrate::Key::Number(n) = crate::migrate::key(number, "") else { return Ok(false) };
        if !self.swapped || n > last {
            return Ok(false);
        }
        let read = self.furthest.is_some_and(|furthest| n <= furthest);
        tx.execute("UPDATE chapters SET read = read OR ?2, fetched_at = MIN(fetched_at, ?3) WHERE id = ?1", params![chapter, read, first_seen])?;
        Ok(true)
    }
}

/// Chapters a source now lists under new addresses, matched to the rows they had under the
/// old ones: new address, row. A site that is redesigned, or uploads its chapters again,
/// changes every address; without this each old chapter not on disk was deleted, with its
/// read mark, page, bookmark, history and saved pages, and came back as new and unread,
/// sending word of the whole back catalog.
///
/// A chapter that left and one that arrived in the same answer are the same when their
/// numbers agree to the hundredth (or, with no number, their names), as when a title moves
/// to another source (`migrate::key`), and their scanlation groups agree. Then, among those
/// still unmatched, when their numbers agree whatever the group: a new site or extension
/// often names the group otherwise, or not at all. Only one-to-one matches count: when two
/// chapters that left, or two that arrived, share what is compared, none of them is matched
/// here, and `Leaving` carries what was read of them instead.
fn readdressed(tx: &Connection, manga: i64, known: &HashMap<String, i64>, chapters: &[WireChapter]) -> Result<Vec<(String, i64)>> {
    use crate::migrate::{key, Key};
    use std::collections::hash_map::Entry;
    fn one(map: &mut HashMap<(Key, String), Option<usize>>, at: (Key, String), value: usize) {
        match map.entry(at) {
            Entry::Occupied(mut taken) => *taken.get_mut() = None,
            Entry::Vacant(free) => drop(free.insert(Some(value))),
        }
    }
    let group = |name: Option<&str>| name.unwrap_or("").trim().to_lowercase();
    let listed: HashSet<&str> = chapters.iter().map(|c| c.url.as_str()).collect();

    // Number, name, group, and the address or the row.
    let arriving: Vec<(f64, &str, String, &str)> = chapters
        .iter()
        .filter(|c| !c.url.is_empty() && !known.contains_key(&c.url))
        .map(|c| {
            let number = if c.chapter_number >= 0.0 { c.chapter_number } else { number_from_name(&c.name) };
            (number, c.name.as_str(), group(c.scanlator.as_deref()), c.url.as_str())
        })
        .collect();
    if arriving.is_empty() {
        return Ok(Vec::new());
    }
    let mut leaving: Vec<(f64, String, String, i64)> = Vec::new();
    let mut stmt = tx.prepare("SELECT url, id, chapter_number, name, scanlator FROM chapters WHERE manga_id = ?1")?;
    let rows =
        stmt.query_map([manga], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, f64>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?)))?;
    for row in rows {
        let (url, id, number, name, scanlator) = row?;
        if !listed.contains(url.as_str()) {
            leaving.push((number, name, group(scanlator.as_deref()), id));
        }
    }

    let (mut came, mut went) = (vec![false; arriving.len()], vec![false; leaving.len()]);
    let mut matched = Vec::new();
    for by_group in [true, false] {
        let at = |number: f64, name: &str, grp: &str| (key(number, name), if by_group { grp.to_owned() } else { String::new() });
        let (mut arrive, mut leave) = (HashMap::new(), HashMap::new());
        for (i, (number, name, grp, _)) in arriving.iter().enumerate().filter(|(i, _)| !came[*i]) {
            one(&mut arrive, at(*number, name, grp), i);
        }
        for (i, (number, name, grp, _)) in leaving.iter().enumerate().filter(|(i, _)| !went[*i]) {
            one(&mut leave, at(*number, name, grp), i);
        }
        for (at, a) in arrive {
            if let (Some(a), Some(Some(l))) = (a, leave.get(&at)) {
                (came[a], went[*l]) = (true, true);
                matched.push((arriving[a].3.to_owned(), leaving[*l].3));
            }
        }
    }
    Ok(matched)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        conn
    }

    fn manga(url: &str, title: &str) -> WireManga {
        serde_json::from_value(json!({ "url": url, "title": title, "thumbnailUrl": "https://example.org/c.jpg" })).unwrap()
    }

    fn chapter(url: &str, name: &str, date_upload: i64) -> WireChapter {
        serde_json::from_value(json!({ "url": url, "name": name, "dateUpload": date_upload })).unwrap()
    }

    #[test]
    fn listing_makes_and_keeps_titles() {
        let mut conn = database();
        let cards = save_listing(&mut conn, 7, &[manga("/a", "Alpha"), manga("/b", "Beta"), manga("/a", "Alpha"), manga("", "No key")]).unwrap();
        assert_eq!(cards.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["Alpha", "Beta"]);
        assert!(cards[0].cover.as_deref().unwrap().starts_with(&format!("api/manga/{}/cover?v=", cards[0].id)));

        // Once opened, a title keeps its name whatever a list calls it, and stays one row.
        apply_update(&mut conn, cards[0].id, &manga("/a", "Alpha: The Full Name"), &[], true, false).unwrap();
        conn.execute("UPDATE manga SET in_library = 1 WHERE id = ?1", [cards[0].id]).unwrap();
        let again = save_listing(&mut conn, 7, &[manga("/a", "ALPHA")]).unwrap();
        assert_eq!((again[0].id, again[0].title.as_str(), again[0].in_library), (cards[0].id, "Alpha: The Full Name", true));
        assert_eq!(save_listing(&mut conn, 8, &[manga("/a", "Other source")]).unwrap()[0].title, "Other source");
    }

    #[test]
    fn chapters_follow_the_source() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let day = 86_400_000;

        let first = [chapter("/a/2", "Chapter 2", 2 * day), chapter("/a/1", "Vol.1 Ch. 1.5 - Start", day)];
        assert!(apply_update(&mut conn, id, &manga("/a", "Alpha"), &first, true, true).unwrap().is_empty(), "a first fetch is not news");
        let title = read_title(&conn, id).unwrap();
        assert!(title.initialized);
        assert_eq!(
            title.chapters.iter().map(|c| (c.name.as_str(), c.number, c.fetched_at)).collect::<Vec<_>>(),
            [("Chapter 2", 2.0, 2 * 86_400), ("Vol.1 Ch. 1.5 - Start", 1.5, 86_400)]
        );

        // Reading state survives a refresh; a new chapter is reported; a dropped one goes.
        conn.execute("UPDATE chapters SET read = 1 WHERE manga_id = ?1 AND url = '/a/2'", [id]).unwrap();
        let second = [chapter("/a/3", "Chapter 3", 3 * day), chapter("/a/2", "Chapter 2 (v2)", 0)];
        let added = apply_update(&mut conn, id, &manga("/a", "Alpha"), &second, false, true).unwrap();
        let title = read_title(&conn, id).unwrap();
        assert_eq!(title.chapters.iter().map(|c| (c.name.as_str(), c.read)).collect::<Vec<_>>(), [("Chapter 3", false), ("Chapter 2 (v2)", true)]);
        assert_eq!(added, [title.chapters[0].id]);
        assert_eq!(title.chapters[1].date_upload, 2 * day, "an unknown date does not erase a known one");

        // An empty list is the source failing. A downloaded chapter is never dropped.
        assert!(apply_update(&mut conn, id, &manga("/a", "Alpha"), &[], false, true).is_err());
        assert_eq!(read_title(&conn, id).unwrap().chapters.len(), 2);
        conn.execute("UPDATE chapters SET download_path = 'x.cbz' WHERE manga_id = ?1 AND url = '/a/2'", [id]).unwrap();
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &[chapter("/a/4", "Chapter 4", 0)], false, true).unwrap();
        let names: Vec<String> = read_title(&conn, id).unwrap().chapters.into_iter().map(|c| c.name).collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"Chapter 2 (v2)".to_owned()) && names.contains(&"Chapter 4".to_owned()));
    }

    #[test]
    fn new_addresses_keep_what_was_read() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let old = [chapter("/old/3", "Chapter 3", 0), chapter("/old/2", "Chapter 2", 0), chapter("/old/1", "Chapter 1", 0), chapter("/old/x", "Extra", 0)];
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &old, false, true).unwrap();
        conn.execute("UPDATE chapters SET read = 1, read_at = 5, bookmark = 1 WHERE manga_id = ?1 AND url = '/old/1'", [id]).unwrap();
        conn.execute("UPDATE chapters SET last_page_read = 7 WHERE manga_id = ?1 AND url = '/old/2'", [id]).unwrap();
        let ids: Vec<i64> = read_title(&conn, id).unwrap().chapters.iter().map(|c| c.id).collect();

        // The site moved every chapter; one more came out; the extra is gone for good.
        let new = [chapter("/new/4", "Chapter 4", 0), chapter("/new/3", "Ch. 3", 0), chapter("/new/2", "Chapter 2", 0), chapter("/new/1", "Chapter 1", 0)];
        let added = apply_update(&mut conn, id, &manga("/a", "Alpha"), &new, false, true).unwrap();
        let title = read_title(&conn, id).unwrap();
        assert_eq!(title.chapters.len(), 4);
        assert_eq!(added, [title.chapters[0].id], "only chapter 4 is news");
        let at = |url: &str| -> (i64, bool, bool, i64, i64) {
            conn.query_row("SELECT id, read, bookmark, last_page_read, COALESCE(read_at, 0) FROM chapters WHERE manga_id = ?1 AND url = ?2", params![id, url], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
        };
        let (one, read, bookmark, _, read_at) = at("/new/1");
        assert!(read && bookmark, "read mark and bookmark come along");
        assert_eq!(read_at, 5);
        assert!(ids.contains(&one), "the same row, so history and saved pages stay");
        assert_eq!(at("/new/2").3, 7);

        // Two arrivals with one number match no row, but take what was read of the chapter
        // that left with it, and are not news.
        conn.execute("UPDATE chapters SET read = 1 WHERE manga_id = ?1 AND url = '/new/4'", [id]).unwrap();
        let twice = [
            chapter("/z/4a", "Chapter 4", 0),
            chapter("/z/4b", "Chapter 4", 0),
            chapter("/new/3", "Ch. 3", 0),
            chapter("/new/2", "Chapter 2", 0),
            chapter("/new/1", "Chapter 1", 0),
        ];
        let added = apply_update(&mut conn, id, &manga("/a", "Alpha"), &twice, false, true).unwrap();
        assert!(added.is_empty(), "chapter 4 was seen before");
        let read: i64 = conn.query_row("SELECT COUNT(*) FROM chapters WHERE manga_id = ?1 AND url LIKE '/z/4_' AND read", [id], |r| r.get(0)).unwrap();
        assert_eq!(read, 2, "both uploads are read");
    }

    fn grouped(url: &str, name: &str, group: Option<&str>) -> WireChapter {
        serde_json::from_value(json!({ "url": url, "name": name, "scanlator": group })).unwrap()
    }

    #[test]
    fn a_source_that_renames_its_groups_keeps_what_was_read() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let old = [
            grouped("/old/3", "Chapter 3", Some("Team A")),
            grouped("/old/2", "Chapter 2", Some("Team A")),
            grouped("/old/1", "Chapter 1", Some("Team A")),
            grouped("/old/1b", "Chapter 1", Some("Team B")),
        ];
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &old, false, true).unwrap();
        conn.execute("UPDATE chapters SET read = 1, read_at = 5 WHERE manga_id = ?1 AND url IN ('/old/1', '/old/2')", [id]).unwrap();
        let ids: Vec<i64> = read_title(&conn, id).unwrap().chapters.iter().map(|c| c.id).collect();

        // A new extension lists every chapter at a new address, with no group.
        let new =
            [grouped("/new/4", "Chapter 4", None), grouped("/new/3", "Chapter 3", None), grouped("/new/2", "Chapter 2", None), grouped("/new/1", "Chapter 1", None)];
        let added = apply_update(&mut conn, id, &manga("/a", "Alpha"), &new, false, true).unwrap();
        let title = read_title(&conn, id).unwrap();
        assert_eq!(added, [title.chapters[0].id], "only chapter 4 is news");
        let read: Vec<(&str, bool)> = title.chapters.iter().map(|c| (c.name.as_str(), c.read)).collect();
        assert_eq!(read, [("Chapter 4", false), ("Chapter 3", false), ("Chapter 2", true), ("Chapter 1", true)]);
        assert!(ids.contains(&title.chapters[2].id), "chapter 2 keeps its row, whatever its group is called");
        assert!(!ids.contains(&title.chapters[3].id), "chapter 1 was uploaded twice, so no row is its own");
    }

    #[test]
    fn a_source_that_renumbers_keeps_the_place_reached() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let old = [chapter("/old/3", "Chapter 3", 0), chapter("/old/2", "Chapter 2", 0), chapter("/old/1", "Chapter 1", 0)];
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &old, false, true).unwrap();
        conn.execute("UPDATE chapters SET read = 1 WHERE manga_id = ?1 AND url IN ('/old/1', '/old/2')", [id]).unwrap();

        // The source moved the title and numbers it otherwise: nothing matches by number.
        let new = [chapter("/new/4", "Chapter 4", 0), chapter("/new/25", "Chapter 2.5", 0), chapter("/new/15", "Chapter 1.5", 0)];
        let added = apply_update(&mut conn, id, &manga("/a", "Alpha"), &new, false, true).unwrap();
        let title = read_title(&conn, id).unwrap();
        assert_eq!(added, [title.chapters[0].id], "only what comes after the last chapter is news");
        let read: Vec<(&str, bool)> = title.chapters.iter().map(|c| (c.name.as_str(), c.read)).collect();
        assert_eq!(read, [("Chapter 4", false), ("Chapter 2.5", false), ("Chapter 1.5", true)]);

        // A source that only drops one chapter and adds one is not a move.
        let next = [chapter("/new/5", "Chapter 5", 0), chapter("/new/4", "Chapter 4", 0), chapter("/new/25", "Chapter 2.5", 0), chapter("/new/x", "Chapter 0.5", 0)];
        let added = apply_update(&mut conn, id, &manga("/a", "Alpha"), &next, false, true).unwrap();
        assert_eq!(added.len(), 2);
    }

    #[test]
    fn titles_only_ever_shown_are_let_go() {
        let mut conn = database();
        let listed = [manga("/plain", "Plain"), manga("/read", "Read"), manga("/kept", "Kept"), manga("/fresh", "Fresh"), manga("/noted", "Noted")];
        let ids: Vec<i64> = save_listing(&mut conn, 7, &listed).unwrap().iter().map(|c| c.id).collect();
        let long_ago = now() - UNSEEN_KEPT_FOR - 10;
        conn.execute("UPDATE manga SET seen_at = ?1 WHERE url != '/fresh'", [long_ago]).unwrap();
        for id in [ids[1], ids[4]] {
            apply_update(&mut conn, id, &manga("/x", "X"), &[chapter("/c1", "Chapter 1", 0)], false, true).unwrap();
        }
        conn.execute("UPDATE chapters SET last_page_read = 3 WHERE manga_id = ?1", [ids[1]]).unwrap();
        conn.execute("INSERT INTO page_marks (chapter_id, page, created_at) SELECT id, 0, 1 FROM chapters WHERE manga_id = ?1", [ids[4]]).unwrap();
        conn.execute("UPDATE manga SET in_library = 1 WHERE id = ?1", [ids[2]]).unwrap();
        // The chapters' fetch counts as a look: put it back in the past too.
        conn.execute("UPDATE manga SET seen_at = ?1, chapters_at = ?1 WHERE url != '/fresh'", [long_ago]).unwrap();

        assert_eq!(prune(&mut conn, now()).unwrap(), 1, "only the plain one goes");
        let left: Vec<String> = conn.prepare("SELECT url FROM manga ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(left, ["/read", "/kept", "/fresh", "/noted"]);
        assert_eq!(prune(&mut conn, now()).unwrap(), 0);
    }

    #[test]
    fn an_answer_without_chapters_is_a_failure() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        assert!(apply_update(&mut conn, id, &manga("/a", "Alpha"), &[], true, true).is_ok(), "a title that never had any may have none");
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &[chapter("/1", "Chapter 1", 0)], true, true).unwrap();
        conn.execute("UPDATE manga SET chapters_at = 5", []).unwrap();

        let answer = apply_update(&mut conn, id, &manga("/a", "Alpha"), &[], true, true);
        assert_eq!(answer.unwrap_err().code, "no_chapters");
        assert_eq!(read_title(&conn, id).unwrap().chapters.len(), 1, "what was there stays");
        let at: i64 = conn.query_row("SELECT chapters_at FROM manga", [], |r| r.get(0)).unwrap();
        assert_eq!(at, 5, "the chapters were not seen again");
        assert!(apply_update(&mut conn, id, &manga("/a", "Alpha"), &[], true, false).is_ok(), "chapters were not asked for");
    }

    #[test]
    fn chapters_left_out_of_one_answer_come_back_as_they_were() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let all = [chapter("/3", "Chapter 3", 0), chapter("/2", "Chapter 2", 0), chapter("/1", "Chapter 1", 0)];
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &all, false, true).unwrap();
        conn.execute("UPDATE chapters SET read = 1, read_at = 5, bookmark = 1 WHERE url = '/1'", []).unwrap();
        conn.execute("UPDATE chapters SET last_page_read = 4, fetched_at = 9 WHERE url = '/2'", []).unwrap();

        // One answer leaves chapters 1 and 2 out: they go, and are remembered.
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &all[..1], false, true).unwrap();
        assert_eq!(read_title(&conn, id).unwrap().chapters.len(), 1);
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM chapters_left WHERE manga_id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(left, 2);

        // The next lists them again, with one that is new: only that one is news.
        let more = [chapter("/4", "Chapter 4", 0), chapter("/3", "Chapter 3", 0), chapter("/2", "Chapter 2", 0), chapter("/1", "Chapter 1", 0)];
        let added = apply_update(&mut conn, id, &manga("/a", "Alpha"), &more, false, true).unwrap();
        let title = read_title(&conn, id).unwrap();
        assert_eq!(added, [title.chapters[0].id], "only chapter 4 is news");
        let at = |url: &str| -> (bool, bool, i64, i64, i64) {
            conn.query_row("SELECT read, bookmark, last_page_read, COALESCE(read_at, 0), fetched_at FROM chapters WHERE url = ?1", [url], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
        };
        assert!(at("/1").0 && at("/1").1, "read mark and bookmark are back");
        assert_eq!(at("/1").3, 5);
        assert_eq!((at("/2").2, at("/2").4), (4, 9), "the page reached and the first-seen time too");
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM chapters_left", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "each memory is used once");

        // Memories older than 90 days are let go.
        conn.execute("INSERT INTO chapters_left VALUES (?1, 'n500', '', 1, 0, 0, NULL, 0, 0)", [id]).unwrap();
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &more, false, true).unwrap();
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM chapters_left", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn chapters_missing_and_removed_are_told_of() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        conn.execute("UPDATE manga SET in_library = 1 WHERE id = ?1", [id]).unwrap();
        let all: Vec<WireChapter> = (1..=6).rev().map(|n| chapter(&format!("/{n}"), &format!("Chapter {n}"), 0)).collect();
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &all, false, true).unwrap();
        let title = read_title(&conn, id).unwrap();
        assert!(title.gaps.is_empty() && title.removed.is_none());

        // The source takes 3 and 4 down.
        let fewer: Vec<WireChapter> = all.iter().filter(|c| c.url != "/3" && c.url != "/4").cloned().collect();
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &fewer, false, true).unwrap();
        let title = read_title(&conn, id).unwrap();
        assert_eq!(title.gaps, [Gap { from: 3, to: 4, hidden: false }]);
        let removed = title.removed.unwrap();
        assert_eq!((removed.count, removed.numbers), (2, vec![3.0, 4.0]));
        let two = title.chapters.iter().find(|c| c.number == 2.0).unwrap().id;
        assert_eq!(read_reader(&conn, two, None).unwrap().skipped, Some(Gap { from: 3, to: 4, hidden: false }), "the reader says so before going on");
        let one = title.chapters.iter().find(|c| c.number == 1.0).unwrap().id;
        assert_eq!(read_reader(&conn, one, None).unwrap().skipped, None);

        // Said not to be missing, and the note put away.
        gaps::hide(&conn, id, 3, 4, true).unwrap();
        conn.execute("UPDATE manga SET removed_seen = ?2 WHERE id = ?1", params![id, now()]).unwrap();
        let title = read_title(&conn, id).unwrap();
        assert!(title.gaps[0].hidden && title.removed.is_none());
        assert_eq!(read_reader(&conn, two, None).unwrap().skipped, None);
        gaps::hide(&conn, id, 3, 4, false).unwrap();
        conn.execute("UPDATE manga SET removed_seen = 0", []).unwrap();

        // Another source with those chapters is merged in: nothing is missing any more.
        let other = save_listing(&mut conn, 8, &[manga("/b", "Alpha")]).unwrap()[0].id;
        apply_update(&mut conn, other, &manga("/b", "Alpha"), &all, false, true).unwrap();
        merge(&mut conn, id, other).unwrap();
        let title = read_title(&conn, id).unwrap();
        assert!(title.gaps.is_empty() && title.removed.is_none());
    }

    #[test]
    fn reader_stays_with_the_group() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let up = |url: &str, number: f64, group: &str| -> WireChapter {
            serde_json::from_value(json!({ "url": url, "name": format!("Chapter {number}"), "scanlator": group })).unwrap()
        };
        // Newest first, two groups taking turns, and B without chapter 3.
        let list =
            [up("/4a", 4.0, "A"), up("/4b", 4.0, "B"), up("/3a", 3.0, "A"), up("/2a", 2.0, "A"), up("/2b", 2.0, "B"), up("/1b", 1.0, "B"), up("/1a", 1.0, "A")];
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &list, true, true).unwrap();
        let by_url = |url: &str| -> i64 { conn.query_row("SELECT id FROM chapters WHERE url = ?1", [url], |r| r.get(0)).unwrap() };
        let ends = |url: &str, group: Option<&str>| {
            let reader = read_reader(&conn, by_url(url), group.map(str::to_owned)).unwrap();
            (reader.prev, reader.next)
        };

        assert_eq!(ends("/1b", None), (None, Some(by_url("/2b"))), "the next chapter is B's, not A's upload of the same one");
        assert_eq!(ends("/1a", None), (None, Some(by_url("/2a"))));
        assert_eq!(ends("/2b", None), (Some(by_url("/1b")), Some(by_url("/3a"))), "B has no chapter 3: A's fills in");
        assert_eq!(ends("/3a", None), (Some(by_url("/2a")), Some(by_url("/4a"))));
        assert_eq!(ends("/3a", Some("B")), (Some(by_url("/2b")), Some(by_url("/4b"))), "after filling in, back to the group read before");
        assert_eq!(ends("/3a", Some("Nobody")).1, Some(by_url("/4a")), "a group the title does not have is not followed");
        assert_eq!(ends("/4b", None), (Some(by_url("/3a")), None));
        let ahead = read_reader(&conn, by_url("/1b"), None).unwrap().ahead;
        assert_eq!(ahead, [by_url("/2b"), by_url("/3a"), by_url("/4b")], "downloading ahead follows B, with A's chapter 3 filling in");

        // With one upload per chapter, an upload the title hides is still followed by its own group.
        conn.execute("UPDATE manga SET dedupe = 1, scanlators = '[\"A\"]' WHERE id = ?1", [id]).unwrap();
        assert_eq!(ends("/1b", None).1, Some(by_url("/2b")));
        assert_eq!(ends("/1a", None).1, Some(by_url("/2a")));
    }

    #[test]
    fn reader_fills_a_gap_with_the_best_group() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let up = |url: &str, number: f64, group: &str| -> WireChapter {
            serde_json::from_value(json!({ "url": url, "name": format!("Chapter {number}"), "scanlator": group })).unwrap()
        };
        // A has 1-3, then 6 and 7. B has 4 and 5, C only 4 (listed first), D only 5.
        let list = [
            up("/7a", 7.0, "A"),
            up("/6a", 6.0, "A"),
            up("/5b", 5.0, "B"),
            up("/5d", 5.0, "D"),
            up("/4c", 4.0, "C"),
            up("/4b", 4.0, "B"),
            up("/3a", 3.0, "A"),
            up("/2a", 2.0, "A"),
            up("/1a", 1.0, "A"),
        ];
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &list, true, true).unwrap();
        let by_url = |url: &str| -> i64 { conn.query_row("SELECT id FROM chapters WHERE url = ?1", [url], |r| r.get(0)).unwrap() };
        let ends = |url: &str, group: Option<&str>| {
            let reader = read_reader(&conn, by_url(url), group.map(str::to_owned)).unwrap();
            (reader.prev, reader.next, reader.group)
        };

        assert_eq!(ends("/3a", None).1, Some(by_url("/4b")), "B goes on through 4 and 5; C stops after 4");
        assert_eq!(ends("/4b", Some("A")), (Some(by_url("/3a")), Some(by_url("/5b")), "A".into()), "B fills in again, A is still followed");
        assert_eq!(ends("/5b", Some("A")).1, Some(by_url("/6a")), "and A is back for 6");
        assert_eq!(ends("/4b", None).1, Some(by_url("/5b")), "opened by itself, B's chapter is followed by B's");
        assert_eq!(ends("/4c", Some("A")).1, Some(by_url("/5b")), "a tie goes to the list's order");
        conn.execute("UPDATE manga SET scanlators = '[\"D\"]' WHERE id = ?1", [id]).unwrap();
        assert_eq!(ends("/4c", Some("A")).1, Some(by_url("/5d")), "before all of that comes the title's order of groups");
        assert_eq!(ends("/2a", None).1, Some(by_url("/3a")), "which moves nobody off the group being read");
        conn.execute("UPDATE manga SET scanlators = '[\"C\",\"B\"]' WHERE id = ?1", [id]).unwrap();
        assert_eq!(ends("/3a", None).1, Some(by_url("/4c")), "C was put first, though B goes on longer");

        // Only the group's own chapters: from 3 straight on to 6, and back.
        conn.execute("UPDATE manga SET group_only = 1 WHERE id = ?1", [id]).unwrap();
        assert_eq!(ends("/3a", None), (Some(by_url("/2a")), Some(by_url("/6a")), "A".into()));
        assert_eq!(ends("/6a", None).0, Some(by_url("/3a")));
        assert_eq!(ends("/4c", None), (None, None, "C".into()), "C has no other chapter");
        assert!(read_title(&conn, id).unwrap().group_only);
    }

    /// A title whose chapters are given newest first as `(url, number, group)`.
    fn uploads(conn: &mut Connection, source: i64, list: &[(&str, f64, &str)]) -> i64 {
        let id = save_listing(conn, source, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let list: Vec<WireChapter> = list
            .iter()
            .map(|(url, number, group)| serde_json::from_value(json!({ "url": url, "name": format!("Chapter {number}"), "scanlator": group })).unwrap())
            .collect();
        apply_update(conn, id, &manga("/a", "Alpha"), &list, true, true).unwrap();
        id
    }

    /// Opens a chapter in the reader at `at`, and reads it to its end with `read`.
    fn opens(conn: &Connection, url: &str, at: i64, read: bool) {
        let id: i64 = conn.query_row("SELECT id FROM chapters WHERE url = ?1", [url], |r| r.get(0)).unwrap();
        save_place(conn, id, 0, read.then_some(true)).unwrap();
        conn.execute("UPDATE history SET read_at = ?2 WHERE chapter_id = ?1", [id, at]).unwrap();
    }

    /// Where Resume goes: the chapter's address, and the group followed.
    fn resumes(conn: &Connection, id: i64) -> (Option<String>, Option<String>) {
        let title = read_title(conn, id).unwrap();
        let next = title.reading.next(&title.chapters).map(|c| c.id);
        let url = next.map(|id| conn.query_row("SELECT url FROM chapters WHERE id = ?1", [id], |r| r.get(0)).unwrap());
        (url, title.reading.group)
    }

    #[test]
    fn resume_stays_with_the_group() {
        let mut conn = database();
        // Three groups, A listed last of chapter 2 and first of the others. A has no chapter 4.
        let list = [
            ("/5a", 5.0, "A"),
            ("/5b", 5.0, "B"),
            ("/4b", 4.0, "B"),
            ("/4c", 4.0, "C"),
            ("/3a", 3.0, "A"),
            ("/3b", 3.0, "B"),
            ("/3c", 3.0, "C"),
            ("/2c", 2.0, "C"),
            ("/2b", 2.0, "B"),
            ("/2a", 2.0, "A"),
            ("/1a", 1.0, "A"),
        ];
        let id = uploads(&mut conn, 7, &list);
        let at = |url: &str, group: &str| (Some(url.to_owned()), Some(group.to_owned()));
        assert_eq!(resumes(&conn, id), (Some("/1a".into()), None), "nothing read: from the start");

        opens(&conn, "/2a", 10, false);
        assert_eq!(resumes(&conn, id), at("/2a", "A"), "the chapter open is unfinished");
        opens(&conn, "/2a", 10, true);
        assert_eq!(resumes(&conn, id), at("/3a", "A"), "not chapter 2 again from B or C, nor chapter 3 from C");
        opens(&conn, "/3a", 20, true);
        assert_eq!(resumes(&conn, id), at("/4b", "A"), "B fills in, as in the reader");
        opens(&conn, "/4b", 30, false);
        assert_eq!(resumes(&conn, id), at("/4b", "A"), "and A is still followed while it is read");
        opens(&conn, "/4b", 30, true);
        assert_eq!(resumes(&conn, id), at("/5a", "A"), "then back to A");
        opens(&conn, "/5a", 40, true);
        assert_eq!(resumes(&conn, id), at("/1a", "A"), "at the end, what was passed over");
        opens(&conn, "/1a", 50, true);
        assert_eq!(resumes(&conn, id), (None, Some("A".into())), "every chapter is read, though not every upload");
    }

    #[test]
    fn resume_goes_over_to_a_group_picked() {
        let mut conn = database();
        let list = [("/4a", 4.0, "A"), ("/4b", 4.0, "B"), ("/3b", 3.0, "B"), ("/2a", 2.0, "A"), ("/2b", 2.0, "B"), ("/1a", 1.0, "A"), ("/1b", 1.0, "B")];
        let id = uploads(&mut conn, 7, &list);
        opens(&conn, "/1a", 10, true);
        opens(&conn, "/2b", 20, true);
        assert_eq!(resumes(&conn, id), (Some("/3b".into()), Some("B".into())), "A had chapter 2 as well, so B was picked");
        opens(&conn, "/3b", 30, true);
        assert_eq!(resumes(&conn, id).0, Some("/4b".into()));

        // With A alone, chapter 3 is passed over.
        conn.execute("DELETE FROM history", []).unwrap();
        conn.execute("UPDATE chapters SET read = 0", []).unwrap();
        conn.execute("UPDATE manga SET group_only = 1 WHERE id = ?1", [id]).unwrap();
        opens(&conn, "/2a", 40, true);
        assert_eq!(resumes(&conn, id).0, Some("/4a".into()));
    }

    #[test]
    fn resume_without_a_chapter_opened() {
        let mut conn = database();
        let list = [("/3b", 3.0, "B"), ("/3a", 3.0, "A"), ("/2b", 2.0, "B"), ("/2a", 2.0, "A"), ("/1a", 1.0, "A"), ("/1b", 1.0, "B")];
        let id = uploads(&mut conn, 7, &list);
        conn.execute("UPDATE manga SET scanlators = '[\"B\"]' WHERE id = ?1", [id]).unwrap();
        assert_eq!(resumes(&conn, id).0, Some("/1b".into()), "the group wanted first");
        // Marked read by hand, or on the source the title was moved from.
        conn.execute("UPDATE chapters SET read = 1 WHERE url IN ('/1a', '/2a')", []).unwrap();
        assert_eq!(resumes(&conn, id), (Some("/3a".into()), Some("A".into())), "the group of the furthest one read");
        conn.execute("UPDATE chapters SET read = 0 WHERE url = '/1a'", []).unwrap();
        assert_eq!(resumes(&conn, id).0, Some("/1a".into()), "the oldest left");
    }

    #[test]
    fn resume_goes_through_merged_titles() {
        let mut conn = database();
        let head = uploads(&mut conn, 7, &[("/3", 3.0, ""), ("/1", 1.0, "")]);
        let other = uploads(&mut conn, 8, &[("/x3", 3.0, ""), ("/x2", 2.0, ""), ("/x1", 1.0, "")]);
        merge(&mut conn, head, other).unwrap();
        opens(&conn, "/1", 10, true);
        assert_eq!(resumes(&conn, head).0, Some("/x2".into()), "the other source has the chapter this one lacks");
        opens(&conn, "/x2", 20, true);
        assert_eq!(resumes(&conn, head).0, Some("/x3".into()), "from the source read last");
        opens(&conn, "/x3", 30, true);
        assert_eq!(resumes(&conn, head).0, None);
    }

    #[test]
    fn reader_neighbors() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let list = [chapter("/3", "Three", 0), chapter("/2", "Two", 0), chapter("/1", "One", 0)];
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &list, true, true).unwrap();
        let ids: Vec<i64> = read_title(&conn, id).unwrap().chapters.iter().map(|c| c.id).collect();

        let middle = read_reader(&conn, ids[1], None).unwrap();
        assert_eq!((middle.prev, middle.next), (Some(ids[2]), Some(ids[0])), "reading goes from the bottom of the list up");
        assert_eq!(read_reader(&conn, ids[0], None).unwrap().next, None);
        assert_eq!(read_reader(&conn, ids[2], None).unwrap().prev, None);
        assert!(read_reader(&conn, 999, None).is_err());
    }

    #[test]
    fn kinds() {
        for (genre, source, lang, kind) in [
            (Some("Action, Manhwa"), Some("Example"), Some("en"), "manhwa"),
            (Some("Drama, Long Strip"), None, None, "manhwa"),
            (Some("Manhua, Comedy"), Some("Some Toons"), Some("en"), "manhua"),
            (Some("Comic"), None, Some("en"), "comic"),
            (Some("Manga, Romance"), Some("Some Toons"), Some("ko"), "manga"),
            (Some("Action"), Some("Some Toons"), Some("en"), "manhwa"),
            (Some("Action, Comical"), Some("Example"), Some("en"), "manga"),
            (None, Some("Example"), Some("ko"), "manhwa"),
            (None, Some("Example"), Some("zh-Hans"), "manhua"),
            (None, None, None, "manga"),
        ] {
            assert_eq!(kind_of(genre, source, lang), kind, "{genre:?} {source:?} {lang:?}");
        }
    }

    #[test]
    fn a_title_keeps_its_reader_settings() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &[chapter("/1", "One", 0)], true, true).unwrap();
        let chapter = read_title(&conn, id).unwrap().chapters[0].id;
        let plain = read_reader(&conn, chapter, None).unwrap();
        assert_eq!((plain.kind, plain.reader_prefs), ("manga", None));

        let kept = stored_prefs(Some(json!({ "contrast": 120 }))).unwrap();
        conn.execute("UPDATE manga SET genre = 'Action, Webtoon', reader_prefs = ?2 WHERE id = ?1", params![id, kept]).unwrap();
        let view = read_reader(&conn, chapter, None).unwrap();
        assert_eq!((view.kind, view.reader_prefs), ("manhwa", Some(json!({ "contrast": 120 }))));

        assert_eq!(stored_prefs(Some(json!({}))).unwrap(), None, "nothing kept is stored as nothing");
        assert_eq!(stored_prefs(None).unwrap(), None);
        assert!(stored_prefs(Some(json!([1]))).is_err());
        assert!(stored_prefs(Some(json!({ "tint": "x".repeat(MAX_READER_PREFS) }))).is_err());
    }

    #[test]
    fn a_title_tells_its_rhythm_and_its_bookmarks() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let list = [chapter("/3", "Three", 21 * DAY_MS), chapter("/2", "Two", 14 * DAY_MS), chapter("/1", "One", 7 * DAY_MS)];
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &list, true, true).unwrap();
        conn.execute("UPDATE chapters SET bookmark = 1 WHERE manga_id = ?1 AND url = '/2'", [id]).unwrap();
        let title = read_title(&conn, id).unwrap();
        assert_eq!(title.release_days, Some(7));
        assert_eq!(title.chapters.iter().map(|c| c.bookmark).collect::<Vec<_>>(), [false, true, false]);
        assert!(read_reader(&conn, title.chapters[1].id, None).unwrap().chapter.bookmark);
        assert_eq!(among(&Some(Vec::new())), None, "no chapter named is no chapter changed");
        assert_eq!(among(&None).as_deref(), Some(""));
    }

    #[test]
    fn rhythms() {
        assert_eq!(rhythm(vec![10, 3, 17, 17, 24]), Some((7, 24)));
        assert_eq!(rhythm(vec![1, 2]), None, "two days say too little");
        assert_eq!(rhythm(vec![5, 5, 5, 5]), None, "what came out together is one day");
        assert_eq!(rhythm(vec![0, 7, 14, 60, 67, 74]), Some((7, 74)), "one long break does not sway it");
        assert_eq!(rhythm(vec![0, 400, 800]), Some((MAX_RELEASE_DAYS, 800)));
        assert_eq!(rhythm((0..40).collect()), Some((1, 39)));
    }

    #[test]
    fn numbers_from_names() {
        for (name, number) in [
            ("Chapter 12", 12.0),
            ("Vol.2 Ch. 10.5 - Rain", 10.5),
            ("Episode 7", 7.0),
            ("#33 The End", 33.0),
            ("Volume 3 - 41 A Title", 41.0),
            ("Season 2 14", 14.0),
            ("104.", 104.0),
            ("Oneshot", -1.0),
        ] {
            assert_eq!(number_from_name(name), number, "{name}");
        }
    }

    #[test]
    fn links() {
        assert_eq!(web_url(None, Some("https://example.org/".into()), "/t/1").as_deref(), Some("https://example.org/t/1"));
        assert_eq!(web_url(None, None, "https://example.org/t/1").as_deref(), Some("https://example.org/t/1"));
        assert_eq!(web_url(None, Some("javascript:alert(1)".into()), "/t/1"), None);
        assert_eq!(web_url(None, Some("https://example.org".into()), "opaque-key"), None);
        assert_eq!(web_url(Some("https://example.org/title/9".into()), None, "opaque-key").as_deref(), Some("https://example.org/title/9"), "the source's own wins");
        assert_eq!(web_url(Some("javascript:alert(1)".into()), None, "opaque-key"), None);
        assert_eq!(cover_url(3, Some("")), None);
    }

    #[test]
    fn volumes_from_names() {
        for (name, volume) in
            [("Vol.2 Ch. 10", Some(2.0)), ("Volume 3 - 41 A Title", Some(3.0)), ("vol 4 chapter 1", Some(4.0)), ("Chapter 9", None), ("Volatile 2", None)]
        {
            assert_eq!(volume_from_name(name), volume, "{name}");
        }
    }

    #[test]
    fn genres_named_twice_are_listed_once() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let mut source = manga("/a", "Alpha");
        // A source may name a genre twice, as a genre and again as a tag.
        source.genre = Some("Action, Magic, Drama, , Magic,Comedy, Drama".into());
        apply_update(&mut conn, id, &source, &[], true, false).unwrap();
        assert_eq!(read_title(&conn, id).unwrap().genres, ["Action", "Magic", "Drama", "Comedy"]);
    }

    #[test]
    fn edits_hold_against_the_source() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &[], true, false).unwrap();
        let edit = Edit {
            title: Some(" Alpha, Mine ".into()),
            author: Some(String::new()),
            genres: Some(vec!["Action".into(), " ".into(), "Drama".into()]),
            ..Edit::default()
        };
        assert_eq!(edit_details(&mut conn, id, &edit).unwrap(), 1);
        assert_eq!(edit_details(&mut conn, 999, &edit).unwrap(), 0);
        assert!(edit_details(&mut conn, id, &Edit { title: Some("  ".into()), ..Edit::default() }).is_err(), "a name cannot be cleared");
        assert!(edit_details(&mut conn, id, &Edit::default()).is_err());

        let mut source = manga("/a", "Alpha (source)");
        source.author = Some("Someone".into());
        source.description = Some("From the source".into());
        apply_update(&mut conn, id, &source, &[], true, false).unwrap();
        save_listing(&mut conn, 7, &[manga("/a", "ALPHA")]).unwrap();
        let title = read_title(&conn, id).unwrap();
        assert_eq!((title.title.as_str(), title.author.as_deref(), title.description.as_deref()), ("Alpha, Mine", None, Some("From the source")));
        assert_eq!(title.genres, ["Action", "Drama"]);
        assert_eq!(title.locked, ["title", "author", "genre"]);

        conn.execute("UPDATE manga SET thumbnail_url = 'custom:abc', locked = ?2 WHERE id = ?1", params![id, with_locks(&conn, id, &["cover"]).unwrap()]).unwrap();
        apply_update(&mut conn, id, &source, &[], true, false).unwrap();
        save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap();
        let thumbnail: String = conn.query_row("SELECT thumbnail_url FROM manga WHERE id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(thumbnail, "custom:abc", "a cover set by hand stays");
    }

    #[test]
    fn merged_titles_read_as_one() {
        let mut conn = database();
        let cards = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap();
        let (head, other) = (cards[0].id, save_listing(&mut conn, 8, &[manga("/b", "Alpha")]).unwrap()[0].id);
        apply_update(&mut conn, head, &manga("/a", "Alpha"), &[chapter("/a/2", "Chapter 2", 0), chapter("/a/1", "Chapter 1", 0)], true, true).unwrap();
        apply_update(&mut conn, other, &manga("/b", "Alpha"), &[chapter("/b/3", "Chapter 3", 0), chapter("/b/2", "Chapter 2", 0)], true, true).unwrap();
        conn.execute("UPDATE manga SET in_library = 1 WHERE id IN (?1, ?2)", [head, other]).unwrap();
        assert_eq!(namesakes(&conn, head).unwrap().iter().map(|n| n.id).collect::<Vec<_>>(), [other]);

        merge(&mut conn, head, other).unwrap();
        assert!(merge(&mut conn, other, head).is_err(), "a title is not merged into itself, by any way round");
        let title = read_title(&conn, head).unwrap();
        assert_eq!(title.members.iter().map(|m| m.id).collect::<Vec<_>>(), [head, other]);
        let listed = |conn: &Connection| read_title(conn, head).unwrap().chapters.iter().map(|c| (c.number, c.manga_id, c.duplicate)).collect::<Vec<_>>();
        assert_eq!(listed(&conn), [(3.0, other, false), (2.0, head, false), (2.0, other, false), (1.0, head, false)]);
        assert_eq!(read_title(&conn, other).unwrap().merged_into, Some(head));
        let in_library: bool = conn.query_row("SELECT in_library FROM manga WHERE id = ?1", [other], |r| r.get(0)).unwrap();
        assert!(!in_library, "a merged title is no longer in the library on its own");

        // One upload per chapter: the first source's.
        conn.execute("UPDATE manga SET dedupe = 1 WHERE id = ?1", [head]).unwrap();
        assert_eq!(listed(&conn), [(3.0, other, false), (2.0, head, false), (2.0, other, true), (1.0, head, false)]);
        let duplicate = read_title(&conn, head).unwrap().chapters[2].id;
        let reader = read_reader(&conn, duplicate, None).unwrap();
        assert_eq!((reader.manga_id, reader.chapters.len()), (head, 3), "an open duplicate stands in for the upload that shows");
        assert!(reader.chapters.iter().any(|c| c.id == duplicate));
        let first = read_title(&conn, head).unwrap().chapters[3].id;
        let reader = read_reader(&conn, first, None).unwrap();
        assert_eq!(reader.chapters.len(), 3, "otherwise reading passes over it");
        assert_eq!(reader.next, Some(read_title(&conn, head).unwrap().chapters[1].id));

        // Reading one upload to its end marks the other read when asked to.
        settings::set(&conn, MARK_DUPLICATES, &json!(true)).unwrap();
        let twin = read_title(&conn, head).unwrap().chapters[1].id;
        conn.execute("UPDATE chapters SET read = 1 WHERE id = ?1", [twin]).unwrap();
        read_duplicates(&conn, twin).unwrap();
        assert!(read_title(&conn, head).unwrap().chapters[2].read);

        conn.execute("UPDATE manga SET merged_into = NULL WHERE id = ?1", [other]).unwrap();
        assert_eq!(read_title(&conn, head).unwrap().chapters.len(), 2);
    }

    #[test]
    fn groups_in_order() {
        let mut list: Vec<ChapterView> = [(1.0, "A"), (1.0, "B"), (2.0, "B"), (-1.0, "C")]
            .iter()
            .enumerate()
            .map(|(id, (number, group))| ChapterView {
                id: id as i64,
                name: format!("Ch {number}"),
                number: *number,
                scanlator: Some((*group).into()),
                date_upload: 0,
                fetched_at: 0,
                read: false,
                last_page_read: 0,
                page_count: None,
                downloaded: false,
                bookmark: false,
                manga_id: 1,
                ..Default::default()
            })
            .collect();
        tell_apart(&mut list);
        prefer(&mut list, &[1], &["B".into()], None);
        assert_eq!(list.iter().map(|c| c.duplicate).collect::<Vec<_>>(), [true, false, false, false]);
        prefer(&mut list, &[1], &[], None);
        assert_eq!(list.iter().map(|c| c.duplicate).collect::<Vec<_>>(), [true, false, false, false], "no order: the group with the most uploads");
        prefer(&mut list, &[1], &[], Some("A"));
        assert_eq!(list.iter().map(|c| c.duplicate).collect::<Vec<_>>(), [false, true, false, false], "before that, the group being read");
        list[0].downloaded = true;
        prefer(&mut list, &[1], &[], Some("B"));
        assert!(!list[0].duplicate, "what is saved already shows");
        list[1].read = true;
        prefer(&mut list, &[1], &["A".into()], Some("A"));
        assert!(!list[1].duplicate, "a chapter read in one upload is read");
    }

    #[test]
    fn uploads_of_one_chapter() {
        // Newest first: `(title, group, number, name)`, and the chapters they are told to be of.
        let of = |list: &[(i64, &'static str, f64, &'static str)]| {
            apart(&list.iter().map(|&(manga, group, number, name)| Upload { manga, group, number, name }).collect::<Vec<_>>())
        };
        assert_eq!(of(&[(1, "A", 2.0, "Ch 2"), (1, "B", 2.0, "Two"), (1, "A", 1.0, "Ch 1")]), [1, 1, 2]);
        assert_eq!(of(&[(1, "", 1.0, "Ch 1"), (2, "", 1.0, "Ch 1")]), [1, 1], "two sources, one chapter");
        assert_eq!(of(&[(1, "A", -1.0, "Extra "), (1, "B", -1.0, "extra"), (1, "A", -1.0, "Notes")]), [1, 1, 2]);
        // The numbers start over: nobody's second chapter 1 is an upload of the first.
        assert_eq!(of(&[(1, "", 1.0, "S2 Ch 1"), (1, "", 1.0, "Ch 1")]), [0, 1]);
        assert_eq!(of(&[(1, "A", 1.0, "S2 1"), (1, "B", 1.0, "S2 1"), (1, "A", 1.0, "1"), (1, "B", 1.0, "1")]), [1, 1, 3, 3]);
        assert_eq!(of(&[(1, "B", 1.0, "Vol.2 Ch.1"), (1, "A", 1.0, "Vol.1 Ch.1")]), [0, 1]);
        assert_eq!(of(&[(1, "B", 1.0, "Vol.1 Ch.1"), (1, "A", 1.0, "Ch.1")]), [1, 1], "one that names no volume is not of another");
    }

    #[test]
    fn a_title_shows_one_upload_per_chapter() {
        let mut conn = database();
        let id = uploads(&mut conn, 7, &[("/3c", 3.0, "C"), ("/3a", 3.0, "A"), ("/2b", 2.0, "B"), ("/2a", 2.0, "A"), ("/1a", 1.0, "A"), ("/1b", 1.0, "B")]);
        let shown = |conn: &Connection| -> Vec<String> {
            let title = read_title(conn, id).unwrap();
            let kept = title.chapters.iter().filter(|c| !c.duplicate).map(|c| c.id);
            kept.map(|id| conn.query_row("SELECT url FROM chapters WHERE id = ?1", [id], |r| r.get(0)).unwrap()).collect()
        };
        assert_eq!(shown(&conn).len(), 6, "every upload, until one per chapter is asked for");
        conn.execute("UPDATE manga SET dedupe = 1", []).unwrap();
        assert_eq!(shown(&conn), ["/3a", "/2a", "/1a"], "A has the most: the list stays with A");
        opens(&conn, "/1b", 10, true);
        assert_eq!(shown(&conn), ["/3a", "/2b", "/1b"], "what was read shows, and B's from there on");
        assert_eq!(resumes(&conn, id).0.as_deref(), Some("/2b"));
        // The reader's list names each chapter once, in the uploads reading goes through.
        let open: i64 = conn.query_row("SELECT id FROM chapters WHERE url = '/2a'", [], |r| r.get(0)).unwrap();
        let reader = read_reader(&conn, open, None).unwrap();
        assert_eq!(reader.chapters.len(), 3);
        assert!([Some(open), reader.prev, reader.next].iter().flatten().all(|id| reader.chapters.iter().any(|c| c.id == *id)));
        conn.execute("UPDATE manga SET scanlators = '[\"C\",\"B\",\"A\"]' WHERE id = ?1", [id]).unwrap();
        assert_eq!(shown(&conn), ["/3c", "/2b", "/1b"], "the order kept comes before both");
    }

    #[test]
    fn another_upload_is_no_news() {
        let mut conn = database();
        let up = |url: &str, number: f64, group: &str| -> WireChapter {
            serde_json::from_value(json!({ "url": url, "name": format!("Chapter {number}"), "scanlator": group })).unwrap()
        };
        let id = uploads(&mut conn, 7, &[("/1a", 1.0, "A")]);
        conn.execute("UPDATE manga SET dedupe = 1", []).unwrap();
        let mut list = vec![up("/1a", 1.0, "A")];
        let mut look = |conn: &mut Connection, more: &[WireChapter]| {
            list.splice(0..0, more.iter().map(|c| up(&c.url, number_from_name(&c.name), c.scanlator.as_deref().unwrap())));
            let added = apply_update(conn, id, &manga("/a", "Alpha"), &list, false, true).unwrap();
            let found = news(conn, id, added).unwrap();
            let named = |ids: Vec<i64>| -> Vec<String> {
                let url = |id| conn.query_row("SELECT url FROM chapters WHERE id = ?1", [id], |r| r.get(0)).unwrap();
                ids.into_iter().map(url).collect()
            };
            (named(found.news), named(found.save))
        };
        assert_eq!(look(&mut conn, &[up("/2b", 2.0, "B"), up("/2a", 2.0, "A")]), (vec!["/2a".into()], vec!["/2a".into()]), "two at once are one chapter");
        assert_eq!(look(&mut conn, &[up("/1b", 1.0, "B")]), (vec![], vec![]), "chapter 1 was here");
        // The group wanted first comes later: not told of twice, but it is what the title shows.
        assert_eq!(look(&mut conn, &[up("/3b", 3.0, "B")]).0, ["/3b"]);
        conn.execute("UPDATE manga SET scanlators = '[\"A\",\"B\"]' WHERE id = ?1", [id]).unwrap();
        assert_eq!(look(&mut conn, &[up("/3a", 3.0, "A")]), (vec![], vec!["/3a".into()]));
        opens(&conn, "/3b", 10, true);
        assert_eq!(look(&mut conn, &[up("/3c", 3.0, "C")]), (vec![], vec![]), "read already");
        conn.execute("UPDATE manga SET dedupe = 0 WHERE id = ?1", [id]).unwrap();
        assert_eq!(look(&mut conn, &[up("/2c", 2.0, "C")]), (vec!["/2c".into()], vec!["/2c".into()]), "every upload is told of when all show");
    }

    #[test]
    fn pages_keep_notes() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &[chapter("/1", "One", 0)], true, true).unwrap();
        let chapter = read_title(&conn, id).unwrap().chapters[0].id;
        conn.execute("INSERT INTO page_marks (chapter_id, page, note, created_at) VALUES (?1, 4, 'the map', 10)", [chapter]).unwrap();
        let marks = read_reader(&conn, chapter, None).unwrap().marks;
        assert_eq!(marks, [PageMark { chapter_id: chapter, chapter_name: "One".into(), page: 4, note: "the map".into(), created_at: 10 }]);
        assert_eq!(plain_name("Solo Leveling!"), plain_name("solo  leveling"));
    }

    #[test]
    fn streamed_pages_move_the_place_on() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &[chapter("/1", "One", 0)], true, true).unwrap();
        let chapter = read_title(&conn, id).unwrap().chapters[0].id;
        let place = |conn: &Connection| read_title(conn, id).unwrap().chapters.iter().map(|c| (c.last_page_read, c.read)).next().unwrap();
        conn.execute("UPDATE chapters SET page_count = 5 WHERE id = ?1", [chapter]).unwrap();

        assert!(!streamed_page(&conn, chapter, 2).unwrap());
        assert_eq!(place(&conn), (2, false));
        assert!(!streamed_page(&conn, chapter, 1).unwrap(), "going back leaves the place");
        assert_eq!(place(&conn), (2, false));
        assert!(streamed_page(&conn, chapter, 4).unwrap(), "the last page finishes it");
        assert_eq!(place(&conn), (4, true));
        conn.execute("UPDATE chapters SET read = 1, last_page_read = 0 WHERE id = ?1", [chapter]).unwrap();
        assert!(!streamed_page(&conn, chapter, 3).unwrap());
        assert_eq!(place(&conn), (0, true), "a chapter read already is left alone");

        conn.execute("UPDATE chapters SET read = 0 WHERE id = ?1", [chapter]).unwrap();
        settings::set(&conn, OPDS_PROGRESS, &json!(false)).unwrap();
        assert!(!streamed_page(&conn, chapter, 4).unwrap());
        assert_eq!(place(&conn), (0, false), "nothing moves with the option off");
    }

    #[test]
    fn chapters_only_on_disk_keep_their_place_in_the_list() {
        let mut conn = database();
        let id = save_listing(&mut conn, 7, &[manga("/a", "Alpha")]).unwrap()[0].id;
        let list = |numbers: &[i64]| numbers.iter().map(|n| chapter(&format!("/a/{n}"), &format!("Chapter {n}"), 0)).collect::<Vec<_>>();
        apply_update(&mut conn, id, &manga("/a", "Alpha"), &list(&[4, 3, 2, 1]), false, true).unwrap();
        conn.execute("UPDATE chapters SET download_path = 'x.cbz' WHERE url IN ('/a/2', '/a/4')", []).unwrap();
        // The source drops 2 and 4, and goes on listing new ones on top.
        for listed in [&[5, 3, 1][..], &[6, 5, 3, 1], &[7, 6, 5, 3, 1]] {
            apply_update(&mut conn, id, &manga("/a", "Alpha"), &list(listed), false, true).unwrap();
        }
        let numbers: Vec<f64> = read_title(&conn, id).unwrap().chapters.iter().map(|c| c.number).collect();
        assert_eq!(numbers, [7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0]);
    }

    #[test]
    fn tracker_links_go_to_the_title_that_is_followed() {
        let mut conn = database();
        let ids: Vec<i64> = save_listing(&mut conn, 7, &[manga("/a", "Alpha"), manga("/b", "Alpha, elsewhere")]).unwrap().iter().map(|card| card.id).collect();
        let link = |conn: &Connection, manga: i64, tracker: i64, media: i64| {
            conn.execute("INSERT INTO tracks (manga_id, tracker, media_id) VALUES (?1, ?2, ?3)", [manga, tracker, media]).unwrap();
        };
        link(&conn, ids[0], 2, 10);
        link(&conn, ids[1], 2, 20);
        link(&conn, ids[1], 3, 30);
        merge(&mut conn, ids[0], ids[1]).unwrap();
        let mut stmt = conn.prepare("SELECT manga_id, tracker, media_id FROM tracks ORDER BY manga_id, tracker").unwrap();
        let left = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<rusqlite::Result<Vec<(i64, i64, i64)>>>().unwrap();
        assert_eq!(left, [(ids[0], 2, 10), (ids[0], 3, 30), (ids[1], 2, 20)], "the title's own link stands, and the other is not lost");
    }

    #[test]
    fn a_source_names_no_cover_of_mangos_own() {
        let mut conn = database();
        let mut bad = manga("/a", "Alpha");
        bad.thumbnail_url = Some("custom:../../mango.db".into());
        let id = save_listing(&mut conn, 7, &[bad.clone()]).unwrap()[0].id;
        apply_update(&mut conn, id, &bad, &[], true, false).unwrap();
        let cover: Option<String> = conn.query_row("SELECT thumbnail_url FROM manga WHERE id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(cover, None);
    }
}
