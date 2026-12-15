//! The path guard: only files inside a checked folder are opened or shown, as written, as
//! resolved, and with no link on the way out of it. `open` and `reveal` ask it through
//! `checked_file` in `lib.rs`; every closure here is passed in, so the tests give it made-up
//! drives, links and servers.

use crate::store;
use std::path::{Path, PathBuf};

/// What opening or showing a path no checked folder holds says.
pub(crate) const OUTSIDE: &str = "This file is not in a checked folder.";

/// Only files inside a checked folder are opened or shown, as written, as resolved, and with no
/// link on the way out of it (`link_out`, checked before anything is resolved). A path that climbs
/// out with `..` is refused, and so is a name with a stream (`::$DATA`) on Windows.
pub(crate) fn check(folders: &[PathBuf], path: &str, read: impl Fn(&Path) -> Result<Option<PathBuf>, ()>, real: impl Fn(&Path) -> PathBuf, link: impl Fn(&Path) -> bool) -> Result<PathBuf, &'static str> {
    use std::path::Component;
    let p = Path::new(path);
    if !readable(folders, p) {
        return Err(OUTSIDE);
    }
    // A stream exists only on Windows; elsewhere `:` is a letter like any other.
    if cfg!(windows) && p.components().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().contains(':'))) {
        return Err("This file name cannot be opened.");
    }
    // `real` reads a name ending in a dot or a space without that end when the path does not exist
    // as named, so the links on both spellings are read.
    let trimmed: PathBuf = p.components().map(|c| match c {
        Component::Normal(n) if cfg!(windows) => PathBuf::from(n.to_string_lossy().trim_end_matches(['.', ' '])),
        c => PathBuf::from(c.as_os_str()),
    }).collect();
    if link_out(folders, p, &read, &real) || (trimmed != p && link_out(folders, &trimmed, &read, &real)) || !inside(folders, path, &real) {
        return Err(OUTSIDE);
    }
    let r = real(p);
    // A name ending in a dot or a space that `real` could not keep is not there as named: without
    // that end it would be the sibling's file.
    if cfg!(windows) && store::ends_oddly(p) && !store::ends_oddly(&r) {
        return Err("This file is not there any more. Choose Read folders again.");
    }
    if resolved_inside(folders, p, &r, &real, link) { Ok(r) } else { Err(OUTSIDE) }
}

/// `path` goes through a link below `folders` that leads out of them by its text, or one that
/// cannot be read. Each link is read with `read` (`read_link`), never followed, and the walk goes
/// on from where it leads, so the system follows no link whose target is not known yet: one out of
/// the folders could lead to a server, asked before the path is refused (`decisions/2026/10/05/nothing-hidden-no-network-by-default.md`). A target
/// with a root but no drive (`\Device\Mup\...`) is a system path and is refused. The folders
/// holding `path` by its text count as where `real` puts them too (a Section's folder that is
/// itself a junction). A path through more than 32 links is refused.
fn link_out(folders: &[PathBuf], path: &Path, read: impl Fn(&Path) -> Result<Option<PathBuf>, ()>, real: impl Fn(&Path) -> PathBuf) -> bool {
    use std::path::Component;
    // Resolved only once a link is found.
    let cell = std::cell::OnceCell::new();
    let homes = || cell.get_or_init(|| folders.iter().cloned().chain(folders.iter().filter(|f| store::within(path, f)).map(|f| real(f))).collect::<Vec<_>>());
    let mut p = path.to_path_buf();
    for _ in 0..=32 {
        let parts: Vec<Component> = p.components().collect();
        let mut at = PathBuf::new();
        let mut next = None;
        for (i, c) in parts.iter().enumerate() {
            at.push(c);
            // A checked folder and the folders above it may be links: the Section is wherever they lead.
            if folders.iter().any(|f| store::within(f, &at)) || cell.get().is_some_and(|h: &Vec<PathBuf>| h.iter().any(|f| store::within(f, &at))) {
                continue;
            }
            let Ok(t) = read(&at) else { return true };
            let Some(t) = t else { continue };
            if cfg!(windows) && t.has_root() && !matches!(t.components().next(), Some(Component::Prefix(_))) {
                return true;
            }
            let t = lexical(&at.parent().unwrap_or(&at).join(t));
            if !homes().iter().any(|f| store::within(&t, f)) {
                return true;
            }
            next = Some(t.join(parts[i + 1..].iter().collect::<PathBuf>()));
            break;
        }
        match next {
            Some(n) => p = n,
            None => return false,
        }
    }
    true
}

