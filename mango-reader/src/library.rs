//! The library: the titles the owner follows, their categories, and the reading history.
//!
//! Everything here reads and writes the database only, so the home screen never
//! waits for the extension host.

use crate::{
    db::now,
    error::{AppError, Result},
    titles::{apart, cover_url, group_of, head_of, listed_chapters, members, reading, Upload},
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Whether the title `m` is followed: in the library, or merged into a title that is.
pub const FOLLOWED: &str = "(m.barred = 0 AND (m.in_library = 1 OR EXISTS (SELECT 1 FROM manga hd WHERE hd.id = m.merged_into AND hd.in_library = 1)))";

/// Whether the title `m` shows one upload per chapter and has uploads from more than one group or
/// source: only then can one of its chapters be there twice.
const UPLOADED_TWICE: &str = "(m.dedupe AND (MIN(c.manga_id) != MAX(c.manga_id) OR MIN(COALESCE(c.scanlator, '')) != MAX(COALESCE(c.scanlator, ''))))";

/// Joins each title `m` to its chapters `c` and to those of the titles merged into it.
const WITH_CHAPTERS: &str = "LEFT JOIN (SELECT id AS part, id AS head FROM manga WHERE in_library = 1
                    UNION ALL SELECT id, merged_into FROM manga WHERE merged_into IS NOT NULL AND barred = 0) k ON k.head = m.id
         LEFT JOIN chapters c ON c.manga_id = k.part";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub id: i64,
    pub title: String,
    pub cover: Option<String>,
    pub source_name: Option<String>,
    /// Who wrote and drew it, and its genres as the source lists them: the library's search looks at these too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    pub status: i64,
    pub added_at: i64,
    pub total: i64,
    pub unread: i64,
    pub downloaded: i64,
    /// When a chapter of it was last opened in the reader; 0 for never.
    pub last_read_at: i64,
    /// When its newest chapter came out, or was first seen when the source gives no date.
    pub latest_at: i64,
    pub categories: Vec<i64>,
    /// The kind of problem that keeps it from being checked for new chapters, when one lasts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The reader's own rating, from 1 to 10.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Category {
    pub id: i64,
    pub name: String,
    /// The category it sits inside, if any.
    pub parent: Option<i64>,
}

/// A number of something, by name, for the stats.
#[derive(Serialize, Debug, PartialEq)]
pub struct Count {
    pub name: String,
    pub count: i64,
}

/// What the reading adds up to.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    /// Titles in the library; of those, the ones begun and the ones read to the end.
    pub titles: i64,
    pub started: i64,
    pub finished: i64,
    /// Chapters of library titles, and chapters read of any title.
    pub chapters: i64,
    pub read: i64,
    pub downloaded: i64,
    pub bookmarks: i64,
    pub page_marks: i64,
    /// Days on which something was read, and how many of them in a row lead up to today.
    pub days: i64,
    pub streak: i64,
    /// Chapters read in each of the last twelve months, the oldest first, as "2026-10".
    pub months: Vec<Count>,
    /// Library titles by source, by genre and by status, the most first.
    pub sources: Vec<Count>,
    pub genres: Vec<Count>,
    pub statuses: Vec<Count>,
}

/// Where to pick up again: the chapter last opened, or the next unread one of that title (`titles::Reading`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resume {
    pub manga_id: i64,
    pub title: String,
    pub cover: Option<String>,
    pub chapter_id: i64,
    pub chapter_name: String,
    /// The scanlation group reading follows, when this chapter is another one's, filling in for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub page: i64,
    pub page_count: Option<i64>,
}

#[derive(Serialize)]
pub struct LibraryView {
    pub items: Vec<LibraryItem>,
    pub categories: Vec<Category>,
    pub resume: Option<Resume>,
    /// The same for the other titles in progress, the one read last first.
    pub open: Vec<Resume>,
}

/// How many titles in progress are told of beside the one read last.
const OPEN: usize = 6;

/// How many of the titles read last are looked at to find those.
const LOOKED_AT: usize = 4 * OPEN;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub chapter_id: i64,
    pub chapter_name: String,
    pub read_at: i64,
    pub page: i64,
    pub page_count: Option<i64>,
    pub read: bool,
    pub manga_id: i64,
    pub title: String,
    pub cover: Option<String>,
}

pub enum Bulk {
    Read,
    Unread,
    /// Takes the titles out of the library. Their chapters and progress stay.
    Remove,
    /// Adds the titles to these categories; with `replace`, takes them out of all others.
    Categories {
        ids: Vec<i64>,
        replace: bool,
    },
}

