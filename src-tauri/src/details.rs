//! File details read in the background: how long a video or audio track is, and how many pages a
//! PDF has. Kept in the cache as `details.json` by file (path, size, date), so a file is read once
//! until it changes. A cloud-only file is never read (`decisions/2026/10/05/checked-folders-on-any-drive.md`).

use crate::queue::{Plan, Queue, Worker};
use crate::scan::{class_of, Class, Item, Role, Section};
use crate::thumbs::Thumbs;
use crate::tools::Fail;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// What one file gave. Both empty: the file was read and gave nothing.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default)]
pub struct Detail {
    /// Seconds, for video and audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s: Option<f32>,
    /// Pages, for a PDF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p: Option<u32>,
}

/// The Job queue's worker for details: a job is a file's key and type, by its path.
struct Lengths {
    thumbs: Arc<Thumbs>,
}

pub struct Details {
    q: Arc<Queue<Lengths>>,
}

fn key_of(i: &Item) -> String {
    format!("{}|{}|{}", i.path, i.size, i.mtime)
}

/// The files worth a detail: lessons and tracks for their length, a PDF for its pages.
fn wanted(i: &Item) -> bool {
    !i.cloud && i.role != Role::Code && i.role != Role::Cc && (matches!(class_of(&i.ext), Some(Class::Video | Class::Audio)) || i.ext == "pdf")
}

impl Worker for Lengths {
    type Entry = Detail;
    type Job = (String, String);
    /// File key by path.
    type Shown = HashMap<String, String>;
    type Out = (String, Detail);
    type Batch = HashMap<String, Detail>;
    const FILE: &'static str = "details.json";
    const NAME: &'static str = "file details";
    const SEND: Duration = Duration::from_millis(1000);
    const SAVE: Duration = Duration::from_secs(15);

    fn threads(&self) -> usize {
        2
    }

    /// Details of files no Work holds any more are dropped. A Section that is not connected keeps
    /// what is known; nothing is read for it.
    fn plan(&self, sec: &Section, files: &HashMap<String, Detail>, plan: &mut Plan<Self>) {
        for i in sec.works.iter().flat_map(|w| &w.items).filter(|i| wanted(i)) {
            let key = key_of(i);
            if sec.online && !files.contains_key(&key) {
                plan.job(i.path.clone(), (key.clone(), i.ext.clone()));
            }
            plan.uses(key.clone());
            plan.shown.insert(i.path.clone(), key);
        }
    }

    fn same(now: &(String, String), taken: &(String, String)) -> bool {
        now.0 == taken.0
    }

    fn run(&self, q: &Queue<Self>, path: &str, (key, ext): &(String, String)) -> Option<(String, Detail)> {
        let p = Path::new(path);
        // The catalog may be older than the file: one made cloud-only since is not opened.
        let got = if crate::scan::now_cloud(path) {
            Err(Fail::Retry("only in the cloud now".into()))
        } else if ext == "pdf" {
            match self.thumbs.tools.path("pdfium", 0) {
                Some(dll) => crate::pdf::pages(&dll, p).map(|n| Detail { s: None, p: Some(n) }),
                None => Err(Fail::Retry("no PDFium".into())),
            }
        } else if self.thumbs.tools.path("ffmpeg", 1).is_none() {
            Err(Fail::Retry("no ffprobe".into()))
        } else {
            match self.thumbs.seconds(p) {
                Some(s) => Ok(Detail { s: Some(s as f32), p: None }),
                None => Err(Fail::Bad("no length".into())),
            }
        };
        match got {
            Ok(d) => {
                q.put(key.clone(), d);
                Some((path.to_string(), d))
            }
            Err(Fail::Bad(_)) => {
                q.put(key.clone(), Detail::default());
                None
            }
            Err(Fail::Retry(_)) => None,
        }
    }

    fn batch(&self, done: Vec<(String, Detail)>, _left: usize, _left_changed: bool) -> Option<HashMap<String, Detail>> {
        (!done.is_empty()).then(|| done.into_iter().collect())
    }
}

impl Details {
    pub fn new(thumbs: Arc<Thumbs>) -> Arc<Details> {
        let cache = thumbs.cache();
        Arc::new(Details { q: Queue::new(Lengths { thumbs }, cache) })
    }

