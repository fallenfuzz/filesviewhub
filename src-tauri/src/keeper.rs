//! The Keeper: the catalog, the settings, the catalog's stamp and the read queue, and every change
//! that touches the catalog (`decisions/2026/12/08/the-keeper-owns-the-catalog-and-its-lock-order.md`).
//! It takes the catalog's lock before the settings', lets the settings go before the catalog is
//! saved, and saves the catalog under its lock, so the file never holds an older catalog than the
//! app shows. Commands read their arguments and call it; Tauri stays outside.

use crate::drives::{self, Drive};
use crate::scan::{self, Catalog};
use crate::store::{self, CheckedFolder, Kind, Settings};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};

/// What a change asked for while a read runs or waits says.
pub const READING: &str = "The folders are being read. Try again when that is done.";

/// What the Keeper tells the rest of the app.
pub trait Workers: Send + Sync {
    /// The cache folder now: a read leaves it out, as it does the data folder.
    fn cache(&self) -> PathBuf;
    /// A read is in Section `section`, `files` files in.
    fn progress(&self, section: &str, files: usize);
    /// Folders whose Folder kind was dropped by a read, as `Settings::drop_lost_kinds` gives them.
    fn kinds_lost(&self, lost: Vec<(String, String)>);
    /// The catalog's Works changed: plan the thumbnails, details and shots again for Sections
    /// `only` (the Sections read, those whose connection changed), or for every Section.
    fn changed(&self, catalog: &Catalog, only: Option<&[String]>);
}

/// The Sections a drive check marked not connected, and the catalog's version after (`changes`);
/// no ids and version 0 when it marked none.
#[derive(serde::Serialize, Default, Debug, PartialEq)]
pub struct Away {
    pub ids: Vec<String>,
    pub changes: u64,
}

/// The drives connected now.
pub type Drives = Box<dyn Fn() -> Vec<Drive> + Send + Sync>;

pub struct Keeper {
    /// Where `catalog.json` and `settings.json` are; a read leaves it out.
    data: PathBuf,
    catalog: Mutex<Catalog>,
    settings: Mutex<Settings>,
    /// Raised, under the catalog's lock, each time its Works change: a Section a read changed takes
    /// it as its own stamp (`sections`).
    stamp: AtomicU64,
    /// Each Section's stamp: the catalog's stamp when a read last changed its Works or unlisted
    /// files; none (0) for a Section no read has changed since the app started. Taken only while
    /// the catalog's lock is held, and never held while taking another lock.
    sections: Mutex<HashMap<String, u64>>,
    /// The catalog's version: raised, under its lock, by every change to it (a read, a forget, a
    /// rename, a drive marked away). The heads and the drive check carry it, so the page drops a
    /// reply older than one it applied, as replies to separate commands can arrive out of order.
    changes: AtomicU64,
    /// How many reads have changed the catalog: a drive check whose listing is older than a read
    /// is dropped, since the read saw the drives later.
    reads: AtomicU64,
    /// Reads running or waiting their turn.
    waiting: AtomicUsize,
    queue: Mutex<Queue>,
    turn: Condvar,
    drives: Drives,
    workers: Box<dyn Workers>,
}

/// Tickets: each read takes the next one and runs when `serving` reaches it.
#[derive(Default)]
struct Queue {
    next: u64,
    serving: u64,
    /// The reads waiting or running, by ticket.
    asked: Vec<Asked>,
    /// What a read others joined gave, and how many of them have yet to take it.
    done: std::collections::HashMap<u64, (Result<(), String>, usize)>,
}

/// One read in the queue.
struct Asked {
    ticket: u64,
    what: (Option<String>, Option<Vec<String>>),
    started: bool,
    /// Reads asked for as this one, while it waited, that take its result.
    joined: usize,
}

thread_local! {
    /// The settings' guards this thread holds (`Keeper::settings`).
    static HELD: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The settings, held: while it lives this thread may not take the catalog, since a change takes
/// the catalog's lock before the settings' and the other order can deadlock.
pub struct SettingsGuard<'a>(MutexGuard<'a, Settings>);

impl std::ops::Deref for SettingsGuard<'_> {
    type Target = Settings;
    fn deref(&self) -> &Settings {
        &self.0
    }
}

impl std::ops::DerefMut for SettingsGuard<'_> {
    fn deref_mut(&mut self) -> &mut Settings {
        &mut self.0
    }
}

impl Drop for SettingsGuard<'_> {
    fn drop(&mut self) {
        HELD.with(|h| h.set(h.get() - 1));
    }
}

/// Panics, in tests and the dev app, when this thread holds the settings' guard; in a package it
/// logs and gives an error, as a panic there would leave the settings' lock poisoned for good. A
/// change stops on that error, since going on would wait for ever on the settings this thread holds.
#[track_caller]
fn settings_not_held() -> Result<(), String> {
    if HELD.with(|h| h.get()) == 0 {
        return Ok(());
    }
    let why = format!("the catalog is taken while the settings are held, at {}: take the catalog first, or let the settings go", std::panic::Location::caller());
    if cfg!(debug_assertions) {
        panic!("{why}");
    }
    log::error!("{why}");
    Err(why)
}

impl Keeper {
    pub fn new(data: PathBuf, settings: Settings, catalog: Catalog, drives: Drives, workers: Box<dyn Workers>) -> Keeper {
        Keeper {
            data,
            catalog: Mutex::new(catalog),
            settings: Mutex::new(settings),
            stamp: AtomicU64::new(0),
            sections: Mutex::new(HashMap::new()),
            changes: AtomicU64::new(0),
            reads: AtomicU64::new(0),
            waiting: AtomicUsize::new(0),
            queue: Mutex::new(Queue::default()),
            turn: Condvar::new(),
            drives,
            workers,
        }
    }

