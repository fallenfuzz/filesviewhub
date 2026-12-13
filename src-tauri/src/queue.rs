//! The Job queue the background workers share: thumbnails (`thumbs.rs`), file details
//! (`details.rs`) and Review's photo measures (`shots.rs`). It keeps the Index of what each file
//! gave, saved in the cache by file key with a version; a plan for each Section, made again only
//! for the Sections a read read; the jobs left, the ones on screen first; and the threads that do
//! them and send and save what they gave on a timer. Each worker supplies only what to do with one
//! Section's files and with one job (`Worker`).

use crate::scan::{Catalog, Section};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The cache folder, shared by every queue: moving the cache moves it for all.
pub type Cache = Arc<Mutex<PathBuf>>;

/// The plan of what belongs to no Section (a folder tile's chosen cover), made on a whole plan:
/// every cover chosen or removed plans the whole catalog, and a cover is the app's own copy.
const REST: &str = "";

/// One worker: what it keeps, plans and does. Everything else is the queue's.
pub trait Worker: Send + Sync + Sized + 'static {
    /// What the Index keeps for one file key.
    type Entry: Serialize + DeserializeOwned + Send;
    /// One job.
    type Job: Clone + Send;
    /// What a Section's plan shows besides its jobs, such as the thumbnails ready.
    type Shown: Default + Send;
    /// What one job gave, held until the next send.
    type Out: Send;
    /// What is sent to the window.
    type Batch: Serialize + Clone + Send;
    /// The Index's file in the cache folder.
    const FILE: &'static str;
    /// The Index's version: an Index of another version is not used.
    const VERSION: u32 = 1;
    /// What the log calls it.
    const NAME: &'static str;
    /// How often what is new is sent.
    const SEND: Duration;
    /// How long what is not saved waits while jobs are left; with none left it is saved at once.
    const SAVE: Duration;
    fn threads(&self) -> usize;
    /// Plans one Section: its jobs, the keys of the files it uses, and what it shows.
    fn plan(&self, sec: &Section, files: &HashMap<String, Self::Entry>, plan: &mut Plan<Self>);
    /// Plans what belongs to no Section, on a whole plan.
    fn plan_rest(&self, _files: &HashMap<String, Self::Entry>, _plan: &mut Plan<Self>) {}
    /// Whether job `now`, planned since, is still job `taken` that a worker did.
    fn same(now: &Self::Job, taken: &Self::Job) -> bool;
    /// Does one job. What the Index learns goes in with `Queue::put`.
    fn run(&self, q: &Queue<Self>, id: &str, job: &Self::Job) -> Option<Self::Out>;
    /// What a job gave reaches its Section's plan.
    fn finished(&self, _shown: &mut Self::Shown, _id: &str, _out: &Self::Out) {}
    /// Whether what a job gave, not sent yet, still holds under a new plan of its Section (None:
    /// the Section is gone).
    fn still(&self, _shown: Option<&Self::Shown>, _out: &Self::Out) -> bool {
        true
    }
    /// What to send, if anything, from what the jobs gave since the last send and the jobs left.
    fn batch(&self, done: Vec<Self::Out>, left: usize, left_changed: bool) -> Option<Self::Batch>;
    /// An entry no plan uses any more was dropped from the Index.
    fn dropped(&self, _dir: &Path, _key: &str, _entry: &Self::Entry) {}
}

/// One Section's plan, as `Worker::plan` fills it.
pub struct Plan<W: Worker> {
    jobs: Vec<(String, W::Job)>,
    lazy: Vec<(String, W::Job)>,
    keys: Vec<String>,
    pub shown: W::Shown,
}

impl<W: Worker> Plan<W> {
    fn new() -> Self {
        Plan { jobs: vec![], lazy: vec![], keys: vec![], shown: W::Shown::default() }
    }

    /// A job to do, by an id unique in the catalog.
    pub fn job(&mut self, id: String, job: W::Job) {
        self.jobs.push((id, job));
    }