/// A path with `.` and `..` worked out by its text.
fn lexical(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// `path` may be read to judge it: it is in one of `folders` by its text, or on the drive letter
/// of one, and has no `..`, no `\\?\` or `\\.\` start (`inside`) and no drive letter without a
/// `\` after it (`E:Books`, read from a folder the system keeps per drive).
fn readable(folders: &[PathBuf], p: &Path) -> bool {
    use std::path::{Component, Prefix};
    let letter = drive_letter(p);
    !matches!(p.components().next(), Some(Component::Prefix(x)) if x.kind().is_verbatim() || matches!(x.kind(), Prefix::DeviceNS(_)))
        && !p.components().any(|c| matches!(c, Component::ParentDir))
        && (letter.is_none() || p.has_root())
        && folders.iter().any(|f| store::within(p, f) || (letter.is_some() && drive_letter(f) == letter))
}

/// The drive letter a path starts with, in capitals; `None` for a network path, any other start
/// and every path on macOS and Linux.
fn drive_letter(p: &Path) -> Option<u8> {
    use std::path::{Component, Prefix};
    match p.components().next() {
        Some(Component::Prefix(x)) => match x.kind() {
            Prefix::Disk(l) => Some(l.to_ascii_uppercase()),
            _ => None,
        },
        _ => None,
    }
}

/// `path` is in one of `folders`, by its text, or as `real` resolves both when it is on the drive
/// letter of one of them (another spelling of a folder, as a short 8.3 name). Any other path is
/// judged by its text only: resolving it could connect to a server before the answer is known
/// (a network path, a drive letter mapped elsewhere, a host under macOS' `/net`), and a log line
/// can name any server. A path with a `\\?\` or `\\.\` start is refused: the app never gives one,
/// and in one `/` is no separator, so `..` could hide in a name.
fn inside(folders: &[PathBuf], path: &str, real: impl Fn(&Path) -> PathBuf) -> bool {
    let p = Path::new(path);
    let letter = drive_letter(p);
    readable(folders, p)
        && (folders.iter().any(|f| store::within(p, f)) || {
            let r = real(p);
            folders.iter().filter(|f| drive_letter(f) == letter).any(|f| store::within(&r, &real(f)))
        })
}

pub(crate) fn is_link(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink())
}

/// Where a link or junction leads, read and not followed; `None` for anything else or nothing
/// there, and `Err` for a link, or anything, that cannot be read. A name ending in a dot or a space
/// is read as named; `check` reads the spelling without that end too.
pub(crate) fn link_target(p: &Path) -> Result<Option<PathBuf>, ()> {
    let p = store::named(p);
    match p.symlink_metadata() {
        Ok(m) if m.file_type().is_symlink() => std::fs::read_link(&p).map(Some).map_err(drop),
        Ok(_) => Ok(None),
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => Ok(None),
        // What cannot be looked at may be a link the system would follow.
        Err(_) => Err(()),
    }
}

