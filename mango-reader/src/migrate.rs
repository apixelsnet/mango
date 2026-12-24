//! Migration: a title's place in the library goes over to the same title on another source.
//!
//! Nothing to do with the database's own migrations in `db.rs`. Everything here reads and
//! writes the database only; the caller has the other title's chapters fetched first.

use crate::{
    db::now,
    error::{AppError, Result},
    titles::{cover_url, id_list},
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// What goes along. Left out, everything does and the old title leaves the library.
#[derive(Deserialize)]
#[serde(default)]
pub struct Options {
    /// Read chapters, bookmarks, the page reached and the history.
    pub chapters: bool,
    pub categories: bool,
    /// Tracker links.
    pub tracks: bool,
    /// Leave the old title in the library with all it has: a copy, not a move.
    pub keep: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { chapters: true, categories: true, tracks: true, keep: false }
    }
}

/// One of the two titles, as the screen that compares them shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    pub id: i64,
    pub title: String,
    pub cover: Option<String>,
    /// None when the extension that provides the source is not installed.
    pub source_name: Option<String>,
    pub source_lang: Option<String>,
    pub in_library: bool,
    pub chapters: i64,
    pub read: i64,
    /// The highest chapter number it has, and the highest that is read. -1 when there is none.
    pub latest: f64,
    pub last_read: f64,
    pub downloaded: i64,
}

#[derive(Serialize)]
pub struct Comparison {
    pub from: Side,
    pub to: Side,
    /// Chapters of the new title that would be marked read.
    pub read: i64,
    /// Categories and tracker links that would come along.
    pub categories: i64,
    pub tracks: i64,
}

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Outcome {
    pub read: i64,
    pub categories: i64,
    pub tracks: i64,
    /// Pages kept with a note.
    pub marks: i64,
}

fn same_title() -> AppError {
    AppError::bad_request("A title cannot be moved onto itself")
}

fn no_title() -> AppError {
    AppError::new(404, "unknown_title", "No such title")
}

/// Two chapters are the same one when their numbers agree to the hundredth. Without a
/// number, as with a one-shot or a prologue, their names must.
#[derive(PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Number(i64),
    Name(String),
}

pub(crate) fn key(number: f64, name: &str) -> Key {
    if number >= 0.0 {
        Key::Number((number * 100.0).round() as i64)
    } else {
        Key::Name(name.trim().to_lowercase())
    }
}

