//! The local source: titles the owner already has on disk, laid out as
//! `<root>/<title>/<chapter>`. A chapter is a `.cbz`, a `.cbr`, a `.zip`, a `.rar`, an
//! `.epub`, a `.pdf` or a folder of images. Whether an archive is a ZIP or a RAR is read off
//! its first bytes, not its name: comic archives are often named after the wrong one.
//! An EPUB's pages come in the order its book gives them, not by name.
//! A title with no chapter level is one chapter: a folder of images, or an archive
//! straight in the root. Such a chapter goes by `WHOLE` in place of a name on disk.
//!
//! Pure Rust: the extension host is never involved. The folder is only ever read.
//! Names that reach this module come out of the database, where they were put from a
//! directory listing; they are still checked before they touch the file system.

use crate::{
    db::now,
    error::{AppError, Result},
    pdf::Pdfs,
    titles::{WireChapter, WireManga},
};
use rusqlite::{params, Connection};
use serde_json::json;
use std::{
    borrow::Cow,
    cmp::Ordering,
    collections::{HashMap, VecDeque},
    fs,
    io::Read,
    iter::Peekable,
    path::{Component, Path, PathBuf},
    str::Chars,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

/// The local source's id, the same one Mihon-compatible apps use, which backups carry.
pub const SOURCE: i64 = 0;
/// The stand-in for an extension that the source hangs under.
pub const PKG: &str = "mango.local";
/// Titles per page of the source's list.
const PAGE: usize = 100;
/// The name of the one chapter of a title that has no chapter level: the title itself.
const WHOLE: &str = ".";
/// Cap on one image, against a broken or hostile file.
const MAX_IMAGE: u64 = 64 << 20;
/// Limits on a RAR: the memory its unpacking may ask for, its files and its parts.
const MAX_DICTIONARY: u64 = 256 << 20;
const MAX_FILES: u64 = 100_000;
const MAX_PARTS: usize = 1000;
const IMAGES: [&str; 8] = ["jpg", "jpeg", "png", "webp", "gif", "avif", "jxl", "bmp"];

/// How many archives stay open at once.
const OPEN_ARCHIVES: usize = 8;

#[derive(Clone)]
pub struct Local {
    root: PathBuf,
    /// Archives read lately, the latest first; see `Opened`.
    open: Arc<Mutex<VecDeque<(PathBuf, Stamp, Arc<Mutex<Opened>>)>>>,
    /// Each archive's ComicInfo.xml, or that it has none, with the size and time of change
    /// of the file it was read from.
    infos: Arc<Mutex<HashMap<PathBuf, (Stamp, Option<String>)>>>,
    pdfs: Pdfs,
}

/// A file's size and time of change: when either differs, it is read again.
type Stamp = (u64, Option<SystemTime>);
/// How many archives' ComicInfo.xml are remembered before the list starts over.
const KNOWN_INFOS: usize = 20_000;

/// An archive kept open, so that a chapter read page by page is opened and its names sorted
/// once.
/// It is opened again when its file changed since: another size or time of change. Both are
/// kept beside it rather than in it, so looking through the open ones waits for none of them.
struct Opened {
    archive: Archive,
    /// Its pages' names, in reading order.
    names: Vec<String>,
}

/// An archive of either kind, its names listed.
enum Archive {
    Zip(zip::ZipArchive<fs::File>),
    /// The parts it comes in, most often one, and its files' names in the order they are in.
    Rar(Vec<rars::Archive>, Vec<String>),
}

impl Archive {
    fn open(path: &Path) -> Result<Self> {
        let mut start = Vec::new();
        fs::File::open(path)?.take(6).read_to_end(&mut start)?;
        if start != b"Rar!\x1a\x07" {
            let zip = zip::ZipArchive::new(fs::File::open(path)?).map_err(|_| AppError::new(422, "broken_file", "This archive is damaged"))?;
            return Ok(Self::Zip(zip));
        }
        let options = || rars::ArchiveReadOptions::default().with_max_header_count(MAX_FILES);
        let mut parts = vec![rars::ArchiveReader::read_path_with_options(path, options()).map_err(rar_error)?];
        // `Name.part1.rar` goes on in `Name.part2.rar` beside it, the older `Name.rar` in `Name.r00`.
        while parts[0].is_volume() {
            let next = match rars::volume_name::part_width(path) {
                Some(width) => rars::volume_name::part_style(path, parts.len(), width),
                None => rars::volume_name::old_style(path, parts.len()),
            };
            match next.filter(|next| next.is_file() && parts.len() < MAX_PARTS) {
                Some(next) => parts.push(rars::ArchiveReader::read_path_with_options(next, options()).map_err(rar_error)?),
                None => break,
            }
        }
        // Told of now, not page by page: the names can be read without the password.
        if parts.iter().any(|part| part.members().any(|file| file.meta.is_encrypted)) {
            return Err(AppError::new(422, "locked_file", LOCKED));
        }
        // A file split over two parts is listed in both, and counts once.
        let names = parts.iter().flat_map(|part| part.member_refs().filter(|file| !file.is_split_before()).map(|file| name_in(&file)).collect::<Vec<_>>()).collect();
        Ok(Self::Rar(parts, names))
    }

    /// The names of its files. A name that does not decode cannot be asked for by name.
    fn names(&self) -> Vec<String> {
        match self {
            Self::Zip(zip) => zip.file_names().filter_map(|name| name.ok()).map(Cow::into_owned).collect(),
            Self::Rar(_, names) => names.clone(),
        }
    }

    /// One file, or no more than one byte past `limit` of it.
    fn read(&mut self, name: &str, limit: u64) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        match self {
            Self::Zip(zip) => {
                zip.by_name(name)?.take(limit + 1).read_to_end(&mut bytes)?;
            }
            Self::Rar(parts, names) => {
                let missing = || AppError::not_found("No such page");
                let at = names.iter().position(|known| known == name).ok_or_else(missing)?;
                let options = rars::ArchiveReadOptions::default().with_max_member_output_bytes(MAX_IMAGE).with_max_rar50_dictionary_bytes(MAX_DICTIONARY);
                bytes = rars::read_volume_member_at_with_options(parts, at, options).map_err(rar_error)?.ok_or_else(missing)?;
            }
        }
        Ok(bytes)
    }

    /// The text of a small file in it.
    fn text(&mut self, name: &str, limit: u64) -> Option<String> {
        String::from_utf8(self.read(name, limit).ok().filter(|bytes| bytes.len() as u64 <= limit)?).ok()
    }
}

