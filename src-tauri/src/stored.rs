//! StoredData's files as a whole (`decisions/2026/12/13/storeddata-files-are-versioned-and-brought-from-an-older-copy.md`):
//! each file's version and its upgrade steps, the one open step at start, and bringing the data of
//! an older copy of the app.
//!
//! A file without `v` is version 1. An app opens only versions up to its own: a newer settings,
//! Marks, covers or moves file stops it, a newer catalog is parked and the folders are read again.
//! Before a file is upgraded the old one is kept as `<name>.v<N>.json`.

use crate::scan::Catalog;
use crate::marks::{self, Marks};
use crate::store::{self, Settings};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// One upgrade step: a file of version N, as JSON, made version N + 1.
type Step = fn(&mut Value);

/// The files that cannot be made again, each with the version this app writes and its steps up
/// to it: `steps[0]` takes version 1 to 2, and so on.
const KEPT: [(&str, u32, &[Step]); 4] = [
    ("settings.json", 1, &[]),
    // Version 1 had no Ticks; version 2 reads it with none. Version 3 keeps one record per Work;
    // version 4 reads it with no positions.
    ("marks.json", marks::VERSION, &[|_| {}, marks::v2_to_v3, |_| {}]),
    ("covers.json", 1, &[]),
    ("moves.json", 1, &[]),
];

/// The folder a copy being brought from an older one is put together in, and the marker written
/// once all of it is there.
const BRINGING: &str = "Brought";
const DONE: &str = ".done";
/// The marker once moving into place has begun: the next start finishes it with no check.
const MOVING: &str = ".moving";
/// What is brought, at the top of StoredData, whatever its case: the data files, the chosen
/// covers' pictures and the cache. Never the window's own files, the log, a lock or a marker.
const BROUGHT_FILES: [&str; 5] = ["settings.json", "marks.json", "covers.json", "moves.json", "catalog.json"];
const BROUGHT_DIRS: [&str; 2] = ["Covers", "Cache"];

/// StoredData as `run()` starts the app with.
pub struct Opened {
    pub settings: Settings,
    pub catalog: Catalog,
    pub marks: Marks,
    /// What a bring finished at this start did, for the toast after the restart.
    pub brought: Option<Brought>,
}

/// A copy brought from an older one, as the start that moved it found it.
#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct Brought {
    /// The older copy's StoredData.
    pub from: String,
    /// Where the copy was kept instead, when this copy had data of its own by then.
    pub unused: Option<String>,
}

/// Why StoredData was not opened; the app says it and closes, having changed none of its files.
#[derive(Debug, PartialEq)]
pub enum Refused {
    /// A file that cannot be made again, written by a newer FilesViewHub.
    Newer { file: PathBuf, v: u32 },
    /// Another FilesViewHub runs from this folder.
    Running,
    /// Data brought from an older copy could not all be moved into place.
    Unfinished(String),
    /// The lock file could not be made.
    Lock(String),
    /// A settings or Marks file that is there but cannot be read.
    Unreadable { file: PathBuf, e: String },
}

impl Refused {
    pub fn message(&self) -> String {
        match self {
            Refused::Newer { file, v } => format!(
                "{} was saved by a newer FilesViewHub (file version {v}). This one would lose what it holds, \
                 so it changed nothing. Start the newer FilesViewHub instead.",
                file.display()
            ),
            Refused::Running => "FilesViewHub is running from this folder already, on this PC or another. Use that window, or close it first.".into(),
            Refused::Unreadable { file, e } => format!(
                "FilesViewHub cannot read {} ({e}). It changed nothing, so nothing is lost. Close any program using \
                 StoredData (a sync or backup program, a virus checker) and start FilesViewHub again.",
                file.display()
            ),
            Refused::Lock(e) => format!("FilesViewHub cannot make its lock file in StoredData ({e}). Check that the folder can be written, and start it again."),
            Refused::Unfinished(e) => format!(
                "FilesViewHub could not finish bringing your data from the older copy ({e}). Nothing is lost: \
                 the older copy is as it was, and what was copied is in StoredData. Close any program using \
                 StoredData and start FilesViewHub again."
            ),
        }
    }

    /// The message box's title.
    pub fn title(&self) -> &'static str {
        match self {
            Refused::Newer { .. } => "FilesViewHub is older than its data",
            Refused::Running => "FilesViewHub is running already",
            Refused::Unfinished(_) => "FilesViewHub could not finish bringing your data",
            Refused::Lock(_) | Refused::Unreadable { .. } => "FilesViewHub cannot start",
        }
    }
}

/// Opens StoredData in `dir`: finishes a copy brought from an older one, refuses a newer file
/// that cannot be made again, upgrades older ones (keeping each as it was), and reads the
/// settings, the catalog and the Marks. Covers and moves are read later by their own modules, at
/// a version this step has checked.
pub fn open(dir: &Path) -> Result<Opened, Refused> {
    hold(dir)?;
    let brought = finish_bringing(dir).map_err(Refused::Unfinished)?;
    adopt_tmp(dir);
    newer(dir)?;
    readable(dir)?;
    for (name, to, steps) in KEPT {
        if let Err(e) = upgrade(dir, name, to, steps) {
            log::warn!("{name} could not be upgraded to version {to} ({e}); it is read as it is");
        }
    }
    let mut settings: Settings = store::load_in(&dir.join("settings.json"), dir);
    let mut catalog = open_catalog(dir);
    let mut marks = open_marks(dir);
    old_drive_keys(dir, &mut settings, &mut catalog, &mut marks);
    Ok(Opened { settings, catalog, marks, brought })
}

