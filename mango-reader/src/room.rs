//! The room a reader's files have, where whoever runs Mango for others keeps them in bounds.
//! They may name a file (`MANGO_HOLD_FILE`) and write two kinds of line in it: `full`, the
//! storage is used up, and `storage <used> <of>` in bytes. What is used there is told late,
//! by minutes, and a quick source fills a good part of a small plan in those. So the files
//! are measured here, before each chapter, and the queue stops short of what the plan gives.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex as StdMutex},
    time::{Duration, Instant},
};

/// What a screen is told may be this old.
const KEPT: Duration = Duration::from_secs(30);
/// What a chapter is taken to weigh before any is saved.
const CHAPTER: u64 = 8 << 20;
/// The part of the storage left unused: folders and the database grow a little beside a chapter.
const SPARE: u64 = 100;

/// What there is room for, as measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Bytes the files may still grow by.
    pub left: u64,
    /// Bytes this account's saved chapters take.
    pub saved: u64,
}

impl Look {
    /// What a chapter weighs, by the `count` this account has saved.
    pub fn chapter(&self, count: i64) -> u64 {
        match u64::try_from(count) {
            Ok(count) if count > 0 && self.saved > 0 => (self.saved / count).max(1),
            _ => CHAPTER,
        }
    }
}

#[derive(Clone)]
pub struct Room {
    file: Option<PathBuf>,
    /// The data directory: every account's files count.
    root: PathBuf,
    /// This account's saved chapters.
    downloads: PathBuf,
    /// All that is used, and what of it is this account's saved chapters, as last measured.
    last: Arc<StdMutex<Option<(Instant, u64, u64)>>>,
}

impl Room {
    pub fn new(file: Option<PathBuf>, root: &Path, downloads: PathBuf) -> Self {
        Self { file, root: root.to_owned(), downloads, last: Arc::default() }
    }

    /// The file's lines, notes after `#` left out. None that is not there, or cannot be read, holds nothing.
    fn lines(&self) -> Vec<String> {
        let text = self.file.as_deref().and_then(|file| fs::read_to_string(file).ok()).unwrap_or_default();
        text.lines().map(|line| line.split('#').next().unwrap_or("").trim().to_owned()).collect()
    }

    /// Whether the file says the storage is used up.
    pub fn told_full(&self) -> bool {
        self.lines().iter().any(|line| line == "full")
    }

    /// The bytes the reader's files may take, or None where no line says so.
    fn given(&self) -> Option<u64> {
        self.lines().iter().find_map(|line| line.strip_prefix("storage ")?.split_whitespace().nth(1)?.parse().ok()).filter(|of| *of > 0)
    }

    /// What there is room for: measured now when `fresh`, else at most half a minute ago. None where nothing limits it.
    pub async fn look(&self, fresh: bool) -> Option<Look> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let given = this.given()?;
            let kept = *this.last.lock().unwrap_or_else(|e| e.into_inner());
            let (used, saved) = match kept {
                Some((at, used, saved)) if !fresh && at.elapsed() < KEPT => (used, saved),
                _ => {
                    let (used, saved) = measure(&this.root, &this.downloads);
                    *this.last.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), used, saved));
                    (used, saved)
                }
            };
            Some(Look { left: (given - given / SPARE).saturating_sub(used), saved })
        })
        .await
        .ok()
        .flatten()
    }

    /// Files went: the next look measures again.
    pub fn changed(&self) {
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// What the files under `root` take on the disk, and what of that is under `downloads`. Left out
/// is what Mango makes anew for itself: the page caches, and the extension host's archive of
/// classes, some 30 MB that it writes when it first falls asleep. A link is not followed.
fn measure(root: &Path, downloads: &Path) -> (u64, u64) {
    let (users, classes) = (root.join("users"), root.join("host").join(crate::host::CLASSES));
    let (mut used, mut saved) = (0, 0);
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        let holds_cache = folder == root || folder.parent() == Some(&users);
        let ours = folder.starts_with(downloads);
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                if !(holds_cache && entry.file_name() == "cache") {
                    folders.push(entry.path());
                }
                continue;
            }
            if entry.path() == classes {
                continue;
            }
            let size = on_disk(&meta);
            used += size;
            if ours {
                saved += size;
            }
        }
    }
    (used, saved)
}

#[cfg(unix)]
fn on_disk(meta: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::blocks(meta) * 512
}

#[cfg(not(unix))]
fn on_disk(meta: &fs::Metadata) -> u64 {
    meta.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mango-room-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: PathBuf, kib: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::File::create(path).unwrap();
        std::io::Write::write_all(&mut &file, &vec![7u8; kib << 10]).unwrap();
        file.sync_all().unwrap();
    }

    #[test]
    fn the_file_says_what_is_given() {
        let dir = folder("file");
        let file = dir.join("limits");
        let room = Room::new(Some(file.clone()), &dir, dir.join("downloads"));
        assert!(!room.told_full() && room.given().is_none(), "no file, no limit");
        for (text, full, given) in [
            ("full\n", true, None),
            ("plan Free\nstorage 10 2000\n  full  # a note\n", true, Some(2000)),
            ("# full\nstorage 10 2000\n", false, Some(2000)),
            ("fuller\nstorage 10\nstorage 1 x\nstorage 1 0\n", false, None),
            ("", false, None),
        ] {
            fs::write(&file, text).unwrap();
            assert_eq!((room.told_full(), room.given()), (full, given), "{text:?}");
        }
        assert!(!Room::new(None, &dir, dir.join("downloads")).told_full());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn every_accounts_files_count_and_no_page_cache() {
        let dir = folder("measure");
        let limits = folder("measure-limits").join("limits");
        write(dir.join("mango.db"), 64);
        write(dir.join("cache/pages/1/0"), 512);
        write(dir.join("host").join(crate::host::CLASSES), 512);
        write(dir.join("users/2/cache/pages/1/0"), 512);
        write(dir.join("users/2/downloads/S/T/One.cbz"), 256);
        write(dir.join("users/2/downloads/S/cache/Two.cbz"), 256);
        write(dir.join("users/3/downloads/S/T/One.cbz"), 128);
        fs::write(&limits, "storage 0 1048576\n").unwrap();
        let room = Room::new(Some(limits.clone()), &dir, dir.join("users/2/downloads"));
        let look = room.look(true).await.unwrap();
        assert_eq!(look.saved, 512 << 10, "this account's own, a title named cache too");
        assert_eq!(look.left, (1 << 20) - (1 << 20) / SPARE - (704 << 10));
        assert_eq!(look.chapter(2), 256 << 10);
        assert_eq!(look.chapter(0), CHAPTER, "a guess before any is saved");

        fs::remove_file(dir.join("users/3/downloads/S/T/One.cbz")).unwrap();
        assert_eq!(room.look(false).await.unwrap(), look, "kept a while");
        room.changed();
        assert_eq!(room.look(false).await.unwrap().left, look.left + (128 << 10));
        fs::write(&limits, "storage 0 1000\n").unwrap();
        assert_eq!(room.look(false).await.unwrap().left, 0, "over it already");
        fs::write(&limits, "plan Free\n").unwrap();
        assert!(room.look(true).await.is_none());
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(limits.parent().unwrap()).unwrap();
    }
}
