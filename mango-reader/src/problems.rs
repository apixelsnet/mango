//! What is wrong and stays wrong: titles whose source fails, chapters that cannot be saved,
//! backups that are not made. Failures are sorted into a few kinds, so the screens can say
//! what to do about them, and the owner is told of the ones that last, if they ask for that.

use crate::{
    backups,
    db::{now, Db},
    error::{AppError, Result},
    library::FOLLOWED,
    notify::Notifier,
    offsite, settings,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{collections::HashMap, time::Duration};

/// Whether the owner is told of problems that last, where new chapters are told of.
pub const TELL: &str = "notify.problems";

/// The site cannot be reached or answers with an error of its own.
pub const DOWN: &str = "down";
/// The site checks that a person is asking: passed in the source's web view.
pub const CHECK: &str = "check";
/// The site turns this server away.
pub const BLOCKED: &str = "blocked";
/// The site asks for fewer requests.
pub const BUSY: &str = "busy";
/// No answer in time.
pub const SLOW: &str = "slow";
/// The site has no such page any more.
pub const GONE: &str = "gone";
/// The source lists no chapters for a title that had some.
pub const EMPTY: &str = "empty";
/// The extension is missing, or lacks something it needs.
pub const EXTENSION: &str = "extension";
/// Not asked, because the source had just failed for other titles.
pub const UNCHECKED: &str = "unchecked";
/// This server's disk is full.
pub const DISK: &str = "disk";
/// Anything else.
pub const ERROR: &str = "error";

/// Seconds until a title that failed is asked again, by how often in a row it has. After
/// these it waits for the next run, as every title does.
const AGAIN: [i64; 2] = [30 * 60, 2 * 3600];
/// Failures in a row after which a title counts as having a problem, not a hiccup.
const LASTING: i64 = 3;
/// A source that failed this long is told of.
const TOLD_AFTER: i64 = 3 * 86_400;
const LOOK_EVERY: Duration = Duration::from_secs(10 * 60);

/// Which kind of failure this is.
pub fn kind(e: &AppError) -> &'static str {
    match e.code.as_str() {
        "unknown_source" | "needs_optional_module" | "not_implemented" | "bad_extension" => return EXTENSION,
        "timeout" | "host_timeout" => return SLOW,
        "no_chapters" => return EMPTY,
        "source_busy" => return BUSY,
        "site_check" => return CHECK,
        "site_refuses" => return BLOCKED,
        _ => {}
    }
    let text = e.message.to_ascii_lowercase();
    if text.contains("cloudflare") {
        return CHECK;
    }
    match status(&text) {
        Some(401 | 403 | 451) => return BLOCKED,
        Some(404 | 410) => return GONE,
        Some(429) => return BUSY,
        Some(500..=599) => return DOWN,
        _ => {}
    }
    if ["failed to connect", "unable to resolve", "connection re", "no route to host", "unknownhost", "unexpected end of stream"]
        .iter()
        .any(|sign| text.contains(sign))
    {
        return DOWN;
    }
    if text.contains("timeout") || text.contains("timed out") {
        return SLOW;
    }
    ERROR
}

/// The HTTP status a message names, as "HTTP 503" or "HTTP error 404". Takes lower case.
fn status(text: &str) -> Option<u16> {
    let after = &text[text.find("http ")? + 5..];
    let digits: String = after.trim_start_matches("error ").chars().take_while(char::is_ascii_digit).collect();
    (digits.len() == 3).then(|| digits.parse().ok())?
}

/// Whether a failure is the whole site's rather than one page's.
pub fn outage(kind: &str) -> bool {
    matches!(kind, DOWN | CHECK | BLOCKED | BUSY | SLOW)
}

/// Notes that a title could not be checked, and when it is asked again.
pub fn failed(conn: &Connection, manga: i64, e: &AppError, at: i64) -> Result<()> {
    let kind = kind(e);
    // Asking again soon does not bring back a page or an extension that is gone.
    let hopeless = matches!(kind, GONE | EXTENSION);
    conn.execute(
        "INSERT INTO update_errors (manga_id, error, at, kind, since, retry_at) VALUES (?1, ?2, ?3, ?4, ?3, CASE WHEN ?5 THEN NULL ELSE ?3 + ?6 END)
         ON CONFLICT(manga_id) DO UPDATE SET error = excluded.error, at = excluded.at, kind = excluded.kind, tries = tries + 1,
             retry_at = CASE WHEN tries = 1 AND NOT ?5 THEN ?3 + ?7 ELSE NULL END",
        params![manga, e.message, at, kind, hopeless, AGAIN[0], AGAIN[1]],
    )?;
    Ok(())
}