/// Takes the JSON of a `marks.json` or Marks backup of an older version to the current one, as
/// opening StoredData does; one of a newer version stays as it is.
pub fn upgrade_marks(val: &mut Value) {
    let (_, to, steps) = KEPT.iter().find(|(name, ..)| *name == "marks.json").expect("marks.json is kept");
    let from = v_of(val);
    if from >= *to {
        return;
    }
    step_up(val, from, *to, steps);
}

/// Runs the steps that take JSON of version `from` to `to`.
fn step_up(val: &mut Value, from: u32, to: u32, steps: &[Step]) {
    for step in &steps[(from - 1) as usize..(to - 1) as usize] {
        step(val);
    }
    val["v"] = to.into();
}

/// Refuses a settings or Marks file that is there but cannot be read, tried again for 2 s (a virus
/// checker holds a file a moment): read as missing, the first change would save over it.
fn readable(dir: &Path) -> Result<(), Refused> {
    for name in ["settings.json", "marks.json"] {
        let file = dir.join(name);
        let mut tries = 0;
        loop {
            match std::fs::read(&file) {
                Ok(_) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) if tries == 10 => return Err(Refused::Unreadable { file, e: e.to_string() }),
                Err(_) => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
        }
    }
    Ok(())
}

/// The Marks, upgraded as they are read: a `marks.json` the upgrade above could not write (a
/// program holding it) still reads whole, and the next save writes it in the current version. Set
/// aside only when even that fails. Records left holding nothing are dropped.
fn open_marks(dir: &Path) -> Marks {
    let path = dir.join("marks.json");
    let read = std::fs::read_to_string(&path).ok().and_then(|text| {
        let mut v: Value = serde_json::from_str(text.strip_prefix('\u{FEFF}').unwrap_or(&text)).ok()?;
        if v_of(&v) > marks::VERSION {
            return None;
        }
        upgrade_marks(&mut v);
        serde_json::from_value::<Marks>(v).ok()
    });
    let mut m = read.unwrap_or_else(|| store::load_in(&path, dir));
    m.v = marks::VERSION;
    m.edit_all(|_| {});
    m
}

/// The version a file says it is, 1 when it says none; None when there is no file or it is not
/// JSON (`store::load` then sets it aside).
fn version(path: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(text.strip_prefix('\u{FEFF}').unwrap_or(&text)).ok()?;
    Some(v_of(&v))
}

/// A `v` that is not a whole number is read as newer than any: refused, never guessed at.
fn v_of(v: &Value) -> u32 {
    match v.get("v") {
        None => 1,
        Some(n) => n.as_u64().map_or(u32::MAX, |n| n.clamp(1, u32::MAX as u64) as u32),
    }
}

/// The lock that keeps one FilesViewHub on a StoredData folder, held while the app runs: a
/// second one would write its own settings and Marks over the first's. A restart's new process
/// waits for the old one to let go.
fn hold(dir: &Path) -> Result<(), Refused> {
    static HELD: std::sync::Mutex<Vec<(PathBuf, std::fs::File)>> = std::sync::Mutex::new(Vec::new());
    let mut held = HELD.lock().unwrap();
    if held.iter().any(|(d, _)| d == dir) {
        return Ok(());
    }
    let f = std::fs::File::options().create(true).truncate(false).write(true).open(dir.join("app.lock")).map_err(|e| Refused::Lock(e.to_string()))?;
    // A restart after a bring waits for the old process to end; any other start barely waits.
    let tries = if dir.join(BRINGING).exists() { 50 } else { 5 };
    for _ in 0..tries {
        match f.try_lock() {
            Ok(()) => {
                held.push((dir.to_path_buf(), f));
                return Ok(());
            }
            Err(std::fs::TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(200)),
            // A file system with no locks (some network shares): run as before.
            Err(std::fs::TryLockError::Error(_)) => return Ok(()),
        }
    }
    Err(Refused::Running)
}

/// A file that cannot be made again whose save was cut short between its two renames on a drive
/// that renames in two steps (FAT): the whole temporary file takes its place.
fn adopt_tmp(dir: &Path) {
    for (name, ..) in KEPT {
        let (path, tmp) = (dir.join(name), dir.join(name).with_extension("json.tmp"));
        let whole = std::fs::read_to_string(&tmp).ok().is_some_and(|t| serde_json::from_str::<Value>(&t).is_ok());
        if !path.exists() && whole && std::fs::rename(&tmp, &path).is_ok() {
            log::warn!("{name} was missing and its whole temporary file took its place");
        }
    }
}

/// The first file in `dir` that cannot be made again and is newer than this app reads.
fn newer(dir: &Path) -> Result<(), Refused> {
    for (name, to, _) in KEPT {
        let file = dir.join(name);
        if let Some(v) = version(&file).filter(|v| *v > to) {
            return Err(Refused::Newer { file, v });
        }
    }
    Ok(())
}

/// Takes one file of an older version to `to`: keeps it as `<name>.v<N>.json` (never over one
/// kept before), runs each step in order and saves it.
fn upgrade(dir: &Path, name: &str, to: u32, steps: &[Step]) -> Result<(), String> {
    let path = dir.join(name);
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(()) };
    let Ok(mut val) = serde_json::from_str::<Value>(text.strip_prefix('\u{FEFF}').unwrap_or(&text)) else { return Ok(()) };
    let from = v_of(&val);
    if from >= to {
        return Ok(());
    }
    let kept = dir.join(format!("{}.v{from}.json", name.trim_end_matches(".json")));
    if !kept.exists() {
        copy_flushed(&path, &kept).map_err(|e| e.to_string())?;
    }
    step_up(&mut val, from, to, steps);
    store::save(&path, &val)?;
    log::info!("{name} upgraded from version {from} to {to}; the old one is kept as {}", kept.display());
    Ok(())
}