    /// A job done only when the window asks for it (`Queue::want`).
    pub fn lazy(&mut self, id: String, job: W::Job) {
        self.lazy.push((id, job));
    }

    /// A file key whose entry the Index keeps.
    pub fn uses(&mut self, key: String) {
        self.keys.push(key);
    }
}

#[derive(Serialize, Deserialize)]
#[serde(bound(deserialize = "E: DeserializeOwned"))]
struct Index<E> {
    v: u32,
    files: HashMap<String, E>,
}

impl<E> Default for Index<E> {
    fn default() -> Self {
        Index { v: 0, files: HashMap::new() }
    }
}

struct Planned<W: Worker> {
    ids: Vec<String>,
    keys: Vec<String>,
    shown: W::Shown,
}

/// What the queue holds, lent by `Queue::view`.
pub struct State<W: Worker> {
    index: Index<W::Entry>,
    dirty: bool,
    saved: Instant,
    /// By Section id, and `REST`.
    plans: HashMap<String, Planned<W>>,
    /// How many plans use each file key.
    refs: HashMap<String, u32>,
    /// Jobs left by id, with the plan each is in.
    todo: HashMap<String, (String, W::Job)>,
    lazy: HashMap<String, (String, W::Job)>,
    queue: VecDeque<String>,
    urgent: VecDeque<String>,
    /// Ids a worker is doing now. An id on screen waits in both queues, and a second worker
    /// would do it again.
    busy: HashSet<String>,
    /// The ids the window asked for last, asked for again after each plan: the tiles on screen.
    wanted: Vec<String>,
    outbox: Vec<(String, W::Out)>,
    left_sent: usize,
}

impl<W: Worker> State<W> {
    pub fn files(&self) -> &HashMap<String, W::Entry> {
        &self.index.files
    }

    /// Forgets what a file gave, so the next plan does it again.
    pub fn forget(&mut self, key: &str) -> Option<W::Entry> {
        let e = self.index.files.remove(key);
        self.dirty |= e.is_some();
        e
    }

    pub fn shown(&self) -> impl Iterator<Item = &W::Shown> {
        self.plans.values().map(|p| &p.shown)
    }

    pub fn left(&self) -> usize {
        self.todo.len()
    }

    /// The job left for an id.
    #[cfg(test)]
    pub fn todo(&self, id: &str) -> Option<&W::Job> {
        self.todo.get(id).map(|(_, j)| j)
    }

    #[cfg(test)]
    pub fn todo_jobs(&self) -> impl Iterator<Item = &W::Job> {
        self.todo.values().map(|(_, j)| j)
    }

    #[cfg(test)]
    pub fn lazy(&self, id: &str) -> Option<&W::Job> {
        self.lazy.get(id).map(|(_, j)| j)
    }

    #[cfg(test)]
    pub fn urgent(&self, id: &str) -> bool {
        self.urgent.iter().any(|u| u == id)
    }

