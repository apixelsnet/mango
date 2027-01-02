//! The running copies of one extension.
//!
//! An extension lives on one thread and does one thing at a time. So that a source can be
//! asked for several pages at once, it is opened a few times over, each copy on a thread of
//! its own, and only while there is that much to do. The copies keep to the extension's
//! request limits together and share its settings. A copy that did nothing for a while is
//! closed, and opened again when it is wanted: that takes a few milliseconds.

use super::{
    former,
    outside::{Outside, Way},
};
use mango_ext_runtime::{meter, thread, Error, Extension, Kind, Options, Pace, Source};
use serde_json::{Map, Value};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};
use tokio::sync::{oneshot, OwnedSemaphorePermit, Semaphore};

/// How many copies of one extension run at most.
const COPIES: usize = 4;
/// What one copy may hold in memory. A long page that is put in order takes 100 MB and more,
/// and of 1,841 extensions tried ten took over 256 MB for a list, and four more than this.
pub const MEMORY: usize = 384 << 20;
/// A copy beyond the first is closed after this long without work.
const SPARE_FOR: Duration = Duration::from_secs(30);
/// The first one stays longer: some sources keep a sign-in only while they run.
const KEPT_FOR: Duration = Duration::from_secs(300);
/// A copy clears up what its work left behind when nothing came for this long.
const REST_AFTER: Duration = Duration::from_secs(2);
/// How much longer than its limit a call is waited for before its copy is given up.
const GRACE: Duration = Duration::from_secs(20);

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

/// One copy, on its thread.
pub struct Copy {
    pub extension: Extension,
    /// As its settings make them: an address may be one of those.
    pub sources: Vec<Source>,
    outside: Rc<Outside>,
}

impl Copy {
    pub fn source(&self, id: i64) -> Result<&Source, Error> {
        let gone = || Error::new(Kind::NotFound, format!("Source {id} is gone from {}", self.extension.info().package_id));
        self.sources.iter().find(|source| source.id == id).ok_or_else(gone)
    }
}

/// Work for a copy, which gives back how to answer: that waits until what the work changed is kept.
type Job = Box<dyn FnOnce(Result<&Copy, &Error>) -> Box<dyn FnOnce()> + Send>;

struct Order {
    job: Job,
    until: Instant,
    /// Its place among the copies. Whoever gives up on the work takes it back.
    place: Arc<Mutex<Option<OwnedSemaphorePermit>>>,
}

struct Running {
    number: usize,
    jobs: mpsc::Sender<Order>,
    /// How many jobs it has before it.
    waiting: Arc<AtomicUsize>,
    /// What it held in memory after its last job.
    holds: Arc<AtomicUsize>,
    used: Instant,
}

/// What the copies of one extension have in common.
struct Common {
    /// Empty for a file that is being looked at before it is installed.
    file: PathBuf,
    pkg: String,
    way: Arc<Way>,
    pace: Pace,
    limit: Duration,
    kept: Mutex<Kept>,
    /// Where the settings are written down.
    settings: PathBuf,
    /// Nothing was written down before it was opened here.
    fresh: bool,
}

/// The settings as all copies have them.
#[derive(Default)]
struct Kept {
    values: Value,
    /// Counts the changes.
    version: u64,
}

#[derive(Clone)]
pub struct Copies {
    common: Arc<Common>,
    running: Arc<Mutex<(usize, Vec<Running>)>>,
    places: Arc<Semaphore>,
}

/// Set when a copy cleared up or ended: there is memory to hand back to the system.
pub static CLEARED: AtomicBool = AtomicBool::new(false);

/// Why a job has no result of its own.
pub enum Lost {
    /// It took too long, and its copy is given up.
    Late,
    /// Its thread came to an end over it.
    Broken,
}

impl Copies {
    /// `folder` is where the settings of every extension are, one file each.
    pub fn new(pkg: &str, file: PathBuf, folder: &Path, way: Arc<Way>, limit: Duration) -> Self {
        let settings = folder.join(format!("{pkg}.json"));
        let values = super::read_json::<Value>(&settings);
        let (fresh, kept) = (values.is_none(), Mutex::new(Kept { values: values.unwrap_or_default(), version: 1 }));
        Self {
            common: Arc::new(Common { file, pkg: pkg.to_owned(), way, pace: Pace::default(), limit, kept, settings, fresh }),
            running: Arc::default(),
            places: Arc::new(Semaphore::new(COPIES)),
        }
    }