/// The `v` a catalog file starts with (`{"v":3,`), read from its first bytes only: a catalog can
/// be hundreds of MB. None when it starts otherwise (version 1 could).
fn leading_v(path: &Path) -> Option<u32> {
    let mut head = [0u8; 32];
    let n = std::io::Read::read(&mut std::fs::File::open(path).ok()?, &mut head).ok()?;
    let text = std::str::from_utf8(&head[..n]).ok()?;
    let rest = text.strip_prefix('\u{FEFF}').unwrap_or(text).strip_prefix("{\"v\":")?;
    rest[..rest.find(|c: char| !c.is_ascii_digit())?].parse().ok()
}

/// The catalog: a newer one is parked as `catalog.v<N>.json` and the folders are read again; an
/// older one is written again in the current form once, only when that gives every Section back
/// exactly, else it stays in its version, at every later save too.
fn open_catalog(dir: &Path) -> Catalog {
    let path = dir.join("catalog.json");
    if let Some(v) = leading_v(&path).filter(|v| *v > crate::packed::VERSION) {
        let parked = dir.join(format!("catalog.v{v}.json"));
        match std::fs::rename(&path, &parked) {
            Ok(()) => log::warn!("the catalog was saved by a newer FilesViewHub (version {v}); parked as {} and read again", parked.display()),
            Err(e) => log::warn!("the catalog was saved by a newer FilesViewHub (version {v}) and could not be parked ({e}); read again"),
        }
        return Catalog::default();
    }
    let mut cat: Catalog = store::load_in(&path, dir);
    let was = cat.v;
    let old = (1..crate::packed::VERSION).contains(&was) && !cat.sections.is_empty();
    match (crate::packed::migrate(&mut cat), old) {
        (true, true) => match store::save_rebuildable(&path, &cat) {
            Ok(()) => log::info!("catalog of version {was} written again as version {}", crate::packed::VERSION),
            Err(e) => log::warn!("catalog of version {was} could not be written again ({e})"),
        },
        (false, true) => log::error!("catalog of version {was} kept as version {was}: the current form would not give it back exactly"),
        _ => {}
    }
    cat
}

/// Keys kept inside a whole drive's Section in an earlier version as `{serial}:/path` are rewritten as
/// `{serial}:path`, the key its files have now, so Marks, Ticks, Review choices, Folder kinds,
/// move folders and Undo stay with them. Each file changed is saved.
fn old_drive_keys(dir: &Path, s: &mut Settings, cat: &mut Catalog, m: &mut Marks) {
    let drives = s.whole_drives();
    if drives.is_empty() {
        return;
    }
    if s.rekey(&drives) > 0 {
        let _ = store::save(&dir.join("settings.json"), &*s);
    }
    if m.rekey(&drives) > 0 {
        let _ = store::save(&dir.join("marks.json"), &*m);
    }
    let mut n = 0;
    let mut fix = |k: &mut String| {
        if let Some(to) = store::rekey(k, &drives) {
            *k = to;
            n += 1;
        }
    };
    for sec in &mut cat.sections {
        fix(&mut sec.id);
        sec.split_from.iter_mut().for_each(&mut fix);
        sec.links.iter_mut().for_each(|l| fix(&mut l.id));
        sec.works.iter_mut().for_each(|w| fix(&mut w.id));
    }
    if n > 0 {
        let _ = store::save_rebuildable(&dir.join("catalog.json"), &*cat);
    }
    crate::moves::rekey(&dir.join("moves.json"), &drives);
}

fn copy_flushed(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::copy(from, to)?;
    std::fs::File::options().write(true).open(to)?.sync_all()
}