/// A file's name in a RAR, with `/` between folders whichever way the archive writes it.
fn name_in(file: &rars::ArchiveMemberRef) -> String {
    String::from_utf8_lossy(file.name_bytes()).replace('\\', "/")
}

const LOCKED: &str = "This archive is locked with a password";

fn rar_error(e: rars::Error) -> AppError {
    use rars::ErrorKind;
    let locked = matches!(e.root_cause(), rars::Error::FeatureDisabled { feature: "encryption" });
    let (code, message) = match e.kind() {
        _ if locked => ("locked_file", LOCKED),
        ErrorKind::Io => return AppError::internal(format!("archive: {e}")),
        ErrorKind::UnsupportedFormat | ErrorKind::UnsupportedFeature => ("unsupported_file", "This kind of RAR archive is not read. Pack it again as a ZIP or CBZ."),
        ErrorKind::ResourceLimit => ("too_large", "This page, or the memory its archive needs, is larger than Mango allows"),
        _ => ("broken_file", "This archive is damaged"),
    };
    AppError::new(422, code, message)
}

/// A chapter's pages: where they are and their names, in reading order.
enum Pages {
    Folder(PathBuf, Vec<String>),
    Archive(PathBuf, Vec<String>),
    Pdf(PathBuf),
}

/// Runs file work off the async threads.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(|e| AppError::internal(e.to_string()))?
}

impl Local {
    pub fn new(root: PathBuf) -> Self {
        Self { root, open: Arc::default(), infos: Arc::default(), pdfs: Pdfs::default() }
    }

    /// Runs `work` on the archive at `path`, opening it unless it is open already as it is now.
    fn archive<T>(&self, path: &Path, work: impl FnOnce(&mut Opened) -> Result<T>) -> Result<T> {
        let meta = fs::metadata(path).map_err(|_| AppError::not_found("This chapter is no longer in the local folder"))?;
        let stamp = (meta.len(), meta.modified().ok());
        let known = {
            let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            let at = open.iter().position(|(at, seen, _)| at == path && *seen == stamp);
            at.and_then(|at| open.remove(at)).map(|found| {
                open.push_front(found.clone());
                found.2
            })
        };
        let held = match known {
            Some(held) => held,
            None => {
                // Opened without the list held: a big archive on a slow disk keeps no other waiting.
                let mut archive = Archive::open(path)?;
                let mut names: Vec<String> = archive
                    .names()
                    .into_iter()
                    .filter(|name| is_image(name) && !name.starts_with("__MACOSX/") && !name.rsplit('/').next().is_some_and(|file| file.starts_with('.')))
                    .collect();
                names.sort_by(|a, b| natural_cmp(a, b));
                if is_epub(path) {
                    if let Some(ordered) = epub_pages(&mut archive, &names) {
                        names = ordered;
                    }
                }
                let fresh = Arc::new(Mutex::new(Opened { archive, names }));
                let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
                open.retain(|(at, ..)| at != path);
                open.push_front((path.to_path_buf(), stamp, fresh.clone()));
                open.truncate(OPEN_ARCHIVES);
                fresh
            }
        };
        let mut held = held.lock().unwrap_or_else(|e| e.into_inner());
        work(&mut held)
    }

