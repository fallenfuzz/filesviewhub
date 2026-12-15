//! The player's files (`decisions/2026/12/13/video-and-audio-play-inside-the-app.md`): the
//! `media:` scheme serves a Video or Audio file in a checked folder to the page, one range at a
//! time, and `media_state` says why one did not play. Only the paths `open` takes are served
//! (`checked_file`), read from the catalog on each request, so the scope follows checks, unchecks
//! and a Drive coming back with nothing to add or take back.

use crate::{AppState, checked_file, scan, store};
use std::io::{Read, Seek, SeekFrom};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::Manager;

/// The most one response carries. A request with no `Range`, or with one to the end, gets this much,
/// so no file is ever read whole into memory; the player asks again for the rest.
pub const CHUNK: u64 = 2 * 1024 * 1024;

/// The type the page is told, by the file's extension; the web view reads the bytes anyway.
pub fn mime(ext: &str) -> &'static str {
    match ext {
        "mp4" | "m4v" | "insv" | "lrv" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "ts" => "video/mp2t",
        "flv" => "video/x-flv",
        "mpg" | "mpeg" => "video/mpeg",
        "3gp" => "video/3gpp",
        "mp3" => "audio/mpeg",
        "m4a" | "m4b" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "wma" => "audio/x-ms-wma",
        _ => "application/octet-stream",
    }
}

/// The bytes to send, first and last, for a `Range` header on a file of `len` bytes: its first
/// range only, at most `CHUNK` long. No header starts at 0. `None` when it cannot be met (416).
pub fn range(header: Option<&str>, len: u64) -> Option<(u64, u64)> {
    if len == 0 {
        return None;
    }
    let (start, end) = match header {
        None => (0, len - 1),
        Some(h) => {
            let spec = h.trim().strip_prefix("bytes=")?.split(',').next()?.trim();
            let (a, b) = spec.split_once('-')?;
            let (a, b) = (a.trim(), b.trim());
            match (a.parse::<u64>().ok(), b.parse::<u64>().ok()) {
                (Some(a), Some(b)) if a <= b => (a, b.min(len - 1)),
                (Some(a), None) if b.is_empty() => (a, len - 1),
                // The last `n` bytes.
                (None, Some(n)) if a.is_empty() && n > 0 => (len.saturating_sub(n), len - 1),
                _ => return None,
            }
        }
    };
    (start < len).then(|| (start, end.min(start + CHUNK - 1)))
}

/// The last path served and where it leads, with the folders it was checked against: the player
/// asks for one file many times a second, and the whole check reads links on a network drive. A
/// later request still walks the links below its folder, so a link put in since is not followed.
static LAST: Mutex<Option<(Vec<PathBuf>, String, String)>> = Mutex::new(None);

/// The last file a read failed on, and when, for `media_state`; a later read of it that works
/// clears it.
static FAILED: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// The reads in progress, each with its number and when it started: one that hangs on a drive
/// gone is the stall the player sees, while later requests may still be answered from the
/// system's cache.
static READING: Mutex<Vec<(u64, String, Instant)>> = Mutex::new(Vec::new());
static READS: AtomicU64 = AtomicU64::new(0);

/// How long a read waits before the drive counts as hung: a later request for the same file is
/// refused at once (503), and `media_state` does not read it again.
const HUNG: Duration = Duration::from_secs(5);

fn hung(path: &str) -> bool {
    lock(&READING).iter().any(|(_, p, at)| p == path && at.elapsed() > HUNG)
}

/// The threads the `media:` scheme reads on. A drive gone mid-read can hold one for 400-480 s on
/// Windows, so their number is capped and a request past the cap waits in line, holding no thread.
static POOL: Pool = Pool::new(4);

type Job = Box<dyn FnOnce() + Send>;

/// A capped set of threads, started as requests need them and kept for later ones.
pub struct Pool {
    max: usize,
    /// The jobs waiting, the threads started and how many of them wait for a job.
    line: Mutex<(VecDeque<Job>, usize, usize)>,
    ready: Condvar,
}