/// A file name `upgrade` keeps or `open_catalog` parks: `<name>.v<N>.json`.
pub fn kept_copy(name: &str) -> bool {
    name.strip_suffix(".json").and_then(|n| n.rsplit_once(".v")).is_some_and(|(stem, v)| !stem.is_empty() && !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}

/// The StoredData in a folder the person picked: the folder itself, or its `StoredData`. Refused
/// when neither holds settings or Marks, when it is this copy's own, or when a newer
/// FilesViewHub saved it.
pub fn source(picked: &Path, own: &Path) -> Result<PathBuf, String> {
    let holds = |d: &Path| d.join("settings.json").is_file() || d.join("marks.json").is_file();
    let src = [picked.to_path_buf(), picked.join("StoredData")].into_iter().find(|d| holds(d))
        .ok_or("This folder holds no FilesViewHub data. Pick the folder of the older FilesViewHub, or its StoredData folder.")?;
    let (real, mine) = (store::real(&src), store::real(own));
    if store::within_any_case(&real, &mine) || store::within_any_case(&mine, &real) {
        return Err("This is this copy's own StoredData. Pick the folder of the older FilesViewHub.".into());
    }
    if newer(&src).is_err() {
        return Err("This data was saved by a newer FilesViewHub. Start that one instead.".into());
    }
    if running(&src) {
        return Err("The older FilesViewHub is running, or a move of photos in it was cut short. Close it, or start it once and close it, then try again.".into());
    }
    Ok(src)
}

/// The FilesViewHub of a StoredData folder runs, or its move journal has a move not finished.
/// This version on holds `app.lock`; on Windows any version's window holds WebView2's
/// `WebView/EBWebView/lockfile` open with no sharing while it runs. Only opened, never made, so
/// the folder stays as it was. On Linux and macOS an older copy running is not seen.
fn running(src: &Path) -> bool {
    let locked = |name: &str| std::fs::File::options().write(true).open(src.join(name)).is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
    let planned = std::fs::read_to_string(src.join("moves.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|j| j.get("moves").and_then(Value::as_array).cloned()).unwrap_or_default().iter()
        .flat_map(|m| m.get("files").and_then(Value::as_array).cloned().unwrap_or_default()).any(|f| f.get("state").and_then(Value::as_str) == Some("planned"));
    let webview = src.join("WebView").join("EBWebView").join("lockfile");
    let window = cfg!(windows) && webview.exists() && std::fs::File::options().write(true).open(&webview).is_err();
    locked("app.lock") || locked("moves.lock") || planned || window
}

/// This copy holds nothing of its own a bring would replace: no checked folder, no Mark, Tick,
/// Review choice or time opened, no chosen cover and no move.
pub fn empty(dir: &Path) -> bool {
    let none = |name: &str, keys: &[&str]| {
        let Ok(t) = std::fs::read_to_string(dir.join(name)) else { return !dir.join(name).exists() };
        let Ok(v) = serde_json::from_str::<Value>(&t) else { return false };
        keys.iter().all(|k| match v.get(*k) {
            None | Some(Value::Null) => true,
            Some(Value::Array(a)) => a.is_empty(),
            Some(Value::Object(o)) => o.is_empty(),
            Some(_) => false,
        })
    };
    let damaged = std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".damaged"));
    let pictures = std::fs::read_dir(dir.join("Covers")).into_iter().flatten().next().is_some();
    !damaged && !pictures && none("settings.json", &["folders"]) && none("marks.json", &["works", "marks", "ticks", "review", "opened"]) && none("covers.json", &["by"]) && none("moves.json", &["moves"])
}

/// Renames, tried again for 5 s: on Windows a virus checker or indexer holds a new file a moment.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if tries < 25 && e.kind() != std::io::ErrorKind::NotFound => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            r => return r,
        }
    }
}

/// Whether a path inside StoredData is brought: not the window's files, the log or a half-made
/// copy at the top, and never a temporary or lock file.
fn in_copy(rel: &Path) -> bool {
    let top = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = rel.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let is = |names: &[&str]| names.iter().any(|n| n.eq_ignore_ascii_case(&top));
    let at_top = rel.components().count() == 1;
    let kept = is(&BROUGHT_DIRS) || (at_top && (is(&BROUGHT_FILES) || top.ends_with(".json.damaged") || kept_copy(&top)));
    kept && !name.ends_with(".tmp") && !name.ends_with(".lock")
}

/// Every file `bring` would copy from `src`, by path inside it.
fn files(src: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out = vec![];
    let mut dirs = vec![PathBuf::new()];
    while let Some(rel) = dirs.pop() {
        for e in std::fs::read_dir(src.join(&rel))? {
            let e = e?;
            let r = rel.join(e.file_name());
            if !in_copy(&r) {
                continue;
            }
            let t = e.file_type()?;
            if t.is_dir() {
                dirs.push(r);
            } else if t.is_file() {
                out.push(r);
            }
        }
    }
    Ok(out)
}

/// The bytes `bring` would copy from `src`.
pub fn size(src: &Path) -> u64 {
    files(src).unwrap_or_default().iter().filter_map(|r| std::fs::metadata(src.join(r)).ok()).map(|m| m.len()).sum()
}

/// Copies the StoredData in `src` into `own/Brought`, each file flushed, and marks it done. The
/// next `open` moves it into place, before anything reads StoredData; the caller restarts the
/// app. `src` is only read. A copy cut short is deleted, and so is one the next start finds
/// without its marker.
pub fn bring(src: &Path, own: &Path) -> Result<(), String> {
    let stage = own.join(BRINGING);
    let made = (|| -> std::io::Result<()> {
        if stage.exists() {
            std::fs::remove_dir_all(&stage)?;
        }
        for rel in files(src)? {
            let to = stage.join(&rel);
            std::fs::create_dir_all(to.parent().unwrap_or(&stage))?;
            // The cache is made again, so only the rest is flushed: thousands of thumbnails each
            // flushed would take minutes on a stick.
            if rel.components().next().is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("cache")) {
                std::fs::copy(src.join(&rel), &to)?;
            } else {
                copy_flushed(&src.join(&rel), &to)?;
            }
        }
        local_cache_only(&stage.join("settings.json"))?;
        store::sync_dir(&stage);
        let done = stage.join(DONE);
        std::fs::write(&done, src.to_string_lossy().as_bytes())?;
        std::fs::File::options().write(true).open(&done)?.sync_all()
    })();
    made.map_err(|e| {
        let _ = std::fs::remove_dir_all(&stage);
        format!("The data could not be copied: {e}")
    })
}

/// A brought cache folder on a network share or a drive not here is dropped, so the cache is the
/// default one: the app would read and write it at every start without a click.
fn local_cache_only(settings: &Path) -> std::io::Result<()> {
    let Ok(text) = std::fs::read_to_string(settings) else { return Ok(()) };
    let Ok(mut v) = serde_json::from_str::<Value>(&text) else { return Ok(()) };
    let Some(dir) = v.get("cache_dir").and_then(Value::as_str).map(str::to_string) else { return Ok(()) };
    let network = dir.starts_with("\\\\") || dir.starts_with("//");
    if network || !Path::new(&dir).exists() {
        v["cache_dir"] = Value::Null;
        log::info!("the brought cache folder {dir} is not used: the cache is in StoredData");
        store::save(settings, &v).map_err(std::io::Error::other)?;
    }
    Ok(())
}