/// A title and the ones merged into it: the title itself first, the others in the order they came.
fn family(conn: &Connection, id: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare("SELECT id FROM manga WHERE id = ?1 OR merged_into = ?1 ORDER BY id != ?1, merged_at, id")?;
    let ids = stmt.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// The two ends of a move. Titles merged into one another are read as one, so they move as one.
struct Ends {
    /// The old title and the ones merged into it.
    old: Vec<i64>,
    /// The new title and the ones merged into it.
    new: Vec<i64>,
    /// The title that is in the library afterwards: the new one, or the one it is merged into.
    title: i64,
}

fn ends(conn: &Connection, from: i64, to: i64) -> Result<Ends> {
    if from == to {
        return Err(same_title());
    }
    let head =
        |id: i64| -> Result<Option<i64>> { conn.query_row("SELECT merged_into FROM manga WHERE id = ?1", [id], |r| r.get(0)).optional()?.ok_or_else(no_title) };
    head(from)?;
    // One of the old title's own sources can take its place, and then stands on its own.
    let title = head(to)?.filter(|head| *head != from).unwrap_or(to);
    let mut old = family(conn, from)?;
    old.retain(|id| *id != to);
    let mut new = family(conn, title)?;
    new.retain(|id| !old.contains(id));
    Ok(Ends { old, new, title })
}

/// The title a move from `from` onto `to` puts in the library.
pub fn lands_on(conn: &Connection, from: i64, to: i64) -> Result<i64> {
    Ok(ends(conn, from, to)?.title)
}

/// What the old title knows about one chapter. Several uploads of it count as one.
#[derive(Default)]
struct Old {
    read: bool,
    page: i64,
    bookmark: bool,
    read_at: Option<i64>,
    /// When it was last open in the reader, from the history.
    opened: Option<i64>,
}

/// What one chapter of the new title takes over.
struct Change {
    id: i64,
    /// It becomes read.
    read: bool,
    /// The page reached, 0 for none to set.
    page: i64,
    bookmark: bool,
    read_at: Option<i64>,
    opened: Option<i64>,
}

/// Works out what the new title's chapters take over, changing nothing.
/// As other readers do it: every numbered chapter up to the last one read counts as read, so a
/// source that splits or numbers its chapters differently still lands in the right place.
fn plan(conn: &Connection, ends: &Ends) -> Result<Vec<Change>> {
    let mut olds: HashMap<Key, Old> = HashMap::new();
    let mut furthest: Option<i64> = None;
    {
        let mut stmt = conn.prepare(&format!(
            "SELECT c.chapter_number, c.name, c.read, c.last_page_read, c.bookmark, c.read_at, h.read_at
             FROM chapters c LEFT JOIN history h ON h.chapter_id = c.id WHERE c.manga_id IN ({})",
            id_list(&ends.old)
        ))?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let key = key(r.get(0)?, &r.get::<_, String>(1)?);
            let (read, page): (bool, i64) = (r.get(2)?, r.get(3)?);
            if let (Key::Number(number), true) = (&key, read) {
                furthest = furthest.max(Some(*number));
            }
            let old = olds.entry(key).or_default();
            old.read |= read;
            old.page = old.page.max(page);
            old.bookmark |= r.get::<_, bool>(4)?;
            old.read_at = old.read_at.max(r.get(5)?);
            old.opened = old.opened.max(r.get(6)?);
        }
    }

    let mut changes = Vec::new();
    let mut stmt =
        conn.prepare(&format!("SELECT id, chapter_number, name, read, last_page_read, bookmark FROM chapters WHERE manga_id IN ({})", id_list(&ends.new)))?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let key = key(r.get(1)?, &r.get::<_, String>(2)?);
        let (was_read, had_page, had_bookmark): (bool, i64, bool) = (r.get(3)?, r.get(4)?, r.get(5)?);
        let behind = matches!((&key, furthest), (Key::Number(number), Some(furthest)) if *number <= furthest);
        let old = olds.get(&key);
        let read = !was_read && (behind || old.is_some_and(|old| old.read));
        let page = if was_read || read || had_page > 0 { 0 } else { old.map_or(0, |old| old.page) };
        let bookmark = !had_bookmark && old.is_some_and(|old| old.bookmark);
        let opened = old.and_then(|old| old.opened);
        if read || page > 0 || bookmark || opened.is_some() {
            changes.push(Change { id: r.get(0)?, read, page, bookmark, read_at: old.and_then(|old| old.read_at), opened });
        }
    }
    Ok(changes)
}

/// The chapters of the new title that the old one had, with when it first saw them: matched by
/// number or name, as reading progress is. One that matches none but comes before the highest
/// number the old title has was there under another number, and counts as seen when it `joined`.
fn seen_before(conn: &Connection, ends: &Ends, joined: i64) -> Result<Vec<(i64, i64)>> {
    let mut seen: HashMap<Key, i64> = HashMap::new();
    let mut last: Option<i64> = None;
    let mut stmt = conn.prepare(&format!("SELECT chapter_number, name, fetched_at FROM chapters WHERE manga_id IN ({})", id_list(&ends.old)))?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, f64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
        let (number, name, fetched_at) = row?;
        let at = key(number, &name);
        if let Key::Number(n) = at {
            last = last.max(Some(n));
        }
        let first = seen.entry(at).or_insert(fetched_at);
        *first = (*first).min(fetched_at);
    }
    let mut stmt = conn.prepare(&format!("SELECT id, chapter_number, name FROM chapters WHERE manga_id IN ({})", id_list(&ends.new)))?;
    let mut found = Vec::new();
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?, r.get::<_, String>(2)?)))? {
        let (id, number, name) = row?;
        let at = key(number, &name);
        let behind = matches!((&at, last), (Key::Number(n), Some(last)) if *n <= last);
        if let Some(first) = seen.get(&at) {
            found.push((id, *first));
        } else if behind {
            found.push((id, joined));
        }
    }
    Ok(found)
}

/// One of the two titles, with the chapters of all of `parts`.
fn side(conn: &Connection, id: i64, parts: &[i64]) -> Result<Side> {
    conn.query_row(
        &format!(
            "SELECT m.title, m.thumbnail_url, s.name, s.lang,
                m.in_library OR EXISTS (SELECT 1 FROM manga head WHERE head.id = m.merged_into AND head.in_library),
                COUNT(c.id), COALESCE(SUM(c.read), 0),
                COALESCE(MAX(c.chapter_number), -1), COALESCE(MAX(CASE WHEN c.read THEN c.chapter_number END), -1),
                COALESCE(SUM(c.download_path IS NOT NULL), 0)
             FROM manga m LEFT JOIN chapters c ON c.manga_id IN ({}) LEFT JOIN sources s ON s.id = m.source_id
             WHERE m.id = ?1 GROUP BY m.id",
            id_list(parts)
        ),
        [id],
        |r| {
            let thumbnail: Option<String> = r.get(1)?;
            Ok(Side {
                id,
                title: r.get(0)?,
                cover: cover_url(id, thumbnail.as_deref()),
                source_name: r.get(2)?,
                source_lang: r.get(3)?,
                in_library: r.get(4)?,
                chapters: r.get(5)?,
                read: r.get(6)?,
                latest: r.get(7)?,
                last_read: r.get(8)?,
                downloaded: r.get(9)?,
            })
        },
    )
    .optional()?
    .ok_or_else(no_title)
}