    /// The settings. A change to them alone is saved by the caller (`store::save`). While the
    /// guard lives, this thread may not take the catalog or call a change: that panics.
    pub fn settings(&self) -> SettingsGuard<'_> {
        let g = self.settings.lock().unwrap();
        HELD.with(|h| h.set(h.get() + 1));
        SettingsGuard(g)
    }

    /// Lends the catalog and its stamp. Waits while the catalog is saved, about 1 s on a large
    /// one, so a command that calls it runs off the main thread.
    #[track_caller]
    pub fn with_catalog<R>(&self, f: impl FnOnce(&Catalog, u64) -> R) -> R {
        let c = self.lock_catalog();
        f(&c, self.stamp.load(Ordering::SeqCst))
    }

    /// Lends the catalog, each Section's stamp by id (a Section not listed is at 0) and the
    /// catalog's version (`changes`).
    #[track_caller]
    pub fn with_section_stamps<R>(&self, f: impl FnOnce(&Catalog, &HashMap<String, u64>, u64) -> R) -> R {
        let c = self.lock_catalog();
        let st = self.sections.lock().unwrap();
        f(&c, &st, self.changes.load(Ordering::SeqCst))
    }

    /// Lends the catalog while Section `id` is still at `stamp`; None when it changed or is gone.
    /// A part the page asks for names the stamp its Section had in the heads it began with.
    #[track_caller]
    pub fn with_section_at<R>(&self, id: &str, stamp: u64, f: impl FnOnce(&Catalog) -> R) -> Option<R> {
        let c = self.lock_catalog();
        let now = self.sections.lock().unwrap().get(id).copied().unwrap_or(0);
        (c.sections.iter().any(|s| s.id == id) && now == stamp).then(|| f(&c))
    }

    #[track_caller]
    fn lock_catalog(&self) -> MutexGuard<'_, Catalog> {
        let _ = settings_not_held();
        self.catalog.lock().unwrap()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.data.join(name)
    }

    /// Saves the catalog while its lock is still held, after the change made under it: two changes
    /// in flight then reach the file in the order they were made, and the file never holds an
    /// older catalog than the app shows. The settings are let go first, so the commands that take
    /// them alone never wait for this save. It raises the catalog's version (`changes`).
    fn save_catalog(&self, c: &MutexGuard<Catalog>) -> Result<(), String> {
        self.changes.fetch_add(1, Ordering::SeqCst);
        store::save_rebuildable(&self.file("catalog.json"), &**c)
    }

    fn save_settings(&self, s: &Settings) -> Result<(), String> {
        store::save(&self.file("settings.json"), s)
    }

    /// The catalog and the settings, in that order, for a change: refused while a read runs or
    /// waits, since the read would put back what the change took away.
    #[track_caller]
    fn for_change(&self) -> Result<(MutexGuard<'_, Catalog>, MutexGuard<'_, Settings>), String> {
        settings_not_held()?;
        let c = self.catalog.lock().unwrap();
        let s = self.settings.lock().unwrap();
        if self.waiting.load(Ordering::SeqCst) > 0 {
            return Err(READING.into());
        }
        Ok((c, s))
    }

    /// Reads every checked folder again, or only Section `only`, or only its folders at `under`
    /// (paths from the Section's folder, `scan::scan_under`). A Section on a Drive that is not connected keeps what was read
    /// last time, shown as offline. A read asked for while another runs or waits waits its turn,
    /// first come first served; one asked for as another still waiting (the same Section and
    /// folder) joins it and gives what it gives. Blocking: it can take minutes.
    pub fn read(&self, only: Option<String>, under: Option<Vec<String>>) -> Result<(), String> {
        settings_not_held()?;
        let what = (only, under);
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(a) = q.asked.iter_mut().find(|a| !a.started && a.what == what) {
            a.joined += 1;
            let ticket = a.ticket;
            loop {
                if let Some((result, left)) = q.done.get_mut(&ticket) {
                    let result = result.clone();
                    *left -= 1;
                    if *left == 0 {
                        q.done.remove(&ticket);
                    }
                    return result;
                }
                q = self.turn.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        }
        let ticket = q.next;
        q.next += 1;
        q.asked.push(Asked { ticket, what: what.clone(), started: false, joined: 0 });
        self.waiting.fetch_add(1, Ordering::SeqCst);
        while q.serving != ticket {
            q = self.turn.wait(q).unwrap_or_else(|e| e.into_inner());
        }
        if let Some(a) = q.asked.iter_mut().find(|a| a.ticket == ticket) {
            a.started = true;
        }
        drop(q);
        // Ends the turn when dropped, a read that panics too.
        let mut turn = Turn { keeper: self, ticket, result: Err("The read stopped.".into()) };
        turn.result = self.run_read(what.0, what.1);
        turn.result.clone()
    }

    fn run_read(&self, only: Option<String>, under: Option<Vec<String>>) -> Result<(), String> {
        // Each checked folder leaves out the Split-out Sections inside it, as it does an unticked folder (`decisions/2026/10/14/a-folder-takes-its-own-kind-or-becomes-a-section.md`).
        let (folders, kinds, gap) = {
            let s = self.settings.lock().unwrap();
            let folders = s.folders.iter().map(|f| s.as_read(f)).collect::<Vec<_>>();
            (folders, s.folders.iter().map(|f| s.kinds_in(f)).collect::<Vec<_>>(), i64::from(s.photo_gap.max(1)) * 3600)
        };
        let old = self.lock_catalog().clone();
        let cache = self.workers.cache();
        let ds = (self.drives)();
        let mut sections = vec![];
        // The Sections this read reads; the others are kept as they were.
        let mut read = vec![];
        let mine = [store::real(&self.data), store::real(&cache)];
        for (cf, kinds) in folders.iter().zip(&kinds) {
            let cf = &own_folders_left_out(cf, &ds, &mine);
            if only.as_ref().is_some_and(|o| *o != cf.id()) && let Some(prev) = old.sections.iter().find(|s| s.id == cf.id()) {
                sections.push(prev.clone());
                continue;
            }
            read.push(cf.id());
            let name = cf.shown_name();
            self.workers.progress(&name, 0);
            let started = std::time::Instant::now();
            let progress = |n: usize| self.workers.progress(&name, n);
            let prev = old.sections.iter().find(|s| s.id == cf.id());
            let part = match (&under, prev) {
                (Some(u), Some(p)) if !u.is_empty() => scan::scan_under(cf, &ds, p, u, kinds, Some(&cache), gap, &progress),
                _ => None,
            };
            if let Some(sec) = part {
                let u = under.as_deref().unwrap_or_default();
                log::info!("read {} again in {}: {} Works in {:.1} s{}", u.join(", "), sec.path, sec.works.len(), started.elapsed().as_secs_f32(), scan::cloud_note(&sec, u));
                sections.push(sec);
                continue;
            }
            match scan::scan_folder(cf, &ds, Some(&cache), gap, kinds, &progress) {
                Some(sec) => {
                    log::info!("scanned {} ({} files, {} Works) in {:.1} s{}", sec.path, sec.files, sec.works.len(), started.elapsed().as_secs_f32(), scan::cloud_note(&sec, &[]));
                    sections.push(sec)
                }
                None => {
                    // The drives as they are now: one unplugged during the read is not connected, not missing.
                    let sec = scan::not_read(cf, &(self.drives)(), prev);
                    log::info!("{} {}", cf.last_path, if sec.gone { "is not there any more" } else { "is not connected" });
                    sections.push(sec);
                }
            }
        }
        // A catalog kept in an older version (`packed::migrate`) stays so.
        let mut cat = Catalog { v: old.v, sections };
        {
            // A Section renamed while it was read (Section settings) keeps its new name.
            let s = self.settings.lock().unwrap();
            for cf in &s.folders {
                if let Some(sec) = cat.sections.iter_mut().find(|x| x.id == cf.id()) {
                    // A whole drive's name follows its label as read now.
                    let drive = if cf.rel.is_empty() && sec.online { Some(sec.drive.clone()) } else { cf.drive.clone() };
                    sec.name = CheckedFolder { drive, unchecked: vec![], ..cf.clone() }.shown_name();
                }
            }
            scan::link_sections(&mut cat, &s);
        }
        // Saved before it is shown, and outside the catalog's lock, so no reader waits for it: while
        // a read runs or waits every other change is refused, so nothing else writes the file. A
        // read that cannot save changes nothing.
        store::save_rebuildable(&self.file("catalog.json"), &cat)?;
        // Compared with the catalog this read began with, outside the lock: while a read runs no
        // other change reaches the Works, so that is the catalog it replaces.
        let changed: Vec<bool> = cat.sections.iter()
            .map(|s| !old.sections.iter().any(|o| o.id == s.id && o.works == s.works && o.unlisted == s.unlisted))
            .collect();
        {
            let mut c = self.lock_catalog();
            *c = cat.clone();
            // Raised with the catalog, so a drive check listed before this read is dropped.
            self.reads.fetch_add(1, Ordering::SeqCst);
            self.changes.fetch_add(1, Ordering::SeqCst);
            let now = self.stamp.fetch_add(1, Ordering::SeqCst) + 1;
            let mut st = self.sections.lock().unwrap();
            *st = cat.sections.iter().zip(&changed)
                .map(|(s, &ch)| (s.id.clone(), if ch { now } else { st.get(&s.id).copied().unwrap_or(0) }))
                .collect();
        }
        // A folder with a Folder kind renamed or moved on disk loses it, and the page says so once.
        let ds = (self.drives)();
        let lost = {
            let mut s = self.settings.lock().unwrap();
            let lost = s.drop_lost_kinds(&ds);
            if !lost.is_empty() {
                self.save_settings(&s)?;
            }
            lost
        };
        if !lost.is_empty() {
            self.workers.kinds_lost(lost);
        }
        self.workers.changed(&cat, Some(&read));
        Ok(())
    }

    /// How many reads have changed the catalog, for `mark_away`; None while a read runs or waits.
    pub fn read_count(&self) -> Option<u64> {
        (self.waiting.load(Ordering::SeqCst) == 0).then(|| self.reads.load(Ordering::SeqCst))
    }

    /// Marks the Sections on a Drive not `present` as not connected, with no folder read, and
    /// returns their ids; none when a read runs or waits, or one changed the catalog since
    /// `reads_before` (`read_count`) was taken before the drives were listed.
    pub fn mark_away(&self, present: &drives::Present, reads_before: u64) -> Result<Away, String> {
        settings_not_held()?;
        let folders = self.settings.lock().unwrap().folders.clone();
        let (cat, changes) = {
            let mut c = self.lock_catalog();
            if self.read_count() != Some(reads_before) {
                return Ok(Away::default());
            }
            let away = scan::mark_away(&mut c, &folders, present);
            if away.is_empty() {
                return Ok(Away::default());
            }
            for sec in c.sections.iter().filter(|s| away.contains(&s.id)) {
                log::info!("{} is not connected", sec.path);
            }
            self.save_catalog(&c)?;
            ((away, c.clone()), self.changes.load(Ordering::SeqCst))
        };
        self.workers.changed(&cat.1, Some(&cat.0));
        Ok(Away { ids: cat.0, changes })
    }

    /// Stops showing a checked folder: one gone from its Drive, or on a Drive that is not
    /// connected, which the folder tree cannot show to untick. The Split-out Sections made from its
    /// folders go with it. Its Marks stay, as Orphaned Marks.
    pub fn forget(&self, id: &str) -> Result<(), String> {
        let (mut c, mut s) = self.for_change()?;
        s.folders.retain(|f| f.id() != id);
        let mut gone = s.drop_loose_splits();
        gone.push(id.to_string());
        s.prune_offered();
        self.save_settings(&s)?;
        c.sections.retain(|x| !gone.contains(&x.id));
        self.stamp.fetch_add(1, Ordering::SeqCst);
        scan::link_sections(&mut c, &s);
        drop(s);
        self.save_catalog(&c)?;
        log::info!("stopped showing {id}");
        Ok(())
    }

    /// Renames a Section in place: its name in the settings and in the catalog, with no read. An
    /// empty name gives it its folder's name again, as a read would.
    pub fn rename(&self, id: &str, name: Option<String>) -> Result<(), String> {
        let (mut c, mut s) = self.for_change()?;
        let f = s.folders.iter_mut().find(|f| f.id() == id).ok_or("no such Section")?;
        let kind = f.kind;
        f.set_section(name, kind, true);
        let shown = f.shown_name();
        self.save_settings(&s)?;
        if let Some(sec) = c.sections.iter_mut().find(|x| x.id == id) {
            sec.name = shown;
        }
        // A Split-out Section's name, cleared, follows its row again.
        scan::link_sections(&mut c, &s);
        drop(s);
        self.save_catalog(&c)
    }

    /// Makes the folder with key `key` (`{Section id}/{path}`) a Split-out Section of kind `kind`
    /// (`decisions/2026/10/14/a-folder-takes-its-own-kind-or-becomes-a-section.md`), last among the
    /// Sections or at `at`, and returns its id. Only the settings change: the page then reads again
    /// the Section it came from, which reads the new one too.
    pub fn split(&self, key: &str, kind: Kind, at: Option<usize>) -> Result<String, String> {
        // Listed before the locks are taken: a drive slow to answer holds up no command.
        let ds = (self.drives)();
        let (c, mut s) = self.for_change()?;
        let from = s.folders.iter().filter(|f| store::rel_in(key, &f.id()).is_some()).max_by_key(|f| f.rel.len()).ok_or("This folder is not inside a checked folder.")?;
        if !ds.iter().any(|d| d.serial == from.serial) {
            return Err("Its drive is not connected.".into());
        }
        // A folder whose files are part of a card outside it (a book's format folder) is no place of its own.
        if let Some(sec) = c.sections.iter().find(|x| x.id == from.id()) && scan::splits_a_work(sec, key) {
            return Err("Its files are part of a card outside it.".into());
        }
        let new = s.split_out(key, kind, at)?;
        self.save_settings(&s)?;
        log::info!("{new} is a Section of its own now ({kind:?})");
        Ok(new)
    }

    /// Puts Split-out Section `id` back into the Section it came from as a folder with the Folder
    /// kind `kind` and the views `views`, and returns that Section's id, which the page reads again.
    /// Only the settings change.
    pub fn put_back(&self, id: &str, kind: Kind, views: BTreeMap<String, String>) -> Result<String, String> {
        let ds = (self.drives)();
        let (c, mut s) = self.for_change()?;
        if !s.folders.iter().any(|f| f.id() == id && ds.iter().any(|d| d.serial == f.serial)) {
            return Err("Its drive is not connected.".into());
        }
        let into = s.put_back(id, kind, views.clone())?;
        s.prune_offered();
        // Photos inside a Photos Section is its own kind: the folder keeps only its views (`decisions/2026/10/14/a-folder-takes-its-own-kind-or-becomes-a-section.md`).
        if kind == Kind::Photos && c.sections.iter().any(|x| x.id == into && x.kind == Kind::Photos) {
            s.set_folder_kind(id, store::FolderSetting { kind: None, views });
        }
        self.save_settings(&s)?;
        log::info!("{id} is back in {into} as a folder ({kind:?})");
        Ok(into)
    }

    /// Tells the workers the catalog as it is: at start, and after the cache moved.
    pub fn replan(&self) {
        let cat = self.lock_catalog().clone();
        self.workers.changed(&cat, None);
    }
}