    /// Takes over what the Java host was told of these sources, where nothing was kept here
    /// before. True: there was something new, and the copies that run were made without it.
    pub fn take_over(&self, former: &Path, sources: &[i64]) -> bool {
        let Some(values) = former::settings(former, sources).filter(|_| self.common.fresh) else { return false };
        let mut kept = held(&self.common.kept);
        if !lay_over(&values, &mut kept.values) {
            return false;
        }
        kept.version += 1;
        self.common.write(&kept.values);
        true
    }

    pub fn is_open(&self) -> bool {
        !held(&self.running).1.is_empty()
    }

    /// When the last copy was used. None: none is open, or one is at work.
    pub fn resting_since(&self) -> Option<Instant> {
        let running = held(&self.running);
        let busy = running.1.iter().any(|copy| copy.waiting.load(Ordering::SeqCst) > 0);
        running.1.iter().map(|copy| copy.used).max().filter(|_| !busy)
    }

    /// What its copies hold in memory, as far as known.
    pub fn holds(&self) -> usize {
        held(&self.running).1.iter().map(|copy| copy.holds.load(Ordering::SeqCst)).sum()
    }

    /// Lets every copy go once it has done what it was given. The next job opens a new one.
    pub fn close(&self) {
        held(&self.running).1.clear();
    }

    /// Closes the copies that did nothing for a while.
    pub fn tidy(&self) {
        let mut running = held(&self.running);
        let first = running.1.first().map(|copy| copy.number);
        running.1.retain(|copy| {
            let limit = if Some(copy.number) == first { KEPT_FOR } else { SPARE_FOR };
            copy.waiting.load(Ordering::SeqCst) > 0 || copy.used.elapsed() < limit
        });
    }

    /// Has a copy do some work: the first that is free, or a new one. Gives back which it was.
    pub async fn run<T: Send + 'static>(&self, work: impl FnOnce(&Copy) -> Result<T, Error> + Send + 'static) -> (usize, Result<Result<T, Error>, Lost>) {
        let place = self.places.clone().acquire_owned().await.ok();
        self.give(None, place, work).await
    }

    /// Has the copy with this number do it, when it is done with what it has.
    pub async fn run_on<T: Send + 'static>(&self, number: usize, work: impl FnOnce(&Copy) -> Result<T, Error> + Send + 'static) -> Result<Result<T, Error>, Lost> {
        self.give(Some(number), None, work).await.1
    }

    async fn give<T: Send + 'static>(
        &self,
        number: Option<usize>,
        place: Option<OwnedSemaphorePermit>,
        work: impl FnOnce(&Copy) -> Result<T, Error> + Send + 'static,
    ) -> (usize, Result<Result<T, Error>, Lost>) {
        let (answer, answered) = oneshot::channel();
        let job: Job = Box::new(move |copy| {
            let outcome = copy.map_err(Error::clone).and_then(work);
            Box::new(move || drop(answer.send(outcome)))
        });
        let place = Arc::new(Mutex::new(place));
        let limit = self.common.limit;
        let order = Order { job, until: Instant::now() + limit, place: place.clone() };
        let number = self.hand(number, order);
        match tokio::time::timeout(limit + GRACE, answered).await {
            Ok(Ok(outcome)) => (number, Ok(outcome)),
            Ok(Err(_)) => (number, Err(Lost::Broken)),
            Err(_) => {
                // What hangs in one cannot be ended from here. It is left behind, and its place is free again.
                held(&self.running).1.retain(|copy| copy.number != number);
                held(&place).take();
                (number, Err(Lost::Late))
            }
        }
    }

    /// Puts an order before a copy, and gives back which.
    fn hand(&self, number: Option<usize>, mut order: Order) -> usize {
        let mut running = held(&self.running);
        loop {
            let (made, copies) = &mut *running;
            let free = |copy: &Running| copy.waiting.load(Ordering::SeqCst) == 0;
            let found = number.and_then(|number| copies.iter().position(|copy| copy.number == number)).or_else(|| copies.iter().position(free));
            let at = match found {
                Some(at) => at,
                None if copies.len() < COPIES => {
                    *made += 1;
                    copies.push(self.open(*made));
                    copies.len() - 1
                }
                None => (0..copies.len()).min_by_key(|at| copies[*at].waiting.load(Ordering::SeqCst)).unwrap_or_default(),
            };
            let copy = &mut copies[at];
            copy.waiting.fetch_add(1, Ordering::SeqCst);
            copy.used = Instant::now();
            match copy.jobs.send(order) {
                Ok(()) => return copy.number,
                // Its thread has ended.
                Err(mpsc::SendError(back)) => {
                    order = back;
                    copies.remove(at);
                }
            }
        }
    }

    fn open(&self, number: usize) -> Running {
        let (jobs, orders) = mpsc::channel();
        let (waiting, holds) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (common, running, left, now) = (self.common.clone(), self.running.clone(), waiting.clone(), holds.clone());
        let started = thread("extension", move || {
            let leave = || held(&running).1.retain(|copy| copy.number != number);
            let done = || {
                now.store(meter::of_this_thread(), Ordering::SeqCst);
                left.fetch_sub(1, Ordering::SeqCst);
                if let Some(copy) = held(&running).1.iter_mut().find(|copy| copy.number == number) {
                    copy.used = Instant::now();
                }
            };
            let rested = || {
                now.store(meter::of_this_thread(), Ordering::SeqCst);
                CLEARED.store(true, Ordering::SeqCst);
            };
            work(&common, &orders, done, leave, rested);
            leave();
            CLEARED.store(true, Ordering::SeqCst);
        });
        if let Err(why) = started {
            // The orders' end is gone with the thread, which the next `send` notices.
            eprintln!("no thread for {}: {why}", self.common.pkg);
        }
        Running { number, jobs, waiting, holds, used: Instant::now() }
    }
}

