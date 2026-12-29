//! Library updates: ask each library title's source for new chapters, on a schedule
//! or on request. Sources run side by side, a few at a time; within one source the
//! titles go one after another with a pause, so no source is hammered. One failing
//! title or source never stops the rest.
//!
//! Asked to, a run leaves out the titles no chapter is expected of yet: a weekly series
//! is asked around its day, not twice every day. See `expected`.

use crate::{
    db::{now, Db},
    downloads::Downloads,
    error::{AppError, Result},
    library::FOLLOWED,
    notify::Notifier,
    problems::{self, Problem, UNCHECKED},
    settings,
    titles::{cover_url, id_list, rhythm, Found, Titles, MAX_RELEASE_DAYS},
    trackers::{self, Trackers},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex as StdMutex},
    time::Duration,
};
use tokio::{sync::Semaphore, task::JoinSet};

pub const HOURS: &str = "updates.hours";
pub const SKIP_COMPLETED: &str = "updates.skipCompleted";
pub const SKIP_UNREAD: &str = "updates.skipUnread";
/// Leave out the titles with chapters of which not one was opened yet.
pub const SKIP_UNSTARTED: &str = "updates.skipUnstarted";
/// Category ids. Set and not empty: only titles in one of these are updated.
pub const ONLY: &str = "updates.categories";
/// Category ids whose titles are never updated.
pub const NEVER: &str = "updates.excluded";
/// Leave out the titles no chapter is expected of yet.
pub const SMART: &str = "updates.smart";
const LAST_RUN: &str = "updates.lastRun";