    /// The ids left, in the order they are taken.
    #[cfg(test)]
    pub fn todo_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        self.urgent.iter().chain(&self.queue).filter(|id| self.todo.contains_key(*id) && seen.insert(id.as_str())).cloned().collect()
    }

    /// Does these ids next, the lazy ones too.
    fn ask(&mut self, ids: Vec<String>) {
        self.urgent.clear();
        for id in ids {
            if let Some(j) = self.lazy.remove(&id) {
                self.todo.insert(id.clone(), j);
            }
            if self.todo.contains_key(&id) {
                self.urgent.push_back(id);
            }
        }
    }

    /// Takes a plan out; returns the keys no plan uses now.
    fn unplan(&mut self, sec: &str) -> Vec<String> {
        let Some(p) = self.plans.remove(sec) else { return vec![] };
        for id in &p.ids {
            if self.todo.get(id).is_some_and(|(s, _)| s == sec) {
                self.todo.remove(id);
            }
            if self.lazy.get(id).is_some_and(|(s, _)| s == sec) {
                self.lazy.remove(id);
            }
        }
        let mut unused = vec![];
        for k in p.keys {
            if let Some(n) = self.refs.get_mut(&k) {
                *n -= 1;
                if *n == 0 {
                    self.refs.remove(&k);
                    unused.push(k);
                }
            }
        }
        unused
    }

    fn install(&mut self, sec: &str, p: Plan<W>) {
        for k in &p.keys {
            *self.refs.entry(k.clone()).or_default() += 1;
        }
        let mut ids = Vec::with_capacity(p.jobs.len() + p.lazy.len());
        for (id, job) in p.jobs {
            self.queue.push_back(id.clone());
            self.todo.insert(id.clone(), (sec.to_string(), job));
            ids.push(id);
        }
        for (id, job) in p.lazy {
            self.lazy.insert(id.clone(), (sec.to_string(), job));
            ids.push(id);
        }
        self.plans.insert(sec.to_string(), Planned { ids, keys: p.keys, shown: p.shown });
    }
}

pub struct Queue<W: Worker> {
    worker: W,
    cache: Cache,
    inner: Mutex<State<W>>,
    wake: Condvar,
    /// Held while the Index or a worker's file is written and while the cache moves, so none
    /// lands in the old place.
    io: Mutex<()>,
}

fn load<E: DeserializeOwned>(file: &Path, v: u32) -> Index<E> {
    let i: Index<E> = crate::store::load(file);
    if i.v == v { i } else { Index { v, files: HashMap::new() } }
}

impl<W: Worker> Queue<W> {
    pub fn new(worker: W, cache: Cache) -> Arc<Self> {
        let index = load(&cache.lock().unwrap().join(W::FILE), W::VERSION);
        let inner = State {
            index,
            dirty: false,
            saved: Instant::now(),
            plans: HashMap::new(),
            refs: HashMap::new(),
            todo: HashMap::new(),
            lazy: HashMap::new(),
            queue: VecDeque::new(),
            urgent: VecDeque::new(),
            busy: HashSet::new(),
            wanted: vec![],
            outbox: vec![],
            left_sent: usize::MAX,
        };
        Arc::new(Queue { worker, cache, inner: Mutex::new(inner), wake: Condvar::new(), io: Mutex::new(()) })
    }

    pub fn worker(&self) -> &W {
        &self.worker
    }

    pub fn dir(&self) -> PathBuf {
        self.cache.lock().unwrap().clone()
    }