/// `resolved`, what `real` made of `given`, is in one of `folders` as written or as `real`
/// resolves them. On a mapped network drive it is the server's path (`\\?\UNC\server\share\...`),
/// which only the folder resolved the same way can hold. Only the folders on `given`'s drive
/// letter are resolved (every folder on macOS and Linux, which have none), and only when no folder
/// holds it as written: they reach only the server `given` is on, and a folder on another server
/// that does not answer holds up no open. A link left in it below the folder is one the
/// system could not follow (a WSL or server-side link on a share): where it leads is not known, so
/// the path is refused.
pub(crate) fn resolved_inside(folders: &[PathBuf], given: &Path, resolved: &Path, real: impl Fn(&Path) -> PathBuf, link: impl Fn(&Path) -> bool) -> bool {
    let holds = |f: &Path| {
        let mut p = PathBuf::new();
        let depth = f.components().count();
        store::within(resolved, f)
            && !resolved.components().enumerate().any(|(i, c)| {
                p.push(c);
                i >= depth && link(&p)
            })
    };
    let letter = drive_letter(given);
    !resolved.components().any(|c| matches!(c, std::path::Component::ParentDir))
        && (folders.iter().any(|f| holds(f)) || folders.iter().filter(|f| drive_letter(f) == letter).any(|f| holds(&real(f))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fvh-guard-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// How the system resolves two mapped network drives: Q: to the share the Section is on, R:
    /// to another server; every other path is left as it is.
    fn mapped(p: &Path) -> PathBuf {
        let t = p.to_string_lossy();
        match (t.strip_prefix("Q:"), t.strip_prefix("R:")) {
            (Some(r), _) => PathBuf::from(format!(r"\\?\UNC\wsl$\Ubuntu-24.04{r}")),
            (_, Some(r)) => PathBuf::from(format!(r"\\?\UNC\other\share{r}")),
            _ => p.to_path_buf(),
        }
    }

    /// `open`'s and `reveal`'s check, on paths with no link the walk can see.
    fn opens(folders: &[PathBuf], path: &str, real: impl Fn(&Path) -> PathBuf, link: impl Fn(&Path) -> bool) -> bool {
        check(folders, path, |_| Ok(None), real, link).is_ok()
    }

    /// A `real` that records every path it is asked to resolve.
    fn recording(asked: &std::cell::RefCell<Vec<PathBuf>>) -> impl Fn(&Path) -> PathBuf + '_ {
        move |p: &Path| {
            asked.borrow_mut().push(p.to_path_buf());
            mapped(p)
        }
    }

    /// A file on a mapped network drive opens, though the system resolves it to the server's path
    ///; one on another drive letter, server or share does not. A network path, in any
    /// spelling, and a drive letter no folder is on are never resolved.
    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths")]
    fn a_mapped_drive_opens_only_its_own_folder() {
        let q = [PathBuf::from(r"Q:\tmp\fvh\Books")];
        let given = Path::new(r"Q:\tmp\fvh\Books\a.pdf");
        let none = |_: &Path| false;
        assert!(opens(&q, r"Q:\tmp\fvh\Books\a.pdf", mapped, none));
        assert!(!opens(&q, r"R:\tmp\fvh\Books\a.pdf", mapped, none), "a drive letter mapped elsewhere");
        for (resolved, what) in [
            (r"\\?\UNC\other\share\tmp\fvh\Books\a.pdf", "the same folders on another server"),
            (r"\\?\UNC\wsl$\Other\tmp\fvh\Books\a.pdf", "another share on the same server"),
            (r"\\?\UNC\wsl$\Ubuntu-24.04\tmp\fvh\Books2\a.pdf", "a folder next to it"),
        ] {
            assert!(!resolved_inside(&q, given, Path::new(resolved), mapped, none), "{what}");
        }
        let unfollowed = |p: &Path| p.ends_with("link");
        assert!(!resolved_inside(&q, given, Path::new(r"\\?\UNC\wsl$\Ubuntu-24.04\tmp\fvh\Books\link\a.pdf"), mapped, unfollowed), "a link on the share");
        for path in [
            r"\\other\share\tmp\fvh\Books\a.pdf",
            r"\\wsl$\Other\tmp\fvh\Books\a.pdf",
            r"\\?\UNC\other\share\a.pdf",
            "//other/share/a.pdf",
            r"\/other/share/a.pdf",
            r"/\other\share\a.pdf",
            r"\??\UNC\other\share\a.pdf",
            r"\\?\Q:\tmp\fvh\Books2\a.pdf",
            r"\\?\Q:\tmp\fvh\Books\a.pdf",
            r"\\?\Q:\tmp\fvh\Books\x/../../a.pdf",
            r"\\.\Q:\tmp\fvh\Books2\a.pdf",
            r"\\?\GLOBALROOT\Device\Mup\other\share\a.pdf",
            r"R:\tmp\fvh\Books\a.pdf",
            r"Q:tmp\fvh\Books\a.pdf",
        ] {
            let asked = std::cell::RefCell::new(vec![]);
            assert!(!inside(&q, path, recording(&asked)), "{path}");
            assert!(asked.borrow().is_empty(), "{path} is judged by its text, never resolved");
        }
    }

    /// A link in a checked folder is read, never followed, and one leading out of the folder is
    /// refused before anything is resolved, so a server it leads to is never asked. No
    /// path is read through a link whose target was not read first; a link to a link is read on.
    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths")]
    fn a_link_out_is_refused_unfollowed() {
        let folders = [PathBuf::from(r"E:\Books"), PathBuf::from(r"Q:\tmp\fvh\Books")];
        let links: HashMap<&str, &str> = HashMap::from([
            (r"E:\Books\unc", r"\\server\share"),
            (r"E:\Books\verbatim", r"\\?\UNC\server\share"),
            (r"E:\Books\mup", r"\\?\GLOBALROOT\Device\Mup\server\share"),
            (r"E:\Books\nt", r"\Device\Mup\server\share"),
            (r"E:\Books\global", r"\GLOBAL??\UNC\server\share"),
            (r"E:\Books\mapped", r"R:\share"),
            (r"E:\Books\local", r"\\?\C:\Private"),
            (r"E:\Books\climbs", r"..\Secret"),
            (r"E:\Books\chain", r"E:\Books\hop"),
            (r"E:\Books\hop", r"\\server\share"),
            (r"E:\Books\loop", r"E:\Books\loop"),
            (r"E:\Books\sub", r"Novels"),
            (r"E:\Books\own", r"\\?\E:\Books\Novels"),
            (r"E:\Books\around", r"..\Books\Novels"),
            (r"Q:\tmp\fvh\Books\other", r"Q:\tmp\other"),
            (r"Q:\tmp", r"\\?\UNC\wsl$\Ubuntu-24.04\tmp"),
        ]);
        let asked = std::cell::RefCell::new(vec![]);
        let read = |p: &Path| {
            asked.borrow_mut().push(p.to_path_buf());
            match p.to_string_lossy().as_ref() {
                r"E:\Books\unreadable" => Err(()),
                t => Ok(links.get(t).map(PathBuf::from)),
            }
        };
        let through_a_link = |asked: &[PathBuf]| asked.iter().any(|p| p.ancestors().skip(1).any(|a| links.contains_key(a.to_string_lossy().as_ref()) && !folders.iter().any(|f| store::within(f, a))));
        for link in ["unc", "verbatim", "mup", "nt", "global", "mapped", "local", "climbs", "chain", "loop", "unreadable", r"..\Books\unc", "other"] {
            let path = if link == "other" { r"Q:\tmp\fvh\Books\other\a.pdf".to_string() } else { format!(r"E:\Books\{link}\a.pdf") };
            asked.borrow_mut().clear();
            let resolved = std::cell::RefCell::new(vec![]);
            assert_eq!(check(&folders, &path, read, recording(&resolved), |_| false), Err(OUTSIDE), "{path}");
            assert!(resolved.borrow().iter().all(|p| folders.contains(p)), "{path} is never resolved, only its folder: {:?}", resolved.borrow());
            assert!(!through_a_link(&asked.borrow()), "{path}: read through a link: {:?}", asked.borrow());
        }
        asked.borrow_mut().clear();
        assert_eq!(check(&folders, r"E:\Books\unc::$INDEX_ALLOCATION\a.pdf", read, mapped, |_| false), Err("This file name cannot be opened."));
        assert!(asked.borrow().is_empty(), "a stream name is refused before anything is read");
        for path in [r"E:\Books\a.pdf", r"E:\Books\sub\a.pdf", r"E:\Books\own\a.pdf", r"E:\Books\around\a.pdf", r"Q:\tmp\fvh\Books\a.pdf"] {
            asked.borrow_mut().clear();
            assert!(!link_out(&folders, Path::new(path), read, mapped), "{path}");
            assert!(!through_a_link(&asked.borrow()), "{path}: read through a link: {:?}", asked.borrow());
        }
    }

    /// A path on macOS or Linux is judged by its text only: under macOS' `/net` resolving it would
    /// reach the host it names.
    #[test]
    fn a_path_with_no_drive_letter_is_never_resolved() {
        let folders = [PathBuf::from("/Volumes/Books")];
        for path in ["/net/evil.example/x/a.pdf", "/Volumes/Other/a.pdf"] {
            let asked = std::cell::RefCell::new(vec![]);
            assert!(!inside(&folders, path, recording(&asked)), "{path}");
            assert!(asked.borrow().is_empty(), "{path} is never resolved");
        }
    }

    /// A file a folder holds as written is let through without resolving any folder, and one on a
    /// mapped drive resolves only the folders on its letter, so a folder whose server does not
    /// answer holds up no other open.
    #[test]
    #[cfg_attr(not(windows), ignore = "Windows paths")]
    fn only_the_folders_on_the_paths_drive_are_resolved() {
        let folders = [PathBuf::from(r"R:\Kids"), PathBuf::from(r"Q:\tmp\fvh\Books"), PathBuf::from(r"E:\Books")];
        let none = |_: &Path| false;
        let asked = std::cell::RefCell::new(vec![]);
        assert!(opens(&folders, r"E:\Books\a.pdf", recording(&asked), none));
        assert_eq!(*asked.borrow(), [PathBuf::from(r"E:\Books\a.pdf")], "only the path itself, as open does");
        let asked = std::cell::RefCell::new(vec![]);
        assert!(opens(&folders, r"Q:\tmp\fvh\Books\a.pdf", recording(&asked), none));
        assert!(!asked.borrow().iter().any(|p| p.starts_with(r"R:\")), "R: is never asked");
    }


    /// A path that climbs out with `..`, or through a link or junction inside the folder, followed
    /// or not, is not opened; a file of a local Section is.
    #[test]
    fn open_refuses_a_path_out_of_the_folder() {
        let d = temp("open-out");
        let (books, out) = (d.join("Books"), d.join("Secret"));
        std::fs::create_dir_all(&books).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(books.join("a.pdf"), "a").unwrap();
        std::fs::write(out.join("s.pdf"), "s").unwrap();
        let folders = [books.clone()];
        let s = |p: PathBuf| p.to_string_lossy().to_string();
        assert!(opens(&folders, &s(books.join("a.pdf")), store::real, is_link), "a local Section's file");
        assert!(!opens(&folders, &s(books.join("..").join("Secret").join("s.pdf")), store::real, is_link));
        assert!(!opens(&folders, &s(books.join("x").join("..").join("a.pdf")), store::real, is_link), "any `..` is refused");
        #[cfg(windows)]
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(books.join("link")).arg(&out).output().unwrap().status.success();
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&out, books.join("link")).is_ok();
        assert!(made, "the link is made");
        let through = s(books.join("link").join("s.pdf"));
        assert!(inside(&folders, &through, store::real), "its text is inside");
        assert!(!opens(&folders, &through, store::real, is_link), "where it leads is not");
        let through = Path::new(&through);
        assert!(!resolved_inside(&folders, through, through, store::real, is_link), "a link the system did not follow");
        let a = books.join("a.pdf");
        assert!(resolved_inside(&folders, &a, &store::real(&a), store::real, is_link));
        let checks = |p: &Path| check(&folders, &s(p.to_path_buf()), link_target, store::real, is_link);
        assert_eq!(checks(through), Err(OUTSIDE), "open and reveal refuse it alike");
        assert!(checks(&a).is_ok());
        // A name ending in a dot or a space that is not there as named is read without that end,
        // as `real` would resolve it, and the link there is not followed.
        #[cfg(windows)]
        for name in ["link.", "link "] {
            let p = s(books.join(name).join("s.pdf"));
            let asked = std::cell::RefCell::new(vec![]);
            let real = |q: &Path| {
                asked.borrow_mut().push(q.to_path_buf());
                store::real(q)
            };
            assert_eq!(check(&folders, &p, link_target, real, is_link), Err(OUTSIDE), "{p}");
            assert!(asked.borrow().iter().all(|q| folders.contains(q)), "{p} is not resolved: {:?}", asked.borrow());
        }
        // A link whose name ends in a dot is read as named, not as its name without the dot.
        #[cfg(windows)]
        {
            let v = |p: PathBuf| PathBuf::from(format!(r"\\?\{}", p.display()));
            std::fs::rename(v(books.join("link")), v(books.join("out."))).unwrap();
            assert!(link_out(&folders, &books.join("out.").join("s.pdf"), link_target, store::real), "the link out. leads out");
            assert_eq!(checks(&books.join("out.").join("s.pdf")), Err(OUTSIDE));
            std::fs::remove_dir(v(books.join("out."))).unwrap();
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A folder named `Books.`, as a share can hold, opens its own file, never the one of its
    /// sibling `Books`, and a file of that sibling is refused; a path whose dot Windows drops
    /// still finds the folder without it. NTFS holds such names too, made with `\\?\`.
    #[test]
    #[cfg(windows)]
    fn a_name_ending_in_a_dot_opens_its_own_file() {
        // The long form of the temp folder: TEMP may hold a short name (RUNNER~1), which the app resolves.
        let d = PathBuf::from(std::fs::canonicalize(temp("dot")).unwrap().to_string_lossy().trim_start_matches(r"\\?\").to_string());
        let v = |p: PathBuf| PathBuf::from(format!(r"\\?\{}", p.display()));
        let (dotted, plain, spaced) = (d.join("Books."), d.join("Books"), d.join("Notes "));
        for f in [&dotted, &plain, &spaced] {
            std::fs::create_dir_all(v(f.clone())).unwrap();
            std::fs::write(v(f.join("a.pdf")), f.to_string_lossy().as_bytes()).unwrap();
        }
        let s = |p: PathBuf| p.to_string_lossy().to_string();
        let a = dotted.join("a.pdf");
        assert_eq!(store::real(&a), v(a.clone()), "the dot is kept, with the start that keeps it");
        assert_eq!(std::fs::read_to_string(crate::launch::plain_unc(s(store::real(&a)))).unwrap(), s(dotted.clone()), "its own file opens");
        let folders = [dotted.clone()];
        assert!(opens(&folders, &s(a.clone()), store::real, is_link), "a file of the checked Books.");
        assert!(!opens(&folders, &s(plain.join("a.pdf")), store::real, is_link), "a file of the unchecked Books");
        assert!(!opens(std::slice::from_ref(&plain), &s(a.clone()), store::real, is_link), "and the other way round");
        assert!(opens(std::slice::from_ref(&d), &s(spaced.join("a.pdf")), store::real, is_link), "a folder ending in a space, inside a checked one");
        assert_eq!(store::real(&d.join("Books..").join("a.pdf")), plain.join("a.pdf"), "no such name: the dots go, as Windows drops them");
        assert_eq!(store::real(&plain.join("a.pdf")), plain.join("a.pdf"), "a plain name is as before");
        let gone = d.join("Gone.");
        std::fs::create_dir_all(d.join("Gone")).unwrap();
        std::fs::write(d.join("Gone").join("a.pdf"), "sibling").unwrap();
        assert!(!opens(std::slice::from_ref(&gone), &s(gone.join("a.pdf")), store::real, is_link), "Gone. is not there: never the sibling's file");
        let _ = std::fs::remove_dir_all(v(d));
    }

    /// On Linux a file in `BOOKS` next to the checked `Books` is refused, and the one in `Books`
    /// opens; nothing is written in `BOOKS`, which may be `Books` on a FAT stick.
    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "a folder name in other case is the same folder")]
    fn a_folder_in_other_case_is_another_folder() {
        let d = temp("case");
        for n in ["Books", "BOOKS"] {
            std::fs::create_dir_all(d.join(n)).unwrap();
            std::fs::write(d.join(n).join("a.pdf"), n).unwrap();
        }
        let at = |n: &str| d.join(n).join("a.pdf");
        let open = |n: &str| check(&[d.join("Books")], &at(n).to_string_lossy(), link_target, store::real, is_link);
        assert_eq!(open("Books"), Ok(at("Books")));
        assert_eq!(open("BOOKS"), Err(OUTSIDE));
        assert!(crate::in_checked(&d.join("BOOKS").join("marks.json"), &[d.join("Books")]));
        let _ = std::fs::remove_dir_all(&d);
    }
}