    /// A chapter's ComicInfo.xml: a file in its folder, or an entry in its archive.
    fn comic_info(&self, chapter: &Path) -> Option<String> {
        if chapter.is_dir() {
            return fs::read_to_string(chapter.join("ComicInfo.xml")).ok();
        }
        if is_pdf(chapter) {
            return None;
        }
        // Every refresh asks again about every chapter: what an archive held is remembered
        // until its file changes, without keeping the archive open.
        let meta = fs::metadata(chapter).ok()?;
        let stamp = (meta.len(), meta.modified().ok());
        if let Some((seen, info)) = self.infos.lock().unwrap_or_else(|e| e.into_inner()).get(chapter) {
            if *seen == stamp {
                return info.clone();
            }
        }
        let info = Archive::open(chapter).ok()?.text("ComicInfo.xml", 1 << 20);
        let mut infos = self.infos.lock().unwrap_or_else(|e| e.into_inner());
        if infos.len() >= KNOWN_INFOS {
            infos.clear();
        }
        infos.insert(chapter.to_path_buf(), (stamp, info.clone()));
        info
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Lists the source beside the ones extensions provide, so the rest of Mango treats it like any other.
    pub fn register(conn: &Connection) -> Result<()> {
        conn.execute(
            "INSERT OR IGNORE INTO extensions (pkg, name, version_name, version_code, lib, content_warning, installed_at, updated_at)
             VALUES (?1, 'Local source', '1', 1, '', 0, ?2, ?2)",
            params![PKG, now()],
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO sources (id, pkg, name, lang, base_url, supports_latest) VALUES (?1, ?2, 'Local', 'other', NULL, 1)",
            params![SOURCE, PKG],
        )?;
        Ok(())
    }

    /// One page of titles: every folder in the root, by name, or the most recently changed first.
    pub fn browse(&self, latest: bool, query: &str, page: i64) -> Result<(Vec<WireManga>, bool)> {
        let needle = query.trim().to_lowercase();
        let mut titles: Vec<(String, i64)> = entries(&self.root)
            .into_iter()
            .filter(|(name, meta)| meta.is_dir() || (meta.is_file() && archive_stem(name).is_some()))
            .filter(|(name, _)| needle.is_empty() || name.to_lowercase().contains(&needle))
            .map(|(name, meta)| (name, modified(&meta)))
            .collect();
        if latest {
            titles.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| natural_cmp(&a.0, &b.0)));
        } else {
            titles.sort_by(|a, b| natural_cmp(&a.0, &b.0));
        }
        let from = (page.max(1) as usize - 1) * PAGE;
        let more = titles.len() > from + PAGE;
        let mangas = titles.into_iter().skip(from).take(PAGE).map(|(name, changed)| manga(&name, changed)).collect();
        Ok((mangas, more))
    }

    /// A title's details and chapters. Chapters are listed newest first, like a source does.
    pub fn details(&self, title: &str) -> Result<(WireManga, Vec<WireChapter>)> {
        let path = child(&self.root, title)?;
        let meta = fs::metadata(&path).map_err(|_| AppError::not_found("This title is no longer in the local folder"))?;
        let mut chapters = listed(&path, &meta, title);
        chapters.sort_by(|a, b| natural_cmp(&b.1, &a.1));

        let mut manga = manga(title, modified(&meta));
        manga.initialized = true;
        // Details come from a ComicInfo.xml in the title's folder, or else in its first chapter.
        let info = fs::read_to_string(path.join("ComicInfo.xml")).ok().or_else(|| {
            let (first, _, _) = chapters.last()?;
            self.comic_info(&within(&path, first))
        });
        if let Some(xml) = info {
            manga.description = tag(&xml, "Summary");
            manga.author = tag(&xml, "Writer");
            manga.artist = tag(&xml, "Penciller");
            manga.genre = tag(&xml, "Genre");
        }
        // A chapter's own ComicInfo.xml names and numbers it, where it says so.
        let chapters = chapters
            .into_iter()
            .map(|(url, shown, changed)| {
                let own = if url == WHOLE { None } else { self.comic_info(&path.join(&url)) };
                let info = |name: &str| own.as_deref().and_then(|xml| tag(xml, name));
                let number = info("Number").and_then(|number| number.parse::<f64>().ok()).filter(|number| number.is_finite() && *number >= 0.0);
                WireChapter {
                    name: info("Title").unwrap_or(shown),
                    chapter_number: number.unwrap_or(-1.0),
                    scanlator: info("Translator"),
                    date_upload: changed * 1000,
                    memo: json!({}),
                    url,
                }
            })
            .collect();
        Ok((manga, chapters))
    }

    /// `cover.jpg` or its kin in the title's folder, else the first page of the first chapter.
    pub fn cover(&self, title: &str) -> Result<Vec<u8>> {
        let dir = child(&self.root, title)?;
        let named = entries(&dir).into_iter().find(|(name, meta)| meta.is_file() && is_cover(name));
        if let Some((name, _)) = named {
            return read_image(&dir.join(name));
        }
        let meta = fs::metadata(&dir).map_err(|_| AppError::not_found("This title is no longer in the local folder"))?;
        let mut chapters = listed(&dir, &meta, title);
        chapters.sort_by(|a, b| natural_cmp(&a.1, &b.1));
        let (first, _, _) = chapters.first().ok_or_else(|| AppError::not_found("This title has no cover"))?;
        self.page(title, first, 0)
    }

    pub fn page_count(&self, title: &str, chapter: &str) -> Result<i64> {
        Ok(match self.pages(title, chapter)? {
            Pages::Folder(_, names) | Pages::Archive(_, names) => names.len() as i64,
            Pages::Pdf(file) => self.pdfs.count(&file)? as i64,
        })
    }

    pub fn page(&self, title: &str, chapter: &str, index: usize) -> Result<Vec<u8>> {
        let missing = || AppError::not_found("No such page");
        match self.pages(title, chapter)? {
            Pages::Folder(dir, names) => read_image(&dir.join(names.get(index).ok_or_else(missing)?)),
            Pages::Archive(file, names) => self.archive(&file, |opened| {
                let bytes = opened.archive.read(names.get(index).ok_or_else(missing)?, MAX_IMAGE)?;
                if bytes.len() as u64 > MAX_IMAGE {
                    return Err(AppError::new(422, "too_large", "This page is larger than Mango reads"));
                }
                Ok(bytes)
            }),
            Pages::Pdf(file) => self.pdfs.page(&file, index),
        }
    }

    fn pages(&self, title: &str, chapter: &str) -> Result<Pages> {
        let base = child(&self.root, title)?;
        // The title itself, when it is its own one chapter.
        let path = if chapter == WHOLE { base } else { child(&base, chapter)? };
        let gone = |_| AppError::not_found("This chapter is no longer in the local folder");
        if fs::metadata(&path).map_err(gone)?.is_dir() {
            let mut names: Vec<String> = entries(&path)
                .into_iter()
                .filter(|(name, meta)| meta.is_file() && is_image(name) && !(chapter == WHOLE && is_cover(name)))
                .map(|(name, _)| name)
                .collect();
            names.sort_by(|a, b| natural_cmp(a, b));
            return Ok(Pages::Folder(path, names));
        }
        if is_pdf(&path) {
            return Ok(Pages::Pdf(path));
        }
        // Pages are read out of the archive by name. Nothing is ever unpacked to disk,
        // so an entry's path cannot reach outside it.
        let names = self.archive(&path, |opened| Ok(opened.names.clone()))?;
        Ok(Pages::Archive(path, names))
    }
}