    pub fn io(&self) -> MutexGuard<'_, ()> {
        self.io.lock().unwrap()
    }

    /// Lends what the queue holds.
    pub fn view<R>(&self, f: impl FnOnce(&mut State<W>) -> R) -> R {
        f(&mut self.inner.lock().unwrap())
    }

    pub fn entry(&self, key: &str) -> Option<W::Entry>
    where
        W::Entry: Clone,
    {
        self.inner.lock().unwrap().index.files.get(key).cloned()
    }

    /// Keeps what a file gave.
    pub fn put(&self, key: String, e: W::Entry) {
        let mut g = self.inner.lock().unwrap();
        g.index.files.insert(key, e);
        g.dirty = true;
    }

    /// Starts the workers and the thread that sends what is new and saves the Index.
    pub fn start(self: &Arc<Self>, send: impl Fn(W::Batch) + Send + 'static) {
        for _ in 0..self.worker.threads() {
            let q = self.clone();
            std::thread::spawn(move || q.work());
        }
        let q = self.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(W::SEND);
            let (batch, save) = {
                let mut g = q.inner.lock().unwrap();
                let left = g.todo.len();
                let done = std::mem::take(&mut g.outbox).into_iter().map(|(_, o)| o).collect();
                let batch = q.worker.batch(done, left, left != g.left_sent);
                if batch.is_some() {
                    g.left_sent = left;
                }
                (batch, g.dirty && (left == 0 || g.saved.elapsed() > W::SAVE))
            };
            if let Some(b) = batch {
                send(b);
            }
            if save {
                q.save();
            }
        });
    }

    pub fn save(&self) {
        let _io = self.io();
        self.write_index();
    }

    /// Writes the Index; the caller holds `io`.
    pub fn write_index(&self) {
        let text = {
            let mut g = self.inner.lock().unwrap();
            g.dirty = false;
            g.saved = Instant::now();
            serde_json::to_string(&g.index)
        };
        let f = self.dir().join(W::FILE);
        let tmp = f.with_extension("json.tmp");
        let dir = f.parent().map(Path::to_path_buf).unwrap_or_default();
        let written = text.map_err(std::io::Error::from).and_then(|t| std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&tmp, t)).and_then(|_| std::fs::rename(&tmp, &f)));
        if written.is_err() {
            log::warn!("could not save {}", f.display());
        }
    }

    /// Points every queue at a moved cache. Call with `io` held, after `save`; each other queue
    /// then calls `reload`.
    pub fn set_dir(&self, dir: PathBuf) {
        *self.cache.lock().unwrap() = dir;
        self.reload();
    }

    /// Reads the Index from the cache folder: carried along, or empty when it starts empty.
    pub fn reload(&self) {
        let index = load(&self.dir().join(W::FILE), W::VERSION);
        self.inner.lock().unwrap().index = index;
    }

    /// Plans the Sections `only` names again, or the whole catalog; a Section's plan is made from
    /// its files alone. Plans of Sections gone from the catalog go, and an Index entry goes when
    /// no plan uses its file.
    pub fn plan(&self, cat: &Catalog, only: Option<&[String]>) {
        {
            let mut g = self.inner.lock().unwrap();
            let g = &mut *g;
            let secs: Vec<&Section> = cat.sections.iter().filter(|s| only.is_none_or(|o| o.contains(&s.id))).collect();
            let mut unused = vec![];
            let mut replanned: HashSet<String> = secs.iter().map(|s| s.id.clone()).collect();
            if only.is_none() {
                replanned.extend(g.plans.keys().cloned());
                g.plans.clear();
                g.refs.clear();
                g.todo.clear();
                g.lazy.clear();
                g.queue.clear();
            } else {
                let present: HashSet<&str> = cat.sections.iter().map(|s| s.id.as_str()).collect();
                replanned.extend(g.plans.keys().filter(|k| k.as_str() != REST && !present.contains(k.as_str())).cloned());
                for sec in &replanned {
                    unused.extend(g.unplan(sec));
                }
            }
            for sec in secs {
                let mut p = Plan::new();
                self.worker.plan(sec, &g.index.files, &mut p);
                g.install(&sec.id, p);
            }
            if only.is_none() {
                let mut p = Plan::new();
                self.worker.plan_rest(&g.index.files, &mut p);
                g.install(REST, p);
            }
            let dir = self.dir();
            let before = g.index.files.len();
            if only.is_none() {
                let refs = &g.refs;
                let worker = &self.worker;
                g.index.files.retain(|k, e| {
                    let keep = refs.contains_key(k);
                    if !keep {
                        worker.dropped(&dir, k, e);
                    }
                    keep
                });
            } else {
                for k in unused.iter().filter(|k| !g.refs.contains_key(*k)) {
                    if let Some(e) = g.index.files.remove(k) {
                        self.worker.dropped(&dir, k, &e);
                    }
                }
            }
            let gone = before - g.index.files.len();
            g.dirty |= gone > 0;
            let (plans, worker) = (&g.plans, &self.worker);
            g.outbox.retain(|(sec, o)| !replanned.contains(sec) || worker.still(plans.get(sec).map(|p| &p.shown), o));
            // Ids left over from earlier plans are passed over when taken; past this many they go.
            if g.queue.len() > 2 * g.todo.len() + 1024 {
                let (todo, mut seen) = (&g.todo, HashSet::new());
                g.queue.retain(|id| todo.contains_key(id) && seen.insert(id.clone()));
            }
            let wanted = g.wanted.clone();
            g.ask(wanted);
            log::info!("{}: {} Sections planned, {} known, {} to do, {} dropped", W::NAME, replanned.len(), g.index.files.len(), g.todo.len(), gone);
        }
        self.wake.notify_all();
    }

    /// Does these ids next: the cards on screen, or the titles of an open dialog.
    pub fn want(&self, ids: Vec<String>) {
        let mut g = self.inner.lock().unwrap();
        g.wanted = ids.clone();
        g.ask(ids);
        drop(g);
        self.wake.notify_all();
    }

    pub(crate) fn next(&self) -> (String, W::Job) {
        let mut g = self.inner.lock().unwrap();
        loop {
            while let Some(id) = g.urgent.pop_front().or_else(|| g.queue.pop_front()) {
                if g.busy.contains(&id) {
                    continue;
                }
                if let Some((_, job)) = g.todo.get(&id) {
                    let job = job.clone();
                    g.busy.insert(id.clone());
                    return (id, job);
                }
            }
            g = self.wake.wait(g).unwrap();
        }
    }

    fn work(&self) {
        loop {
            let (id, job) = self.next();
            // A panic in a decoder must neither end the worker nor leave the id busy for good.
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.worker.run(self, &id, &job))).unwrap_or(None);
            self.finish(id, &job, out);
        }
    }

    /// Takes what a job gave, when the id still waits for the same job. A new plan with the same
    /// job keeps the result; a newer job for the id is done next instead.
    pub(crate) fn finish(&self, id: String, job: &W::Job, out: Option<W::Out>) {
        let mut g = self.inner.lock().unwrap();
        let g = &mut *g;
        g.busy.remove(&id);
        if g.todo.get(&id).is_some_and(|(_, now)| W::same(now, job)) {
            let Some((sec, _)) = g.todo.remove(&id) else { return };
            if let Some(o) = out {
                if let Some(p) = g.plans.get_mut(&sec) {
                    self.worker.finished(&mut p.shown, &id, &o);
                }
                g.outbox.push((sec, o));
            }
        } else if g.todo.contains_key(&id) {
            g.urgent.push_front(id);
            self.wake.notify_all();
        }
    }
}