impl Pool {
    pub const fn new(max: usize) -> Self {
        Pool { max, line: Mutex::new((VecDeque::new(), 0, 0)), ready: Condvar::new() }
    }

    /// Runs `job` on one of the threads, starting one if none waits and the cap allows.
    pub fn run(&'static self, job: impl FnOnce() + Send + 'static) {
        let mut l = lock(&self.line);
        l.0.push_back(Box::new(job));
        if l.2 == 0 && l.1 < self.max {
            l.1 += 1;
            std::thread::spawn(move || self.work());
        } else {
            self.ready.notify_one();
        }
    }

    fn work(&self) {
        loop {
            let job = {
                let mut l = lock(&self.line);
                loop {
                    if let Some(j) = l.0.pop_front() {
                        break j;
                    }
                    l.2 += 1;
                    l = self.ready.wait(l).unwrap_or_else(|e| e.into_inner());
                    l.2 -= 1;
                }
            };
            // A job that panics must not take its thread out of the count.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        }
    }
}

/// Answers one request of the `media:` scheme on `POOL`; at once, with no thread, when a read of
/// the same file already hangs.
pub fn serve(app: tauri::AppHandle, path: String, range: Option<String>, responder: tauri::UriSchemeResponder) {
    if hung(&path) {
        responder.respond(refused(&path));
        return;
    }
    POOL.run(move || responder.respond(respond(&app, &path, range.as_deref())));
}

fn refused(path: &str) -> tauri::http::Response<Vec<u8>> {
    log::info!("not read again while a read hangs: {path}");
    tauri::http::Response::builder().status(503).body(vec![]).unwrap()
}

/// Files only in the cloud the person agreed to download by playing them (`approve`); any other is
/// refused, so the player never makes the cloud app download a file by itself.
static APPROVED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The person agreed to download `path` from the cloud to play it.
pub fn approve(path: &str) {
    lock(&APPROVED).get_or_insert_with(HashSet::new).insert(path.to_string());
}

fn approved(path: &str) -> bool {
    lock(&APPROVED).as_ref().is_some_and(|a| a.contains(path))
}

/// Where `path` leads, if it may be served now. The lock is not held while the drive is asked.
fn served(state: &AppState, path: &str) -> Option<String> {
    let folders = crate::online_folders(state);
    let hit = lock(&LAST).as_ref().filter(|(f, p, _)| *f == folders && p == path).map(|(_, _, r)| r.clone());
    if let Some(real) = hit {
        return crate::guard::resolved_inside(&folders, Path::new(path), Path::new(&real), store::real, crate::guard::is_link).then_some(real);
    }
    let real = checked_file(state, path).ok()?;
    *lock(&LAST) = Some((folders, path.to_string(), real.clone()));
    Some(real)
}

/// One response of the `media:` scheme for the file at `path` (percent-decoded), read on the
/// caller's thread (`serve` gives it one of `POOL`'s).
pub fn respond(app: &tauri::AppHandle, path: &str, range_header: Option<&str>) -> tauri::http::Response<Vec<u8>> {
    let state = app.state::<AppState>();
    let res = tauri::http::Response::builder().header("Accept-Ranges", "bytes");
    let status = |s: u16| tauri::http::Response::builder().status(s).body(vec![]).unwrap();
    let ext = crate::launch::type_of(path);
    if !matches!(scan::class_of(&ext), Some(scan::Class::Video | scan::Class::Audio)) {
        return status(403);
    }
    // A request that waited in line behind the read that hangs.
    if hung(path) {
        return refused(path);
    }
    // The check reads the drive too, so a drive gone can hang it as long as the read.
    let n = READS.fetch_add(1, Ordering::Relaxed);
    lock(&READING).push((n, path.to_string(), Instant::now()));
    let r = served(&state, path).map(|real| {
        if scan::now_cloud(&real) && !approved(path) {
            return Err(409);
        }
        if range_header.is_none() {
            // Each media request carries one (#36); one without is answered with the first CHUNK all the same.
            log::warn!("media request with no Range: {path}");
        }
        Ok(read(path, &real, range_header))
    });
    lock(&READING).retain(|(m, ..)| *m != n);
    let r = match r {
        None => return status(403),
        Some(Err(code)) => {
            log::info!("not played: {path} is only in the cloud");
            return status(code);
        }
        Some(Ok(r)) => r,
    };
    let failed = |e: String| {
        log::warn!("cannot play {path}: {e}");
        *lock(&FAILED) = Some((path.to_string(), Instant::now()));
    };
    match r {
        Ok(Ok((start, len, buf))) => {
            let mut f = lock(&FAILED);
            if f.as_ref().is_some_and(|(p, _)| p == path) {
                *f = None;
            }
            let end = start + buf.len() as u64 - 1;
            // Never kept in the web view's cache, so a folder unchecked is not served from it.
            res.status(206)
                .header("Cache-Control", "no-store")
                .header("Content-Type", mime(&ext))
                .header("Content-Range", format!("bytes {start}-{end}/{len}"))
                .header("Content-Length", buf.len())
                .body(buf)
                .unwrap()
        }
        Ok(Err(len)) => tauri::http::Response::builder().status(416).header("Content-Range", format!("bytes */{len}")).body(vec![]).unwrap(),
        Err(e) => {
            let missing = e.kind() == std::io::ErrorKind::NotFound;
            failed(e.to_string());
            status(if missing { 404 } else { 503 })
        }
    }
}

/// A range read: its start, the file's length and the bytes, never empty; or the file's length,
/// when the range cannot be met.
type Part = Result<(u64, u64, Vec<u8>), u64>;

/// The range asked for of `real`.
fn read(path: &str, real: &str, range_header: Option<&str>) -> std::io::Result<Part> {
    let mut file = std::fs::File::open(store::named(Path::new(real)))?;
    let len = file.metadata()?.len();
    let Some((start, end)) = range(range_header, len) else { return Ok(Err(len)) };
    let mut buf = Vec::with_capacity((end - start + 1) as usize);
    file.seek(SeekFrom::Start(start))?;
    file.by_ref().take(end - start + 1).read_to_end(&mut buf)?;
    // A file that shrank since its length was read, or a share that gave nothing.
    if buf.is_empty() {
        return Err(std::io::Error::other(format!("nothing read at byte {start} of {path}")));
    }
    Ok(Ok((start, len, buf)))
}

/// Why a file did not play, for the player to choose what to do.
#[derive(serde::Serialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Its Drive is not connected: say so, open nothing.
    Away,
    /// Not there any more: say so, open nothing.
    Gone,
    /// There, but its drive refuses or fails to read it (a share's limit, a lock, a drive pulled
    /// while the system still has part of it): say so, open nothing.
    Unreadable,
    /// No checked folder holds it now (unchecked while it played): stop quietly.
    Outside,
    /// Only in the cloud, and not agreed to: stop quietly.
    Cloud,
    /// It can be read, so it opens in the person's program.
    Readable,
}