fn manga(name: &str, changed: i64) -> WireManga {
    WireManga {
        url: name.to_owned(),
        // An archive straight in the root is a title of its own, named without its extension.
        title: archive_stem(name).unwrap_or(name).to_owned(),
        artist: None,
        author: None,
        description: None,
        genre: None,
        status: 0,
        // Not an address: covers of local titles are read from the folder. It changes
        // when the folder does, which is what makes the browser ask again.
        thumbnail_url: Some(format!("local:{changed}")),
        update_strategy: "ALWAYS_UPDATE".into(),
        initialized: false,
        memo: json!({}),
    }
}

/// A path one name below `base`. Anything that is not a plain name is refused.
fn child(base: &Path, name: &str) -> Result<PathBuf> {
    let mut parts = Path::new(name).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(_)), None) if !name.contains(['/', '\\']) => Ok(base.join(name)),
        _ => Err(AppError::bad_request("Not a name in the local folder")),
    }
}

/// What is in a folder, leaving out hidden names and whatever cannot be read.
fn entries(dir: &Path) -> Vec<(String, fs::Metadata)> {
    let Ok(listing) = fs::read_dir(dir) else { return Vec::new() };
    listing
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok().filter(|name| !name.starts_with('.'))?;
            // `metadata` follows links, so a linked folder counts as a folder.
            Some((name, fs::metadata(entry.path()).ok()?))
        })
        .collect()
}

/// A title's chapters as `(name on disk, name to show, changed)`. Without a chapter level,
/// the title is its own one chapter: an archive, or a folder with pages of its own.
fn listed(path: &Path, meta: &fs::Metadata, title: &str) -> Vec<(String, String, i64)> {
    let found = if meta.is_dir() { chapters(path) } else { Vec::new() };
    let pages = || entries(path).iter().any(|(name, meta)| meta.is_file() && is_image(name) && !is_cover(name));
    if found.is_empty() && (meta.is_file() || pages()) {
        let shown = archive_stem(title).filter(|_| meta.is_file()).unwrap_or(title);
        return vec![(WHOLE.to_owned(), shown.to_owned(), modified(meta))];
    }
    found
}

/// A chapter's path from its title's.
fn within(title: &Path, chapter: &str) -> PathBuf {
    if chapter == WHOLE {
        title.to_path_buf()
    } else {
        title.join(chapter)
    }
}

/// A title's chapters as `(name on disk, name to show, changed)`: archives and folders.
fn chapters(dir: &Path) -> Vec<(String, String, i64)> {
    entries(dir)
        .into_iter()
        .filter_map(|(name, meta)| {
            let shown = match archive_stem(&name) {
                Some(stem) if meta.is_file() => stem.to_owned(),
                None if meta.is_dir() => name.clone(),
                _ => return None,
            };
            Some((name, shown, modified(&meta)))
        })
        .collect()
}