    /// Reads the index again after the cache moved.
    pub fn reload(&self) {
        self.q.reload();
    }

    pub fn start(&self, app: AppHandle) {
        self.q.start(move |b| {
            let _ = app.emit("details", b);
        });
    }

    pub fn save(&self) {
        self.q.save();
    }

    /// Plans what to read for Sections `only`, or the whole catalog.
    pub fn plan(&self, cat: &crate::scan::Catalog, only: Option<&[String]>) {
        self.q.plan(cat, only);
    }

    /// Every detail known, by file path.
    pub fn ready(&self) -> HashMap<String, Detail> {
        self.q.view(|g| g.shown().flatten().filter_map(|(p, k)| g.files().get(k).map(|d| (p.clone(), *d))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::fixture::{catalog, item, scratch, section, work};

    /// The paths waiting to be read, in order.
    fn todo(d: &Details) -> Vec<String> {
        d.q.view(|g| g.todo_ids())
    }

    fn saved(dir: &Path) -> Vec<String> {
        let i: serde_json::Value = crate::store::load(&dir.join(Lengths::FILE));
        let mut k: Vec<String> = i["files"].as_object().map(|f| f.keys().cloned().collect()).unwrap_or_default();
        k.sort();
        k
    }

    /// Lengths and page counts are read for lessons, tracks and PDFs on a connected drive; what is
    /// known stays known, a Section not connected keeps its details, and a file gone or changed
    /// loses its old one.
    #[test]
    fn plan_reads_what_is_unknown_and_drops_what_is_gone() {
        let dir = scratch("details-plan");
        let (a, b, c, e) = (item("s1", "a.mp4"), item("s1", "b.pdf"), item("s1", "c.jpg"), item("s2", "e.mp3"));
        let mut cloud = item("s1", "d.mp4");
        cloud.cloud = true;
        let gone = item("s1", "z.mp4");
        let index = format!(r#"{{"v":1,"files":{{"{}":{{"p":3}},"{}":{{"s":60.0}},"{}":{{"s":5.0}}}}}}"#, key_of(&b), key_of(&e), key_of(&gone)).replace('\\', "\\\\");
        std::fs::write(dir.join(Lengths::FILE), index).unwrap();
        let d = Details::new(Thumbs::new(dir.clone()));
        let s1 = section("s1", true, vec![work("w", false, vec![a.clone(), b.clone(), c, cloud])]);
        let s2 = section("s2", false, vec![work("v", false, vec![e.clone()])]);
        d.plan(&catalog(vec![s1.clone(), s2.clone()]), None);
        assert_eq!(todo(&d), std::slice::from_ref(&a.path));
        let ready = d.ready();
        assert_eq!((ready.get(&b.path).and_then(|x| x.p), ready.get(&e.path).and_then(|x| x.s)), (Some(3), Some(60.0)));
        d.save();
        assert_eq!(saved(&dir), { let mut k = vec![key_of(&b), key_of(&e)]; k.sort(); k }, "the gone file's detail is dropped");
        // b.pdf changed on disk: its old detail goes and it is read again.
        let mut b2 = b.clone();
        b2.size = 2;
        let s1 = section("s1", true, vec![work("w", false, vec![a.clone(), b2.clone()])]);
        d.plan(&catalog(vec![s1, s2]), Some(&["s1".into()]));
        assert_eq!(todo(&d), [a.path.clone(), b2.path.clone()]);
        assert!(!d.ready().contains_key(&b.path));
        d.save();
        assert_eq!(saved(&dir), [key_of(&e)]);
    }

    /// An index of another version is not used: everything is read again.
    #[test]
    fn an_index_of_another_version_is_read_again() {
        let dir = scratch("details-version");
        let a = item("s1", "a.mp4");
        std::fs::write(dir.join(Lengths::FILE), format!(r#"{{"v":0,"files":{{"{}":{{"s":5.0}}}}}}"#, key_of(&a)).replace('\\', "\\\\")).unwrap();
        let d = Details::new(Thumbs::new(dir.clone()));
        d.plan(&catalog(vec![section("s1", true, vec![work("w", false, vec![a.clone()])])]), None);
        assert_eq!(todo(&d), [a.path]);
    }
}
