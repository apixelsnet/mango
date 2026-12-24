//! What an admin keeps from an account: 18+ or mixed extensions, or every source but
//! those picked.
//!
//! The limits are kept in the account's own database. A limited account has no stores
//! and no say over extensions: it is given the ones the admins have. Two things hold
//! the limits. `guard` stands before every route and looks up the source behind the
//! title or chapter asked for. `settle` marks the titles past the limits as barred,
//! which leaves them out of the library and every list, and takes the mark away again
//! when the limits allow them.

use crate::{
    db::{self, Db},
    error::{AppError, Result},
    local::PKG as LOCAL_PKG,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

/// Where an account's limits are kept, in its `state` table, which no route shows or changes.
const KEY: &str = "limits";

/// How far the content of an account's sources may go, by the rating of their extensions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Content {
    #[default]
    Everything,
    /// No extension rated 18+.
    Mixed,
    /// Nor one that has some 18+ titles among others.
    Safe,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub content: Content,
    /// The only sources the account may use, by id. None: any.
    pub sources: Option<Vec<String>>,
}

impl Limits {
    pub fn any(&self) -> bool {
        self.content != Content::Everything || self.sources.is_some()
    }

    /// Whether a source is within the limits. `rating` is its extension's; None when the
    /// extension is not installed, so that nobody knows.
    fn allow(&self, source: i64, rating: Option<i64>) -> bool {
        let rated = match (self.content, rating) {
            (Content::Everything, _) => true,
            (_, None) => false,
            (Content::Mixed, Some(rating)) => rating <= 2,
            (Content::Safe, Some(rating)) => rating <= 1,
        };
        rated && self.sources.as_ref().is_none_or(|ids| ids.contains(&source.to_string()))
    }

    pub fn allows(&self, conn: &Connection, source: i64) -> Result<bool> {
        if !self.any() {
            return Ok(true);
        }
        let rating = conn
            .prepare_cached("SELECT e.content_warning FROM sources s JOIN extensions e ON e.pkg = s.pkg WHERE s.id = ?1")?
            .query_row([source], |r| r.get(0))
            .optional()?;
        Ok(self.allow(source, rating))
    }
}

/// An account's limits, at hand for every request.
#[derive(Clone, Default)]
pub struct Held(Arc<RwLock<Limits>>);

impl Held {
    pub fn load(db: &Db) -> Result<Self> {
        let limits = db.now(|conn| read(conn))?;
        Ok(Self(Arc::new(RwLock::new(limits))))
    }