/// A copy's life: it opens, does what comes, and ends when nobody can give it work any more.
/// `done` says that it is free again, `leave` that it is to be given nothing more, and
/// `rested` that it cleared up.
fn work(common: &Common, orders: &mpsc::Receiver<Order>, done: impl Fn(), leave: impl Fn(), rested: impl Fn()) {
    let Ok(mut order) = orders.recv() else { return };
    let mut seen = Seen::default();
    let Ok(copy) = catch_unwind(AssertUnwindSafe(|| common.open(&mut seen, order.until))) else { return };
    loop {
        match &copy {
            Ok(copy) => {
                copy.outside.until(order.until);
                common.bring(copy, &mut seen);
            }
            // It is tried anew by the next job, and not by those that wait for this one.
            Err(_) => leave(),
        }
        let Order { job, place, .. } = order;
        let Ok(answer) = catch_unwind(AssertUnwindSafe(|| job(copy.as_ref()))) else { return };
        let kept = copy.as_ref().map(|copy| catch_unwind(AssertUnwindSafe(|| common.keep(copy, &mut seen))));
        answer();
        done();
        held(&place).take();
        // One that broke is not used on.
        if matches!(kept, Ok(Err(_))) {
            return;
        }
        order = match orders.recv_timeout(REST_AFTER) {
            Ok(next) => next,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(copy) = &copy {
                    if !matches!(catch_unwind(AssertUnwindSafe(|| copy.extension.rest())), Ok(Ok(()))) {
                        return;
                    }
                    rested();
                }
                let Ok(next) = orders.recv() else { return };
                next
            }
        };
    }
}

/// What a copy knows of the settings.
#[derive(Default)]
struct Seen {
    values: Value,
    version: u64,
    written: u64,
}

impl Common {
    fn open(&self, seen: &mut Seen, until: Instant) -> Result<Copy, Error> {
        let bytes = std::fs::read(&self.file).map_err(|e| Error::new(Kind::Load, format!("its file cannot be read: {e}")))?;
        {
            let kept = held(&self.kept);
            (seen.values, seen.version) = (kept.values.clone(), kept.version);
        }
        let outside = Rc::new(Outside::new(self.way.clone()));
        outside.until(until);
        let options = Options {
            time_limit: self.limit,
            memory_limit: MEMORY,
            preferences: seen.values.clone(),
            cookies: self.way.cookies.clone(),
            pace: self.pace.clone(),
            ..Options::default()
        };
        let extension = Extension::open(&bytes, outside.clone(), options)?;
        let sources = extension.sources()?;
        outside.belongs_to(&sources);
        Ok(Copy { extension, sources, outside })
    }

    /// Gives a copy what another one saved since.
    fn bring(&self, copy: &Copy, seen: &mut Seen) {
        let kept = held(&self.kept);
        if kept.version == seen.version {
            return;
        }
        (seen.values, seen.version) = (kept.values.clone(), kept.version);
        drop(kept);
        if let Err(why) = copy.extension.load_preferences(&seen.values) {
            eprintln!("{}: its settings could not be passed on: {why}", self.pkg);
        }
        seen.written = copy.extension.preferences_written();
    }