/// The state of `path` now, after the player stopped on it for `why`: the drive is asked again,
/// never the catalog alone. The log keeps both.
#[tauri::command(async)]
pub fn media_state(state: tauri::State<'_, AppState>, path: String, why: String) -> Result<State, String> {
    let r = state_of(&state, &path);
    log::warn!("the player stopped on {path}: {why}; {r:?}");
    r
}

fn state_of(state: &AppState, path: &str) -> Result<State, String> {
    *lock(&LAST) = None;
    // The checked folder holding it: gone from its drive means the drive is.
    let folder = crate::online_folders(state).into_iter().find(|f| store::within(Path::new(path), f));
    let real = match checked_file(state, path) {
        Ok(r) => r,
        Err(e) if e == crate::AWAY => return Ok(State::Away),
        Err(_) if folder.is_none() => return Ok(State::Outside),
        Err(_) if folder.as_ref().is_some_and(|f| !f.exists()) => return Ok(State::Away),
        Err(_) if !store::named(Path::new(path)).exists() => return Ok(State::Gone),
        Err(e) => return Err(e.to_string()),
    };
    if scan::now_cloud(&real) && !approved(path) {
        return Ok(State::Cloud);
    }
    // A read of this file that failed in the `media:` scheme, or one still waiting after 5 s, is the
    // drive failing: a drive's cache can still give its start, so it is not read again, and no
    // program is started on it. Otherwise a first byte read proves the drive answers.
    let failed = lock(&FAILED).take_if(|(p, _)| p == path).is_some();
    let hung = hung(path);
    let mut one = [0u8; 1];
    let readable = !failed && !hung && std::fs::File::open(store::named(Path::new(&real))).and_then(|mut f| f.read(&mut one)).is_ok();
    let there = std::fs::metadata(store::named(Path::new(&real))).is_ok();
    Ok(match (readable, there, folder.is_some_and(|f| f.exists())) {
        (true, ..) => State::Readable,
        (false, true, _) => State::Unreadable,
        (false, false, true) => State::Gone,
        (false, false, false) => State::Away,
    })
}