    pub fn get(&self) -> Limits {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Takes over new limits, for the requests to come first and then for what is stored.
    pub async fn set(&self, db: &Db, limits: Limits) -> Result<()> {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = limits.clone();
        db.call(move |conn| {
            match limits.any() {
                true => db::set_state(conn, KEY, &serde_json::to_string(&limits).map_err(|e| AppError::internal(e.to_string()))?)?,
                false => db::forget_state(conn, KEY)?,
            }
            settle(conn)
        })
        .await
    }
}

fn read(conn: &Connection) -> Result<Limits> {
    match db::state(conn, KEY)? {
        None => Ok(Limits::default()),
        // Limits that cannot be read are not taken for none.
        Some(text) => Ok(serde_json::from_str(&text).unwrap_or(Limits { content: Content::Safe, sources: Some(Vec::new()) })),
    }
}

/// Marks what is past the account's limits as barred, and lets go of what no longer is.
/// Runs when the limits change, and after whatever brings in titles or changes extensions.
pub fn settle(conn: &mut Connection) -> Result<()> {
    let limits = read(conn)?;
    let tx = conn.transaction()?;
    let sources = tx.prepare("SELECT DISTINCT source_id FROM manga")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
    for source in sources {
        if limits.allows(&tx, source)? {
            tx.execute("UPDATE manga SET barred = 0, in_library = (barred = 2) WHERE source_id = ?1 AND barred <> 0", [source])?;
        } else {
            tx.execute("UPDATE manga SET barred = 1 + in_library, in_library = 0 WHERE source_id = ?1 AND barred = 0", [source])?;
        }
    }
    tx.execute("DELETE FROM downloads WHERE chapter_id IN (SELECT c.id FROM chapters c JOIN manga m ON m.id = c.manga_id WHERE m.barred <> 0)", [])?;
    tx.commit()?;
    Ok(())
}

/// Refuses what a limited account asks for past its limits. `path` is a route's, under
/// `/api` or `/opds`. An id that is no number is refused here, as the route would.
pub fn guard(conn: &Connection, limits: &Limits, path: &str) -> Result<()> {
    let mut parts = path.split('/').filter(|part| !part.is_empty()).skip_while(|part| matches!(*part, "api" | "opds" | "v1.2"));
    let id = |part: Option<&str>| part.and_then(|part| part.parse::<i64>().ok()).ok_or_else(|| AppError::not_found("No such endpoint"));
    let source = |source: i64| if limits.allows(conn, source)? { Ok(()) } else { Err(past()) };
    let source_of = |sql: &str, id: i64| -> Result<()> {
        // What is not there is the route's to say.
        conn.prepare_cached(sql)?.query_row([id], |r| r.get(0)).optional()?.map_or(Ok(()), source)
    };
    let title = |id: i64| source_of("SELECT source_id FROM manga WHERE id = ?1", id);
    let what = parts.next().unwrap_or_default();
    let first = parts.next();
    match what {
        "stores" | "catalog" | "extensions" => Err(admins()),
        "sources" if first.is_some() => {
            source(id(first)?)?;
            match parts.next() {
                Some("preferences") => Err(admins()),
                _ => Ok(()),
            }
        }
        "manga" => {
            title(id(first)?)?;
            // Merging and moving name a second title.
            match (parts.next(), parts.next()) {
                (Some("merge" | "migrate"), other) => title(id(other)?),
                _ => Ok(()),
            }
        }
        "chapters" => source_of("SELECT m.source_id FROM chapters c JOIN manga m ON m.id = c.manga_id WHERE c.id = ?1", id(first)?),
        _ => Ok(()),
    }
}

fn past() -> AppError {
    AppError::new(403, "limited", "An admin has not opened this source to your account")
}

fn admins() -> AppError {
    AppError::new(403, "limited", "An admin looks after this account’s sources")
}

/// An installed extension with its sources, on its way from one account to another.
#[derive(Clone, Debug)]
pub struct Given {
    pub pkg: String,
    pub name: String,
    pub rating: i64,
    /// Name, version code and API version, then the icon.
    version: (String, i64, String),
    icon: Option<String>,
    pub sources: Vec<GivenSource>,
}

#[derive(Clone, Debug)]
pub struct GivenSource {
    pub id: i64,
    pub name: String,
    pub lang: String,
    base_url: Option<String>,
    supports_latest: bool,
}

/// The extensions an account has, the local source among them.
pub fn extensions(conn: &Connection) -> Result<Vec<Given>> {
    let mut sources = conn.prepare("SELECT id, name, lang, base_url, supports_latest FROM sources WHERE pkg = ?1 ORDER BY name COLLATE NOCASE, lang, id")?;
    let mut stmt = conn.prepare("SELECT pkg, name, content_warning, version_name, version_code, lib, icon_url FROM extensions ORDER BY pkg")?;
    let mut found = stmt
        .query_map([], |r| {
            let version = (r.get(3)?, r.get(4)?, r.get(5)?);
            Ok(Given { pkg: r.get(0)?, name: r.get(1)?, rating: r.get(2)?, version, icon: r.get(6)?, sources: Vec::new() })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for ext in &mut found {
        ext.sources = sources
            .query_map([&ext.pkg], |r| Ok(GivenSource { id: r.get(0)?, name: r.get(1)?, lang: r.get(2)?, base_url: r.get(3)?, supports_latest: r.get(4)? }))?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(found)
}

/// Gives a limited account the extensions of others that its limits leave it something of.
/// The host has them already. Without a store, they follow the version the host has.
pub fn give(conn: &mut Connection, offered: &[Given]) -> Result<()> {
    let limits = read(conn)?;
    if !limits.any() {
        return Ok(());
    }
    let tx = conn.transaction()?;
    // What was given here and no admin has any more goes. What the account installed itself,
    // before it had limits, came from a repository of its own and stays.
    let given = tx
        .prepare("SELECT pkg FROM extensions WHERE store_id IS NULL AND pkg != ?1")?
        .query_map([LOCAL_PKG], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    for pkg in given.iter().filter(|pkg| !offered.iter().any(|ext| ext.pkg == **pkg)) {
        tx.execute("DELETE FROM extensions WHERE pkg = ?1", [pkg])?;
    }
    for ext in offered.iter().filter(|ext| ext.pkg != LOCAL_PKG && ext.sources.iter().any(|s| limits.allow(s.id, Some(ext.rating)))) {
        let (version_name, version_code, lib) = &ext.version;
        let fresh = tx.execute(
            "INSERT OR IGNORE INTO extensions (pkg, store_id, name, version_name, version_code, lib, content_warning, icon_url, installed_at, updated_at)
             VALUES (?1, NULL, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![ext.pkg, ext.name, version_name, version_code, lib, ext.rating, ext.icon, db::now()],
        )?;
        if fresh == 0 {
            continue;
        }
        for s in &ext.sources {
            tx.execute(
                "INSERT OR REPLACE INTO sources (id, pkg, name, lang, base_url, supports_latest) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![s.id, ext.pkg, s.name, s.lang, s.base_url, s.supports_latest],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        db::migrate(&mut conn).unwrap();
        conn.execute_batch(
            "INSERT INTO extensions (pkg, name, version_name, version_code, lib, content_warning, installed_at, updated_at) VALUES
                 ('safe', 'Safe', '1', 1, '1.6', 1, 0, 0), ('mixed', 'Mixed', '1', 1, '1.6', 2, 0, 0), ('adult', 'Adult', '1', 1, '1.6', 3, 0, 0);
             INSERT INTO sources (id, pkg, name, lang, supports_latest) VALUES (1, 'safe', 'Safe', 'en', 1), (2, 'mixed', 'Mixed', 'en', 1), (3, 'adult', 'Adult', 'en', 1);
             INSERT INTO manga (id, source_id, url, title, in_library) VALUES (11, 1, '/a', 'A', 1), (12, 2, '/b', 'B', 1), (13, 3, '/c', 'C', 1), (14, 3, '/d', 'D', 0), (15, 9, '/e', 'E', 1);
             INSERT INTO chapters (id, manga_id, url, name, chapter_number, source_order, fetched_at) VALUES (21, 11, '/a/1', 'One', 1, 0, 1), (23, 13, '/c/1', 'One', 1, 0, 1);
             INSERT INTO downloads (chapter_id, state, position, added_at) VALUES (21, 'queued', 1, 0), (23, 'queued', 2, 0);",
        )
        .unwrap();
        conn
    }

    fn limit(conn: &mut Connection, content: Content, sources: Option<&[&str]>) -> Limits {
        let limits = Limits { content, sources: sources.map(|ids| ids.iter().map(|id| (*id).to_owned()).collect()) };
        db::set_state(conn, KEY, &serde_json::to_string(&limits).unwrap()).unwrap();
        settle(conn).unwrap();
        limits
    }

    fn ids(conn: &Connection, sql: &str) -> Vec<i64> {
        conn.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    }

    const LIBRARY: &str = "SELECT id FROM manga WHERE in_library = 1 ORDER BY id";

    #[test]
    fn titles_past_the_limits_leave_and_come_back() {
        let mut conn = database();
        limit(&mut conn, Content::Mixed, None);
        assert_eq!(ids(&conn, LIBRARY), [11, 12], "18+ is out, and so is a source nobody knows");
        assert_eq!(ids(&conn, "SELECT chapter_id FROM downloads"), [21]);
        limit(&mut conn, Content::Safe, None);
        assert_eq!(ids(&conn, LIBRARY), [11]);

        // Nothing puts a barred title back, or its chapters in the queue.
        conn.execute("UPDATE manga SET in_library = 1", []).unwrap();
        conn.execute("INSERT INTO downloads (chapter_id, state, position, added_at) VALUES (23, 'queued', 2, 0)", []).unwrap();
        assert_eq!(ids(&conn, LIBRARY), [11]);
        assert_eq!(ids(&conn, "SELECT chapter_id FROM downloads"), [21]);

        limit(&mut conn, Content::Everything, Some(&["3"]));
        assert_eq!(ids(&conn, LIBRARY), [13], "only the source picked, whatever its rating");
        db::forget_state(&conn, KEY).unwrap();
        settle(&mut conn).unwrap();
        assert_eq!(ids(&conn, LIBRARY), [11, 12, 13, 15], "all as before; the one only browsed past stays out");
    }

    #[test]
    fn the_guard_finds_the_source_behind_a_route() {
        let mut conn = database();
        let limits = limit(&mut conn, Content::Mixed, None);
        let get = |path: &str| guard(&conn, &limits, path).map_err(|e| (e.status.as_u16(), e.code.to_string()));
        for open in
            ["/library", "/sources", "/sources/1/popular", "/manga/11", "/manga/11/cover", "/chapters/21/pages/0", "/api/manga/11", "/manga/99", "/v1.2/manga/11"]
        {
            assert_eq!(get(open), Ok(()), "{open}");
        }
        let shut = [
            "/sources/3/popular",
            "/sources/9/search",
            "/manga/13",
            "/manga/14/cover",
            "/manga/11/migrate/13",
            "/manga/11/merge/13",
            "/chapters/23",
            "/chapters/23/pages/0",
            "/chapters/23/file",
            "/api/manga/13",
            "/v1.2/manga/13",
            "/opds/v1.2/chapters/23/file",
            "/stores",
            "/catalog",
            "/extensions",
            "/extensions/adult/install",
            "/sources/1/preferences",
        ];
        for path in shut {
            assert_eq!(get(path), Err((403, "limited".into())), "{path}");
        }
        assert_eq!(get("/manga/%31%33"), Err((404, "not_found".into())), "an id written another way does not slip by");
    }

    #[test]
    fn a_limited_account_is_given_what_its_limits_allow() {
        let admin = database();
        let offered = extensions(&admin).unwrap();
        let mut kid = Connection::open_in_memory().unwrap();
        db::migrate(&mut kid).unwrap();
        give(&mut kid, &offered).unwrap();
        assert!(ids(&kid, "SELECT id FROM sources").is_empty(), "an account without limits looks after itself");
        limit(&mut kid, Content::Mixed, Some(&["2", "3"]));
        give(&mut kid, &offered).unwrap();
        give(&mut kid, &offered).unwrap();
        assert_eq!(ids(&kid, "SELECT id FROM sources"), [2]);
    }

    #[test]
    fn limits_that_cannot_be_read_are_not_none() {
        let conn = database();
        db::set_state(&conn, KEY, "{oops").unwrap();
        assert!(!read(&conn).unwrap().allows(&conn, 1).unwrap());
    }

    #[test]
    fn what_the_admins_take_out_goes_from_a_limited_account() {
        let admin = database();
        let mut kid = Connection::open_in_memory().unwrap();
        kid.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        db::migrate(&mut kid).unwrap();
        crate::local::Local::register(&kid).unwrap();
        // One of its own, from before it had limits.
        kid.execute_batch(
            "INSERT INTO stores (id, url, index_url, name, signing_key, added_at) VALUES (1, 'u', 'i', 'n', 'k', 0);
             INSERT INTO extensions (pkg, store_id, name, version_name, version_code, lib, content_warning, installed_at, updated_at) VALUES ('own', 1, 'Own', '1', 1, '1.6', 1, 0, 0);",
        )
        .unwrap();
        limit(&mut kid, Content::Mixed, None);
        give(&mut kid, &extensions(&admin).unwrap()).unwrap();
        let names = |conn: &Connection| -> Vec<String> {
            conn.prepare("SELECT pkg FROM extensions WHERE pkg != ?1 ORDER BY pkg")
                .unwrap()
                .query_map([LOCAL_PKG], |r| r.get(0))
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        };
        assert_eq!(names(&kid), ["mixed", "own", "safe"]);
        admin.execute("DELETE FROM extensions WHERE pkg = 'mixed'", []).unwrap();
        give(&mut kid, &extensions(&admin).unwrap()).unwrap();
        assert_eq!(names(&kid), ["own", "safe"]);
        assert_eq!(ids(&kid, "SELECT id FROM sources WHERE id IN (1, 2)"), [1], "its sources go with it");
        assert_eq!(ids(&kid, "SELECT id FROM sources WHERE id = 0"), [0], "the local source is nobody's to take");
    }
}