/// A made-up catalog for the workers' tests.
#[cfg(test)]
pub mod fixture {
    use crate::scan::{Catalog, Item, Section, Work};
    use crate::store::Kind;

    pub fn item(dir: &str, name: &str) -> Item {
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
        Item { name: name.into(), rel: name.into(), key: name.into(), path: format!("D:\\{dir}\\{name}"), ext, size: 1, mtime: 1, cloud: false, title: name.into(), group: String::new(), role: Default::default(), lang: String::new(), at: None }
    }

    pub fn work(id: &str, event: bool, items: Vec<Item>) -> Work {
        Work { id: id.into(), title: id.into(), path: format!("D:\\{id}"), folder: vec![], is_folder: true, items, media: vec![], size: 0, added: 0, cloud: 0, year: None, taken: event.then_some((0, 1)), event, day_only: false }
    }

    pub fn section(id: &str, online: bool, works: Vec<Work>) -> Section {
        Section { id: id.into(), name: id.into(), path: format!("D:\\{id}"), drive: "D".into(), kind: Kind::Photos, guessed: false, online, gone: false, works, files: 0, scanned_at: 0, unlisted: vec![], empty: vec![], whole_tree: false, split_from: None, links: vec![] }
    }

    pub fn catalog(sections: Vec<Section>) -> Catalog {
        Catalog { v: 1, sections }
    }

    /// A folder under the checkout's `.scratch/`, empty.
    pub fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.scratch/queue").join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    pub fn cache(dir: &std::path::Path) -> super::Cache {
        std::sync::Arc::new(std::sync::Mutex::new(dir.to_path_buf()))
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::*;
    use super::*;
    use crate::scan::Item;

