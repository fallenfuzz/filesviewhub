//! The open step: what opening a file does. It plays in the app's player, waits for the person
//! to agree to a download from the cloud, is shown in its folder, or opens in a program: the
//! one picked for this opening (Open with), else the one its type opens in (`open_with`), else
//! the system's. `decide` makes that choice from the settings alone, so tests check every rule;
//! `run` does what it chose. The path guard (`guard.rs`) has passed the path first.

use crate::programs;
use crate::store::{self, Settings};
use std::path::Path;

/// What opening a file does.
#[derive(Debug, PartialEq)]
pub enum Launch {
    /// It plays in the app's player.
    Play,
    /// It is only in the cloud, this many bytes: the person agrees before it downloads.
    Cloud(u64),
    /// It is shown in its folder: a program or script, or a type the app does not open.
    Reveal,
    /// It opens in this program, or in the system's program for its type.
    Open(Option<String>),
}

/// What the person asked for.
#[derive(Default)]
pub struct Ask<'a> {
    /// The program picked for this one opening (Open with): a program's id, or
    /// `programs::INSIDE` for the app's player.
    pub program: Option<&'a str>,
    /// The person agreed to a download from the cloud.
    pub download: bool,
    /// The player could not play it: it opens in a program.
    pub outside: bool,
}

/// What opening `path`, a checked path, does. `cloud` gives the size of a file that is only in
/// the cloud. An error says why it cannot open as asked: a program that runs what it opens picked
/// for a program or script, or the player picked for a type it does not play.
pub fn decide(s: &Settings, path: &str, ask: &Ask, cloud: impl Fn(&str) -> Option<u64>) -> Result<Launch, String> {
    let ext = type_of(path);
    let media = programs::plays(&ext);
    let picked = ask.program.filter(|p| !p.is_empty());
    let inside = match picked {
        Some(programs::INSIDE) if media => true,
        Some(programs::INSIDE) => return Err(format!("A .{ext} file does not play in FilesViewHub.")),
        Some(p) if programs::refused(&ext, p) && programs::RUNS.contains(&ext.as_str()) => return Err(format!("A .{ext} file is a program or script, so it is not opened by a program that runs it.")),
        Some(p) if programs::refused(&ext, p) => return Err("That program runs what it opens, or is on another computer, so it opens no file here.".into()),
        Some(_) => false,
        None => !ask.outside && programs::plays_inside(s, &ext),
    };
    if inside {
        return Ok(match cloud(path) {
            Some(n) if !ask.download => Launch::Cloud(n),
            _ => Launch::Play,
        });
    }
    // One that runs what it opens is never taken for a program or script type (`programs::refused`).
    let program = picked.map(String::from).or_else(|| s.open_with.get(&ext).cloned().filter(|p| !programs::refused(&ext, p)));
    // Only a type the catalog knows opens from a click on its name; any other is shown in its
    // folder, unless a program is picked for it (an editor for .js, say).
    if program.is_none() && programs::reveals(&ext) {
        return Ok(Launch::Reveal);
    }
    if !ask.download && let Some(n) = cloud(path) {
        return Ok(Launch::Cloud(n));
    }
    Ok(Launch::Open(program))
}

/// The size of `path` when it is only in the cloud, read as named.
pub fn cloud_size(path: &str) -> Option<u64> {
    std::fs::metadata(store::named(Path::new(path))).ok().filter(crate::scan::is_cloud).map(|m| m.len())
}

/// Shows `path` in its folder or opens it, as `decide` chose; `Play` and `Cloud` are the caller's.
/// A program is reached through the shell, which can take a moment, so this runs off the main
/// thread.
pub async fn run(app: &tauri::AppHandle, launch: Launch, path: String, download: bool) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let program = match launch {
        Launch::Reveal => {
            log::info!("show {path} (only known types are opened)");
            if let Some(why) = unshowable(&path) {
                return Err(why);
            }
            return app.opener().reveal_item_in_dir(&path).map_err(|e| e.to_string());
        }
        Launch::Open(p) => p,
        Launch::Play | Launch::Cloud(_) => return Ok(()),
    };
    log::info!("open {path}{}", if download { " (downloads it from the cloud first)" } else { "" });
    let ext = type_of(&path);
    let r = match program {
        p if path.starts_with(r"\\?\") && path.split('\\').any(|n| n.ends_with(['.', ' '])) => {
            let f = path.clone();
            tauri::async_runtime::spawn_blocking(move || programs::open_as_named(p.as_deref(), &ext, &f)).await.unwrap_or_else(|e| Err(e.to_string()))
        }
        Some(p) => {
            let f = path.clone();
            tauri::async_runtime::spawn_blocking(move || programs::open(&p, &ext, &f)).await.unwrap_or_else(|e| Err(e.to_string()))
        }
        None => open_file(app, &path),
    };
    if let Err(e) = &r {
        log::warn!("cannot open {path}: {e}");
    }
    r
}