const DEFAULT_HOURS: i64 = 12;
/// Failures in a row after which a source's other titles wait for the next run.
const FAILURES_BEFORE_SKIP: usize = 3;
const SOURCES_AT_ONCE: usize = 4;
const BETWEEN_TITLES: Duration = Duration::from_secs(1);
/// How far back the "new chapters" count for the menu looks.
const FRESH_SECS: i64 = 7 * 86_400;
const DAY: i64 = 86_400;
/// How many days before and after the one a chapter is expected on a title is asked.
const GRACE: i64 = 1;
/// After this many expected days with nothing new, a title is asked half as often.
const PATIENCE: i64 = 10;

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub running: bool,
    /// The run was stopped before it got through every title.
    pub stopped: bool,
    pub done: usize,
    pub total: usize,
    /// Titles this run left out because no chapter is expected of them yet.
    pub waiting: usize,
    /// New chapters found by this run.
    pub found: usize,
    pub failed: usize,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateItem {
    pub chapter_id: i64,
    pub chapter_name: String,
    pub fetched_at: i64,
    pub read: bool,
    pub downloaded: bool,
    pub manga_id: i64,
    pub title: String,
    pub cover: Option<String>,
    pub source_name: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateError {
    pub manga_id: i64,
    pub title: String,
    pub error: String,
    pub at: i64,
}

#[derive(Serialize)]
pub struct UpdatesView {
    pub items: Vec<UpdateItem>,
    /// Given back as `?after=`, brings the ones after these. None at the end.
    pub next: Option<String>,
    pub errors: Vec<UpdateError>,
    /// The same by source, with the titles whose extension is not installed.
    pub problems: Vec<Problem>,
    /// Unread chapters found in the last week, for the menu.
    pub fresh: i64,
    pub status: Status,
}

#[derive(Clone)]
pub struct Updates {
    db: Db,
    titles: Titles,
    downloads: Downloads,
    notifier: Notifier,
    trackers: Trackers,
    status: Arc<StdMutex<Status>>,
    /// The chapters the run going on has found so far.
    found: Arc<StdMutex<Vec<i64>>>,
    /// Set to stop the run going on: no title is asked about after it.
    stopping: Arc<std::sync::atomic::AtomicBool>,
}

impl Updates {
    pub fn new(db: Db, titles: Titles, downloads: Downloads, notifier: Notifier, trackers: Trackers) -> Self {
        Self { db, titles, downloads, notifier, trackers, status: Arc::default(), found: Arc::default(), stopping: Arc::default() }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub async fn view(&self, ask: Ask) -> Result<UpdatesView> {
        let status = self.status();
        self.db
            .call(move |conn| {
                let (items, next) = list(conn, &ask)?;
                Ok(UpdatesView { items, next, errors: errors(conn)?, problems: problems::by_source(conn)?, fresh: fresh(conn)?, status })
            })
            .await
    }

    /// Starts a run unless one is going. Answers at once; the run carries on by itself.
    pub fn start(&self) -> Status {
        self.begin(None)
    }

    /// Asks again about the titles that could not be checked, of one source or of all.
    pub async fn retry(&self, source: Option<i64>) -> Result<Status> {
        let titles = self.db.call(move |conn| problems::of_source(conn, source)).await?;
        Ok(if titles.is_empty() { self.status() } else { self.begin(Some(titles)) })
    }

    /// Starts a run of every title, or of `only` these.
    fn begin(&self, only: Option<Vec<i64>>) -> Status {
        let before = {
            let mut status = self.status.lock().unwrap_or_else(|e| e.into_inner());
            if status.running {
                return status.clone();
            }
            std::mem::replace(&mut *status, Status { running: true, started_at: Some(now()), ..Status::default() })
        };
        self.stopping.store(false, std::sync::atomic::Ordering::Relaxed);
        let this = self.clone();
        tokio::spawn(async move { this.run(only, before).await });
        self.status()
    }

    /// Stops the run going on: the titles being asked about finish, no other is asked. What
    /// was found so far is kept and sent word of, as at the end of any run.
    pub fn stop(&self) -> Status {
        if self.status().running {
            self.stopping.store(true, std::sync::atomic::Ordering::Relaxed);
            self.note(|status| status.stopped = true);
            // Stopped by hand, it does not start again by itself.
            let db = self.db.clone();
            tokio::spawn(async move { db.call(|conn| Ok(conn.execute("UPDATE update_errors SET retry_at = NULL", [])?)).await });
        }
        self.status()
    }

    /// Starts a run whenever the owner's interval has passed, and between two of them asks
    /// again about titles that failed. Never returns.
    pub async fn schedule(self) {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let due = self
                .db
                .call(|conn| {
                    let hours = settings::get::<i64>(conn, HOURS).unwrap_or(DEFAULT_HOURS);
                    match settings::get::<i64>(conn, LAST_RUN) {
                        Some(last) => Ok(hours > 0 && now() - last >= hours * 3600),
                        // A fresh install waits one interval rather than updating at once.
                        None => settings::set(conn, LAST_RUN, &now().into()).map(|()| false),
                    }
                })
                .await
                .unwrap_or(false);
            if due {
                self.start();
                continue;
            }
            // With updates only on request, nothing is asked again by itself either.
            let again = self
                .db
                .call(|conn| if settings::get::<i64>(conn, HOURS).unwrap_or(DEFAULT_HOURS) > 0 { problems::due(conn, now()) } else { Ok(Vec::new()) })
                .await
                .unwrap_or_default();
            if !again.is_empty() {
                self.begin(Some(again));
            }
        }
    }

    fn note(&self, change: impl FnOnce(&mut Status)) {
        change(&mut self.status.lock().unwrap_or_else(|e| e.into_inner()));
    }

    /// `before` is what the run before this one came to: asking again about the titles that
    /// failed adds to it, rather than hiding what that run found.
    async fn run(&self, only: Option<Vec<i64>>, before: Status) {
        let again = only.is_some();
        let planned = self.db.call(move |conn| match only {
            Some(titles) => only_these(conn, &titles),
            None => plan(conn, now() / DAY),
        });
        let plan = match planned.await {
            Ok(plan) => plan,
            Err(e) => {
                // The run then has nothing to do; say why rather than report 0 titles without a word.
                tracing::warn!("library update: could not list the titles to update: {e}");
                Default::default()
            }
        };
        self.note(|status| {
            status.total = plan.sources.iter().map(|(_, titles)| titles.len()).sum();
            status.waiting = plan.waiting;
        });

        let gate = Arc::new(Semaphore::new(SOURCES_AT_ONCE));
        let mut sources = JoinSet::new();
        for (_, titles) in plan.sources {
            let (this, gate) = (self.clone(), gate.clone());
            sources.spawn(async move {
                let _slot = gate.acquire_owned().await;
                // A source that is down would cost its whole wait for every title: after a few
                // failures in a row, the rest of its titles are left for the next run.
                let mut failing = 0;
                for (place, (manga, auto_download)) in titles.into_iter().enumerate() {
                    if this.stopping.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    if failing >= FAILURES_BEFORE_SKIP {
                        this.skip(manga).await;
                        continue;
                    }
                    if place > 0 {
                        tokio::time::sleep(BETWEEN_TITLES).await;
                    }
                    failing = if this.one(manga, auto_download).await { failing + 1 } else { 0 };
                }
            });
        }
        while sources.join_next().await.is_some() {}

        let found = std::mem::take(&mut *self.found.lock().unwrap_or_else(|e| e.into_inner()));
        self.notifier.chapters(found).await;
        if again {
            let failed = self.db.call(|conn| problems::count(conn)).await.unwrap_or_default();
            self.note(|status| *status = Status { found: before.found + status.found, failed, ..before });
            return;
        }
        let pull = self.db.call(|conn| Ok(settings::get::<bool>(conn, trackers::PULL).unwrap_or(false))).await.unwrap_or(false);
        if pull {
            self.trackers.pull_all().await;
        }
        let _ = self.db.call(|conn| settings::set(conn, LAST_RUN, &now().into())).await;
        match self.titles.prune().await {
            Ok(0) => {}
            Ok(gone) => tracing::info!("library update: let go of {gone} titles only ever shown while browsing"),
            Err(e) => tracing::warn!("library update: could not let go of old titles: {e}"),
        }
        match self.downloads.tidy_covers().await {
            Ok(0) => {}
            Ok(gone) => tracing::info!("library update: deleted {gone} covers nothing shows any more"),
            Err(e) => tracing::warn!("library update: could not tidy the covers: {e}"),
        }
        self.note(|status| {
            status.running = false;
            status.finished_at = Some(now());
        });
        let status = self.status();
        tracing::info!("library update: {} titles, {} not due, {} new chapters, {} failed", status.total, status.waiting, status.found, status.failed);
    }

    /// Notes a title not asked about this run, because its source failed for the ones before.
    async fn skip(&self, manga: i64) {
        let error = format!("Not checked: the source failed for {FAILURES_BEFORE_SKIP} titles in a row in this update");
        let _ = self.db.call(move |conn| problems::unchecked(conn, manga, &error, now())).await;
        self.note(|status| {
            status.done += 1;
            status.failed += 1;
        });
    }

    /// Asks the source about one title. Answers whether that failed.
    async fn one(&self, manga: i64, auto_download: bool) -> bool {
        let outcome = self.titles.fetch(manga, false, true).await;
        let failed = outcome.is_err();
        let new = match outcome {
            Ok(new) => {
                let _ = self.db.call(move |conn| Ok(conn.execute("DELETE FROM update_errors WHERE manga_id = ?1", [manga])?)).await;
                // Chapters given up on while the source was down get another go.
                self.downloads.source_answered(manga).await;
                new
            }
            Err(e) => {
                let _ = self.db.call(move |conn| problems::failed(conn, manga, &e, now())).await;
                Found::default()
            }
        };
        self.found.lock().unwrap_or_else(|e| e.into_inner()).extend(&new.news);
        self.note(|status| {
            status.done += 1;
            status.found += new.news.len();
            status.failed += usize::from(failed);
        });
        if auto_download && !new.save.is_empty() {
            if let Err(e) = self.downloads.enqueue(new.save).await {
                tracing::warn!("could not queue new chapters: {e}");
            }
        }
        failed
    }
}

#[derive(Default)]
struct Plan {
    /// The titles to update, grouped by source: `(source, [(title, auto-download)])`.
    sources: Vec<(i64, Vec<(i64, bool)>)>,
    /// Titles left out because no chapter is expected of them yet.
    waiting: usize,
}

/// What a run on the day `today`, counted from the epoch, asks about.
/// Titles whose extension is not installed are left out; there is no one to ask.
fn plan(conn: &Connection, today: i64) -> Result<Plan> {
    let ids = |key: &str| settings::get::<Vec<i64>>(conn, key).unwrap_or_default().iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    // A title merged into another updates with it, and goes by that one's categories and downloads.
    let mut sql = format!(
        "SELECT m.source_id, m.id, COALESCE((SELECT auto_download FROM manga WHERE id = m.merged_into), m.auto_download), m.chapters_at
         FROM manga m JOIN sources s ON s.id = m.source_id
         WHERE {FOLLOWED}
           AND NOT (m.update_strategy = 'ONLY_FETCH_ONCE' AND EXISTS (SELECT 1 FROM chapters WHERE manga_id = m.id))"
    );
    if settings::get::<bool>(conn, SKIP_COMPLETED).unwrap_or(false) {
        sql += " AND m.status NOT IN (2, 4)";
    }
    if settings::get::<bool>(conn, SKIP_UNREAD).unwrap_or(false) {
        sql += &format!(
            " AND NOT EXISTS (SELECT 1 FROM chapters c JOIN manga h ON h.id = COALESCE(m.merged_into, m.id)
                WHERE c.manga_id = m.id AND c.read = 0 AND NOT (h.dedupe AND {READ_ELSEWHERE}))"
        );
    }
    if settings::get::<bool>(conn, SKIP_UNSTARTED).unwrap_or(false) {
        // A title with no chapters yet is asked: there is nothing to start on.
        sql += " AND (EXISTS (SELECT 1 FROM chapters WHERE manga_id = m.id AND (read = 1 OR last_page_read > 0))
                  OR NOT EXISTS (SELECT 1 FROM chapters WHERE manga_id = m.id))";
    }
    let (only, never) = (ids(ONLY), ids(NEVER));
    if !only.is_empty() {
        sql += &format!(" AND EXISTS (SELECT 1 FROM manga_categories WHERE manga_id = COALESCE(m.merged_into, m.id) AND category_id IN ({only}))");
    }
    if !never.is_empty() {
        sql += &format!(" AND NOT EXISTS (SELECT 1 FROM manga_categories WHERE manga_id = COALESCE(m.merged_into, m.id) AND category_id IN ({never}))");
    }
    // Within a source, titles that failed last time go last: a few that the source removed
    // must not use up the failures in a row that leave the rest for the next run.
    // A title only left unchecked last time is not one that failed.
    sql += &format!(" ORDER BY m.source_id, EXISTS (SELECT 1 FROM update_errors e WHERE e.manga_id = m.id AND e.kind != '{UNCHECKED}'), m.id");

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, bool>(2)?, r.get::<_, Option<i64>>(3)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let known = if settings::get::<bool>(conn, SMART).unwrap_or(false) { rhythms(conn, today)? } else { HashMap::new() };
    let mut plan = Plan::default();
    for (source, manga, auto_download, asked) in rows {
        // A title whose dates say too little is asked every time.
        if known.get(&manga).is_some_and(|&(every, latest)| !expected(every, latest, asked.map(|at| at / DAY), today)) {
            plan.waiting += 1;
            continue;
        }
        match plan.sources.last_mut() {
            Some((last, titles)) if *last == source => titles.push((manga, auto_download)),
            _ => plan.sources.push((source, vec![(manga, auto_download)])),
        }
    }
    Ok(plan)
}