fn archive_stem(name: &str) -> Option<&str> {
    let (stem, extension) = name.rsplit_once('.')?;
    if !["cbz", "cbr", "zip", "rar", "epub", "pdf"].iter().any(|known| extension.eq_ignore_ascii_case(known)) {
        return None;
    }
    // An archive in parts goes by its first one, and is named without the number.
    match stem.rsplit_once('.').map(|(whole, part)| (whole, part.to_ascii_lowercase())) {
        Some((whole, part)) if extension.eq_ignore_ascii_case("rar") => match part.strip_prefix("part").and_then(|n| n.parse::<u32>().ok()) {
            Some(1) => Some(whole),
            Some(_) => None,
            None => Some(stem),
        },
        _ => Some(stem),
    }
}

fn is_pdf(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

fn is_epub(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("epub"))
}

/// An EPUB's images in reading order: the book's spine, page by page, and in each page
/// its images as they appear. `None` when the book cannot be read that way; its images
/// are then taken by name, as in any archive.
fn epub_pages(archive: &mut Archive, images: &[String]) -> Option<Vec<String>> {
    fn text(archive: &mut Archive, name: &str) -> Option<String> {
        archive.text(name, 4 << 20)
    }
    let container = text(archive, "META-INF/container.xml")?;
    let opf_path = tags(&container, &["rootfile"]).into_iter().find_map(|tag| attr(tag, "full-path"))?;
    let opf = text(archive, &opf_path)?;
    let manifest: HashMap<String, (String, String)> = tags(&opf, &["item"])
        .into_iter()
        .filter_map(|tag| Some((attr(tag, "id")?, (resolve(&opf_path, &attr(tag, "href")?), attr(tag, "media-type").unwrap_or_default()))))
        .collect();
    let mut order: Vec<String> = Vec::new();
    for tag in tags(&opf, &["itemref"]) {
        let Some((href, kind)) = attr(tag, "idref").and_then(|id| manifest.get(&id)) else { continue };
        if kind.starts_with("image/") {
            order.push(href.clone());
            continue;
        }
        let Some(page) = text(archive, href) else { continue };
        for tag in tags(&page, &["img", "image"]) {
            if let Some(src) = attr(tag, "src").or_else(|| attr(tag, "xlink:href")).or_else(|| attr(tag, "href")) {
                order.push(resolve(href, &src));
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    let pages: Vec<String> = order.into_iter().filter(|name| images.contains(name) && seen.insert(name.clone())).collect();
    (!pages.is_empty()).then_some(pages)
}

/// The text of each tag with one of `names`, with or without a prefix, in document order.
fn tags<'a>(xml: &'a str, names: &[&str]) -> Vec<&'a str> {
    xml.split('<')
        .skip(1)
        .filter_map(|piece| {
            let tag = piece.split('>').next()?;
            let local = tag.split([' ', '\t', '\n', '\r', '/']).next()?.rsplit(':').next()?;
            names.iter().any(|name| local.eq_ignore_ascii_case(name)).then_some(tag)
        })
        .collect()
}

/// One attribute's value in a tag's text, with the entities for quotes and ampersands undone.
fn attr(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(at) = rest.find(name) {
        let follows_space = rest[..at].chars().last().is_some_and(char::is_whitespace);
        let after = &rest[at + name.len()..];
        rest = after;
        let Some(value) = after.trim_start().strip_prefix('=').map(str::trim_start).filter(|_| follows_space) else { continue };
        let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let value = value[1..].split(quote).next()?;
        return Some(value.replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"));
    }
    None
}

/// `href` as a name in the archive, read from the file `from`: relative to its folder,
/// with `..` and `%xx` undone and anything after `#` left off.
fn resolve(from: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or_default();
    let mut parts: Vec<String> = from.rsplit_once('/').map(|(dir, _)| dir.split('/').map(str::to_owned).collect()).unwrap_or_default();
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(unescape(part)),
        }
    }
    parts.join("/")
}

/// `%xx` escapes undone; a name that does not decode stays as it was.
fn unescape(part: &str) -> String {
    let bytes = part.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(byte) = part.get(i + 1..i + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| part.to_owned())
}

/// `cover.jpg` and its kin: a title's cover, not a page.
fn is_cover(name: &str) -> bool {
    is_image(name) && name.rsplit_once('.').is_some_and(|(stem, _)| stem.eq_ignore_ascii_case("cover"))
}

fn is_image(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| IMAGES.iter().any(|known| extension.eq_ignore_ascii_case(known)))
}

fn modified(meta: &fs::Metadata) -> i64 {
    meta.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |since| since.as_secs() as i64)
}

fn read_image(path: &Path) -> Result<Vec<u8>> {
    if fs::metadata(path)?.len() > MAX_IMAGE {
        return Err(AppError::new(422, "too_large", "This image is larger than Mango reads"));
    }
    Ok(fs::read(path)?)
}