    /// A worker that keeps a number for each file and records the Sections it planned.
    #[derive(Default)]
    struct Count {
        planned: Mutex<Vec<String>>,
    }

    fn key(i: &Item) -> String {
        format!("{}|{}|{}", i.path, i.size, i.mtime)
    }

    impl Worker for Count {
        type Entry = u32;
        type Job = String;
        type Shown = Vec<String>;
        type Out = String;
        type Batch = Vec<String>;
        const FILE: &'static str = "count.json";
        const VERSION: u32 = 2;
        const NAME: &'static str = "count";
        const SEND: Duration = Duration::from_millis(10);
        const SAVE: Duration = Duration::from_secs(1);
        fn threads(&self) -> usize {
            1
        }
        fn plan(&self, sec: &Section, files: &HashMap<String, u32>, plan: &mut Plan<Self>) {
            self.planned.lock().unwrap().push(sec.id.clone());
            for i in sec.works.iter().flat_map(|w| &w.items) {
                if sec.online && !files.contains_key(&key(i)) {
                    plan.job(i.path.clone(), key(i));
                }
                plan.shown.push(i.path.clone());
                plan.uses(key(i));
            }
        }
        fn same(now: &String, taken: &String) -> bool {
            now == taken
        }
        fn run(&self, q: &Queue<Self>, id: &str, job: &String) -> Option<String> {
            q.put(job.clone(), 1);
            Some(id.into())
        }
        fn batch(&self, done: Vec<String>, _left: usize, _changed: bool) -> Option<Vec<String>> {
            (!done.is_empty()).then_some(done)
        }
    }

    fn todo(q: &Queue<Count>) -> Vec<String> {
        q.view(|g| g.todo_ids())
    }

    fn known(q: &Queue<Count>) -> Vec<String> {
        q.view(|g| {
            let mut k: Vec<String> = g.files().keys().cloned().collect();
            k.sort();
            k
        })
    }

    fn write_index(dir: &Path, v: u32, keys: &[String]) {
        let files: HashMap<&String, u32> = keys.iter().map(|k| (k, 1)).collect();
        std::fs::write(dir.join(Count::FILE), serde_json::json!({ "v": v, "files": files }).to_string()).unwrap();
    }

    /// Planning one Section again plans it alone: another Section's jobs and Index entries stay
    /// as they were; a file changed is done again under its new key, and the entries of the file
    /// changed and the file gone are dropped.
    #[test]
    fn planning_one_section_touches_only_its_files() {
        let dir = scratch("one-section");
        let (a, b, c, gone) = (item("s1", "a.jpg"), item("s1", "b.jpg"), item("s2", "c.jpg"), item("s2", "z.jpg"));
        write_index(&dir, 2, &[key(&b), key(&c), key(&gone)]);
        let q = Queue::new(Count::default(), cache(&dir));
        let s1 = section("s1", true, vec![work("w", false, vec![a.clone(), b.clone()])]);
        let s2 = section("s2", true, vec![work("v", false, vec![c.clone(), gone.clone()])]);
        q.plan(&catalog(vec![s1.clone(), s2]), None);
        assert_eq!(todo(&q), std::slice::from_ref(&a.path));
        let mut c2 = c.clone();
        c2.mtime = 2;
        let s2 = section("s2", true, vec![work("v", false, vec![c2.clone()])]);
        q.worker.planned.lock().unwrap().clear();
        q.plan(&catalog(vec![s1, s2]), Some(&["s2".into()]));
        assert_eq!(*q.worker.planned.lock().unwrap(), ["s2"], "only the Section named is planned");
        assert_eq!(todo(&q), [a.path.clone(), c2.path.clone()]);
        assert_eq!(known(&q), [key(&b)], "the entries of the changed and the gone file are dropped, the other Section's stay");
        let shown: Vec<Vec<String>> = q.view(|g| { let mut s: Vec<_> = g.shown().cloned().collect(); s.sort(); s });
        assert_eq!(shown, [vec![], vec![a.path.clone(), b.path.clone()], vec![c2.path.clone()]]);
    }