    /// Keeps what a copy saved: an extension notes who is signed in there, too. Only what it
    /// changed, as others may have saved something meanwhile.
    fn keep(&self, copy: &Copy, seen: &mut Seen) {
        let written = copy.extension.preferences_written();
        if written == seen.written {
            return;
        }
        seen.written = written;
        let Ok(now) = copy.extension.saved_preferences() else { return };
        let mut kept = held(&self.kept);
        if !carry(&seen.values, &now, &mut kept.values) {
            return;
        }
        kept.version += 1;
        // With changes of others among them, it is given all of them before its next job.
        if kept.version == seen.version + 1 {
            seen.version = kept.version;
        }
        seen.values = now;
        self.write(&kept.values);
    }

    fn write(&self, values: &Value) {
        if let Err(why) = super::write_json(&self.settings, values) {
            eprintln!("{}: its settings could not be written down: {why}", self.pkg);
        }
    }
}

/// Puts each name's keys and values over those in `kept`. True: that changed something.
fn lay_over(values: &Value, kept: &mut Value) -> bool {
    let names = values.as_object().into_iter().flatten();
    let now: Map<String, Value> = names.map(|(name, _)| (name.clone(), kept.get(name).cloned().unwrap_or_default())).collect();
    let mut wanted = now.clone();
    for (name, keys) in values.as_object().into_iter().flatten() {
        if !wanted[name].is_object() {
            wanted[name] = Value::Object(Map::new());
        }
        if let (Some(known), Some(keys)) = (wanted[name].as_object_mut(), keys.as_object()) {
            known.extend(keys.clone());
        }
    }
    carry(&Value::Object(now), &Value::Object(wanted), kept)
}

/// Makes the changes between `before` and `now` to `kept`: for each name, its keys and
/// values. True: there were some.
fn carry(before: &Value, now: &Value, kept: &mut Value) -> bool {
    let empty = Map::new();
    let keys = |of: &Value, name: &str| of.get(name).and_then(Value::as_object).cloned().unwrap_or_default();
    let names = |of: &Value| of.as_object().unwrap_or(&empty).keys().cloned().collect::<Vec<_>>();
    let mut all = names(before);
    all.extend(names(now));
    all.sort();
    all.dedup();
    let mut changed = false;
    for name in all {
        let (old, new) = (keys(before, &name), keys(now, &name));
        let gone = old.keys().filter(|key| !new.contains_key(*key)).map(|key| (key, None));
        let set = new.iter().filter(|(key, value)| old.get(*key) != Some(value)).map(|(key, value)| (key, Some(value)));
        for (key, value) in gone.chain(set) {
            if !kept.is_object() {
                *kept = Value::Object(Map::new());
            }
            let Some(values) = kept.as_object_mut().and_then(|kept| kept.entry(name.as_str()).or_insert_with(|| Value::Object(Map::new())).as_object_mut()) else {
                continue;
            };
            match value {
                Some(value) => drop(values.insert(key.clone(), value.clone())),
                None => drop(values.remove(key)),
            }
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_what_a_copy_changed_is_kept_of_it() {
        let before = json!({ "source_1": { "a": 1, "b": 2, "c": 3 } });
        // Another copy changed `a` and added a name while this one changed `b` and took `c` out.
        let mut kept = json!({ "source_1": { "a": 9, "b": 2, "c": 3 }, "source_2": { "x": true } });
        assert!(carry(&before, &json!({ "source_1": { "a": 1, "b": 5 } }), &mut kept));
        assert_eq!(kept, json!({ "source_1": { "a": 9, "b": 5 }, "source_2": { "x": true } }));
        assert!(!carry(&before, &before, &mut kept));
        assert!(lay_over(&json!({ "source_1": { "b": 7 }, "source_3": { "y": "1" } }), &mut kept));
        assert_eq!(kept, json!({ "source_1": { "a": 9, "b": 7 }, "source_2": { "x": true }, "source_3": { "y": "1" } }));
        assert!(!lay_over(&json!({ "source_3": { "y": "1" } }), &mut kept));
        let mut none = Value::Null;
        assert!(carry(&Value::Null, &json!({ "source_1": { "a": [] } }), &mut none));
        assert_eq!(none, json!({ "source_1": { "a": [] } }));
    }

    #[test]
    fn a_file_that_is_no_extension_answers_every_job_with_why() {
        let folder = super::super::tests::folder("copies");
        // It waits for answers itself, and may be made and let go only where that is fine.
        let way = Arc::new(Way::new(Default::default(), &folder, None).unwrap());
        let copies = Copies::new("org.example", folder.join("none.apk"), &folder, way, Duration::from_secs(5));
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        for _ in 0..3 {
            let (_, outcome) = runtime.block_on(copies.run(|_| Ok(())));
            let Ok(Err(why)) = outcome else { panic!("it opened") };
            assert_eq!(why.kind, Kind::Load);
        }
    }
}