/// On Windows the file opens through Explorer, so the program it opens in sees a signed parent:
/// Foxit PDF Reader warns when an unsigned app (this one) starts it directly.
#[cfg(windows)]
fn open_file(_app: &tauri::AppHandle, path: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    let windir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    // Quoted by hand: Explorer splits an unquoted path at commas, and Windows paths hold no '"'.
    std::process::Command::new(windir.join("explorer.exe")).raw_arg(format!("\"{path}\"")).spawn().map(drop).map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn open_file(app: &tauri::AppHandle, path: &str) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

/// The path the system is given to open: a server's path without its `\\?\` start, which
/// File Explorer and many programs do not take. A path of 260 characters or more keeps it, since
/// without it Windows cannot reach the file, and so does a name ending in a dot or a space, since
/// without it Windows would drop that end and name another file.
pub fn plain_unc(resolved: String) -> String {
    match resolved.strip_prefix(r"\\?\UNC\") {
        Some(r) if r.chars().count() + 2 < 260 && !r.split('\\').any(|n| n.ends_with(['.', ' '])) => format!(r"\\{r}"),
        _ => resolved,
    }
}

/// A file's type, read with trailing dots and spaces dropped, as Windows drops them, so `run.vbs.`
/// is a script too where a share keeps that end.
pub fn type_of(path: &str) -> String {
    let name = Path::new(path).file_name().map(|n| n.to_string_lossy().trim_end_matches(['.', ' ']).to_string()).unwrap_or_default();
    Path::new(&name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Why File Explorer cannot show `path`: on Windows it reads a name ending in a dot or a space
/// without that end, so it would show the file or folder beside it named without it, or nothing
///. `None` for any other path, and on macOS and Linux.
pub fn unshowable(path: &str) -> Option<String> {
    use std::path::Component;
    let names: Vec<String> = Path::new(path).components().filter_map(|c| match c {
        Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
        _ => None,
    }).collect();
    let k = names.iter().position(|n| n.ends_with(['.', ' '])).filter(|_| cfg!(windows))?;
    // The reason before the name, so a long name cut short in the status bar keeps it.
    let n = &names[k];
    let end = if n.ends_with('.') { "dot" } else { "space" };
    Some(format!("File Explorer cannot show a name ending in a {end}: \u{201c}{n}\u{201d}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTEPAD: &str = r"C:\Windows\notepad.exe";
    const ACROBAT: &str = r"C:\Program Files\Adobe\Acrobat.exe";

    fn local(_: &str) -> Option<u64> {
        None
    }

    fn in_cloud(_: &str) -> Option<u64> {
        Some(2048)
    }

    fn with(ext: &str, program: &str) -> Settings {
        let mut s = Settings::default();
        programs::choose(&mut s, ext, Some(program));
        s
    }

    fn once(program: &str) -> Ask<'_> {
        Ask { program: Some(program), ..Default::default() }
    }

    #[test]
    fn a_known_type_opens_in_its_program() {
        let s = Settings::default();
        assert_eq!(decide(&s, r"E:\Books\a.pdf", &Ask::default(), local), Ok(Launch::Open(None)), "the system's");
        assert_eq!(decide(&with("pdf", ACROBAT), r"E:\Books\a.pdf", &Ask::default(), local), Ok(Launch::Open(Some(ACROBAT.into()))), "the type's");
        assert_eq!(decide(&with("pdf", ACROBAT), r"E:\Books\a.pdf", &once(NOTEPAD), local), Ok(Launch::Open(Some(NOTEPAD.into()))), "the one picked wins");
        assert_eq!(decide(&s, r"E:\Books\a.pdf", &once(""), local), Ok(Launch::Open(None)), "an empty pick is none");
    }

    #[test]
    fn a_program_or_script_is_shown_unless_a_program_is_picked() {
        let s = Settings::default();
        assert_eq!(decide(&s, r"E:\Books\run.cmd", &Ask::default(), local), Ok(Launch::Reveal));
        assert_eq!(decide(&s, r"E:\Books\notes", &Ask::default(), local), Ok(Launch::Reveal), "no type");
        assert_eq!(decide(&s, r"E:\Books\run.cmd", &once(NOTEPAD), local), Ok(Launch::Open(Some(NOTEPAD.into()))), "an editor, once");
        assert_eq!(decide(&with("cmd", NOTEPAD), r"E:\Books\run.cmd", &Ask::default(), local), Ok(Launch::Open(Some(NOTEPAD.into()))), "an editor for the type");
    }

    #[test]
    fn a_program_that_runs_what_it_opens_never_opens_a_script() {
        let s = Settings::default();
        let err = decide(&s, r"E:\Books\run.cmd", &once(r"C:\Windows\System32\cmd.exe"), local).unwrap_err();
        assert!(err.contains("program or script"), "{err}");
        assert!(decide(&s, r"E:\Books\run.vbs.", &once(r"C:\Windows\System32\wscript.exe"), local).is_err(), "a trailing dot is no way round");
        let mut set = Settings::default();
        set.open_with.insert("cmd".into(), r"C:\Windows\System32\cmd.exe".into());
        assert_eq!(decide(&set, r"E:\Books\run.cmd", &Ask::default(), local), Ok(Launch::Reveal), "nor when stored for the type");
        assert!(decide(&s, r"E:\Books\a.txt", &once(r"C:\Windows\System32\cmd.exe"), local).is_err(), "nor a plain file, which it would run too");
        assert!(decide(&s, r"E:\Books\a.rdp", &once(r"C:\Windows\System32\mstsc.exe"), local).is_err(), "a program that connects with what it opens");
        assert!(decide(&s, r"E:\Books\a.pdf", &once(r"\\host\share\x.exe"), local).is_err(), "a program on a server");
    }

    #[test]
    fn a_file_only_in_the_cloud_asks_first() {
        let s = Settings::default();
        assert_eq!(decide(&s, r"E:\Books\a.pdf", &Ask::default(), in_cloud), Ok(Launch::Cloud(2048)));
        assert_eq!(decide(&s, r"E:\Books\a.pdf", &once(NOTEPAD), in_cloud), Ok(Launch::Cloud(2048)), "with a program picked too");
        let agreed = Ask { program: Some(NOTEPAD), download: true, ..Default::default() };
        assert_eq!(decide(&s, r"E:\Books\a.pdf", &agreed, in_cloud), Ok(Launch::Open(Some(NOTEPAD.into()))));
        assert_eq!(decide(&s, r"E:\Books\run.cmd", &Ask::default(), in_cloud), Ok(Launch::Reveal), "showing it downloads nothing");
    }

    #[test]
    fn video_plays_in_the_app_unless_a_program_is_picked() {
        let s = Settings::default();
        let player = if programs::INSIDE_BY_DEFAULT { Launch::Play } else { Launch::Open(None) };
        assert_eq!(decide(&s, r"E:\Films\a.mp4", &Ask::default(), local), Ok(player));
        assert_eq!(decide(&s, r"E:\Films\a.mp4", &once(NOTEPAD), local), Ok(Launch::Open(Some(NOTEPAD.into()))));
        assert_eq!(decide(&s, r"E:\Films\a.mp4", &Ask { outside: true, ..Default::default() }, local), Ok(Launch::Open(None)), "the player could not");
        assert_eq!(decide(&with("mp4", programs::INSIDE), r"E:\Films\a.mp4", &Ask::default(), local), Ok(Launch::Play));
        assert_eq!(decide(&with("mp4", NOTEPAD), r"E:\Films\a.mp4", &once(programs::INSIDE), local), Ok(Launch::Play), "the player, once");
        assert_eq!(decide(&with("mp4", programs::INSIDE), r"E:\Films\a.mp4", &Ask::default(), in_cloud), Ok(Launch::Cloud(2048)));
        let agreed = Ask { download: true, ..Default::default() };
        assert_eq!(decide(&with("mp4", programs::INSIDE), r"E:\Films\a.mp4", &agreed, in_cloud), Ok(Launch::Play));
        assert!(decide(&s, r"E:\Books\a.pdf", &once(programs::INSIDE), local).is_err(), "the player plays no book");
    }

    /// File Explorer is never asked to show a name ending in a dot or a space, or what is inside
    /// one: it would show the sibling without that end.
    #[test]
    fn explorer_is_not_asked_to_show_a_name_ending_in_a_dot() {
        for p in [r"Q:\tmp\Books\a.pdf", r"Q:\tmp\Books\a.b.pdf"] {
            assert_eq!(unshowable(p), None);
        }
        if cfg!(windows) {
            assert_eq!(unshowable(r"Q:\tmp\Books.\a.pdf").unwrap(), "File Explorer cannot show a name ending in a dot: \u{201c}Books.\u{201d}");
            assert_eq!(unshowable(r"\\?\Q:\tmp\Books\a.pdf ").unwrap(), "File Explorer cannot show a name ending in a space: \u{201c}a.pdf \u{201d}");
        } else {
            assert_eq!(unshowable("/tmp/Books./a.pdf"), None);
        }
    }

    /// The path the system is given has no `\\?\` start, unless a name ends in a dot or a space or
    /// the path is too long without it.
    #[test]
    fn a_server_path_is_opened_without_its_verbatim_start() {
        assert_eq!(plain_unc(r"\\?\UNC\wsl$\Ubuntu-24.04\tmp\a.pdf".into()), r"\\wsl$\Ubuntu-24.04\tmp\a.pdf");
        assert_eq!(plain_unc(r"\\?\UNC\srv\share\x.\a.pdf".into()), r"\\?\UNC\srv\share\x.\a.pdf");
        let long = format!(r"\\?\UNC\srv\share\{}\a.pdf", "x".repeat(250));
        assert_eq!(plain_unc(long.clone()), long);
        assert_eq!(plain_unc(r"E:\Books\a.pdf".into()), r"E:\Books\a.pdf");
    }

    #[test]
    fn a_type_is_read_without_a_trailing_dot_or_space() {
        for (path, ext) in [(r"\\?\UNC\srv\share\run.VBS.", "vbs"), (r"\\?\UNC\srv\share\run.vbs ", "vbs"), (r"\\?\UNC\srv\Books.\a.pdf", "pdf"), (r"E:\Books\notes", "")] {
            assert_eq!(type_of(path), ext, "{path}");
        }
    }
}