    /// A Section gone from the catalog loses its plan, its jobs and its entries on the next plan of
    /// any Section; a file another Section also uses keeps its entry.
    #[test]
    fn a_section_gone_loses_its_plan() {
        let dir = scratch("gone");
        let (a, shared) = (item("s1", "a.jpg"), item("both", "x.jpg"));
        write_index(&dir, 2, &[key(&shared)]);
        let q = Queue::new(Count::default(), cache(&dir));
        let s1 = section("s1", true, vec![work("w", false, vec![a.clone(), shared.clone()])]);
        let s2 = section("s2", true, vec![work("v", false, vec![shared.clone()])]);
        q.plan(&catalog(vec![s1, s2.clone()]), None);
        assert_eq!(todo(&q), std::slice::from_ref(&a.path));
        q.plan(&catalog(vec![s2]), Some(&["s2".into()]));
        assert!(todo(&q).is_empty(), "the gone Section's job is left");
        assert_eq!(known(&q), [key(&shared)]);
    }

    /// A Section not connected keeps its entries and gets no jobs.
    #[test]
    fn a_section_not_connected_keeps_its_entries() {
        let dir = scratch("offline");
        let (a, b) = (item("s1", "a.jpg"), item("s1", "b.jpg"));
        write_index(&dir, 2, &[key(&b)]);
        let q = Queue::new(Count::default(), cache(&dir));
        q.plan(&catalog(vec![section("s1", false, vec![work("w", false, vec![a, b.clone()])])]), None);
        assert!(todo(&q).is_empty());
        assert_eq!(known(&q), [key(&b)]);
    }

    /// An Index of another version is not used, and one of this version comes back after a save.
    #[test]
    fn an_index_of_another_version_is_not_used() {
        let dir = scratch("version");
        let a = item("s1", "a.jpg");
        write_index(&dir, 1, &[key(&a)]);
        let q = Queue::new(Count::default(), cache(&dir));
        let cat = catalog(vec![section("s1", true, vec![work("w", false, vec![a.clone()])])]);
        q.plan(&cat, None);
        assert_eq!(todo(&q), std::slice::from_ref(&a.path));
        let (id, job) = q.next();
        let out = q.worker.run(&q, &id, &job);
        q.finish(id, &job, out);
        assert!(todo(&q).is_empty());
        q.save();
        let q2 = Queue::new(Count::default(), cache(&dir));
        q2.plan(&cat, None);
        assert!(todo(&q2).is_empty(), "this version's Index is read back");
        assert_eq!(known(&q2), [key(&a)]);
    }

    /// What a job gave is sent once, and a result for a file planned away is not sent.
    #[test]
    fn what_a_job_gave_is_sent_unless_planned_away() {
        let dir = scratch("sent");
        let (a, b) = (item("s1", "a.jpg"), item("s1", "b.jpg"));
        let q = Queue::new(Count::default(), cache(&dir));
        q.plan(&catalog(vec![section("s1", true, vec![work("w", false, vec![a.clone(), b.clone()])])]), None);
        let (id, job) = q.next();
        assert_eq!(id, a.path, "jobs are done in plan order");
        q.finish(id.clone(), &job, Some(id.clone()));
        let (id2, job2) = q.next();
        // Planned again without b while b's job ran: its result is dropped.
        q.plan(&catalog(vec![section("s1", true, vec![work("w", false, vec![a])])]), Some(&["s1".into()]));
        q.finish(id2.clone(), &job2, Some(id2));
        let sent: Vec<String> = q.view(|g| g.outbox.iter().map(|(_, o)| o.clone()).collect());
        assert_eq!(sent, [id]);
    }
}