/// Notes a title left out of a run because its source had just failed for others. A title
/// that failed itself keeps its own reason, which also keeps it last in the next run.
pub fn unchecked(conn: &Connection, manga: i64, why: &str, at: i64) -> Result<()> {
    conn.execute(
        &format!(
            "INSERT INTO update_errors (manga_id, error, at, kind, since, retry_at) VALUES (?1, ?2, ?3, '{UNCHECKED}', ?3, ?3 + ?4)
             ON CONFLICT(manga_id) DO UPDATE SET
                 error = CASE WHEN kind = '{UNCHECKED}' THEN excluded.error ELSE error END,
                 at = CASE WHEN kind = '{UNCHECKED}' THEN excluded.at ELSE at END,
                 tries = tries + 1,
                 retry_at = CASE WHEN tries = 1 THEN ?3 + ?5 ELSE NULL END"
        ),
        params![manga, why, at, AGAIN[0], AGAIN[1]],
    )?;
    Ok(())
}

/// Has the titles of a source that turned this server away asked again soon: something was done about it.
pub fn again(conn: &Connection, source: i64) -> Result<()> {
    conn.execute(
        &format!("UPDATE update_errors SET retry_at = ?1 WHERE kind IN ('{CHECK}', '{BLOCKED}', '{UNCHECKED}') AND manga_id IN (SELECT id FROM manga WHERE source_id = ?2)"),
        params![now(), source],
    )?;
    Ok(())
}

/// Whether opening the source's site in a web view may help: it checks who asks, or wants a
/// sign-in. A site that turns this server's address away does so there too, and a source that
/// opens a web view of its own needs that one.
pub fn web_view_helps(e: &AppError) -> bool {
    let text = e.message.to_ascii_lowercase();
    e.code != "site_refuses"
        && !text.contains("needs the web view, which is")
        && (matches!(kind(e), CHECK | BLOCKED) || text.contains("webview") || text.contains("web view"))
}

/// The titles whose time to be asked again has come.
pub fn due(conn: &Connection, at: i64) -> Result<Vec<i64>> {
    ids(conn, "e.retry_at <= ?1", at)
}

/// The titles that failed, of one source or of all.
pub fn of_source(conn: &Connection, source: Option<i64>) -> Result<Vec<i64>> {
    match source {
        Some(source) => ids(conn, "m.source_id = ?1", source),
        None => ids(conn, "?1 = 0", 0),
    }
}

fn ids(conn: &Connection, which: &str, value: i64) -> Result<Vec<i64>> {
    let mut stmt = conn
        .prepare(&format!("SELECT m.id FROM update_errors e JOIN manga m ON m.id = e.manga_id JOIN sources s ON s.id = m.source_id WHERE {FOLLOWED} AND {which}"))?;
    let ids = stmt.query_map([value], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// How many followed titles could not be checked, those without an extension aside.
pub fn count(conn: &Connection) -> Result<usize> {
    Ok(ids(conn, "?1 = 0", 0)?.len())
}

/// A title that could not be checked, as its own page tells it.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Trouble {
    pub kind: String,
    pub error: String,
    pub since: i64,
}

pub fn of_title(conn: &Connection, manga: i64) -> Result<Option<Trouble>> {
    Ok(conn
        .query_row("SELECT kind, error, since FROM update_errors WHERE manga_id = ?1", [manga], |r| {
            Ok(Trouble { kind: r.get(0)?, error: r.get(1)?, since: r.get(2)? })
        })
        .optional()?)
}

/// The library titles with a problem that lasts, or that trying again does not mend: its
/// kind by title. A problem of a title merged into another counts for that one.
pub fn lasting(conn: &Connection) -> Result<HashMap<i64, String>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT COALESCE(m.merged_into, m.id), CASE WHEN s.id IS NULL THEN '{EXTENSION}' ELSE e.kind END
         FROM manga m LEFT JOIN sources s ON s.id = m.source_id LEFT JOIN update_errors e ON e.manga_id = m.id
         WHERE {FOLLOWED} AND (s.id IS NULL OR e.kind IN ('{GONE}', '{EMPTY}', '{EXTENSION}') OR e.tries >= {LASTING})"
    ))?;
    let found = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(found)
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Failing {
    pub manga_id: i64,
    pub title: String,
    pub kind: String,
    pub error: String,
    pub at: Option<i64>,
}