/// These titles by source, whatever the options leave out: they were asked about before.
fn only_these(conn: &Connection, titles: &[i64]) -> Result<Plan> {
    let mut stmt = conn.prepare(&format!(
        "SELECT m.source_id, m.id, COALESCE((SELECT auto_download FROM manga WHERE id = m.merged_into), m.auto_download)
         FROM manga m JOIN sources s ON s.id = m.source_id LEFT JOIN update_errors e ON e.manga_id = m.id
         WHERE {FOLLOWED} AND m.id IN ({})
         ORDER BY m.source_id, e.kind IS NOT '{UNCHECKED}', m.id",
        id_list(titles)
    ))?;
    let mut plan = Plan::default();
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?)))? {
        let (source, manga, auto_download) = row?;
        match plan.sources.last_mut() {
            Some((last, titles)) if *last == source => titles.push((manga, auto_download)),
            _ => plan.sources.push((source, vec![(manga, auto_download)])),
        }
    }
    Ok(plan)
}

/// The rhythm of each library title whose chapters carry enough dates: `(days between two, day of the latest)`.
/// A date still to come is a source's mistake and is not counted.
fn rhythms(conn: &Connection, today: i64) -> Result<HashMap<i64, (i64, i64)>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT DISTINCT c.manga_id, c.date_upload / 86400000 FROM chapters c JOIN manga m ON m.id = c.manga_id
         WHERE {FOLLOWED} AND c.date_upload > 0 AND c.date_upload / 86400000 <= ?1"
    ))?;
    let mut days: HashMap<i64, Vec<i64>> = HashMap::new();
    for row in stmt.query_map([today], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
        let (manga, day) = row?;
        days.entry(manga).or_default().push(day);
    }
    Ok(days.into_iter().filter_map(|(manga, days)| Some((manga, rhythm(days)?))).collect())
}