/// The two titles side by side, and what moving one onto the other would carry over.
pub fn compare(conn: &Connection, from: i64, to: i64) -> Result<Comparison> {
    let ends = ends(conn, from, to)?;
    let (from_side, to_side) = (side(conn, from, &ends.old)?, side(conn, to, &ends.new)?);
    let read = plan(conn, &ends)?.iter().filter(|change| change.read).count() as i64;
    let categories = conn.query_row(
        "SELECT COUNT(*) FROM manga_categories WHERE manga_id = ?1
         AND category_id NOT IN (SELECT category_id FROM manga_categories WHERE manga_id = ?2)",
        [from, ends.title],
        |r| r.get(0),
    )?;
    let tracks = conn.query_row("SELECT COUNT(*) FROM tracks WHERE manga_id = ?1", [from], |r| r.get(0))?;
    Ok(Comparison { from: from_side, to: to_side, read, categories, tracks })
}

/// Where a title stands: in the library or not, since when, and the title it is merged into.
struct Stand {
    in_library: bool,
    added_at: Option<i64>,
    under: Option<i64>,
    merged_at: Option<i64>,
}

/// Moves `from` onto `to`, or copies it with `keep`. Nothing the new title already has
/// is lost: a chapter read on either side stays read. All of it happens, or none.
///
/// The titles merged into the old one go under the new one, with what was read on them. An
/// old title that is itself merged into another gives its place there to the new one.
pub fn apply(conn: &mut Connection, from: i64, to: i64, options: &Options) -> Result<Outcome> {
    let tx = conn.transaction()?;
    let ends = ends(&tx, from, to)?;
    let to = ends.title;
    let stand = |id: i64| -> Result<Stand> {
        tx.query_row("SELECT in_library, added_at, merged_into, merged_at FROM manga WHERE id = ?1", [id], |r| {
            Ok(Stand { in_library: r.get(0)?, added_at: r.get(1)?, under: r.get(2)?, merged_at: r.get(3)? })
        })
        .optional()?
        .ok_or_else(no_title)
    };
    let (old, new) = (stand(from)?, stand(to)?);
    let now = now();
    let mut outcome = Outcome::default();
    // The title the new one goes under, where the old one was one of its sources.
    let head = old.under.filter(|head| *head != to && !new.in_library);
    // What belongs to the title that is followed goes there: its tracker links.
    let owner = head.unwrap_or(to);

    if options.chapters {
        for change in plan(&tx, &ends)? {
            tx.execute(
                "UPDATE chapters SET read = read OR ?2, bookmark = bookmark OR ?4, read_at = COALESCE(?5, read_at),
                     last_page_read = CASE WHEN ?2 THEN 0 WHEN ?3 > 0 THEN ?3 ELSE last_page_read END
                 WHERE id = ?1",
                params![change.id, change.read, change.page, change.bookmark, change.read_at.or(change.read.then_some(now))],
            )?;
            if let Some(opened) = change.opened {
                tx.execute(
                    "INSERT INTO history (chapter_id, manga_id, read_at) SELECT id, manga_id, ?2 FROM chapters WHERE id = ?1
                     ON CONFLICT(chapter_id) DO UPDATE SET read_at = MAX(read_at, excluded.read_at)",
                    params![change.id, opened],
                )?;
            }
            outcome.read += i64::from(change.read);
        }
        // Pages kept with a note go to the same chapter on the new side.
        let mut stmt = tx.prepare(&format!(
            "SELECT c.chapter_number, c.name, p.page, p.note, p.created_at FROM page_marks p JOIN chapters c ON c.id = p.chapter_id
             WHERE c.manga_id IN ({})",
            id_list(&ends.old)
        ))?;
        let marks: Vec<(f64, String, i64, String, i64)> =
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        if !marks.is_empty() {
            let mut there: HashMap<Key, i64> = HashMap::new();
            let mut stmt = tx.prepare(&format!(
                "SELECT id, chapter_number, name FROM chapters WHERE manga_id IN ({}) ORDER BY manga_id != ?1, source_order",
                id_list(&ends.new)
            ))?;
            for row in stmt.query_map([to], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?, r.get::<_, String>(2)?)))? {
                let (id, number, name) = row?;
                there.entry(key(number, &name)).or_insert(id);
            }
            drop(stmt);
            for (number, name, page, note, created_at) in marks {
                if let Some(chapter) = there.get(&key(number, &name)) {
                    outcome.marks += tx.execute(
                        "INSERT OR IGNORE INTO page_marks (chapter_id, page, note, created_at) VALUES (?1, ?2, ?3, ?4)",
                        params![chapter, page, note, created_at],
                    )? as i64;
                }
            }
        }
    }
    // What was edited by hand on the old title holds on the new one, where nothing was edited
    // there: the name, the people, the description, genres, status and the cover. A cover set
    // by hand names a file the caller copied over first (`Images::copy_cover`).
    let locks = |id: i64| -> Result<Vec<String>> {
        let text: Option<String> = tx.query_row("SELECT locked FROM manga WHERE id = ?1", [id], |r| r.get(0))?;
        Ok(text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default())
    };
    let (theirs, ours) = (locks(from)?, locks(to)?);
    let carried: Vec<&str> = crate::titles::LOCKABLE.into_iter().filter(|field| theirs.iter().any(|f| f == field) && !ours.iter().any(|f| f == field)).collect();
    for field in &carried {
        let column = if *field == "cover" { "thumbnail_url" } else { field };
        tx.execute(&format!("UPDATE manga SET {column} = (SELECT {column} FROM manga WHERE id = ?1) WHERE id = ?2"), [from, to])?;
    }
    if !carried.is_empty() {
        let all: Vec<&str> = crate::titles::LOCKABLE.into_iter().filter(|field| carried.contains(field) || ours.iter().any(|f| f == field)).collect();
        tx.execute("UPDATE manga SET locked = ?2 WHERE id = ?1", params![to, serde_json::json!(all).to_string()])?;
    }
    if options.categories {
        outcome.categories = tx
            .execute("INSERT OR IGNORE INTO manga_categories (manga_id, category_id) SELECT ?2, category_id FROM manga_categories WHERE manga_id = ?1", [from, to])?
            as i64;
    }
    if options.tracks {
        // The old title's link wins over one the new title has to the same tracker.
        outcome.tracks = tx.execute(
            "INSERT OR REPLACE INTO tracks (manga_id, tracker, library_id, media_id, url, title, last_chapter_read, total_chapters,
                 score, status, started_at, finished_at, error)
             SELECT ?2, tracker, library_id, media_id, url, title, last_chapter_read, total_chapters, score, status, started_at,
                 finished_at, error
             FROM tracks WHERE manga_id = ?1",
            [from, owner],
        )? as i64;
        if !options.keep {
            tx.execute("DELETE FROM tracks WHERE manga_id = ?1", [from])?;
        }
    }
    // How it is read goes along, where the new title has no say of its own yet, and which
    // scanlation groups are wanted: groups name themselves the same on every site.
    tx.execute(
        "UPDATE manga SET reader_mode = COALESCE(reader_mode, (SELECT reader_mode FROM manga WHERE id = ?1)),
             reader_fit = COALESCE(reader_fit, (SELECT reader_fit FROM manga WHERE id = ?1)),
             reader_prefs = COALESCE(reader_prefs, (SELECT reader_prefs FROM manga WHERE id = ?1)),
             auto_download = auto_download OR (SELECT auto_download FROM manga WHERE id = ?1),
             scanlators = COALESCE(scanlators, (SELECT scanlators FROM manga WHERE id = ?1)),
             dedupe = dedupe OR (SELECT dedupe FROM manga WHERE id = ?1),
             group_only = group_only OR (SELECT group_only FROM manga WHERE id = ?1),
             note = COALESCE(note, (SELECT note FROM manga WHERE id = ?1)),
             rating = COALESCE(rating, (SELECT rating FROM manga WHERE id = ?1))
         WHERE id = ?2",
        [from, to],
    )?;
    // Chapter numbers said not to be missing are the same ones on every source.
    tx.execute("INSERT OR IGNORE INTO gaps_hidden (manga_id, first, last) SELECT ?2, first, last FROM gaps_hidden WHERE manga_id = ?1", [from, to])?;
    // One of the old title's own sources leaves it to take its place.
    tx.execute("UPDATE manga SET merged_into = NULL, merged_at = NULL WHERE id = ?1 AND merged_into = ?2", [to, from])?;
    if head.is_some() || (old.in_library && !new.in_library) {
        let joined = old.added_at.unwrap_or(now);
        match head {
            Some(head) => {
                tx.execute("UPDATE manga SET merged_into = ?2 WHERE merged_into = ?1", [to, head])?;
                tx.execute("UPDATE manga SET merged_into = ?2, merged_at = ?3, added_at = ?4 WHERE id = ?1", params![to, head, old.merged_at, joined])?;
            }
            None => {
                tx.execute("UPDATE manga SET in_library = 1, added_at = ?2 WHERE id = ?1", params![to, joined])?;
            }
        }
        // The new title joins the library when the old one did, so its whole catalog would
        // count as found since then. What the old title had is not news: it keeps the time
        // the old title first saw it.
        for (chapter, seen) in seen_before(&tx, &ends, joined)? {
            tx.execute("UPDATE chapters SET fetched_at = MIN(fetched_at, ?2) WHERE id = ?1", params![chapter, seen])?;
        }
    }
    if !options.keep {
        // The other sources the old title was read from stay, under the new one.
        tx.execute("UPDATE manga SET merged_into = ?2 WHERE merged_into = ?1", [from, to])?;
        // Its chapters and saved files stay, as when a title is taken out of the library.
        // Its history goes, or the library would offer to go on reading it.
        tx.execute("UPDATE manga SET in_library = 0, added_at = NULL, merged_into = NULL, merged_at = NULL WHERE id = ?1", [from])?;
        for table in ["manga_categories", "update_errors", "history"] {
            tx.execute(&format!("DELETE FROM {table} WHERE manga_id = ?1"), [from])?;
        }
    }
    tx.commit()?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        conn
    }

    fn title(conn: &Connection, source: i64, in_library: bool) -> i64 {
        conn.execute(
            "INSERT INTO manga (source_id, url, title, in_library, added_at) VALUES (?1, '/t', 'Alpha', ?2, ?3)",
            params![source, in_library, in_library.then_some(1000)],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    /// Adds chapters as `(number, name, read)`, newest first.
    fn chapters(conn: &Connection, manga: i64, list: &[(f64, &str, bool)]) -> Vec<i64> {
        list.iter()
            .enumerate()
            .map(|(order, (number, name, read))| {
                conn.execute(
                    "INSERT INTO chapters (manga_id, url, name, chapter_number, source_order, fetched_at, read, read_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7)",
                    params![manga, format!("/c/{order}"), name, number, order as i64, read, read.then_some(500)],
                )
                .unwrap();
                conn.last_insert_rowid()
            })
            .collect()
    }

    fn state(conn: &Connection, manga: i64) -> Vec<(bool, i64, bool)> {
        let mut stmt = conn.prepare("SELECT read, last_page_read, bookmark FROM chapters WHERE manga_id = ?1 ORDER BY source_order").unwrap();
        let rows = stmt.query_map([manga], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        rows
    }

    fn count(conn: &Connection, sql: &str, id: i64) -> i64 {
        conn.query_row(sql, [id], |r| r.get(0)).unwrap()
    }

    #[test]
    fn progress_follows_the_numbers() {
        let mut conn = database();
        let (old, new) = (title(&conn, 1, true), title(&conn, 2, false));
        let had = chapters(&conn, old, &[(4.0, "Ch 4", false), (3.0, "Ch 3", true), (2.0, "Ch 2", false), (1.0, "Ch 1", true), (-1.0, "Prologue", true)]);
        conn.execute("UPDATE chapters SET last_page_read = 7, bookmark = 1 WHERE id = ?1", [had[0]]).unwrap();
        conn.execute("INSERT INTO history (chapter_id, manga_id, read_at) VALUES (?1, ?2, 900)", [had[0], old]).unwrap();
        // The other source splits chapter 2 in two, has one more, and names its extras its own way.
        let got = chapters(
            &conn,
            new,
            &[
                (5.0, "Five", false),
                (4.0, "Four", false),
                (3.0, "Three", false),
                (2.5, "Two, part two", false),
                (2.0, "Two", false),
                (1.0, "One", false),
                (-1.0, " prologue", false),
                (-1.0, "Extra", false),
            ],
        );

        // The new side was fetched after the old title joined the library.
        conn.execute("UPDATE chapters SET fetched_at = 2000 WHERE manga_id = ?1", [new]).unwrap();

        let seen = compare(&conn, old, new).unwrap();
        assert_eq!((seen.read, seen.from.read, seen.from.last_read, seen.to.latest, seen.to.chapters), (5, 3, 3.0, 5.0, 8));
        assert_eq!(state(&conn, new).iter().filter(|c| c.0).count(), 0, "comparing changes nothing");

        let outcome = apply(&mut conn, old, new, &Options::default()).unwrap();
        assert_eq!(outcome.read, 5);
        assert_eq!(
            state(&conn, new),
            [(false, 0, false), (false, 7, true), (true, 0, false), (true, 0, false), (true, 0, false), (true, 0, false), (true, 0, false), (false, 0, false)]
        );
        assert_eq!(count(&conn, "SELECT read_at FROM history WHERE chapter_id = ?1", got[1]), 900, "the history comes along");
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM history WHERE manga_id = ?1", old), 0);
        assert_eq!(count(&conn, "SELECT in_library FROM manga WHERE id = ?1", old), 0);
        assert_eq!(count(&conn, "SELECT added_at FROM manga WHERE id = ?1 AND in_library", new), 1000, "it keeps its place in the library");
        let seen: Vec<i64> = conn
            .prepare("SELECT fetched_at FROM chapters WHERE manga_id = ?1 ORDER BY source_order")
            .unwrap()
            .query_map([new], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(seen, [2000, 0, 0, 1000, 0, 0, 0, 2000], "only what the old title never had is news");
        assert_eq!(state(&conn, old).iter().filter(|c| c.0).count(), 3, "the old title keeps what it had");

        // Again changes nothing more, and what was read on the new side is never taken back.
        conn.execute("UPDATE chapters SET read = 1 WHERE id = ?1", [got[0]]).unwrap();
        assert_eq!(apply(&mut conn, old, new, &Options::default()).unwrap(), Outcome::default());
        assert!(state(&conn, new)[0].0);
    }

    #[test]
    fn the_rest_comes_along() {
        let mut conn = database();
        let (old, new) = (title(&conn, 1, true), title(&conn, 2, false));
        conn.execute_batch("INSERT INTO categories (id, name, position) VALUES (1, 'Action', 0), (2, 'Slow', 1)").unwrap();
        conn.execute("INSERT INTO manga_categories (manga_id, category_id) VALUES (?1, 1), (?1, 2), (?2, 2)", [old, new]).unwrap();
        conn.execute("INSERT INTO tracks (manga_id, tracker, media_id, title, last_chapter_read) VALUES (?1, 2, 77, 'Alpha', 3)", [old]).unwrap();
        conn.execute("INSERT INTO tracks (manga_id, tracker, media_id, title) VALUES (?1, 2, 5, 'Wrong one')", [new]).unwrap();
        conn.execute("UPDATE manga SET reader_mode = 'webtoon', auto_download = 1 WHERE id = ?1", [old]).unwrap();
        conn.execute("UPDATE manga SET reader_fit = 'height' WHERE id = ?1", [new]).unwrap();
        conn.execute("INSERT INTO update_errors (manga_id, error, at) VALUES (?1, 'gone', 1)", [old]).unwrap();

        let seen = compare(&conn, old, new).unwrap();
        assert_eq!((seen.categories, seen.tracks), (1, 1));

        // A copy leaves the old title as it was.
        let copy = Options { keep: true, ..Options::default() };
        assert_eq!(apply(&mut conn, old, new, &copy).unwrap(), Outcome { read: 0, categories: 1, tracks: 1, marks: 0 });
        assert_eq!(count(&conn, "SELECT media_id FROM tracks WHERE manga_id = ?1", new), 77);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM tracks WHERE manga_id = ?1", old), 1);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM manga_categories WHERE manga_id = ?1", old), 2);
        assert_eq!(count(&conn, "SELECT in_library FROM manga WHERE id = ?1", old), 1);
        let reader: (String, String, bool) =
            conn.query_row("SELECT reader_mode, reader_fit, auto_download FROM manga WHERE id = ?1", [new], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(reader, ("webtoon".to_owned(), "height".to_owned(), true));

        // A move empties it.
        apply(&mut conn, old, new, &Options::default()).unwrap();
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM manga_categories WHERE manga_id = ?1", new), 2);
        for table in ["tracks", "manga_categories", "update_errors"] {
            assert_eq!(count(&conn, &format!("SELECT COUNT(*) FROM {table} WHERE manga_id = ?1"), old), 0, "{table}");
        }
        assert_eq!(count(&conn, "SELECT in_library FROM manga WHERE id = ?1", old), 0);
    }

    #[test]
    fn notes_edits_and_groups_come_along() {
        let mut conn = database();
        let (old, new) = (title(&conn, 1, true), title(&conn, 2, false));
        let had = chapters(&conn, old, &[(2.0, "Ch 2", false), (1.0, "Ch 1", true)]);
        let got = chapters(&conn, new, &[(3.0, "Three", false), (2.0, "Two", false)]);
        conn.execute("INSERT INTO page_marks (chapter_id, page, note, created_at) VALUES (?1, 4, 'the map', 70), (?2, 0, 'gone', 71)", [had[0], had[1]]).unwrap();
        conn.execute(
            "UPDATE manga SET title = 'My name', author = 'Me', thumbnail_url = 'custom:ab', locked = '[\"title\",\"author\",\"cover\"]',
                 scanlators = '[\"Team A\"]', dedupe = 1, group_only = 1, note = 'Loved it', rating = 9 WHERE id = ?1",
            [old],
        )
        .unwrap();
        conn.execute("UPDATE manga SET author = 'Theirs', locked = '[\"author\"]' WHERE id = ?1", [new]).unwrap();

        let outcome = apply(&mut conn, old, new, &Options::default()).unwrap();
        assert_eq!(outcome.marks, 1, "chapter 1 is not on the new side");
        let note: String = conn.query_row("SELECT note FROM page_marks WHERE chapter_id = ?1 AND page = 4", [got[1]], |r| r.get(0)).unwrap();
        assert_eq!(note, "the map");
        type Row = (String, String, String, String, String, bool, bool);
        let row: Row = conn
            .query_row("SELECT title, author, thumbnail_url, locked, scanlators, dedupe, group_only FROM manga WHERE id = ?1", [new], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
            })
            .unwrap();
        assert_eq!(row.0, "My name", "a name given by hand comes along");
        assert_eq!(row.1, "Theirs", "what the new side edited stays");
        assert_eq!(row.2, "custom:ab");
        assert_eq!(row.3, r#"["title","author","cover"]"#);
        assert_eq!((row.4.as_str(), row.5, row.6), (r#"["Team A"]"#, true, true));
        let own: (String, i64) = conn.query_row("SELECT note, rating FROM manga WHERE id = ?1", [new], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(own, ("Loved it".into(), 9));
    }

    /// Merges titles into another, the way `titles::merge` does.
    fn merged(conn: &Connection, head: i64, others: &[i64]) {
        for (at, other) in others.iter().enumerate() {
            conn.execute("UPDATE manga SET merged_into = ?1, merged_at = ?2, in_library = 0, added_at = 1500 WHERE id = ?3", params![head, at as i64, other])
                .unwrap();
        }
    }

    fn under(conn: &Connection, id: i64) -> Option<i64> {
        conn.query_row("SELECT merged_into FROM manga WHERE id = ?1", [id], |r| r.get(0)).unwrap()
    }

    fn in_library(conn: &Connection) -> Vec<i64> {
        let mut stmt = conn.prepare("SELECT id FROM manga WHERE in_library ORDER BY id").unwrap();
        let ids = stmt.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        ids
    }

    #[test]
    fn merged_sources_move_along() {
        let mut conn = database();
        let (old, extra, new) = (title(&conn, 1, true), title(&conn, 2, false), title(&conn, 3, false));
        merged(&conn, old, &[extra]);
        chapters(&conn, old, &[(1.0, "One", true)]);
        // Read further on the source merged in, with a bookmark and a page kept there.
        let theirs = chapters(&conn, extra, &[(3.0, "Three", false), (2.0, "Two", true), (1.0, "One", false)]);
        conn.execute("UPDATE chapters SET last_page_read = 6, bookmark = 1 WHERE id = ?1", [theirs[0]]).unwrap();
        conn.execute("INSERT INTO page_marks (chapter_id, page, note, created_at) VALUES (?1, 4, 'the map', 70)", [theirs[0]]).unwrap();
        conn.execute("INSERT INTO gaps_hidden (manga_id, first, last) VALUES (?1, 7, 9)", [old]).unwrap();
        let got = chapters(&conn, new, &[(4.0, "Four", false), (3.0, "Three", false), (2.0, "Two", false), (1.0, "One", false)]);

        let seen = compare(&conn, old, new).unwrap();
        assert_eq!((seen.read, seen.from.read, seen.from.latest, seen.from.last_read), (2, 2, 3.0, 2.0), "both sources count as the title");
        let outcome = apply(&mut conn, old, new, &Options::default()).unwrap();
        assert_eq!((outcome.read, outcome.marks), (2, 1));
        assert_eq!(state(&conn, new), [(false, 0, false), (false, 6, true), (true, 0, false), (true, 0, false)]);
        assert_eq!(count(&conn, "SELECT page FROM page_marks WHERE chapter_id = ?1", got[1]), 4);
        assert_eq!(count(&conn, "SELECT last FROM gaps_hidden WHERE manga_id = ?1", new), 9);
        assert_eq!(in_library(&conn), [new]);
        assert_eq!((under(&conn, extra), under(&conn, old)), (Some(new), None), "the other source is read under the new title");
        assert_eq!(state(&conn, extra).iter().filter(|c| c.0).count(), 1, "with what was read on it");
    }

    #[test]
    fn a_source_of_the_title_takes_its_place() {
        let mut conn = database();
        let (old, extra, third) = (title(&conn, 1, true), title(&conn, 2, false), title(&conn, 3, false));
        merged(&conn, old, &[extra, third]);
        chapters(&conn, old, &[(2.0, "Two", true), (1.0, "One", true)]);
        chapters(&conn, extra, &[(2.0, "Two", false), (1.0, "One", false)]);

        apply(&mut conn, old, extra, &Options::default()).unwrap();
        assert_eq!(in_library(&conn), [extra]);
        assert_eq!((under(&conn, extra), under(&conn, third), under(&conn, old)), (None, Some(extra), None));
        assert!(state(&conn, extra).iter().all(|c| c.0));
    }

    #[test]
    fn onto_a_title_merged_into_another() {
        let mut conn = database();
        let (old, other, part) = (title(&conn, 1, true), title(&conn, 2, true), title(&conn, 3, false));
        merged(&conn, other, &[part]);
        chapters(&conn, old, &[(1.0, "One", true)]);
        chapters(&conn, part, &[(1.0, "One", false)]);
        conn.execute("INSERT INTO tracks (manga_id, tracker, media_id) VALUES (?1, 2, 77)", [old]).unwrap();

        assert!(compare(&conn, old, part).unwrap().to.in_library);
        assert_eq!(lands_on(&conn, old, part).unwrap(), other);
        apply(&mut conn, old, part, &Options::default()).unwrap();
        assert_eq!(in_library(&conn), [other], "no card of its own for a title that shows under another");
        assert_eq!(under(&conn, part), Some(other));
        assert!(state(&conn, part)[0].0);
        assert_eq!(count(&conn, "SELECT media_id FROM tracks WHERE manga_id = ?1", other), 77);
    }

    #[test]
    fn one_source_of_a_title_is_replaced() {
        let mut conn = database();
        let (whole, dead, new) = (title(&conn, 1, true), title(&conn, 2, false), title(&conn, 3, false));
        merged(&conn, whole, &[dead]);
        chapters(&conn, dead, &[(2.0, "Two", false), (1.0, "One", true)]);
        chapters(&conn, new, &[(3.0, "Three", false), (2.0, "Two", false), (1.0, "One", false)]);
        conn.execute("UPDATE chapters SET fetched_at = 2000 WHERE manga_id = ?1", [new]).unwrap();

        apply(&mut conn, dead, new, &Options::default()).unwrap();
        assert_eq!(in_library(&conn), [whole]);
        assert_eq!((under(&conn, new), under(&conn, dead)), (Some(whole), None));
        assert_eq!(count(&conn, "SELECT added_at FROM manga WHERE id = ?1", new), 1500);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM chapters WHERE manga_id = ?1 AND fetched_at > 1500", new), 1, "only what the old source never had is news");
        assert!(state(&conn, new)[2].0);
    }

    #[test]
    fn what_is_left_out_stays() {
        let mut conn = database();
        let (old, new) = (title(&conn, 1, true), title(&conn, 2, false));
        chapters(&conn, old, &[(1.0, "Ch 1", true)]);
        chapters(&conn, new, &[(1.0, "Ch 1", false)]);
        conn.execute("INSERT INTO categories (id, name, position) VALUES (1, 'Action', 0)", []).unwrap();
        conn.execute("INSERT INTO manga_categories (manga_id, category_id) VALUES (?1, 1)", [old]).unwrap();
        conn.execute("INSERT INTO tracks (manga_id, tracker, media_id) VALUES (?1, 2, 77)", [old]).unwrap();

        let bare = Options { chapters: false, categories: false, tracks: false, keep: false };
        assert_eq!(apply(&mut conn, old, new, &bare).unwrap(), Outcome::default());
        assert!(!state(&conn, new)[0].0);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM manga_categories WHERE manga_id = ?1", new), 0);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM tracks WHERE manga_id = ?1", old), 1, "a link that is not moved is not dropped");
        assert_eq!(count(&conn, "SELECT in_library FROM manga WHERE id = ?1", new), 1);

        assert_eq!(apply(&mut conn, old, old, &bare).unwrap_err().status, 400);
        assert_eq!(apply(&mut conn, old, 999, &bare).unwrap_err().status, 404);
        assert!(compare(&conn, 999, new).is_err_and(|e| e.status == 404));
    }
}