/// The name of the system's program for the type of `path`, which the player could not play, for
/// the toast that opens it there (`None` when the system has none). A file only in the cloud is
/// not given to the system as a sample, which could fetch it.
#[tauri::command(async)]
pub fn media_program(state: tauri::State<'_, AppState>, path: String) -> Result<Option<String>, String> {
    let real = checked_file(&state, &path)?;
    let ext = crate::launch::type_of(&real);
    let sample = (!scan::now_cloud(&real)).then_some(real);
    let list = crate::programs::list(vec![(ext, 1, sample)], &Default::default());
    Ok(list.rows.into_iter().next().and_then(|r| r.default).map(|p| p.name).filter(|n| !n.is_empty()))
}

/// Whether a Video file holds a picture, a cover picture aside, read by ffprobe: a lesson of
/// sound only in an `.mp4` has width 0 and is no failure. `true` when it cannot be told.
#[tauri::command(async)]
pub fn media_has_video(state: tauri::State<'_, AppState>, path: String) -> Result<bool, String> {
    if scan::class_of(&crate::launch::type_of(&path)) != Some(scan::Class::Video) {
        return Ok(true);
    }
    let real = checked_file(&state, &path)?;
    if scan::now_cloud(&real) {
        return Ok(true);
    }
    let Some(probe) = state.thumbs.tools.path("ffmpeg", 1) else { return Ok(true) };
    let p = store::named(Path::new(&real));
    let a: [&std::ffi::OsStr; 9] = ["-v".as_ref(), "error".as_ref(), "-protocol_whitelist".as_ref(), "file".as_ref(), "-show_entries".as_ref(),
        "stream=codec_type:stream_disposition=attached_pic".as_ref(), "-of".as_ref(), "csv=p=0".as_ref(), p.as_os_str()];
    Ok(match crate::tools::run(&probe, &a, Duration::from_secs(30)) {
        Ok(out) => has_picture(&String::from_utf8_lossy(&out)),
        Err(_) => true,
    })
}

/// ffprobe's lines, `video,0` for a picture stream and `video,1` for a cover picture.
fn has_picture(lines: &str) -> bool {
    lines.lines().any(|l| l.trim() == "video,0")
}