/// Whether a title is worth asking today. It gets a chapter every `every` days and the last
/// came out on the day `latest`; `asked` is the day its source was last asked. All days are
/// counted from the epoch.
///
/// A title is asked from the day before a chapter is expected to the day after. It is also
/// asked once when such days went by unasked, so a Mango that was switched off catches up.
/// After a long silence the days it is expected on move apart, up to four weeks.
fn expected(every: i64, latest: i64, asked: Option<i64>, today: i64) -> bool {
    let Some(asked) = asked else { return true };
    let since = (today - latest).max(0);
    let mut every = every.clamp(1, MAX_RELEASE_DAYS);
    while every < MAX_RELEASE_DAYS && since / every >= PATIENCE {
        every = (every * 2).min(MAX_RELEASE_DAYS);
    }
    // How many expected days have come into reach since the latest chapter.
    let reached = (since + GRACE) / every;
    if reached == 0 {
        return false;
    }
    let opened = latest + reached * every - GRACE;
    today <= opened + 2 * GRACE || asked < opened
}

/// A chapter counts as an update when Mango first saw it after its title joined the library,
/// or after it was merged into a library title. A title `h` that shows one upload per chapter
/// counts the first upload of it that was found.
fn is_update() -> String {
    format!("{FOLLOWED} AND c.fetched_at > COALESCE(m.added_at, 0) AND NOT (h.dedupe AND c.again)")
}