/// The programs a brought settings file opens types in, for the person to see before the copy.
pub fn programs(src: &Path) -> Vec<String> {
    let s: Settings = std::fs::read_to_string(src.join("settings.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut p: Vec<String> = s.open_with.into_values().collect();
    p.sort();
    p.dedup();
    p
}

/// Moves a copy brought from an older one into place. What this copy had under each name is
/// set aside in `Replaced-<time>` and kept, listed on "What this app does". Each step is a rename,
/// so a start cut short finishes the rest at the next one, and the marker goes only once nothing
/// else is left. A copy without its marker was cut short before it was done and is deleted. One
/// that finds this copy holding data of its own, or that a newer FilesViewHub saved, is kept as
/// `Brought-not-used-<time>`.
fn finish_bringing(dir: &Path) -> Result<Option<Brought>, String> {
    let stage = dir.join(BRINGING);
    if !stage.is_dir() {
        return Ok(None);
    }
    let started = stage.join(MOVING).exists();
    let Ok(from) = std::fs::read_to_string(stage.join(if started { MOVING } else { DONE })) else {
        log::warn!("a copy of older data cut short was found in {} and deleted", stage.display());
        let _ = std::fs::remove_dir_all(&stage);
        return Ok(None);
    };
    let now = store::now();
    if !started && (!empty(dir) || newer(&stage).is_err()) {
        let unused = dir.join(format!("{BRINGING}-not-used-{now}"));
        log::warn!("data brought from {from} was not moved into place: this copy has data of its own, or it is newer; kept as {}", unused.display());
        rename(&stage, &unused).map_err(|e| e.to_string())?;
        return Ok(Some(Brought { from, unused: Some(unused.to_string_lossy().into()) }));
    }
    let aside = dir.join(format!("Replaced-{now}"));
    let moved = (|| -> std::io::Result<()> {
        if !started {
            rename(&stage.join(DONE), &stage.join(MOVING))?;
            store::sync_dir(&stage);
        }
        // Listed whole before each round, never renamed out of a listing being read, and listed
        // again until only the marker is left.
        loop {
            let left: Vec<_> = std::fs::read_dir(&stage)?.collect::<Result<Vec<_>, _>>()?.into_iter().filter(|e| e.file_name() != MOVING).collect();
            if left.is_empty() {
                break;
            }
            for e in left {
                let to = dir.join(e.file_name());
                if to.exists() {
                    std::fs::create_dir_all(&aside)?;
                    rename(&to, &aside.join(e.file_name()))?;
                }
                rename(&e.path(), &to)?;
            }
        }
        store::sync_dir(dir);
        std::fs::remove_file(stage.join(MOVING))?;
        std::fs::remove_dir(&stage)
    })();
    moved.map_err(|e| format!("{e}"))?;
    log::info!("data brought from {from}");
    Ok(Some(Brought { from, unused: None }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fvh-stored-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The fixtures: each StoredData file in each version an app has written, and one version
    /// newer than this app reads (`tests/stored/`).
    fn fixture(name: &str) -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("stored").join(name)).unwrap()
    }

    fn put(dir: &Path, name: &str, fixture_name: &str) {
        std::fs::write(dir.join(name), fixture(fixture_name)).unwrap();
    }

    /// An upgrade that could not write `marks.json` (a program holding it) loses nothing: the
    /// file of version 2 still reads whole, upgraded in memory, and is never set aside.
    #[test]
    fn marks_the_upgrade_could_not_write_still_read_whole() {
        let d = temp("marks-unwritten");
        put(&d, "marks.json", "marks-v2.json");
        let m = open_marks(&d);
        assert_eq!((m.mark_count(), m.tick_count(), m.review.len()), (2, 1, 1));
        assert!(m.works.values().any(|r| r.opened.is_some()));
        assert_eq!(std::fs::read_to_string(d.join("marks.json")).unwrap(), fixture("marks-v2.json"), "left as it was");
        assert!(std::fs::read_dir(&d).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().contains("damaged")));
        // A record a file holds with nothing in it is dropped as it is read.
        std::fs::write(d.join("marks.json"), r#"{"v":2,"marks":{"a":null},"opened":{"b":null}}"#).unwrap();
        assert!(open_marks(&d).is_empty());
    }

    /// Each kept file has one upgrade step for each version before its own.
    /// A settings or Marks file that is there but cannot be read (a program holding it, no
    /// permission) stops the app: read as missing, the first change would save over it.
    #[cfg(unix)]
    #[test]
    fn a_kept_file_that_cannot_be_read_stops_the_app() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("unreadable");
        put(&d, "marks.json", "marks-v3.json");
        let f = d.join("marks.json");
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&f).is_ok() {
            return; // run as root: every file reads
        }
        let r = open(&d).err();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(r, Some(Refused::Unreadable { .. })), "{r:?}");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), fixture("marks-v3.json"));
    }

    #[test]
    fn every_kept_file_has_its_steps() {
        for (name, to, steps) in KEPT {
            assert_eq!(steps.len() as u32, to - 1, "{name}");
        }
    }

    #[test]
    fn every_current_file_opens_as_it_is() {
        let d = temp("current");
        for (name, f) in [("settings.json", "settings-v1.json"), ("marks.json", "marks-v4.json"), ("covers.json", "covers-v1.json"), ("moves.json", "moves-v1.json"), ("catalog.json", "catalog-v3.json")] {
            put(&d, name, f);
        }
        let before: Vec<_> = KEPT.iter().map(|(n, ..)| std::fs::read(d.join(n)).unwrap()).collect();
        let o = open(&d).unwrap();
        assert!(!o.settings.folders.is_empty());
        assert!(o.marks.mark_count() > 0 && o.marks.tick_count() > 0 && !o.marks.review.is_empty() && !o.marks.works.values().all(|r| r.opened.is_none()) && o.marks.works.values().any(|r| !r.positions.is_empty()));
        assert!(!o.catalog.sections.is_empty() && o.catalog.v == crate::packed::VERSION);
        let after: Vec<_> = KEPT.iter().map(|(n, ..)| std::fs::read(d.join(n)).unwrap()).collect();
        assert_eq!(before, after, "a file of the current version was written again");
        assert!(std::fs::read_dir(&d).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().contains(".v")), "a copy was kept with nothing upgraded");
    }

    #[test]
    fn older_marks_are_kept_as_they_were_and_upgraded() {
        let d = temp("older-marks");
        put(&d, "marks.json", "marks-v1.json");
        let o = open(&d).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("marks.v1.json")).unwrap(), fixture("marks-v1.json"));
        assert_eq!(version(&d.join("marks.json")), Some(marks::VERSION));
        let was: Value = serde_json::from_str(&fixture("marks-v1.json")).unwrap();
        let was = was["marks"].as_object().unwrap();
        assert_eq!(o.marks.mark_count(), was.len());
        assert!(was.iter().all(|(k, m)| o.marks.mark(k).is_some_and(|x| x.m == m["m"] && x.at == m["at"])));
        // Opened again, it is current: the copy kept first stays as it was.
        std::fs::write(d.join("marks.v1.json"), "kept").unwrap();
        open(&d).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("marks.v1.json")).unwrap(), "kept");
    }

    /// Version 2, the last with separate maps, is kept and becomes one record per Work with
    /// every Mark, Tick, Review choice and time opened in it.
    #[test]
    fn version_2_marks_are_kept_and_become_one_record_per_work() {
        let d = temp("marks-v2");
        put(&d, "marks.json", "marks-v2.json");
        let o = open(&d).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("marks.v2.json")).unwrap(), fixture("marks-v2.json"));
        let now: Value = serde_json::from_str(&std::fs::read_to_string(d.join("marks.json")).unwrap()).unwrap();
        let mut want: Value = serde_json::from_str(&fixture("marks-v3.json")).unwrap();
        want["v"] = marks::VERSION.into();
        assert_eq!(now, want);
        assert_eq!((o.marks.mark_count(), o.marks.tick_count(), o.marks.review.len()), (2, 1, 1));
    }

    #[test]
    fn a_moves_file_without_a_version_is_version_1() {
        let d = temp("moves-v1");
        put(&d, "moves.json", "moves-v1.json");
        assert_eq!(version(&d.join("moves.json")), Some(1));
        open(&d).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("moves.json")).unwrap(), fixture("moves-v1.json"));
    }

    #[test]
    fn older_catalogs_open_with_every_section() {
        let want: Catalog = serde_json::from_str(&fixture("catalog-v3.json")).unwrap();
        for f in ["catalog-v1.json", "catalog-v2.json"] {
            let d = temp(f);
            put(&d, "catalog.json", f);
            let o = open(&d).unwrap();
            assert_eq!(o.catalog.sections, want.sections, "{f}");
            assert_eq!(leading_v(&d.join("catalog.json")), Some(crate::packed::VERSION), "{f} was not written again");
        }
    }

    /// A newer file that cannot be made again stops the app, and nothing in StoredData changes.
    #[test]
    fn a_newer_kept_file_refuses_and_changes_nothing() {
        for (name, f, v) in [("settings.json", "settings-v2.json", 2), ("marks.json", "marks-v5.json", 5), ("covers.json", "covers-v2.json", 2), ("moves.json", "moves-v2.json", 2)] {
            let d = temp(&format!("newer-{name}"));
            put(&d, name, f);
            put(&d, "catalog.json", "catalog-v1.json");
            let other = if name == "marks.json" { "settings.json" } else { "marks.json" };
            put(&d, other, if other == "marks.json" { "marks-v1.json" } else { "settings-v1.json" });
            // The lock is the running app's, not data.
            let listed = |d: &Path| { let mut v: Vec<_> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()).filter(|p| !p.ends_with("app.lock")).map(|p| (p.clone(), std::fs::read(p).unwrap())).collect(); v.sort(); v };
            let before = listed(&d);
            let e = open(&d).err().unwrap_or_else(|| panic!("{name} of version {v} opened"));
            assert_eq!(e, Refused::Newer { file: d.join(name), v });
            assert!(e.message().contains(name));
            assert_eq!(listed(&d), before, "{name}: StoredData changed");
        }
    }

    #[test]
    fn a_newer_catalog_is_parked_and_read_again() {
        let d = temp("newer-catalog");
        put(&d, "catalog.json", "catalog-v4.json");
        let o = open(&d).unwrap();
        assert!(o.catalog.sections.is_empty());
        assert_eq!(std::fs::read_to_string(d.join("catalog.v4.json")).unwrap(), fixture("catalog-v4.json"));
        assert!(!d.join("catalog.json").exists() && !d.join("catalog.json.damaged").exists());
    }

    /// A data folder of an older copy, as the last package left it.
    fn older_copy(name: &str) -> PathBuf {
        let app = temp(name);
        let d = app.join("StoredData");
        std::fs::create_dir_all(d.join("Cache")).unwrap();
        std::fs::create_dir_all(d.join("Covers")).unwrap();
        std::fs::create_dir_all(d.join("Logs")).unwrap();
        std::fs::create_dir_all(d.join("WebView").join("EBWebView")).unwrap();
        put(&d, "settings.json", "settings-v1.json");
        put(&d, "marks.json", "marks-v1.json");
        put(&d, "covers.json", "covers-v1.json");
        put(&d, "moves.json", "moves-v1.json");
        put(&d, "catalog.json", "catalog-v2.json");
        std::fs::write(d.join("Covers").join("0123456789abcdef.jpg"), b"jpeg").unwrap();
        std::fs::write(d.join("Cache").join("thumbs.json"), b"{\"v\":1,\"files\":{}}").unwrap();
        std::fs::write(d.join("Logs").join("FilesViewHub.log"), b"log").unwrap();
        std::fs::write(d.join("WebView").join("EBWebView").join("x"), b"w").unwrap();
        std::fs::write(d.join("moves.lock"), b"").unwrap();
        std::fs::write(d.join("marks.json.tmp"), b"half").unwrap();
        app
    }

    #[test]
    fn the_picked_folder_is_the_app_folder_or_its_storeddata() {
        let old = older_copy("pick");
        let own = temp("pick-own");
        assert_eq!(source(&old, &own).unwrap(), old.join("StoredData"));
        assert_eq!(source(&old.join("StoredData"), &own).unwrap(), old.join("StoredData"));
        assert!(source(&own, &own).is_err(), "an empty folder was taken");
        put(&own, "settings.json", "settings-v1.json");
        assert!(source(&own, &own).unwrap_err().contains("own"));
        put(&old.join("StoredData"), "marks.json", "marks-v5.json");
        assert!(source(&old, &own).unwrap_err().contains("newer"));
    }

    #[test]
    fn data_brought_from_an_older_copy_replaces_the_empty_one_and_the_old_stays() {
        let old = older_copy("bring");
        let src = old.join("StoredData");
        let own = temp("bring-own");
        std::fs::create_dir_all(own.join("WebView")).unwrap();
        std::fs::create_dir_all(own.join("Cache")).unwrap();
        std::fs::write(own.join("Cache").join("thumbs.json"), b"{}").unwrap();
        std::fs::write(own.join("WebView").join("mine"), b"m").unwrap();
        std::fs::write(own.join("settings.json"), b"{\"v\":1,\"folders\":[]}").unwrap();
        let listed = |d: &Path| files(d).unwrap().into_iter().map(|r| (r.clone(), std::fs::read(d.join(r)).unwrap())).collect::<std::collections::BTreeMap<_, _>>();
        let all_before = { let mut v = vec![]; let mut s = vec![src.clone()]; while let Some(d) = s.pop() { for e in std::fs::read_dir(d).unwrap() { let p = e.unwrap().path(); if p.is_dir() { s.push(p) } else { v.push((p.clone(), std::fs::read(&p).unwrap())) } } } v.sort(); v };
        let want = listed(&src);
        assert_eq!(size(&src), want.values().map(|b| b.len() as u64).sum::<u64>());
        assert!(!want.keys().any(|r| r.starts_with("WebView") || r.starts_with("Logs") || r.to_string_lossy().ends_with(".lock") || r.to_string_lossy().ends_with(".tmp")));
        bring(&src, &own).unwrap();
        let o = open(&own).unwrap();
        assert_eq!(o.brought, Some(Brought { from: src.to_string_lossy().into(), unused: None }));
        assert!(!own.join(BRINGING).exists());
        assert_eq!(std::fs::read(own.join("WebView").join("mine")).unwrap(), b"m", "this copy's window files were touched");
        assert_eq!(std::fs::read(own.join("Covers").join("0123456789abcdef.jpg")).unwrap(), b"jpeg");
        assert_eq!(std::fs::read(own.join("Cache").join("thumbs.json")).unwrap(), b"{\"v\":1,\"files\":{}}");
        assert_eq!(std::fs::read_to_string(own.join("marks.v1.json")).unwrap(), fixture("marks-v1.json"), "the brought Marks were not kept before their upgrade");
        assert!(!o.settings.folders.is_empty() && o.marks.mark_count() > 0 && !o.catalog.sections.is_empty());
        let all_after = { let mut v = vec![]; let mut s = vec![src.clone()]; while let Some(d) = s.pop() { for e in std::fs::read_dir(d).unwrap() { let p = e.unwrap().path(); if p.is_dir() { s.push(p) } else { v.push((p.clone(), std::fs::read(&p).unwrap())) } } } v.sort(); v };
        assert_eq!(all_before, all_after, "the older copy changed");
    }

    #[test]
    fn a_copy_cut_short_is_deleted_and_one_moved_in_part_is_finished() {
        let own = temp("cut");
        std::fs::create_dir_all(own.join(BRINGING)).unwrap();
        std::fs::write(own.join(BRINGING).join("marks.json"), fixture("marks-v2.json")).unwrap();
        std::fs::write(own.join("marks.json"), b"{\"v\":2,\"marks\":{}}").unwrap();
        let o = open(&own).unwrap();
        assert!(o.brought.is_none() && o.marks.mark_count() == 0 && !own.join(BRINGING).exists());
        // Moving begun, with marks.json moved and Cache not yet: the next start moves the rest.
        let src = older_copy("cut-src").join("StoredData");
        bring(&src, &own).unwrap();
        std::fs::rename(own.join(BRINGING).join(DONE), own.join(BRINGING).join(MOVING)).unwrap();
        std::fs::rename(own.join(BRINGING).join("marks.json"), own.join("marks.json")).unwrap();
        let o = open(&own).unwrap();
        assert!(o.brought.is_some_and(|b| b.unused.is_none()) && o.marks.mark_count() > 0);
        assert!(own.join("Cache").join("thumbs.json").exists() && !own.join(BRINGING).exists());
    }

    /// A copy brought and never moved into place, found once this copy has data of its own, is
    /// kept aside unused, and this copy's own files stay as they are.
    #[test]
    fn a_leftover_copy_never_replaces_data_of_this_copy() {
        let own = temp("leftover");
        let src = older_copy("leftover-src").join("StoredData");
        bring(&src, &own).unwrap();
        put(&own, "marks.json", "marks-v4.json");
        let o = open(&own).unwrap();
        assert!(o.brought.as_ref().is_some_and(|b| b.unused.as_deref().is_some_and(|u| u.contains("Brought-not-used-"))));
        assert_eq!(std::fs::read_to_string(own.join("marks.json")).unwrap(), fixture("marks-v4.json"));
        let unused: Vec<_> = std::fs::read_dir(&own).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("Brought-not-used-")).collect();
        assert_eq!(unused.len(), 1);
        assert_eq!(std::fs::read_to_string(own.join(&unused[0]).join("marks.json")).unwrap(), fixture("marks-v1.json"));
    }

    /// Only the data files, covers and cache are brought, whatever their case; never the window's
    /// files, the log, a lock, a marker or a network cache folder.
    #[test]
    fn only_data_is_brought_whatever_its_case() {
        let src = older_copy("case").join("StoredData");
        for d in ["webview", "LOGS", "brought", "Replaced-1"] {
            std::fs::create_dir_all(src.join(d)).unwrap();
            std::fs::write(src.join(d).join("x"), b"x").unwrap();
        }
        for f in ["app.LOCK", ".moving", ".done", "other.txt"] {
            std::fs::write(src.join(f), b"x").unwrap();
        }
        std::fs::write(src.join("marks.v1.json"), b"{}").unwrap();
        std::fs::write(src.join("SETTINGS.json.damaged"), b"x").unwrap();
        let mut s: Value = serde_json::from_str(&fixture("settings-v1.json")).unwrap();
        s["cache_dir"] = "\\\\server\\share\\cache".into();
        std::fs::write(src.join("settings.json"), s.to_string()).unwrap();
        let mut got: Vec<String> = files(&src).unwrap().iter().map(|r| r.to_string_lossy().replace('\\', "/")).collect();
        got.sort();
        assert_eq!(got, ["Cache/thumbs.json", "Covers/0123456789abcdef.jpg", "SETTINGS.json.damaged", "catalog.json", "covers.json", "marks.json", "marks.v1.json", "moves.json", "settings.json"]);
        let own = temp("case-own");
        bring(&src, &own).unwrap();
        let o = open(&own).unwrap();
        assert!(o.brought.is_some_and(|b| b.unused.is_none()) && o.settings.cache_dir.is_none() && !o.settings.open_with.is_empty());
        assert_eq!(programs(&src), ["C:\\Programs\\Reader\\reader.exe"]);
    }

    #[test]
    fn a_version_that_is_not_a_number_is_refused() {
        let d = temp("odd-v");
        std::fs::write(d.join("marks.json"), r#"{"v":"3","marks":{}}"#).unwrap();
        assert!(matches!(open(&d), Err(Refused::Newer { .. })));
    }

    #[test]
    fn a_whole_temporary_file_takes_the_place_of_a_missing_one() {
        let d = temp("tmp");
        std::fs::write(d.join("marks.json.tmp"), fixture("marks-v2.json")).unwrap();
        assert!(open(&d).unwrap().marks.mark_count() > 0);
        std::fs::write(d.join("settings.json.tmp"), b"{\"v\":1,\"fol").unwrap();
        assert!(open(&d).unwrap().settings.folders.is_empty() && d.join("settings.json.tmp").exists());
    }

    #[test]
    fn an_older_copy_moving_photos_is_not_brought() {
        let src = older_copy("busy").join("StoredData");
        let own = temp("busy-own");
        std::fs::write(src.join("moves.json"), fixture("moves-v1.json").replace("\"moved\"", "\"planned\"")).unwrap();
        assert!(source(&src, &own).unwrap_err().contains("running"));
    }

    /// A window of any version holds WebView2's lockfile with no sharing while it runs.
    #[cfg(windows)]
    #[test]
    fn an_older_copy_whose_window_is_open_is_not_brought() {
        use std::os::windows::fs::OpenOptionsExt;
        let src = older_copy("window").join("StoredData");
        let own = temp("window-own");
        let lock = src.join("WebView").join("EBWebView").join("lockfile");
        std::fs::write(&lock, b"").unwrap();
        assert!(source(&src, &own).is_ok(), "a window closed long ago left its lockfile");
        let held = std::fs::File::options().read(true).write(true).share_mode(0).open(&lock).unwrap();
        assert!(source(&src, &own).unwrap_err().contains("running"));
        drop(held);
    }

    /// Writes `tests/stored/`'s catalog files from the packing samples, in each version a
    /// catalog has been written in. Run on Windows (the Linux build folder is a copy):
    /// `FVH_WRITE_FIXTURE=1 cargo test --lib stored::tests::write_catalog_fixtures -- --ignored`.
    #[test]
    #[ignore]
    fn write_catalog_fixtures() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("stored");
        let sections = crate::scan::samples_for_packing();
        for v in 1..=crate::packed::VERSION {
            std::fs::write(dir.join(format!("catalog-v{v}.json")), serde_json::to_string(&Catalog { v, sections: sections.clone() }).unwrap()).unwrap();
        }
    }
}