/// Sets whether the next lesson or track starts by itself (`Settings::play_next`).
#[tauri::command]
pub fn set_play_next(state: tauri::State<'_, AppState>, on: bool) -> Result<store::Settings, String> {
    let mut s = state.keeper.settings();
    s.play_next = on;
    store::save(&store::settings_file(), &*s)?;
    Ok(s.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_is_its_first_part_and_at_most_a_chunk() {
        let big = 10 * CHUNK;
        assert_eq!(range(None, big), Some((0, CHUNK - 1)));
        assert_eq!(range(Some("bytes=0-"), big), Some((0, CHUNK - 1)));
        assert_eq!(range(Some("bytes=100-199"), big), Some((100, 199)));
        assert_eq!(range(Some("bytes=100-199, 300-399"), big), Some((100, 199)));
        assert_eq!(range(Some("bytes=-10"), 1000), Some((990, 999)));
        assert_eq!(range(Some("bytes=990-5000"), 1000), Some((990, 999)));
        assert_eq!(range(Some("bytes=0-"), 10), Some((0, 9)));
    }

    #[test]
    fn a_range_that_cannot_be_met_is_refused() {
        assert_eq!(range(Some("bytes=1000-"), 1000), None);
        assert_eq!(range(Some("bytes=5-1"), 1000), None);
        assert_eq!(range(Some("items=0-1"), 1000), None);
        assert_eq!(range(Some("bytes=-0"), 1000), None);
        assert_eq!(range(Some("bytes=-"), 1000), None);
        assert_eq!(range(None, 0), None);
    }

    #[test]
    fn a_cover_picture_is_no_picture_stream() {
        assert!(has_picture("audio\nvideo,0\n"));
        assert!(!has_picture("audio\nvideo,1\n"));
        assert!(!has_picture("audio\n"));
    }

    #[test]
    fn an_empty_read_is_a_failure_not_a_range() {
        let dir = std::env::temp_dir().join("fvh-media-empty-test");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("empty.mp4");
        std::fs::write(&f, b"").unwrap();
        let real = f.to_string_lossy();
        // An empty file has no range to send: 416, never a range ending before it starts.
        assert!(matches!(read("x", &real, Some("bytes=0-")), Ok(Err(0))));
        std::fs::write(&f, b"abc").unwrap();
        assert!(matches!(read("x", &real, Some("bytes=1-")), Ok(Ok((1, 3, ref b))) if b == b"bc"));
    }

    #[test]
    fn a_cloud_file_is_served_only_once_agreed() {
        assert!(!approved("D:\\c\\agreed.mp4"));
        approve("D:\\c\\agreed.mp4");
        assert!(approved("D:\\c\\agreed.mp4"));
        assert!(!approved("D:\\c\\other.mp4"));
    }

    #[test]
    fn the_pool_runs_no_more_than_its_cap_at_once_and_reuses_its_threads() {
        use std::sync::atomic::AtomicUsize;
        static P: Pool = Pool::new(2);
        static NOW: AtomicUsize = AtomicUsize::new(0);
        static MOST: AtomicUsize = AtomicUsize::new(0);
        let (done, all) = std::sync::mpsc::channel();
        for _ in 0..8 {
            let done = done.clone();
            P.run(move || {
                let n = NOW.fetch_add(1, Ordering::SeqCst) + 1;
                MOST.fetch_max(n, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(30));
                NOW.fetch_sub(1, Ordering::SeqCst);
                done.send(std::thread::current().id()).unwrap();
            });
        }
        let ids: HashSet<_> = (0..8).map(|_| all.recv_timeout(Duration::from_secs(10)).unwrap()).collect();
        assert_eq!(MOST.load(Ordering::SeqCst), 2);
        assert!(ids.len() <= 2);
        assert_eq!(lock(&P.line).1, 2);
    }

    #[test]
    fn a_job_that_panics_keeps_its_thread() {
        static P: Pool = Pool::new(1);
        P.run(|| panic!("a read gone wrong"));
        let (done, ran) = std::sync::mpsc::channel();
        P.run(move || done.send(()).unwrap());
        ran.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(lock(&P.line).1, 1);
    }

    #[test]
    fn every_video_and_audio_type_has_its_media_type() {
        for e in ["mp4", "mkv", "avi", "mov", "wmv", "m4v", "webm", "ts", "flv", "mpg", "mpeg", "3gp", "insv", "lrv", "mp3", "m4a", "m4b", "aac", "flac", "ogg", "opus", "wav", "wma"] {
            assert!(matches!(scan::class_of(e), Some(scan::Class::Video | scan::Class::Audio)), "{e}");
            assert_ne!(mime(e), "application/octet-stream", "{e}");
        }
    }
}