/// Whether another upload of the chapter `c`, from another group or source, is read under the title `h`.
const READ_ELSEWHERE: &str = "EXISTS (SELECT 1 FROM chapters o
    WHERE o.read = 1 AND o.manga_id IN (SELECT id FROM manga WHERE id = h.id OR merged_into = h.id)
      AND c.chapter_number >= 0 AND o.chapter_number BETWEEN c.chapter_number - 0.005 AND c.chapter_number + 0.005
      AND (o.manga_id != c.manga_id OR COALESCE(o.scanlator, '') != COALESCE(c.scanlator, '')))";

/// Whether the update `c` is read, which with one upload per chapter it also is in another one.
/// That one came along or later: an older chapter of the same number is of a season before.
fn is_read() -> String {
    format!("(c.read OR (h.dedupe AND {}))", READ_ELSEWHERE.replace("WHERE o.read = 1", "WHERE o.read = 1 AND o.fetched_at >= c.fetched_at"))
}

/// Which of the updates are asked for.
#[derive(Default)]
pub struct Ask {
    /// 200 when not given.
    pub limit: Option<i64>,
    pub unread: bool,
    /// Those after this place, which the answer before named as `next`.
    pub after: Option<String>,
}

/// A place in the list: the values it is ordered by, for the last item given.
type Place = (i64, String, i64, i64);

fn place_name(place: &Place) -> String {
    URL_SAFE_NO_PAD.encode(json!(place).to_string())
}

fn place_of(name: &str) -> Result<Place> {
    let read = || serde_json::from_slice(&URL_SAFE_NO_PAD.decode(name).ok()?).ok();
    read().ok_or_else(|| AppError::bad_request("Not a place in the list: give `after` as `next` was given"))
}