/// What is wrong with one source, and the titles it keeps from being checked.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub source_id: String,
    /// None when nothing here knows the source's name.
    pub source_name: Option<String>,
    /// The extension the source comes from: the one installed, or one a store offers.
    pub pkg: Option<String>,
    /// The kind most of its titles failed by.
    pub kind: String,
    pub error: String,
    /// None for an extension that is not installed: nothing says when it went.
    pub since: Option<i64>,
    /// When it is asked again, if before the next run.
    pub retry_at: Option<i64>,
    /// A store has a newer version of the extension.
    pub update_available: bool,
    pub titles: Vec<Failing>,
}

/// The sources that keep followed titles from being checked, the ones that hold up most titles first.
pub fn by_source(conn: &Connection) -> Result<Vec<Problem>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT m.source_id, COALESCE(s.name, (SELECT name FROM catalog_sources WHERE source_id = m.source_id LIMIT 1)),
                COALESCE(s.pkg, (SELECT pkg FROM catalog_sources WHERE source_id = m.source_id LIMIT 1)),
                EXISTS (SELECT 1 FROM extensions x JOIN catalog c ON c.store_id = x.store_id AND c.pkg = x.pkg WHERE x.pkg = s.pkg AND c.version_code > x.version_code),
                m.id, m.title, CASE WHEN s.id IS NULL THEN '{EXTENSION}' ELSE e.kind END,
                CASE WHEN s.id IS NULL THEN 'Its extension is not installed' ELSE e.error END,
                CASE WHEN s.id IS NULL THEN NULL ELSE e.at END, CASE WHEN s.id IS NULL THEN NULL ELSE e.since END,
                CASE WHEN s.id IS NULL THEN NULL ELSE e.retry_at END
         FROM manga m LEFT JOIN sources s ON s.id = m.source_id LEFT JOIN update_errors e ON e.manga_id = m.id
         WHERE {FOLLOWED} AND (s.id IS NULL OR e.manga_id IS NOT NULL)
         ORDER BY m.source_id, m.title COLLATE NOCASE"
    ))?;
    let mut problems: Vec<Problem> = Vec::new();
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let source_id = r.get::<_, i64>(0)?.to_string();
        let title = Failing { manga_id: r.get(4)?, title: r.get(5)?, kind: r.get(6)?, error: r.get(7)?, at: r.get(8)? };
        let (since, retry_at): (Option<i64>, Option<i64>) = (r.get(9)?, r.get(10)?);
        match problems.last_mut().filter(|problem| problem.source_id == source_id) {
            Some(problem) => {
                problem.titles.push(title);
                problem.since = problem.since.min(since);
                problem.retry_at = [problem.retry_at, retry_at].into_iter().flatten().min();
            }
            None => problems.push(Problem {
                source_id,
                source_name: r.get(1)?,
                pkg: r.get(2)?,
                kind: String::new(),
                error: String::new(),
                since,
                retry_at,
                update_available: r.get(3)?,
                titles: vec![title],
            }),
        }
    }
    for problem in &mut problems {
        // The titles not asked say nothing of what is wrong; the ones that failed do.
        let told: Vec<&Failing> = problem.titles.iter().filter(|title| title.kind != UNCHECKED).collect();
        let told = if told.is_empty() { problem.titles.iter().collect() } else { told };
        let often = |kind: &str| told.iter().filter(|title| title.kind == kind).count();
        let most = told.iter().rev().max_by_key(|title| often(&title.kind)).expect("a problem has a title");
        (problem.kind, problem.error) = (most.kind.clone(), most.error.clone());
    }
    problems.sort_by_key(|problem| std::cmp::Reverse(problem.titles.len()));
    Ok(problems)
}

/// What the owner should hear of: a name to know each by, and a sentence.
fn worth_telling(conn: &Connection, at: i64) -> Result<Vec<(String, String)>> {
    let mut list = Vec::new();
    for problem in by_source(conn)? {
        let Some(since) = problem.since.filter(|since| at - since >= TOLD_AFTER) else { continue };
        let titles = match problem.titles.len() {
            1 => format!("\"{}\"", problem.titles[0].title),
            n => format!("{n} titles"),
        };
        let name = problem.source_name.as_deref().unwrap_or("A source");
        list.push((format!("source:{}", problem.source_id), format!("{name}: {titles} not checked for {} days. {}", (at - since) / 86_400, problem.error)));
    }
    if let Some(failure) = settings::get::<backups::Failure>(conn, backups::FAILED) {
        list.push(("backup".into(), format!("The backup could not be made: {}", failure.error)));
    }
    if let Some(sent) = settings::get::<offsite::Sent>(conn, offsite::LAST).filter(|sent| !sent.ok) {
        list.push(("offsite".into(), format!("The backup could not be copied off this server: {}", sent.error.as_deref().unwrap_or("no answer"))));
    }
    let full: Option<String> = conn.query_row(&format!("SELECT error FROM downloads WHERE kind = '{DISK}' LIMIT 1"), [], |r| r.get(0)).optional()?;
    if let Some(error) = full {
        list.push(("disk".into(), format!("Downloads stopped. {error}")));
    }
    Ok(list)
}