/// A read's turn; dropped, the next read in the queue starts.
struct Turn<'a> {
    keeper: &'a Keeper,
    ticket: u64,
    result: Result<(), String>,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let k = self.keeper;
        // Poisoned or not, the queue is whole: each change to it is one step.
        let mut q = k.queue.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = q.asked.iter().position(|a| a.ticket == self.ticket) {
            let a = q.asked.remove(i);
            if a.joined > 0 {
                q.done.insert(self.ticket, (self.result.clone(), a.joined));
            }
        }
        q.serving += 1;
        k.waiting.fetch_sub(1, Ordering::SeqCst);
        drop(q);
        k.turn.notify_all();
    }
}

/// A checked folder with StoredData and the cache added to what it leaves out, found by real
/// path, so a junction or another spelling of the folder never makes the app read its own files
/// (`decisions/2026/10/05/app-data-local-cache-movable.md`, `decisions/2026/10/07/app-data-in-storeddata-next-to-the-app.md`).
fn own_folders_left_out(cf: &CheckedFolder, ds: &[Drive], mine: &[PathBuf]) -> CheckedFolder {
    let mut cf = cf.clone();
    let Some(d) = ds.iter().find(|d| d.serial == cf.serial) else { return cf };
    let root = store::real(&drives::join_on_drive(d, &cf.rel));
    for m in mine {
        if store::within_any_case(m, &root) && !store::within_any_case(&root, m) {
            let inside = m.components().skip(root.components().count()).map(|c| c.as_os_str().to_string_lossy().to_string()).collect::<Vec<_>>().join("/");
            if !cf.unchecked.iter().any(|u| u.eq_ignore_ascii_case(&inside)) {
                cf.unchecked.push(inside);
            }
        }
    }
    cf
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Arc;

    /// A temp folder of its own: `drive` holds the folders read, `data` the Keeper's files.
    struct Place {
        root: PathBuf,
    }

    impl Place {
        fn new(name: &str) -> Place {
            let root = std::env::temp_dir().join(format!("fvh-keeper-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("data")).unwrap();
            Place { root }
        }
        fn drive(&self, n: u32) -> Drive {
            let path = self.root.join(format!("drive{n}"));
            std::fs::create_dir_all(&path).unwrap();
            Drive { path: path.to_string_lossy().into(), label: format!("D{n}"), serial: n, kind: "fixed".into(), free: 0, total: 0, system: false }
        }
        fn file(&self, n: u32, rel: &str) {
            let p = self.root.join(format!("drive{n}")).join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        fn data(&self) -> PathBuf {
            self.root.join("data")
        }
        fn on_disk(&self) -> Catalog {
            store::load(&self.data().join("catalog.json"))
        }
        fn settings_on_disk(&self) -> Settings {
            store::load(&self.data().join("settings.json"))
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn folder(serial: u32, rel: &str, last_path: &Path) -> CheckedFolder {
        CheckedFolder { serial, rel: rel.into(), last_path: last_path.join(rel).to_string_lossy().into(), unchecked: vec![], name: None, kind: Some(Kind::Books), drive: Some(format!("D{serial}")), split: false }
    }

    /// What the Keeper told, and a gate that holds a read at its first progress in a Section.
    #[derive(Default)]
    struct Told {
        cache: PathBuf,
        progress: Mutex<Vec<String>>,
        changed: Mutex<Vec<usize>>,
        /// The Sections each change named, None for all.
        planned: Mutex<Vec<Option<Vec<String>>>>,
        lost: Mutex<Vec<(String, String)>>,
        /// The Section whose first progress waits until `open`.
        hold: Mutex<Option<String>>,
        held: Mutex<bool>,
        /// Wakes the read waiting at the gate; waits only with `hold`.
        gate: Condvar,
        /// Wakes the test waiting for a read at the gate; waits only with `held`. One Condvar
        /// for both locks panics on macOS, whose Condvar allows one mutex only (#40).
        reached: Condvar,
    }

    impl Told {
        fn hold_at(&self, section: &str) {
            *self.hold.lock().unwrap() = Some(section.into());
        }
        /// Waits until a read is held at the gate.
        fn wait_held(&self) {
            let mut h = self.held.lock().unwrap();
            while !*h {
                h = self.reached.wait(h).unwrap();
            }
        }
        fn open(&self) {
            *self.hold.lock().unwrap() = None;
            self.gate.notify_all();
        }
    }

    /// The Workers the test sees, shared with the Keeper.
    struct Shared(Arc<Told>);

    impl Workers for Shared {
        fn cache(&self) -> PathBuf {
            self.0.cache.clone()
        }
        fn progress(&self, section: &str, files: usize) {
            if files == 0 {
                self.0.progress.lock().unwrap().push(section.into());
            }
            let t = &self.0;
            if t.hold.lock().unwrap().as_deref() == Some(section) {
                *t.held.lock().unwrap() = true;
                t.reached.notify_all();
                let mut h = t.hold.lock().unwrap();
                while h.as_deref() == Some(section) {
                    h = t.gate.wait(h).unwrap();
                }
            }
        }
        fn kinds_lost(&self, lost: Vec<(String, String)>) {
            self.0.lost.lock().unwrap().extend(lost);
        }
        fn changed(&self, catalog: &Catalog, only: Option<&[String]>) {
            self.0.changed.lock().unwrap().push(catalog.sections.len());
            self.0.planned.lock().unwrap().push(only.map(<[String]>::to_vec));
        }
    }

    /// A Keeper over `place` with checked folders `folders`, the drives in `drives` (changeable).
    fn keeper(place: &Place, folders: Vec<CheckedFolder>, drives: Arc<Mutex<Vec<Drive>>>) -> (Arc<Keeper>, Arc<Told>) {
        let told = Arc::new(Told { cache: place.root.join("cache"), ..Default::default() });
        let settings = Settings { folders, ..Default::default() };
        let k = Keeper::new(place.data(), settings, Catalog::default(), Box::new(move || drives.lock().unwrap().clone()), Box::new(Shared(told.clone())));
        (Arc::new(k), told)
    }

    /// Waits until `done`, failing after 30 s: a read that panicked never gets there, and the
    /// test would spin until the CI job's timeout.
    fn until(done: impl Fn() -> bool) {
        let start = std::time::Instant::now();
        while !done() {
            assert!(start.elapsed() < std::time::Duration::from_secs(30), "still waiting after 30 s");
            std::thread::yield_now();
        }
    }

    fn names(k: &Keeper) -> Vec<String> {
        k.with_catalog(|c, _| c.sections.iter().map(|s| s.name.clone()).collect())
    }

    /// A read saves the catalog it makes, raises the stamp and tells the workers once.
    #[test]
    fn a_read_saves_raises_the_stamp_and_tells() {
        let p = Place::new("read");
        let d = p.drive(1);
        p.file(1, "Books/Dune/Dune.pdf");
        let (k, told) = keeper(&p, vec![folder(1, "Books", Path::new(&d.path))], Arc::new(Mutex::new(vec![d])));
        k.read(None, None).unwrap();
        assert_eq!(names(&k), ["Books"]);
        assert_eq!(k.with_catalog(|c, stamp| (c.sections[0].works.len(), stamp)), (1, 1));
        assert_eq!(p.on_disk().sections, k.with_catalog(|c, _| c.sections.clone()), "the file holds what the app shows");
        assert_eq!(*told.changed.lock().unwrap(), [1]);
        assert_eq!(*told.progress.lock().unwrap(), ["Books"]);
        assert_eq!(k.read_count(), Some(1));
    }

    /// A read asked for while another runs waits its turn and runs as asked, in the order asked;
    /// a change asked for meanwhile is refused, and so is a drive check.
    #[test]
    fn two_reads_queue_one_after_the_other() {
        let p = Place::new("queue");
        let d = p.drive(1);
        p.file(1, "Books/Dune/Dune.pdf");
        p.file(1, "Comics/Watchmen/Watchmen.pdf");
        let root = PathBuf::from(&d.path);
        let (k, told) = keeper(&p, vec![folder(1, "Books", &root), folder(1, "Comics", &root)], Arc::new(Mutex::new(vec![d])));
        k.read(None, None).unwrap();
        told.progress.lock().unwrap().clear();
        told.hold_at("Books");
        let first = std::thread::spawn({
            let k = k.clone();
            move || k.read(Some("00000001:Books".into()), None)
        });
        told.wait_held();
        let second = std::thread::spawn({
            let k = k.clone();
            move || k.read(Some("00000001:Comics".into()), None)
        });
        until(|| k.waiting.load(Ordering::SeqCst) >= 2);
        assert_eq!(k.forget("00000001:Books"), Err(READING.into()));
        assert!(k.mark_away(&drives::Present::default(), 1).unwrap().ids.is_empty(), "the read decides");
        assert_eq!(k.rename("00000001:Books", Some("Mine".into())), Err(READING.into()));
        assert_eq!(k.read_count(), None, "no drive check while reads run or wait");
        told.open();
        first.join().unwrap().unwrap();
        second.join().unwrap().unwrap();
        assert_eq!(*told.progress.lock().unwrap(), ["Books", "Comics"], "in the order asked, each as asked");
        assert_eq!(told.changed.lock().unwrap().len(), 3);
        assert_eq!(k.with_catalog(|_, stamp| stamp), 3);
        assert_eq!(k.read_count(), Some(3));
    }

    /// A read asked for as one still waiting joins it: one read for both, with its result.
    #[test]
    fn the_same_read_asked_twice_while_waiting_runs_once() {
        let p = Place::new("join");
        let d = p.drive(1);
        p.file(1, "Books/Dune/Dune.pdf");
        let (k, told) = keeper(&p, vec![folder(1, "Books", Path::new(&d.path))], Arc::new(Mutex::new(vec![d])));
        told.hold_at("Books");
        let running = std::thread::spawn({
            let k = k.clone();
            move || k.read(None, None)
        });
        told.wait_held();
        let asked: Vec<_> = (0..2).map(|_| std::thread::spawn({
            let k = k.clone();
            move || k.read(None, None)
        })).collect();
        // One waits with a ticket, the other joins it.
        let asked_now = || k.queue.lock().unwrap().asked.iter().map(|a| 1 + a.joined).sum::<usize>();
        until(|| asked_now() >= 3);
        told.open();
        running.join().unwrap().unwrap();
        for a in asked {
            a.join().unwrap().unwrap();
        }
        assert_eq!(*told.progress.lock().unwrap(), ["Books", "Books"], "two reads, not three");
        assert_eq!(k.read_count(), Some(2));
        let q = k.queue.lock().unwrap();
        assert!(q.done.is_empty() && q.asked.is_empty(), "nothing left in the queue");
    }

    /// A read that panics lets the next one run.
    #[test]
    fn a_failed_read_lets_the_next_one_run() {
        let p = Place::new("panic");
        let d = p.drive(1);
        p.file(1, "Books/Dune/Dune.pdf");
        let calls = Arc::new(AtomicUsize::new(0));
        let told = Arc::new(Told { cache: p.root.join("cache"), ..Default::default() });
        let settings = Settings { folders: vec![folder(1, "Books", Path::new(&d.path))], ..Default::default() };
        let c = calls.clone();
        let k = Arc::new(Keeper::new(p.data(), settings, Catalog::default(), Box::new(move || {
            assert!(c.fetch_add(1, Ordering::SeqCst) > 0, "the drives could not be listed");
            vec![d.clone()]
        }), Box::new(Shared(told.clone()))));
        let k2 = k.clone();
        assert!(std::thread::spawn(move || k2.read(None, None)).join().is_err());
        assert_eq!(k.read_count(), Some(0), "nothing waits after a failed read");
        k.read(None, None).unwrap();
        assert_eq!(names(&k), ["Books"]);
    }

    /// A read that cannot save changes nothing the app shows, and the next read runs.
    #[test]
    fn a_read_that_cannot_save_changes_nothing() {
        let p = Place::new("no-save");
        let d = p.drive(1);
        p.file(1, "Books/Dune/Dune.pdf");
        let (k, told) = keeper(&p, vec![folder(1, "Books", Path::new(&d.path))], Arc::new(Mutex::new(vec![d])));
        // A folder where the save writes its temporary file stops it.
        std::fs::create_dir_all(p.data().join("catalog.json.tmp")).unwrap();
        assert!(k.read(None, None).is_err());
        assert_eq!(k.with_catalog(|c, stamp| (c.sections.len(), stamp)), (0, 0));
        assert!(told.changed.lock().unwrap().is_empty());
        assert_eq!(k.read_count(), Some(0));
        std::fs::remove_dir(p.data().join("catalog.json.tmp")).unwrap();
        k.read(None, None).unwrap();
        assert_eq!(names(&k), ["Books"]);
    }

    /// A read leaves out the app's own data folder and cache when they are inside a checked folder.
    #[test]
    fn a_read_leaves_the_apps_own_folders_out() {
        let p = Place::new("own");
        let top = Drive { path: p.root.to_string_lossy().into(), label: "D1".into(), serial: 1, kind: "fixed".into(), free: 0, total: 0, system: false };
        p.file(1, "Dune/Dune.pdf");
        std::fs::write(p.data().join("Dune.pdf"), b"x").unwrap();
        std::fs::create_dir_all(p.root.join("cache")).unwrap();
        std::fs::write(p.root.join("cache").join("Foundation.pdf"), b"x").unwrap();
        let (k, _) = keeper(&p, vec![folder(1, "", &p.root)], Arc::new(Mutex::new(vec![top])));
        k.read(None, None).unwrap();
        let paths = k.with_catalog(|c, _| c.sections[0].works.iter().flat_map(|w| w.items.iter().map(|i| i.path.clone())).chain(c.sections[0].unlisted.iter().map(|u| u.path.clone())).collect::<Vec<_>>());
        assert!(paths.iter().any(|x| x.ends_with("Dune.pdf") && x.contains("drive1")), "{paths:?}");
        assert!(!paths.iter().any(|x| x.contains("Foundation") || !x.contains("drive1")), "the app's own files are read: {paths:?}");
    }

    /// Renames and forgets made at once on two threads each leave the file as the app holds it
    /// (or a read's newer catalog, saved a moment before it is shown), and the last one made is
    /// the one on disk.
    #[test]
    fn saves_keep_their_order() {
        let p = Place::new("order-saves");
        let d = p.drive(1);
        p.file(1, "Books/Dune/Dune.pdf");
        p.file(1, "Comics/Watchmen/Watchmen.pdf");
        let root = PathBuf::from(&d.path);
        let (k, _) = keeper(&p, vec![folder(1, "Books", &root), folder(1, "Comics", &root)], Arc::new(Mutex::new(vec![d])));
        k.read(None, None).unwrap();
        std::thread::scope(|t| {
            let (k, p) = (&k, &p);
            t.spawn(move || {
                for i in 0..40 {
                    // Refused while the other thread reads, as the page is: asked again.
                    while let Err(e) = k.rename("00000001:Books", Some(format!("Books {i}"))) {
                        assert_eq!(e, READING);
                    }
                    // A read of the other thread may have saved a newer catalog it shows a moment later,
                    // made with this name too.
                    let name = |c: &Catalog| c.sections.iter().find(|x| x.id == "00000001:Books").map(|x| x.name.clone());
                    k.with_catalog(|c, _| assert_eq!((name(&p.on_disk()), name(c)), (Some(format!("Books {i}")), Some(format!("Books {i}"))), "the file holds this rename"));
                }
            });
            t.spawn(move || {
                for _ in 0..20 {
                    k.forget("00000001:Comics").unwrap();
                    k.with_catalog(|c, _| assert_eq!(p.on_disk().sections, c.sections, "the file holds this forget"));
                    // Ticked again, as the folder tree does, and read.
                    k.settings().folders.push(folder(1, "Comics", &PathBuf::from(&p.root).join("drive1")));
                    k.read(None, None).unwrap();
                    k.with_catalog(|c, _| assert_eq!(p.on_disk().sections, c.sections, "the file holds this read"));
                }
            });
        });
        assert_eq!(names(&k), ["Books 39", "Comics"]);
        assert_eq!(p.on_disk().sections, k.with_catalog(|c, _| c.sections.clone()));
    }

    /// A Section renamed in Section settings while it is read keeps its new name.
    #[test]
    fn a_rename_during_a_read_is_kept() {
        let p = Place::new("rename-during");
        let d = p.drive(1);
        p.file(1, "Books/Dune/Dune.pdf");
        let (k, told) = keeper(&p, vec![folder(1, "Books", Path::new(&d.path))], Arc::new(Mutex::new(vec![d])));
        told.hold_at("Books");
        let read = std::thread::spawn({
            let k = k.clone();
            move || k.read(None, None)
        });
        told.wait_held();
        // As `set_section` does: the settings alone.
        k.settings().folders[0].set_section(Some("Reading list".into()), Some(Kind::Books), true);
        told.open();
        read.join().unwrap().unwrap();
        assert_eq!(names(&k), ["Reading list"]);
        assert_eq!(p.on_disk().sections[0].name, "Reading list");
    }

    /// A drive taken away during a read leaves its Section not connected, with what was read last
    /// time; a folder gone from a drive still there is gone.
    #[test]
    fn a_drive_taken_away_during_a_read_is_not_connected() {
        let p = Place::new("away");
        let (d1, d2) = (p.drive(1), p.drive(2));
        p.file(1, "Books/Dune/Dune.pdf");
        p.file(2, "Comics/Watchmen/Watchmen.pdf");
        p.file(2, "Music/Abbey Road/01 Come Together.mp3");
        let drives = Arc::new(Mutex::new(vec![d1.clone(), d2.clone()]));
        let (k, told) = keeper(&p, vec![folder(1, "Books", Path::new(&d1.path)), folder(2, "Comics", Path::new(&d2.path)), folder(2, "Music", Path::new(&d2.path))], drives.clone());
        k.read(None, None).unwrap();
        told.hold_at("Books");
        let read = std::thread::spawn({
            let k = k.clone();
            move || k.read(None, None)
        });
        told.wait_held();
        // Drive 2 goes while Books is read: its folders are not there, and the list no longer has it.
        std::fs::rename(p.root.join("drive2"), p.root.join("unplugged")).unwrap();
        drives.lock().unwrap().retain(|d| d.serial != 2);
        told.open();
        read.join().unwrap().unwrap();
        let state = k.with_catalog(|c, _| c.sections.iter().map(|s| (s.name.clone(), s.online, s.gone, s.works.len())).collect::<Vec<_>>());
        assert_eq!(state, [("Books".into(), true, false, 1), ("Comics".into(), false, false, 1), ("Music".into(), false, false, 1)]);
        // Back in, with Music deleted: Music is gone, Comics read again.
        std::fs::rename(p.root.join("unplugged"), p.root.join("drive2")).unwrap();
        std::fs::remove_dir_all(p.root.join("drive2").join("Music")).unwrap();
        drives.lock().unwrap().push(d2);
        k.read(None, None).unwrap();
        let state = k.with_catalog(|c, _| c.sections.iter().map(|s| (s.online, s.gone)).collect::<Vec<_>>());
        assert_eq!(state, [(true, false), (true, false), (false, true)]);
    }

    /// The drive check marks a Section on a drive gone as not connected, saves and tells; a check
    /// listed before a read is dropped.
    #[test]
    fn a_drive_check_older_than_a_read_is_dropped() {
        let p = Place::new("check");
        let d = p.drive(7);
        p.file(7, "Books/Dune/Dune.pdf");
        let (k, told) = keeper(&p, vec![folder(7, "Books", Path::new(&d.path))], Arc::new(Mutex::new(vec![d])));
        k.read(None, None).unwrap();
        let none = drives::Present::default();
        let before = k.read_count().unwrap();
        k.read(None, None).unwrap();
        assert!(k.mark_away(&none, before).unwrap().ids.is_empty(), "listed before the last read");
        let now = k.read_count().unwrap();
        let stamp = k.with_catalog(|_, s| s);
        let version = k.with_section_stamps(|_, _, v| v);
        let away = k.mark_away(&none, now).unwrap();
        assert_eq!(away.ids, ["00000007:Books"]);
        assert_eq!(away.changes, version + 1, "a newer version, so older heads cannot undo it");
        assert!(!p.on_disk().sections[0].online);
        assert_eq!(told.changed.lock().unwrap().len(), 3);
        assert_eq!(k.with_catalog(|_, s| s), stamp, "the Works did not change");
        assert_eq!(k.mark_away(&none, now).unwrap(), Away::default(), "marked once");
    }

    /// A read gives a new stamp only to the Sections whose Works or unlisted files changed, so the
    /// page asks again for those alone; a part asked of a Section at an older stamp is refused.
    #[test]
    fn a_read_restamps_only_the_sections_that_changed() {
        let p = Place::new("restamp");
        let d = p.drive(1);
        p.file(1, "Books/Dune/Dune.pdf");
        p.file(1, "Comics/Watchmen/Watchmen.pdf");
        let root = PathBuf::from(&d.path);
        let (k, told) = keeper(&p, vec![folder(1, "Books", &root), folder(1, "Comics", &root)], Arc::new(Mutex::new(vec![d])));
        let stamps = |k: &Keeper| k.with_section_stamps(|c, st, _| c.sections.iter().map(|s| st.get(&s.id).copied().unwrap_or(0)).collect::<Vec<_>>());
        k.read(None, None).unwrap();
        let first = stamps(&k);
        assert!(first.iter().all(|&s| s > 0), "{first:?}");
        k.read(None, None).unwrap();
        assert_eq!(stamps(&k), first, "nothing changed on disk");
        p.file(1, "Comics/Saga/Saga.pdf");
        k.read(None, None).unwrap();
        let second = stamps(&k);
        assert_eq!(second[0], first[0], "Books did not change");
        assert!(second[1] > first[1]);
        p.file(1, "Books/Emma/Emma.pdf");
        k.read(Some("00000001:Books".into()), None).unwrap();
        let third = stamps(&k);
        assert!(third[0] > second[0]);
        assert_eq!(third[1], second[1], "Comics was not read");
        // The workers plan again the Sections read, and only those.
        let planned = told.planned.lock().unwrap().clone();
        assert_eq!(planned.first(), Some(&Some(vec!["00000001:Books".to_string(), "00000001:Comics".to_string()])));
        assert_eq!(planned.last(), Some(&Some(vec!["00000001:Books".to_string()])));
        assert_eq!(k.with_section_at("00000001:Books", third[0], |c| c.sections.len()), Some(2));
        assert_eq!(k.with_section_at("00000001:Books", second[0], |_| ()), None, "an older stamp");
        assert_eq!(k.with_section_at("00000001:None", 0, |_| ()), None, "no such Section");
        // A Section stays at its stamp through a rename, which changes only its head, but the
        // catalog's version goes up with every change, a read or not.
        let version = |k: &Keeper| k.with_section_stamps(|_, _, v| v);
        let v = version(&k);
        k.rename("00000001:Comics", Some("Shelf".into())).unwrap();
        assert_eq!(stamps(&k), third);
        assert_eq!(version(&k), v + 1);
        k.read(None, None).unwrap();
        assert_eq!(version(&k), v + 2);
        k.forget("00000001:Comics").unwrap();
        assert_eq!(version(&k), v + 3);
    }

    /// Forget drops the Section and the Split-out Sections made from it, from both files.
    #[test]
    fn forget_drops_a_section_from_both_files() {
        let p = Place::new("forget");
        let d = p.drive(1);
        p.file(1, "Books/Dune/Dune.pdf");
        p.file(1, "Books/Sci-fi/Foundation/Foundation.pdf");
        p.file(1, "Comics/Watchmen/Watchmen.pdf");
        let root = PathBuf::from(&d.path);
        let (k, _) = keeper(&p, vec![folder(1, "Books", &root), folder(1, "Comics", &root)], Arc::new(Mutex::new(vec![d])));
        k.read(None, None).unwrap();
        let split = k.split("00000001:Books/Sci-fi", Kind::Books, None).unwrap();
        k.read(None, None).unwrap();
        assert_eq!(names(&k).len(), 3, "{split} is read");
        let stamp = k.with_catalog(|_, s| s);
        k.forget("00000001:Books").unwrap();
        assert_eq!(names(&k), ["Comics"]);
        assert_eq!(p.on_disk().sections.len(), 1);
        assert_eq!(p.settings_on_disk().folders.iter().map(|f| f.id()).collect::<Vec<_>>(), ["00000001:Comics"]);
        assert_eq!(k.with_catalog(|_, s| s), stamp + 1);
    }

    /// Rename changes the name in both files with no read; an empty name gives the folder's back.
    #[test]
    fn rename_changes_both_files() {
        let p = Place::new("rename");
        let d = p.drive(1);
        p.file(1, "Books/Dune/Dune.pdf");
        let (k, _) = keeper(&p, vec![folder(1, "Books", Path::new(&d.path))], Arc::new(Mutex::new(vec![d])));
        k.read(None, None).unwrap();
        k.rename("00000001:Books", Some("Shelf".into())).unwrap();
        assert_eq!(p.on_disk().sections[0].name, "Shelf");
        assert_eq!(p.settings_on_disk().folders[0].name.as_deref(), Some("Shelf"));
        k.rename("00000001:Books", None).unwrap();
        assert_eq!(names(&k), ["Books"]);
        assert_eq!(k.rename("00000001:None", None), Err("no such Section".into()));
    }

    /// Split and put back change the settings alone, and only on a connected drive.
    #[test]
    fn split_and_put_back_need_the_drive() {
        let p = Place::new("split");
        let d = p.drive(1);
        p.file(1, "Books/Sci-fi/Foundation/Foundation.pdf");
        let drives = Arc::new(Mutex::new(vec![d.clone()]));
        let (k, _) = keeper(&p, vec![folder(1, "Books", Path::new(&d.path))], drives.clone());
        k.read(None, None).unwrap();
        let stamp = k.with_catalog(|_, s| s);
        let split = k.split("00000001:Books/Sci-fi", Kind::Books, None).unwrap();
        assert_eq!(split, "00000001:Books/Sci-fi");
        assert!(p.settings_on_disk().folders.iter().any(|f| f.split));
        assert_eq!(k.with_catalog(|_, s| s), stamp, "the page reads again after");
        drives.lock().unwrap().clear();
        assert_eq!(k.put_back(&split, Kind::Books, BTreeMap::new()), Err("Its drive is not connected.".into()));
        assert_eq!(k.split("00000001:Books/Other", Kind::Books, None), Err("Its drive is not connected.".into()));
        drives.lock().unwrap().push(d);
        assert_eq!(k.put_back(&split, Kind::Books, BTreeMap::new()).unwrap(), "00000001:Books");
        assert!(!p.settings_on_disk().folders.iter().any(|f| f.split));
    }

    /// Taking the catalog while holding the settings would deadlock with a change: it panics.
    #[test]
    #[should_panic(expected = "the catalog is taken while the settings are held")]
    fn the_catalog_after_the_settings_panics() {
        let p = Place::new("order");
        let (k, _) = keeper(&p, vec![], Arc::new(Mutex::new(vec![])));
        let _s = k.settings();
        k.with_catalog(|_, _| ());
    }

    /// The settings let go, the catalog can be taken again on this thread.
    #[test]
    fn the_catalog_after_the_settings_are_let_go() {
        let p = Place::new("order-ok");
        let (k, _) = keeper(&p, vec![], Arc::new(Mutex::new(vec![])));
        drop(k.settings());
        assert_eq!(k.with_catalog(|c, _| c.sections.len()), 0);
    }
}