/// The updates asked for, the newest first, and the place to go on from when there are more.
/// A place holds values and not a count, so chapters found meanwhile move nothing.
/// Chapters of a merged title show under the title it was merged into.
fn list(conn: &Connection, ask: &Ask) -> Result<(Vec<UpdateItem>, Option<String>)> {
    let limit = ask.limit.unwrap_or(200).clamp(1, 1000);
    let after = ask.after.as_deref().map(place_of).transpose()?;
    let (at, title, order, id) = after.clone().unwrap_or_default();
    let mut stmt = conn.prepare(&format!(
        "SELECT c.id, c.name, c.fetched_at, {}, c.download_path IS NOT NULL, h.id, h.title, h.thumbnail_url, s.name, c.source_order
         FROM chapters c JOIN manga m ON m.id = c.manga_id JOIN manga h ON h.id = COALESCE(m.merged_into, m.id)
         LEFT JOIN sources s ON s.id = m.source_id
         WHERE {}{} AND (?6 = 0 OR (c.fetched_at <= ?2 AND (c.fetched_at < ?2 OR (h.title, c.source_order, c.id) > (?3, ?4, ?5))))
         ORDER BY c.fetched_at DESC, h.title, c.source_order, c.id LIMIT ?1",
        is_read(),
        is_update(),
        if ask.unread { format!(" AND NOT {}", is_read()) } else { String::new() },
    ))?;
    // One more than asked for tells whether there are more.
    let mut items = stmt
        .query_map(params![limit + 1, at, title, order, id, after.is_some()], |r| {
            let manga_id: i64 = r.get(5)?;
            let thumbnail: Option<String> = r.get(7)?;
            let item = UpdateItem {
                chapter_id: r.get(0)?,
                chapter_name: r.get(1)?,
                fetched_at: r.get(2)?,
                read: r.get(3)?,
                downloaded: r.get(4)?,
                manga_id,
                title: r.get(6)?,
                cover: cover_url(manga_id, thumbnail.as_deref()),
                source_name: r.get(8)?,
            };
            Ok((item, r.get::<_, i64>(9)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let more = items.len() as i64 > limit;
    items.truncate(limit as usize);
    let next = items.last().filter(|_| more).map(|(item, order)| place_name(&(item.fetched_at, item.title.clone(), *order, item.chapter_id)));
    Ok((items.into_iter().map(|(item, _)| item).collect(), next))
}

/// The library titles that could not be checked.
fn errors(conn: &Connection) -> Result<Vec<UpdateError>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT e.manga_id, m.title, e.error, e.at FROM update_errors e JOIN manga m ON m.id = e.manga_id
         WHERE {FOLLOWED} ORDER BY m.title COLLATE NOCASE"
    ))?;
    let errors =
        stmt.query_map([], |r| Ok(UpdateError { manga_id: r.get(0)?, title: r.get(1)?, error: r.get(2)?, at: r.get(3)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(errors)
}

/// Unread chapters found in the last week: the number beside Updates in the menu.
pub(crate) fn fresh(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        &format!(
            "SELECT COUNT(*) FROM chapters c JOIN manga m ON m.id = c.manga_id JOIN manga h ON h.id = COALESCE(m.merged_into, m.id)
             WHERE c.fetched_at > ?1 AND {} AND NOT {}",
            is_update(),
            is_read()
        ),
        [now() - FRESH_SECS],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        conn.execute_batch(
            "INSERT INTO extensions (pkg, name, version_name, version_code, lib, content_warning, installed_at, updated_at) VALUES ('p', 'P', '1', 1, '1.6', 0, 0, 0);
             INSERT INTO sources (id, pkg, name, lang, supports_latest) VALUES (7, 'p', 'Seven', 'en', 1), (8, 'p', 'Eight', 'en', 1);
             INSERT INTO categories (id, name, position) VALUES (1, 'Reading', 0), (2, 'Paused', 1);
             INSERT INTO manga (id, source_id, url, title, in_library, added_at, status, auto_download, update_strategy) VALUES
                 (1, 7, '/1', 'Ongoing', 1, 100, 1, 1, 'ALWAYS_UPDATE'),
                 (2, 7, '/2', 'Completed', 1, 100, 2, 0, 'ALWAYS_UPDATE'),
                 (3, 8, '/3', 'Once', 1, 100, 1, 0, 'ONLY_FETCH_ONCE'),
                 (4, 8, '/4', 'Not in library', 0, NULL, 1, 0, 'ALWAYS_UPDATE'),
                 (5, 9, '/5', 'Extension gone', 1, 100, 1, 0, 'ALWAYS_UPDATE'),
                 (6, 8, '/6', 'Caught up', 1, 100, 1, 0, 'ALWAYS_UPDATE');
             INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at, read) VALUES
                 (10, 1, 'a', 'Old', 1, 50, 1), (11, 1, 'b', 'New', 0, 9999999999, 0),
                 (30, 3, 'a', 'Only', 0, 50, 1), (60, 6, 'a', 'Read', 0, 9999999999, 1);
             INSERT INTO manga_categories VALUES (1, 1), (6, 2);",
        )
        .unwrap();
        conn
    }

    /// The day the tests take place on.
    const TODAY: i64 = 20_000;

    fn planned(conn: &Connection) -> Vec<(i64, Vec<i64>)> {
        planned_on(conn, TODAY).0
    }

    fn planned_on(conn: &Connection, today: i64) -> (Vec<(i64, Vec<i64>)>, usize) {
        let plan = plan(conn, today).unwrap();
        (plan.sources.into_iter().map(|(source, titles)| (source, titles.into_iter().map(|(id, _)| id).collect())).collect(), plan.waiting)
    }

    fn set(conn: &Connection, key: &str, value: serde_json::Value) {
        settings::set(conn, key, &value).unwrap();
    }

    #[test]
    fn plan_follows_the_options() {
        let conn = database();
        assert_eq!(planned(&conn), [(7, vec![1, 2]), (8, vec![6])], "library titles with a source, grouped by it");
        assert!(plan(&conn, TODAY).unwrap().sources[0].1[0].1, "auto-download travels with the title");
        // A title that failed last time is asked last, so failing ones cannot crowd out the rest.
        conn.execute("INSERT INTO update_errors (manga_id, error, at) VALUES (1, 'gone', 1)", []).unwrap();
        assert_eq!(planned(&conn), [(7, vec![2, 1]), (8, vec![6])]);
        conn.execute("UPDATE update_errors SET kind = 'unchecked'", []).unwrap();
        assert_eq!(planned(&conn), [(7, vec![1, 2]), (8, vec![6])], "one left unchecked did not fail");
        conn.execute("DELETE FROM update_errors", []).unwrap();
        let again = only_these(&conn, &[2, 6, 4, 5]).unwrap().sources;
        assert_eq!(again, [(7, vec![(2, false)]), (8, vec![(6, false)])], "only followed titles with an extension are asked again");

        set(&conn, SKIP_COMPLETED, json!(true));
        assert_eq!(planned(&conn), [(7, vec![1]), (8, vec![6])]);
        set(&conn, SKIP_UNREAD, json!(true));
        assert_eq!(planned(&conn), [(8, vec![6])]);
        set(&conn, SKIP_UNREAD, json!(false));
        // Title 2 gets a chapter nobody opened; titles 1 and 6 have one read.
        conn.execute("INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at, read) VALUES (20, 2, 'a', 'Unopened', 0, 50, 0)", []).unwrap();
        set(&conn, SKIP_COMPLETED, json!(false));
        set(&conn, SKIP_UNSTARTED, json!(true));
        assert_eq!(planned(&conn), [(7, vec![1]), (8, vec![6])], "title 1 was started, title 2 never was");
        conn.execute("UPDATE chapters SET last_page_read = 3 WHERE id = 20", []).unwrap();
        assert_eq!(planned(&conn), [(7, vec![1, 2]), (8, vec![6])], "a page turned is a start");
        set(&conn, SKIP_UNSTARTED, json!(false));
        set(&conn, SKIP_COMPLETED, json!(true));
        set(&conn, ONLY, json!([1]));
        assert_eq!(planned(&conn), [(7, vec![1])]);
        set(&conn, ONLY, json!([]));
        set(&conn, NEVER, json!([2]));
        assert_eq!(planned(&conn), [(7, vec![1])]);
    }

    #[test]
    fn a_title_is_asked_around_its_day() {
        // A weekly title whose latest chapter came out on day 100: `(last asked, today, asked now)`.
        for (asked, today, due) in [
            (100, 101, false),
            (104, 105, false),
            (105, 106, true),
            (106, 107, true),
            (107, 108, true),
            (108, 109, false),
            (104, 111, true),
            (111, 112, false),
            (112, 113, true),
            (160, 162, true),
            // Ten weeks of nothing: every second week from now on.
            (175, 176, false),
            (180, 183, true),
        ] {
            assert_eq!(expected(7, 100, Some(asked), today), due, "asked on {asked}, today is {today}");
        }
        assert!(expected(7, 100, None, 101), "a title never asked is asked");
        assert!((100..120).all(|today| expected(1, 100, Some(today), today)), "a daily one every day, for a while");
        assert!(!expected(1, 100, Some(121), 122), "then less often");
    }

    #[test]
    fn smart_updates_leave_out_what_is_not_due() {
        let conn = database();
        // Title 1 gets a chapter a week, the last one today; the others carry no dates.
        for (id, day) in [(12, TODAY - 14), (13, TODAY - 7), (14, TODAY)] {
            conn.execute(
                "INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at, date_upload) VALUES (?1, 1, ?1, 'Dated', ?1, 50, ?2)",
                params![id, day * 86_400_000],
            )
            .unwrap();
        }
        conn.execute("UPDATE manga SET chapters_at = ?1", [TODAY * DAY]).unwrap();
        assert_eq!(planned_on(&conn, TODAY + 3), (vec![(7, vec![1, 2]), (8, vec![6])], 0), "left alone, every title is asked");

        set(&conn, SMART, json!(true));
        assert_eq!(planned_on(&conn, TODAY + 3), (vec![(7, vec![2]), (8, vec![6])], 1));
        assert_eq!(planned_on(&conn, TODAY + 6), (vec![(7, vec![1, 2]), (8, vec![6])], 0), "the day before it is expected");
        // A chapter dated next year is not believed.
        conn.execute("UPDATE chapters SET date_upload = ?1 WHERE id = 14", [(TODAY + 365) * 86_400_000]).unwrap();
        conn.execute(
            "INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at, date_upload) VALUES (15, 1, 'e', 'Dated', 15, 50, ?1)",
            [(TODAY - 21) * 86_400_000],
        )
        .unwrap();
        assert_eq!(planned_on(&conn, TODAY + 6).1, 0);
    }

    #[test]
    fn updates_are_what_came_after_joining() {
        let conn = database();
        conn.execute("INSERT INTO update_errors (manga_id, error, at) VALUES (2, 'boom', 5), (4, 'unseen', 5)", []).unwrap();
        let (items, next) = list(&conn, &Ask::default()).unwrap();
        assert_eq!(next, None);
        let errors = errors(&conn).unwrap();
        assert_eq!(items.iter().map(|i| i.chapter_name.as_str()).collect::<Vec<_>>(), ["Read", "New"]);
        assert_eq!(errors.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Completed"], "only library titles report errors");
        assert_eq!(fresh(&conn).unwrap(), 1, "the menu counts what is new and unread");
    }

    #[test]
    fn updates_name_a_chapter_once() {
        let conn = database();
        // Two groups' uploads of chapter 5 of title 6, the second one found later, and read first.
        conn.execute(
            "INSERT INTO chapters (id, manga_id, url, name, chapter_number, scanlator, source_order, fetched_at, read, again) VALUES
                 (61, 6, '5a', 'Five', 5, 'A', 2, 9999999990, 0, 0), (62, 6, '5b', 'Five, B', 5, 'B', 1, 9999999991, 0, 1)",
            [],
        )
        .unwrap();
        conn.execute("UPDATE manga SET dedupe = 1", []).unwrap();
        let named = |unread| list(&conn, &Ask { unread, ..Ask::default() }).unwrap().0.into_iter().map(|i| (i.chapter_name, i.read)).collect::<Vec<_>>();
        let row = |name: &str, read| (name.to_owned(), read);
        assert_eq!(named(false), [row("Read", true), row("New", false), row("Five", false)]);
        assert_eq!((named(true).len(), fresh(&conn).unwrap()), (2, 2));
        set(&conn, SKIP_UNREAD, json!(true));
        assert_eq!(planned(&conn), [(7, vec![2])], "title 6 has a chapter to read");

        conn.execute("UPDATE chapters SET read = 1 WHERE id = 62", []).unwrap();
        assert_eq!(named(false), [row("Read", true), row("New", false), row("Five", true)], "read in the other upload");
        assert_eq!((named(true).len(), fresh(&conn).unwrap()), (1, 1));
        assert_eq!(planned(&conn), [(7, vec![2]), (8, vec![6])], "and nothing of title 6 is left unread");

        conn.execute("UPDATE manga SET dedupe = 0", []).unwrap();
        assert_eq!(named(false), [row("Read", true), row("New", false), row("Five, B", true), row("Five", false)], "with every upload shown, every one counts");
        assert_eq!(fresh(&conn).unwrap(), 2);
    }

    #[test]
    fn updates_come_in_pages() {
        let conn = database();
        // Twelve found in the same second and one before it, in two titles; every third is read.
        for n in 0..13 {
            let at = if n == 12 { 500 } else { 600 };
            conn.execute(
                "INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at, read) VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6)",
                params![100 + n, 1 + n % 2, format!("p{n}"), n / 4, at, n % 3 == 0],
            )
            .unwrap();
        }
        let ids = |items: &[UpdateItem]| items.iter().map(|item| item.chapter_id).collect::<Vec<_>>();
        for unread in [false, true] {
            let whole = ids(&list(&conn, &Ask { unread, ..Ask::default() }).unwrap().0);
            assert_eq!(whole.len(), if unread { 1 + 8 } else { 2 + 13 });
            let (mut paged, mut after) = (Vec::new(), None);
            loop {
                let (items, next) = list(&conn, &Ask { limit: Some(4), unread, after }).unwrap();
                paged.extend(ids(&items));
                // One found meanwhile moves nothing.
                conn.execute("UPDATE chapters SET fetched_at = fetched_at + 1 WHERE id = 11", []).unwrap();
                after = next;
                if after.is_none() {
                    break;
                }
            }
            assert_eq!(paged, whole, "each once, in the same order");
        }
        assert_eq!(list(&conn, &Ask { after: Some("nonsense".into()), ..Ask::default() }).err().unwrap().code, "bad_request");
    }

    #[test]
    fn a_merged_title_updates_with_its_head() {
        let conn = database();
        // "Not in library" is merged into "Ongoing": it is asked, takes its auto-download, and its chapters show under it.
        conn.execute("UPDATE manga SET merged_into = 1, added_at = 100 WHERE id = 4", []).unwrap();
        conn.execute("INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at) VALUES (40, 4, 'x', 'Merged', 0, 9999999999)", []).unwrap();
        let plan = plan(&conn, TODAY).unwrap();
        assert!(plan.sources.iter().any(|(source, titles)| *source == 8 && titles.contains(&(4, true))));
        let (items, _) = list(&conn, &Ask::default()).unwrap();
        let merged = items.iter().find(|i| i.chapter_id == 40).unwrap();
        assert_eq!((merged.manga_id, merged.title.as_str()), (1, "Ongoing"));
        set(&conn, ONLY, json!([1]));
        assert!(planned(&conn).iter().any(|(_, titles)| titles.contains(&4)), "in its head's category");
    }
}