/// The problems not told of yet. The ones told of that are over are forgotten.
fn news(conn: &Connection, at: i64) -> Result<Vec<(String, String)>> {
    let found = worth_telling(conn, at)?;
    let told: Vec<String> = conn.prepare("SELECT name FROM alerts")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for over in told.iter().filter(|name| !found.iter().any(|(found, _)| found == *name)) {
        conn.execute("DELETE FROM alerts WHERE name = ?1", [over])?;
    }
    Ok(found.into_iter().filter(|(name, _)| !told.contains(name)).collect())
}

/// Tells the owner of each problem that lasts, once, when they asked for it. Never returns.
pub async fn watch(db: Db, notifier: Notifier) {
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        if let Err(e) = look(&db, &notifier).await {
            tracing::warn!("problems: {e}");
        }
    }
}

async fn look(db: &Db, notifier: &Notifier) -> Result<()> {
    let list = db.call(|conn| if settings::get::<bool>(conn, TELL).unwrap_or(false) { news(conn, now()) } else { Ok(Vec::new()) }).await?;
    if list.is_empty() {
        return Ok(());
    }
    let (names, lines): (Vec<String>, Vec<String>) = list.into_iter().unzip();
    // Told nowhere, it stays news.
    if !notifier.problems(&lines).await {
        return Ok(());
    }
    db.call(move |conn| {
        for name in &names {
            conn.execute("INSERT OR REPLACE INTO alerts (name, at) VALUES (?1, ?2)", params![name, now()])?;
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        conn.execute_batch(
            "INSERT INTO extensions (pkg, name, version_name, version_code, lib, content_warning, installed_at, updated_at) VALUES ('p', 'P', '1', 1, '1.6', 0, 0, 0);
             INSERT INTO sources (id, pkg, name, lang, supports_latest) VALUES (7, 'p', 'Seven', 'en', 1);
             INSERT INTO manga (id, source_id, url, title, in_library) VALUES
                 (1, 7, '/1', 'One', 1), (2, 7, '/2', 'Two', 1), (3, 7, '/3', 'Three', 1), (4, 9, '/4', 'Lost', 1), (5, 7, '/5', 'Seen only', 0);",
        )
        .unwrap();
        conn
    }

    fn error(code: &str, message: &str) -> AppError {
        AppError::new(502, code, message)
    }

    #[test]
    fn a_web_view_is_offered_where_it_helps() {
        for (code, message, helps) in [
            ("site_check", "The site checks that a person is asking", true),
            ("source_error", "The site answered HTTP 403", true),
            ("source_error", "Open in WebView and sign in", true),
            ("site_refuses", "The site turns this server away (Cloudflare). A web view does not change that", false),
            ("source_error", "This source needs the web view, which is switched off", false),
            ("source_error", "The site answered HTTP 404", false),
            ("source_error", "The site answered HTTP 503", false),
        ] {
            assert_eq!(web_view_helps(&error(code, message)), helps, "{message}");
        }
    }

    #[test]
    fn failures_have_a_kind() {
        for (code, message, wanted) in [
            ("source_error", "The site answered HTTP 503", DOWN),
            ("source_error", "The site answered HTTP 403", BLOCKED),
            ("source_error", "HTTP error 404", GONE),
            ("source_error", "The site answered HTTP 429", BUSY),
            ("source_error", "The site's Cloudflare check stopped this request", CHECK),
            ("site_check", "The site checks that a person is asking", CHECK),
            ("site_refuses", "The site turns this server away (Cloudflare)", BLOCKED),
            ("source_error", "Failed to connect to example.org/192.0.2.1:443", DOWN),
            ("source_error", "Unable to resolve host \"example.org\"", DOWN),
            ("source_error", "Read timed out", SLOW),
            ("timeout", "The source did not answer in time", SLOW),
            ("unknown_source", "No installed extension provides this source", EXTENSION),
            ("no_chapters", "", EMPTY),
            ("source_error", "Expected a list at $.data", ERROR),
            ("source_error", "http ünicode", ERROR),
        ] {
            assert_eq!(kind(&error(code, message)), wanted, "{message}");
        }
    }

    #[test]
    fn a_title_is_tried_again_twice_then_waits() {
        let conn = database();
        let down = error("source_error", "The site answered HTTP 503");
        failed(&conn, 1, &down, 1000).unwrap();
        assert!(due(&conn, 1000 + AGAIN[0] - 1).unwrap().is_empty());
        assert_eq!(due(&conn, 1000 + AGAIN[0]).unwrap(), [1]);
        assert!(!lasting(&conn).unwrap().contains_key(&1), "one failure is a hiccup");
        failed(&conn, 1, &down, 3000).unwrap();
        assert_eq!(due(&conn, 3000 + AGAIN[1]).unwrap(), [1]);
        failed(&conn, 1, &down, 20_000).unwrap();
        assert!(due(&conn, i64::MAX).unwrap().is_empty(), "from now on it waits for the runs");
        assert_eq!(of_title(&conn, 1).unwrap().unwrap().since, 1000, "it says since when");
        assert_eq!(lasting(&conn).unwrap()[&1], DOWN);

        failed(&conn, 2, &error("source_error", "The site answered HTTP 404"), 1000).unwrap();
        assert!(due(&conn, i64::MAX).unwrap().is_empty(), "a page that is gone is not asked for again soon");
        // A title not in the library is nobody's problem, and one without its extension cannot be asked.
        failed(&conn, 5, &down, 1000).unwrap();
        failed(&conn, 4, &down, 1000).unwrap();
        assert!(due(&conn, i64::MAX).unwrap().is_empty());
    }

    #[test]
    fn a_title_not_asked_keeps_its_own_reason_and_moves_on() {
        let conn = database();
        failed(&conn, 1, &error("source_error", "boom"), 1000).unwrap();
        unchecked(&conn, 1, "Not checked", 3000).unwrap();
        unchecked(&conn, 2, "Not checked", 3000).unwrap();
        assert_eq!(of_title(&conn, 1).unwrap().unwrap().error, "boom");
        assert_eq!(of_title(&conn, 2).unwrap().unwrap().kind, UNCHECKED);
        assert_eq!(due(&conn, 3000 + AGAIN[0]).unwrap(), [2], "the first waits longer now, or it would be asked every minute");
    }

    #[test]
    fn problems_go_by_source() {
        let conn = database();
        failed(&conn, 1, &error("source_error", "The site answered HTTP 503"), 1000).unwrap();
        failed(&conn, 2, &error("source_error", "The site answered HTTP 503"), 2000).unwrap();
        unchecked(&conn, 3, "Not checked", 2000).unwrap();
        let found = by_source(&conn).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].source_name.as_deref(), found[0].kind.as_str(), found[0].since, found[0].titles.len()), (Some("Seven"), DOWN, Some(1000), 3));
        assert_eq!((found[1].source_id.as_str(), found[1].kind.as_str(), found[1].since), ("9", EXTENSION, None), "no extension");
        assert_eq!(of_source(&conn, Some(7)).unwrap().len(), 3);
        assert_eq!(of_source(&conn, None).unwrap().len(), 3);
        assert_eq!(lasting(&conn).unwrap()[&4], EXTENSION);
    }

    #[test]
    fn a_problem_is_told_of_once() {
        let conn = database();
        let day = 86_400;
        failed(&conn, 1, &error("source_error", "The site answered HTTP 503"), 1000).unwrap();
        assert!(news(&conn, 1000 + 2 * day).unwrap().is_empty(), "two days may pass");
        let told = news(&conn, 1000 + 3 * day).unwrap();
        assert_eq!(told, [("source:7".to_owned(), "Seven: \"One\" not checked for 3 days. The site answered HTTP 503".to_owned())]);
        conn.execute("INSERT INTO alerts VALUES ('source:7', 5)", []).unwrap();
        assert!(news(&conn, 1000 + 4 * day).unwrap().is_empty());
        conn.execute("DELETE FROM update_errors", []).unwrap();
        news(&conn, 1000 + 5 * day).unwrap();
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM alerts", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "over, so it can be told of again");
        settings::set(&conn, backups::FAILED, &serde_json::json!({ "at": 5, "error": "no room" })).unwrap();
        assert_eq!(news(&conn, 10).unwrap()[0].0, "backup");
    }
}