/// The text of one element of a ComicInfo.xml. Enough for a flat file of plain elements.
fn tag(xml: &str, name: &str) -> Option<String> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let start = xml.find(&open)? + open.len();
    let end = start + xml[start..].find(&close)?;
    let text = xml[start..end].replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// Order as a person reads names: runs of digits by their value, so `2` comes before `10`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    fn number(chars: &mut Peekable<Chars>) -> String {
        let mut digits = String::new();
        while let Some(digit) = chars.peek().copied().filter(char::is_ascii_digit) {
            digits.push(digit);
            chars.next();
        }
        digits
    }
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let (m, n) = (number(&mut x), number(&mut y));
                let (m, n) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let order = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(p), Some(q)) => {
                let order = p.to_lowercase().cmp(q.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                x.next();
                y.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

    fn archive(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    /// A folder with two titles: one of archives with a cover and details, one with a chapter that is a folder.
    fn library() -> (PathBuf, Local) {
        let root = std::env::temp_dir().join(format!("mango-local-{:08x}", crate::titles::fnv(&format!("{:?}", std::time::Instant::now()))));
        fs::create_dir_all(root.join("Salt Wind/Chapter 2")).unwrap();
        fs::create_dir_all(root.join("alpha")).unwrap();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        fs::write(root.join("stray.txt"), b"not a title").unwrap();

        let info = "<ComicInfo><Series>Ignored</Series><Summary>Tom &amp; the tide</Summary><Writer> A. Writer </Writer><Genre></Genre></ComicInfo>";
        archive(
            &root.join("Salt Wind/Chapter 1.cbz"),
            &[("10.png", b"\x89PNG ten"), ("2.png", b"\x89PNG two"), ("ComicInfo.xml", info.as_bytes()), ("__MACOSX/1.png", PNG), ("notes.txt", b"x")],
        );
        archive(&root.join("Salt Wind/Chapter 10.zip"), &[("a/001.jpg", b"\xFF\xD8\xFF first")]);
        fs::write(root.join("Salt Wind/Chapter 2/b.png"), b"\x89PNG b").unwrap();
        fs::write(root.join("Salt Wind/Chapter 2/a.PNG"), b"\x89PNG a").unwrap();
        fs::write(root.join("Salt Wind/Cover.png"), b"\x89PNG cover").unwrap();
        fs::write(root.join("Salt Wind/readme.txt"), b"x").unwrap();
        archive(&root.join("alpha/One.cbz"), &[("p.png", b"\x89PNG alpha")]);
        (root.clone(), Local::new(root))
    }

    #[test]
    fn reads_a_folder_of_titles() {
        let (root, local) = library();

        let (titles, more) = local.browse(false, "", 1).unwrap();
        assert_eq!(titles.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["alpha", "Salt Wind"], "folders only, by name");
        assert!(!more);
        assert_eq!(local.browse(false, "WIND", 1).unwrap().0.len(), 1);
        assert!(local.browse(false, "", 2).unwrap().0.is_empty());

        let (manga, chapters) = local.details("Salt Wind").unwrap();
        assert_eq!(chapters.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Chapter 10", "Chapter 2", "Chapter 1"], "newest first, 2 before 10");
        assert_eq!(chapters[0].url, "Chapter 10.zip");
        assert_eq!((manga.description.as_deref(), manga.author.as_deref(), manga.genre), (Some("Tom & the tide"), Some("A. Writer"), None));
        assert!(manga.initialized && manga.thumbnail_url.unwrap().starts_with("local:"));

        // Pages in reading order, whatever the archive's own order; junk is left out.
        assert_eq!(local.page_count("Salt Wind", "Chapter 1.cbz").unwrap(), 2);
        assert_eq!(local.page("Salt Wind", "Chapter 1.cbz", 0).unwrap(), b"\x89PNG two");
        assert_eq!(local.page("Salt Wind", "Chapter 1.cbz", 1).unwrap(), b"\x89PNG ten");
        assert_eq!(local.page("Salt Wind", "Chapter 2", 0).unwrap(), b"\x89PNG a");
        assert_eq!(local.page("Salt Wind", "Chapter 10.zip", 0).unwrap(), b"\xFF\xD8\xFF first");
        assert_eq!(local.page("Salt Wind", "Chapter 2", 9).unwrap_err().status, 404);

        assert_eq!(local.cover("Salt Wind").unwrap(), b"\x89PNG cover", "a cover file wins");
        assert_eq!(local.cover("alpha").unwrap(), b"\x89PNG alpha", "else the first page");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stays_inside_its_folder() {
        let (root, local) = library();
        fs::write(root.parent().unwrap().join("mango-outside.png"), PNG).unwrap();
        for name in ["..", "../alpha", "Salt Wind/Chapter 2", "/etc", "", "a\\b"] {
            assert_eq!(local.details(name).unwrap_err().status, 400, "{name:?}");
            assert_eq!(local.page("alpha", name, 0).unwrap_err().status, 400, "{name:?}");
        }
        assert_eq!(local.details("No such title").unwrap_err().status, 404);
        assert_eq!(local.page("alpha", "Gone.cbz", 0).unwrap_err().status, 404);
        fs::remove_file(root.parent().unwrap().join("mango-outside.png")).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn chapters_name_themselves_and_titles_need_no_chapters() {
        let (root, local) = library();
        let info = "<ComicInfo><Title>The Return</Title><Number>12.5</Number><Translator>Tide Scans</Translator></ComicInfo>";
        archive(&root.join("Salt Wind/c012.cbz"), &[("1.png", b"\x89PNG one"), ("ComicInfo.xml", info.as_bytes())]);
        archive(&root.join("Salt Wind/c013.cbz"), &[("1.png", b"\x89PNG one"), ("ComicInfo.xml", b"<ComicInfo><Number>soon</Number></ComicInfo>")]);
        let (_, chapters) = local.details("Salt Wind").unwrap();
        let named = chapters.iter().find(|c| c.url == "c012.cbz").unwrap();
        assert_eq!((named.name.as_str(), named.chapter_number, named.scanlator.as_deref()), ("The Return", 12.5, Some("Tide Scans")));
        let bare = chapters.iter().find(|c| c.url == "c013.cbz").unwrap();
        assert_eq!((bare.name.as_str(), bare.chapter_number), ("c013", -1.0), "what it does not say comes from the file");

        // Pages straight in a title's folder, and an archive straight in the root.
        fs::create_dir_all(root.join("One Shot")).unwrap();
        fs::write(root.join("One Shot/2.png"), b"\x89PNG second").unwrap();
        fs::write(root.join("One Shot/1.png"), b"\x89PNG first").unwrap();
        fs::write(root.join("One Shot/cover.png"), b"\x89PNG cover").unwrap();
        archive(&root.join("Loose.cbz"), &[("a.png", b"\x89PNG loose"), ("ComicInfo.xml", b"<ComicInfo><Writer>W</Writer></ComicInfo>")]);
        let titles = local.browse(false, "", 1).unwrap().0;
        assert_eq!(
            titles.iter().map(|t| (t.url.as_str(), t.title.as_str())).collect::<Vec<_>>(),
            [("alpha", "alpha"), ("Loose.cbz", "Loose"), ("One Shot", "One Shot"), ("Salt Wind", "Salt Wind")]
        );

        let (_, chapters) = local.details("One Shot").unwrap();
        assert_eq!(chapters.iter().map(|c| (c.url.as_str(), c.name.as_str())).collect::<Vec<_>>(), [(WHOLE, "One Shot")]);
        assert_eq!(local.page_count("One Shot", WHOLE).unwrap(), 2, "the cover is not a page");
        assert_eq!(local.page("One Shot", WHOLE, 0).unwrap(), b"\x89PNG first");

        let (manga, chapters) = local.details("Loose.cbz").unwrap();
        assert_eq!((manga.title.as_str(), manga.author.as_deref()), ("Loose", Some("W")));
        assert_eq!(chapters.iter().map(|c| (c.url.as_str(), c.name.as_str())).collect::<Vec<_>>(), [(WHOLE, "Loose")]);
        assert_eq!(local.page("Loose.cbz", WHOLE, 0).unwrap(), b"\x89PNG loose");
        assert_eq!(local.cover("Loose.cbz").unwrap(), b"\x89PNG loose");
        fs::remove_dir_all(root).unwrap();
    }

    /// A RAR 5 archive with its files stored as they are.
    fn rar(files: &[(&str, &[u8])]) -> Vec<u8> {
        fn number(mut n: usize, out: &mut Vec<u8>) {
            while n > 0x7f {
                out.push(n as u8 | 0x80);
                n >>= 7;
            }
            out.push(n as u8);
        }
        fn crc(bytes: &[u8]) -> u32 {
            let mut crc = flate2::Crc::new();
            crc.update(bytes);
            crc.sum()
        }
        fn header(fields: &[u8], out: &mut Vec<u8>) {
            let mut sized = Vec::new();
            number(fields.len(), &mut sized);
            sized.extend(fields);
            out.extend(crc(&sized).to_le_bytes());
            out.extend(sized);
        }
        let mut out = b"Rar!\x1a\x07\x01\x00".to_vec();
        header(&[1, 0, 0], &mut out);
        for (name, data) in files {
            let mut fields = vec![2, 2];
            number(data.len(), &mut fields);
            fields.push(4);
            number(data.len(), &mut fields);
            fields.push(0);
            fields.extend(crc(data).to_le_bytes());
            fields.extend([0, 1]);
            number(name.len(), &mut fields);
            fields.extend(name.as_bytes());
            header(&fields, &mut out);
            out.extend(*data);
        }
        header(&[5, 0, 0], &mut out);
        out
    }

    #[test]
    fn rar_and_pdf_chapters_read_like_any() {
        let root = std::env::temp_dir().join(format!("mango-local-rar-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Salt Wind")).unwrap();
        let info: &[u8] = b"<ComicInfo><Title>Low Tide</Title><Number>2</Number></ComicInfo>";
        let packed = rar(&[("10.png", b"ten"), ("2.png", b"two"), ("ComicInfo.xml", info), ("notes.txt", b"no page")]);
        fs::write(root.join("Salt Wind/Chapter 2.cbr"), &packed).unwrap();
        // Named after the other kind, both ways round.
        fs::write(root.join("Salt Wind/Chapter 3.cbz"), &packed).unwrap();
        archive(&root.join("Salt Wind/Chapter 4.cbr"), &[("1.png", PNG)]);
        fs::write(root.join("Salt Wind/Chapter 5.pdf"), crate::pdf::tests::book(b"\xff\xd8\xff a picture", "200 0 0 300 0 0 cm /Im0 Do")).unwrap();
        fs::write(root.join("Salt Wind/Chapter 6.cbr"), &packed[..packed.len() / 2]).unwrap();
        fs::write(root.join("Loose.part1.rar"), &packed).unwrap();
        fs::write(root.join("Loose.part2.rar"), b"").unwrap();
        let local = Local::new(root.clone());

        let (titles, _) = local.browse(false, "", 1).unwrap();
        assert_eq!(titles.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(), ["Loose", "Salt Wind"], "a second part is no title");
        let (_, chapters) = local.details("Salt Wind").unwrap();
        assert_eq!(chapters.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Chapter 6", "Chapter 5", "Chapter 4", "Low Tide", "Low Tide"]);
        assert_eq!(chapters[4].chapter_number, 2.0);

        for name in ["Chapter 2.cbr", "Chapter 3.cbz"] {
            assert_eq!(local.page_count("Salt Wind", name).unwrap(), 2);
            assert_eq!(local.page("Salt Wind", name, 0).unwrap(), b"two");
            assert_eq!(local.page("Salt Wind", name, 1).unwrap(), b"ten");
        }
        assert_eq!(local.page("Salt Wind", "Chapter 4.cbr", 0).unwrap(), PNG);
        assert_eq!(local.page_count("Salt Wind", "Chapter 5.pdf").unwrap(), 2);
        assert_eq!(local.page("Salt Wind", "Chapter 5.pdf", 0).unwrap(), b"\xff\xd8\xff a picture");
        assert_eq!(local.page_count("Salt Wind", "Chapter 6.cbr").unwrap_err().status, 422, "a damaged archive is told of");
        assert_eq!(local.page("Loose.part1.rar", WHOLE, 0).unwrap(), b"two");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_epub_reads_in_its_own_order() {
        let (root, local) = library();
        let container = br#"<?xml version="1.0"?><container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
        let opf = br#"<package><manifest>
            <item id="p1" href="Text/b%20page.xhtml" media-type="application/xhtml+xml"/>
            <item id="p2" href="Text/a.xhtml" media-type="application/xhtml+xml"/>
            <item id="i9" href="Images/z.png" media-type="image/png"/>
            </manifest><spine><itemref idref="p1"/><itemref idref='p2'/><itemref idref="i9"/></spine></package>"#;
        archive(
            &root.join("Salt Wind/Volume 1.epub"),
            &[
                ("META-INF/container.xml", container),
                ("OEBPS/content.opf", opf),
                ("OEBPS/Text/b page.xhtml", br#"<html><body><img src="../Images/y.jpg"/><svg><image xlink:href="../Images/x.png"/></svg></body></html>"#),
                ("OEBPS/Text/a.xhtml", br#"<html><body><img alt="" src="../Images/w.png#top"/></body></html>"#),
                ("OEBPS/Images/w.png", b"\x89PNG w"),
                ("OEBPS/Images/x.png", b"\x89PNG x"),
                ("OEBPS/Images/y.jpg", b"\xFF\xD8\xFF y"),
                ("OEBPS/Images/z.png", b"\x89PNG z"),
            ],
        );
        let (_, chapters) = local.details("Salt Wind").unwrap();
        assert!(chapters.iter().any(|c| c.url == "Volume 1.epub" && c.name == "Volume 1"), "an EPUB is a chapter");
        assert_eq!(local.page_count("Salt Wind", "Volume 1.epub").unwrap(), 4);
        let pages: Vec<Vec<u8>> = (0..4).map(|i| local.page("Salt Wind", "Volume 1.epub", i).unwrap()).collect();
        assert_eq!(pages, [b"\xFF\xD8\xFF y".to_vec(), b"\x89PNG x".to_vec(), b"\x89PNG w".to_vec(), b"\x89PNG z".to_vec()], "the spine's order, not the names'");
        // A book whose spine cannot be read still opens, by name.
        archive(&root.join("Salt Wind/Loose.epub"), &[("2.png", b"\x89PNG 2"), ("1.png", b"\x89PNG 1")]);
        assert_eq!(local.page("Salt Wind", "Loose.epub", 0).unwrap(), b"\x89PNG 1");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn natural_order() {
        let mut names = vec!["Chapter 10", "chapter 2", "Chapter 1", "Chapter 1.5", "Chapter 02", "Vol 3 Ch 1", "Vol 12 Ch 1"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["Chapter 1", "Chapter 1.5", "Chapter 02", "chapter 2", "Chapter 10", "Vol 3 Ch 1", "Vol 12 Ch 1"]);
        assert_eq!(tag("<a><Title>  x &lt; y </Title></a>", "Title").as_deref(), Some("x < y"));
        assert_eq!(tag("<a><Title/></a>", "Title"), None);
    }
}