/// The whole library in one answer. Sorting and filtering happen on screen. A title counts
/// the chapters of the titles merged into it; one that shows one upload per chapter counts chapters, not uploads.
pub fn read(conn: &Connection) -> Result<LibraryView> {
    let mut problems = crate::problems::lasting(conn)?;
    let mut stmt = conn.prepare(&format!(
        "SELECT m.id, m.title, m.thumbnail_url, s.name, m.status, COALESCE(m.added_at, 0),
                COUNT(c.id), COALESCE(SUM(c.read = 0), 0),
                COALESCE(SUM(c.download_path IS NOT NULL), 0),
                COALESCE((SELECT MAX(read_at) FROM history WHERE manga_id IN (SELECT m.id UNION ALL SELECT id FROM manga WHERE merged_into = m.id)), 0),
                COALESCE(MAX(CASE WHEN c.date_upload > 0 THEN c.date_upload / 1000 ELSE c.fetched_at END), 0),
                (SELECT group_concat(category_id) FROM manga_categories WHERE manga_id = m.id),
                m.author, m.artist, m.genre, m.rating, COALESCE({UPLOADED_TWICE}, 0)
         FROM manga m
         {WITH_CHAPTERS}
         LEFT JOIN sources s ON s.id = m.source_id
         WHERE m.in_library = 1
         GROUP BY m.id"
    ))?;
    let rows = stmt
        .query_map([], |r| {
            let id: i64 = r.get(0)?;
            let thumbnail: Option<String> = r.get(2)?;
            let categories: Option<String> = r.get(11)?;
            let item = LibraryItem {
                id,
                title: r.get(1)?,
                cover: cover_url(id, thumbnail.as_deref()),
                source_name: r.get(3)?,
                author: r.get::<_, Option<String>>(12)?.filter(|v| !v.is_empty()),
                artist: r.get::<_, Option<String>>(13)?.filter(|v| !v.is_empty()),
                genre: r.get::<_, Option<String>>(14)?.filter(|v| !v.is_empty()),
                status: r.get(4)?,
                added_at: r.get(5)?,
                total: r.get(6)?,
                unread: r.get(7)?,
                downloaded: r.get(8)?,
                last_read_at: r.get(9)?,
                latest_at: r.get(10)?,
                categories: categories.iter().flat_map(|list| list.split(',')).filter_map(|id| id.parse().ok()).collect(),
                problem: problems.remove(&id),
                rating: r.get(15)?,
            };
            Ok((item, r.get::<_, bool>(16)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut items = Vec::with_capacity(rows.len());
    for (mut item, twice) in rows {
        if twice {
            (item.total, item.unread) = count_chapters(conn, item.id)?;
        }
        items.push(item);
    }
    let resume = resume(conn)?;
    let open = open(conn, &items, resume.as_ref().map(|r| r.manga_id))?;
    Ok(LibraryView { items, categories: categories(conn)?, resume, open })
}

/// Where to pick up each of the titles read last, but for the one that `resume` names.
fn open(conn: &Connection, items: &[LibraryItem], resume: Option<i64>) -> Result<Vec<Resume>> {
    let mut started: Vec<&LibraryItem> = items.iter().filter(|i| i.last_read_at > 0 && i.unread > 0 && Some(i.id) != resume).collect();
    started.sort_by_key(|i| std::cmp::Reverse(i.last_read_at));
    let mut open = Vec::new();
    // One whose every chapter is read in some upload counts the others as unread, and is passed over.
    for item in started.into_iter().take(LOOKED_AT) {
        if open.len() == OPEN {
            break;
        }
        open.extend(resume_title(conn, item.id)?);
    }
    Ok(open)
}

fn resume(conn: &Connection) -> Result<Option<Resume>> {
    // What is past the account's limits is not offered, as History does not show it.
    let last: Option<i64> = conn
        .query_row(
            "SELECT h.manga_id FROM history h JOIN manga part ON part.id = h.manga_id
             JOIN manga m ON m.id = COALESCE(part.merged_into, part.id)
             WHERE part.barred = 0 AND m.barred = 0 ORDER BY h.read_at DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let Some(manga) = last else { return Ok(None) };
    let Ok(head) = head_of(conn, manga) else { return Ok(None) };
    resume_title(conn, head)
}

/// Where a title goes on, which its own page works out the same way. None when it is read to
/// its end, was never opened, or is past the account's limits.
fn resume_title(conn: &Connection, head: i64) -> Result<Option<Resume>> {
    let found: Option<(String, Option<String>)> =
        conn.query_row("SELECT title, thumbnail_url FROM manga WHERE id = ?1 AND barred = 0", [head], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((title, thumbnail)) = found else { return Ok(None) };
    let listed = listed_chapters(conn, head)?;
    let reading = reading(conn, head, &listed)?;
    let Some(next) = reading.opened.and_then(|_| reading.next(&listed)) else { return Ok(None) };
    Ok(Some(Resume {
        manga_id: head,
        title,
        cover: cover_url(head, thumbnail.as_deref()),
        chapter_id: next.id,
        chapter_name: next.name.clone(),
        group: reading.group.filter(|group| group != group_of(next)),
        page: next.last_page_read,
        page_count: next.page_count,
    }))
}

// ---------- categories ----------

pub fn categories(conn: &Connection) -> Result<Vec<Category>> {
    let mut stmt = conn.prepare("SELECT id, name, parent_id FROM categories ORDER BY position, id")?;
    let categories = stmt.query_map([], |r| Ok(Category { id: r.get(0)?, name: r.get(1)?, parent: r.get(2)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(categories)
}

/// Puts a category inside another, or with None at the top. A category cannot end up inside itself.
pub fn set_parent(conn: &Connection, id: i64, parent: Option<i64>) -> Result<()> {
    if let Some(mut above) = parent {
        let known = conn.query_row("SELECT 1 FROM categories WHERE id = ?1", [above], |_| Ok(())).optional()?;
        known.ok_or_else(no_category)?;
        // Up from the new parent, the chain must not come back to this one.
        let mut seen = 0;
        loop {
            if above == id {
                return Err(AppError::bad_request("A category cannot sit inside itself"));
            }
            let next: Option<i64> = conn.query_row("SELECT parent_id FROM categories WHERE id = ?1", [above], |r| r.get(0)).optional()?.flatten();
            match next {
                Some(next) if seen < 100 => (above, seen) = (next, seen + 1),
                _ => break,
            }
        }
    }
    match conn.execute("UPDATE categories SET parent_id = ?2 WHERE id = ?1", params![id, parent])? {
        0 => Err(no_category()),
        _ => Ok(()),
    }
}

/// A category name, trimmed and checked against the ones in use.
fn free_name(conn: &Connection, name: &str, except: Option<i64>) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(AppError::bad_request("A category name has 1 to 60 characters"));
    }
    let taken = conn.query_row("SELECT 1 FROM categories WHERE name = ?1 AND id IS NOT ?2", params![name, except], |_| Ok(())).optional()?;
    match taken {
        Some(()) => Err(AppError::new(409, "category_exists", "There is already a category with this name")),
        None => Ok(name.to_owned()),
    }
}

fn no_category() -> AppError {
    AppError::new(404, "unknown_category", "No such category")
}

pub fn add_category(conn: &Connection, name: &str, parent: Option<i64>) -> Result<Category> {
    let name = free_name(conn, name, None)?;
    if let Some(parent) = parent {
        conn.query_row("SELECT 1 FROM categories WHERE id = ?1", [parent], |_| Ok(())).optional()?.ok_or_else(no_category)?;
    }
    conn.execute(
        "INSERT INTO categories (name, position, parent_id) VALUES (?1, (SELECT COALESCE(MAX(position), -1) + 1 FROM categories), ?2)",
        params![name, parent],
    )?;
    Ok(Category { id: conn.last_insert_rowid(), name, parent })
}

pub fn rename_category(conn: &Connection, id: i64, name: &str) -> Result<()> {
    let name = free_name(conn, name, Some(id))?;
    match conn.execute("UPDATE categories SET name = ?2 WHERE id = ?1", params![id, name])? {
        0 => Err(no_category()),
        _ => Ok(()),
    }
}

/// Removes a category. Its titles stay in the library.
pub fn remove_category(conn: &Connection, id: i64) -> Result<()> {
    match conn.execute("DELETE FROM categories WHERE id = ?1", [id])? {
        0 => Err(no_category()),
        _ => Ok(()),
    }
}

/// Puts the categories in the order given. Any left out keep their order, after the others.
pub fn order_categories(conn: &mut Connection, ids: &[i64]) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute("UPDATE categories SET position = position + ?1", [ids.len() as i64 + 1_000_000])?;
    for (position, id) in ids.iter().enumerate() {
        tx.execute("UPDATE categories SET position = ?2 WHERE id = ?1", params![id, position as i64])?;
    }
    tx.commit()?;
    Ok(())
}

/// Sets the categories one title is in. Ids that do not exist are skipped.
pub fn set_categories(conn: &mut Connection, manga: i64, ids: &[i64]) -> Result<()> {
    bulk(conn, &[manga], &Bulk::Categories { ids: ids.to_vec(), replace: true })
}

// ---------- changes to many titles at once ----------

pub fn bulk(conn: &mut Connection, titles: &[i64], action: &Bulk) -> Result<()> {
    if titles.is_empty() {
        return Ok(());
    }
    // Numbers only, so the list can go into the statement as it is.
    let list = titles.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let tx = conn.transaction()?;
    match action {
        Bulk::Read | Bulk::Unread => {
            let read = matches!(action, Bulk::Read);
            tx.execute(
                &format!(
                    // As on a title page (titles.rs, `mark`): marked read now counts as read now in
                    // the statistics, and a chapter read already keeps its own time.
                    "UPDATE chapters SET read = ?1, last_page_read = 0, read_at = CASE WHEN ?1 THEN ?2 ELSE read_at END
                     WHERE (manga_id IN ({list}) OR manga_id IN (SELECT id FROM manga WHERE merged_into IN ({list})))
                       AND (NOT ?1 OR read = 0)"
                ),
                rusqlite::params![read, crate::db::now()],
            )?;
        }
        Bulk::Remove => {
            tx.execute(&format!("UPDATE manga SET in_library = 0, added_at = NULL WHERE id IN ({list})"), [])?;
            tx.execute(&format!("DELETE FROM manga_categories WHERE manga_id IN ({list})"), [])?;
        }
        Bulk::Categories { ids, replace } => {
            if *replace {
                tx.execute(&format!("DELETE FROM manga_categories WHERE manga_id IN ({list})"), [])?;
            }
            for id in ids {
                tx.execute(
                    &format!(
                        "INSERT OR IGNORE INTO manga_categories (manga_id, category_id)
                         SELECT m.id, c.id FROM manga m, categories c WHERE c.id = ?1 AND m.id IN ({list})"
                    ),
                    [id],
                )?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

// ---------- history ----------

/// Notes that a chapter was read just now. Called whenever the reader saves its place.
pub fn remember(conn: &Connection, chapter: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO history (chapter_id, manga_id, read_at) SELECT id, manga_id, ?2 FROM chapters WHERE id = ?1
         ON CONFLICT(chapter_id) DO UPDATE SET read_at = excluded.read_at",
        params![chapter, now()],
    )?;
    Ok(())
}

/// Chapters read, the most recent first. A chapter of a merged title shows under the title it was merged into.
pub fn history(conn: &Connection, limit: i64, offset: i64) -> Result<Vec<HistoryEntry>> {
    let mut stmt = conn.prepare(
        "SELECT h.chapter_id, c.name, h.read_at, c.last_page_read, c.page_count, c.read, m.id, m.title, m.thumbnail_url
         FROM history h JOIN chapters c ON c.id = h.chapter_id JOIN manga part ON part.id = h.manga_id
         JOIN manga m ON m.id = COALESCE(part.merged_into, part.id)
         WHERE part.barred = 0 AND m.barred = 0
         ORDER BY h.read_at DESC, h.chapter_id DESC LIMIT ?1 OFFSET ?2",
    )?;
    let entries = stmt
        .query_map([limit.clamp(1, 500), offset.max(0)], |r| {
            let manga_id: i64 = r.get(6)?;
            let thumbnail: Option<String> = r.get(8)?;
            Ok(HistoryEntry {
                chapter_id: r.get(0)?,
                chapter_name: r.get(1)?,
                read_at: r.get(2)?,
                page: r.get(3)?,
                page_count: r.get(4)?,
                read: r.get(5)?,
                manga_id,
                title: r.get(7)?,
                cover: cover_url(manga_id, thumbnail.as_deref()),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(entries)
}

/// Drops one entry from the history, or all of it. Reading progress is not touched.
pub fn forget(conn: &Connection, chapter: Option<i64>) -> Result<()> {
    match chapter {
        Some(id) => conn.execute("DELETE FROM history WHERE chapter_id = ?1", [id])?,
        None => conn.execute("DELETE FROM history", [])?,
    };
    Ok(())
}

// ---------- stats ----------

const DAY: i64 = 86_400;

/// Days in a row with reading that lead up to `today`, or to the day before: today may not have begun yet.
fn streak(days: &[i64], today: i64) -> i64 {
    let mut want = if days.contains(&today) { today } else { today - 1 };
    let mut count = 0;
    while days.contains(&want) {
        count += 1;
        want -= 1;
    }
    count
}

/// The most of each name first, then by name; only the first `keep`.
fn ranked(counts: HashMap<String, i64>, keep: usize) -> Vec<Count> {
    let mut list: Vec<Count> = counts.into_iter().map(|(name, count)| Count { name, count }).collect();
    list.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    list.truncate(keep);
    list
}

/// What the reading adds up to. Days and months are the reader's own: `east` is how many
/// minutes the reader's clock is ahead of UTC, as the browser says.
pub fn stats(conn: &Connection, east: i64) -> Result<Stats> {
    let count = |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, [], |r| r.get(0))?) };
    let library = view_counts(conn)?;
    // No place is more than 14 hours from UTC.
    let shift = east.clamp(-14 * 60, 14 * 60) * 60;
    let now = now() + shift;
    let today = now.div_euclid(DAY);
    let mut stmt = conn.prepare(
        "SELECT (read_at + ?1) / 86400 FROM chapters WHERE read = 1 AND read_at IS NOT NULL UNION SELECT (read_at + ?1) / 86400 FROM history ORDER BY 1 DESC",
    )?;
    let days = stmt.query_map([shift], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;

    // Twelve months back from this one, each shown even when nothing was read in it.
    let mut months: BTreeMap<String, i64> = BTreeMap::new();
    let mut stmt = conn.prepare("SELECT strftime('%Y-%m', ?1, 'unixepoch', 'start of month', ?2)")?;
    for back in 0..12 {
        months.insert(stmt.query_row(params![now, format!("-{back} months")], |r| r.get(0))?, 0);
    }
    let first = months.keys().next().cloned().unwrap_or_default();
    let mut stmt = conn.prepare(
        "SELECT strftime('%Y-%m', read_at + ?2, 'unixepoch') AS month, COUNT(*) FROM chapters
         WHERE read = 1 AND read_at IS NOT NULL GROUP BY month HAVING month >= ?1",
    )?;
    for row in stmt.query_map(params![&first, shift], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (month, read) = row?;
        if let Some(slot) = months.get_mut(&month) {
            *slot = read;
        }
    }

    let (mut sources, mut genres, mut statuses) = (HashMap::new(), HashMap::new(), HashMap::new());
    let mut stmt =
        conn.prepare("SELECT COALESCE(s.name, 'Not installed'), m.genre, m.status FROM manga m LEFT JOIN sources s ON s.id = m.source_id WHERE m.in_library = 1")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        *sources.entry(r.get::<_, String>(0)?).or_insert(0) += 1;
        for genre in r.get::<_, Option<String>>(1)?.unwrap_or_default().split(',').map(str::trim).filter(|g| !g.is_empty()) {
            *genres.entry(genre.to_owned()).or_insert(0) += 1;
        }
        let status = match r.get::<_, i64>(2)? {
            1 => "Ongoing",
            2 | 4 => "Completed",
            3 => "Licensed",
            5 => "Canceled",
            6 => "On hiatus",
            _ => "Unknown",
        };
        *statuses.entry(status.to_owned()).or_insert(0) += 1;
    }

    Ok(Stats {
        titles: library.len() as i64,
        started: library.iter().filter(|(total, unread)| total > unread).count() as i64,
        finished: library.iter().filter(|(total, unread)| *total > 0 && *unread == 0).count() as i64,
        chapters: library.iter().map(|(total, _)| total).sum(),
        read: count("SELECT COUNT(*) FROM chapters WHERE read = 1")?,
        downloaded: count("SELECT COUNT(*) FROM chapters WHERE download_path IS NOT NULL")?,
        bookmarks: count("SELECT COUNT(*) FROM chapters WHERE bookmark = 1")?,
        page_marks: count("SELECT COUNT(*) FROM page_marks")?,
        days: days.len() as i64,
        streak: streak(&days, today),
        months: months.into_iter().map(|(name, count)| Count { name, count }).collect(),
        sources: ranked(sources, 10),
        genres: ranked(genres, 12),
        statuses: ranked(statuses, 7),
    })
}

/// `(chapters, unread)` of each library title, counted as the library counts them.
fn view_counts(conn: &Connection) -> Result<Vec<(i64, i64)>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT m.id, COUNT(c.id), COALESCE(SUM(c.read = 0), 0), COALESCE({UPLOADED_TWICE}, 0) FROM manga m {WITH_CHAPTERS} WHERE m.in_library = 1 GROUP BY m.id"
    ))?;
    let mut counts = Vec::new();
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        counts.push(if r.get(3)? { count_chapters(conn, r.get(0)?)? } else { (r.get(1)?, r.get(2)?) });
    }
    Ok(counts)
}

/// `(chapters, unread)` of a title that shows one upload per chapter, as its page counts them: a
/// chapter read in one upload is read. Slower than counting uploads, so only a title that needs it does.
fn count_chapters(conn: &Connection, head: i64) -> Result<(i64, i64)> {
    let mut stmt = conn.prepare_cached("SELECT chapter_number, name, scanlator, read FROM chapters WHERE manga_id = ?1 ORDER BY source_order")?;
    let mut uploads: Vec<(i64, f64, String, Option<String>, bool)> = Vec::new();
    for manga in members(conn, head)? {
        for row in stmt.query_map([manga], |r| Ok((manga, r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))? {
            uploads.push(row?);
        }
    }
    let chapters = apart(
        &uploads
            .iter()
            .map(|(manga, number, name, group, _)| Upload { manga: *manga, group: group.as_deref().map_or("", str::trim), number: *number, name })
            .collect::<Vec<_>>(),
    );
    let read: HashSet<usize> = chapters.iter().zip(&uploads).filter(|(_, upload)| upload.4).map(|(chapter, _)| *chapter).collect();
    let all: HashSet<usize> = chapters.into_iter().collect();
    Ok((all.len() as i64, (all.len() - read.len()) as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three library titles and one outside it, each with chapters newest first.
    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        crate::db::migrate(&mut conn).unwrap();
        for (id, title, in_library, chapters) in [(1, "Alpha", 1, 3), (2, "Beta", 1, 2), (3, "Gamma", 1, 0), (4, "Outside", 0, 1)] {
            conn.execute(
                "INSERT INTO manga (id, source_id, url, title, in_library, added_at, thumbnail_url) VALUES (?1, 7, ?2, ?2, ?3, 100, 'c')",
                params![id, title, in_library],
            )
            .unwrap();
            for n in 0..chapters {
                conn.execute(
                    "INSERT INTO chapters (id, manga_id, url, name, source_order, fetched_at, date_upload) VALUES (?1, ?2, ?3, ?3, ?4, 50, ?5)",
                    params![id * 10 + n, id, format!("ch{}", chapters - n), n, (chapters - n) * 1_000_000],
                )
                .unwrap();
            }
        }
        conn
    }

    #[test]
    fn library_counts() {
        let conn = database();
        conn.execute("UPDATE chapters SET read = 1 WHERE id = 12", []).unwrap();
        conn.execute("UPDATE chapters SET download_path = 'a.cbz' WHERE id IN (10, 11)", []).unwrap();
        let view = read(&conn).unwrap();
        let alpha = view.items.iter().find(|i| i.title == "Alpha").unwrap();
        assert_eq!((alpha.total, alpha.unread, alpha.downloaded, alpha.latest_at), (3, 2, 2, 3000));
        let gamma = view.items.iter().find(|i| i.title == "Gamma").unwrap();
        assert_eq!((gamma.total, gamma.unread, gamma.last_read_at), (0, 0, 0), "a title without chapters still shows");
        assert_eq!(view.items.len(), 3, "titles outside the library are left out");
        assert!(view.resume.is_none());
    }

    #[test]
    fn categories_and_bulk() {
        let mut conn = database();
        let reading = add_category(&conn, "  Reading ", None).unwrap();
        let later = add_category(&conn, "Later", None).unwrap();
        assert_eq!(reading.name, "Reading");
        assert_eq!(add_category(&conn, "reading", None).unwrap_err().code, "category_exists");
        assert!(add_category(&conn, "   ", None).is_err());
        rename_category(&conn, later.id, "Plan to read").unwrap();
        rename_category(&conn, later.id, "plan to read").unwrap();
        assert_eq!(rename_category(&conn, 99, "X").unwrap_err().code, "unknown_category");

        order_categories(&mut conn, &[later.id, reading.id]).unwrap();
        assert_eq!(categories(&conn).unwrap().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["plan to read", "Reading"]);

        let cats = |conn: &Connection, title: &str| read(conn).unwrap().items.into_iter().find(|i| i.title == title).unwrap().categories;
        bulk(&mut conn, &[1, 2], &Bulk::Categories { ids: vec![reading.id, 99], replace: false }).unwrap();
        set_categories(&mut conn, 1, &[later.id]).unwrap();
        assert_eq!(cats(&conn, "Alpha"), [later.id]);
        assert_eq!(cats(&conn, "Beta"), [reading.id]);

        bulk(&mut conn, &[1], &Bulk::Read).unwrap();
        assert_eq!(read(&conn).unwrap().items.iter().find(|i| i.id == 1).unwrap().unread, 0);
        bulk(&mut conn, &[1], &Bulk::Unread).unwrap();
        bulk(&mut conn, &[2], &Bulk::Remove).unwrap();
        let view = read(&conn).unwrap();
        assert_eq!(view.items.iter().map(|i| (i.id, i.unread)).collect::<Vec<_>>().len(), 2);
        assert!(view.items.iter().all(|i| i.id != 2));

        remove_category(&conn, later.id).unwrap();
        assert!(cats(&conn, "Alpha").is_empty(), "a removed category lets go of its titles");
    }

    #[test]
    fn history_and_resume() {
        let conn = database();
        // Alpha's chapters are 10 (newest), 11, 12 (oldest).
        remember(&conn, 12).unwrap();
        conn.execute("UPDATE history SET read_at = 10 WHERE chapter_id = 12", []).unwrap();
        remember(&conn, 20).unwrap();
        conn.execute("UPDATE history SET read_at = 20 WHERE chapter_id = 20", []).unwrap();
        remember(&conn, 12).unwrap();
        remember(&conn, 999).unwrap();
        let entries = history(&conn, 10, 0).unwrap();
        assert_eq!(entries.iter().map(|e| e.chapter_id).collect::<Vec<_>>(), [12, 20], "one entry per chapter, latest first");

        conn.execute("UPDATE chapters SET last_page_read = 4 WHERE id = 12", []).unwrap();
        let resume = read(&conn).unwrap().resume.unwrap();
        assert_eq!((resume.chapter_id, resume.page), (12, 4), "an unfinished chapter is where to go on");
        conn.execute("UPDATE chapters SET read = 1 WHERE id = 12", []).unwrap();
        assert_eq!(read(&conn).unwrap().resume.unwrap().chapter_id, 11, "after it, the next one up the list");
        assert!(read(&conn).unwrap().items.iter().find(|i| i.id == 1).unwrap().last_read_at > 0);

        let open = read(&conn).unwrap().open;
        assert_eq!(open.iter().map(|r| (r.manga_id, r.chapter_id)).collect::<Vec<_>>(), [(2, 20)], "the other title in progress, never the one resumed");
        conn.execute("UPDATE chapters SET read = 1 WHERE manga_id = 2", []).unwrap();
        assert!(read(&conn).unwrap().open.is_empty(), "one read to its end is done with");

        forget(&conn, Some(12)).unwrap();
        assert_eq!(history(&conn, 10, 0).unwrap().len(), 1);
        forget(&conn, None).unwrap();
        assert!(history(&conn, 10, 0).unwrap().is_empty());
        conn.execute("DELETE FROM chapters WHERE id = 20", []).unwrap();
    }

    #[test]
    fn continue_reading_stays_with_the_group() {
        let conn = database();
        // Alpha, newest first: 2 by A and by B, 1 by A. Beta: 1 by A and by B.
        for (id, number, group) in [(10, 2, "A"), (11, 2, "B"), (12, 1, "A"), (20, 1, "A"), (21, 1, "B")] {
            conn.execute("UPDATE chapters SET chapter_number = ?2, scanlator = ?3 WHERE id = ?1", params![id, number, group]).unwrap();
        }
        let reads = |id: i64, at: i64| {
            conn.execute("UPDATE chapters SET read = 1 WHERE id = ?1", [id]).unwrap();
            remember(&conn, id).unwrap();
            conn.execute("UPDATE history SET read_at = ?2 WHERE chapter_id = ?1", [id, at]).unwrap();
        };
        reads(20, 10);
        reads(12, 20);
        let view = read(&conn).unwrap();
        let resume = view.resume.unwrap();
        assert_eq!((resume.chapter_id, resume.group), (10, None), "A's chapter 2, not B's, which is listed below it");
        assert!(view.open.is_empty(), "Beta's one chapter is read, though not from every group");

        // A has no chapter 2 any more: B fills in, and the reader is told whom it fills in for.
        conn.execute("DELETE FROM chapters WHERE id = 10", []).unwrap();
        let resume = read(&conn).unwrap().resume.unwrap();
        assert_eq!((resume.chapter_id, resume.group.as_deref()), (11, Some("A")));
        reads(11, 30);
        assert!(read(&conn).unwrap().resume.is_none());
    }

    #[test]
    fn categories_inside_categories() {
        let conn = database();
        let top = add_category(&conn, "Reading", None).unwrap();
        let inner = add_category(&conn, "Weekly", Some(top.id)).unwrap();
        assert_eq!(inner.parent, Some(top.id));
        assert!(add_category(&conn, "Lost", Some(99)).is_err());
        assert!(set_parent(&conn, top.id, Some(inner.id)).is_err(), "no category ends up inside itself");
        assert!(set_parent(&conn, top.id, Some(top.id)).is_err());
        set_parent(&conn, inner.id, None).unwrap();
        set_parent(&conn, top.id, Some(inner.id)).unwrap();
        remove_category(&conn, inner.id).unwrap();
        assert_eq!(categories(&conn).unwrap(), [Category { id: top.id, name: "Reading".into(), parent: None }], "the inner one moves to the top");
    }

    #[test]
    fn merged_titles_count_under_their_head() {
        let conn = database();
        // Beta is merged into Alpha: its two chapters count there, and it is no title of its own.
        conn.execute("UPDATE manga SET merged_into = 1, in_library = 0 WHERE id = 2", []).unwrap();
        conn.execute("UPDATE chapters SET read = 1 WHERE id = 20", []).unwrap();
        let view = read(&conn).unwrap();
        let alpha = view.items.iter().find(|i| i.id == 1).unwrap();
        assert_eq!((alpha.total, alpha.unread, view.items.len()), (5, 4, 2));
        // Shown one upload per chapter, a chapter number the two share counts once.
        conn.execute("UPDATE chapters SET chapter_number = CAST(substr(url, 3) AS REAL)", []).unwrap();
        conn.execute("UPDATE manga SET dedupe = 1 WHERE id = 1", []).unwrap();
        let alpha = read(&conn).unwrap().items.into_iter().find(|i| i.id == 1).unwrap();
        assert_eq!((alpha.total, alpha.unread), (3, 2));
        assert_eq!(stats(&conn, 0).unwrap().chapters, 3, "statistics count as the library does");
        remember(&conn, 21).unwrap();
        assert_eq!(history(&conn, 10, 0).unwrap()[0].manga_id, 1, "its history shows under Alpha");
        assert_eq!(read(&conn).unwrap().resume.unwrap().manga_id, 1);

        // Two groups on one source count once each chapter too; one group's never do.
        conn.execute("UPDATE manga SET merged_into = NULL WHERE id = 2", []).unwrap();
        conn.execute("UPDATE chapters SET chapter_number = 1, scanlator = 'A' WHERE manga_id = 1", []).unwrap();
        let counted = |conn: &Connection| read(conn).unwrap().items.into_iter().find(|i| i.id == 1).unwrap().total;
        assert_eq!(counted(&conn), 3, "the numbers of one group start over");
        conn.execute("UPDATE chapters SET scanlator = 'B' WHERE id = 10", []).unwrap();
        assert_eq!(counted(&conn), 2);
    }

    #[test]
    fn stats_add_up() {
        let conn = database();
        conn.execute("UPDATE chapters SET read = 1, read_at = ?1 WHERE id IN (10, 20)", [now()]).unwrap();
        conn.execute("UPDATE manga SET genre = 'Action, Drama' WHERE id = 1", []).unwrap();
        let seen = stats(&conn, 0).unwrap();
        assert_eq!((seen.titles, seen.started, seen.finished, seen.chapters, seen.read), (3, 2, 0, 5, 2));
        assert_eq!((seen.days, seen.streak, seen.months.len()), (1, 1, 12));
        assert_eq!(seen.months.last().unwrap().count, 2);
        assert_eq!(seen.genres[0], Count { name: "Action".into(), count: 1 });
        assert_eq!(streak(&[10, 9, 8, 5], 11), 3, "today is not over yet");
        assert_eq!(streak(&[9, 8], 11), 0);

        // Read at 23:30 UTC on two days running: in UTC+1 that is 00:30 on the next ones.
        // Two days either way, but a month's last evening counts in the next month there.
        conn.execute("UPDATE chapters SET read = 0, read_at = NULL", []).unwrap();
        let evening = 1_798_759_800; // 2026-12-31 23:30 UTC
        conn.execute("UPDATE chapters SET read = 1, read_at = ?1 WHERE id = 10", [evening]).unwrap();
        conn.execute("UPDATE chapters SET read = 1, read_at = ?1 WHERE id = 20", [evening + 3600]).unwrap();
        assert_eq!(stats(&conn, 0).unwrap().days, 2, "00:30 UTC is the next day in UTC");
        assert_eq!(stats(&conn, 60).unwrap().days, 1, "both are on January 1st in UTC+1");
        assert_eq!(stats(&conn, -120).unwrap().days, 1, "both are on December 31st in UTC-2");
    }

    #[test]
    fn what_is_past_the_limits_is_not_offered_to_go_on_with() {
        let conn = database();
        for (chapter, at) in [(12, 10), (20, 20)] {
            remember(&conn, chapter).unwrap();
            conn.execute("UPDATE history SET read_at = ?2 WHERE chapter_id = ?1", [chapter, at]).unwrap();
        }
        assert_eq!(read(&conn).unwrap().resume.unwrap().manga_id, 2);
        conn.execute("UPDATE manga SET barred = 2, in_library = 0 WHERE id = 2", []).unwrap();
        assert_eq!(read(&conn).unwrap().resume.unwrap().manga_id, 1, "the last one the account may open");

        // Nor beside the one read last, even while it is still in the library.
        conn.execute("UPDATE manga SET barred = 0, in_library = 1 WHERE id = 2", []).unwrap();
        conn.execute("UPDATE history SET read_at = 5 WHERE chapter_id = 20", []).unwrap();
        assert_eq!(read(&conn).unwrap().open.len(), 1);
        conn.execute("UPDATE manga SET barred = 2 WHERE id = 2", []).unwrap();
        assert!(read(&conn).unwrap().open.is_empty());
    }
}
