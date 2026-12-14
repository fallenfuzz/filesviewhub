//! Marks (`marks.json`, `decisions/2026/12/13/marks-keep-one-record-per-work.md`): one Work
//! record per Work id, holding what the person keeps on that Work, and Review's choices by Photo.
//! Each field of the record says once how it joins a backup's (`merge`) and a moved Work's
//! (`carry`), so moving, merging, rekeying and forgetting a Work take every field with them.

use crate::store::{self, rekey, rekey_map};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// The version of `marks.json` this app writes; `stored.rs` upgrades older ones.
pub const VERSION: u32 = 4;

/// A Mark: Next or Done, set by hand, with when it was set (seconds since 1970).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Mark {
    pub m: String,
    pub at: u64,
}

/// When a Work was last opened from the app (seconds since 1970).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(transparent)]
pub struct Opened(pub u64);

/// Each ticked item's Tick key with when it was ticked (`decisions/2026/09/29/ticks-offer-the-mark-never-set-it.md`).
pub type Ticks = HashMap<String, u64>;

/// Where the person stopped in one item of a Work, from the player
/// (`decisions/2026/12/14/the-player-keeps-where-the-person-stopped.md`): the file (its path from the
/// Work's folder), the position in seconds, the file's size and when it was set (seconds since
/// 1970). It holds only while that file is in the Work with that size, and set after the item's Tick.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Position {
    pub file: String,
    pub at: f64,
    pub size: u64,
    pub set: u64,
}

/// Positions by Tick key. A single-file Work's is under `*` (`progress.ts` `ONE_FILE`), the same
/// whatever its file is named, so a carry onto the renamed Work keeps it.
pub type Positions = HashMap<String, Position>;

/// A position in the first seconds is not kept: the item starts again from its beginning. One at
/// 0 s is a dated finish or removal: it holds nothing to resume, and wins over an older position
/// from a backup.
pub const KEPT_AFTER: f64 = 30.0;

impl Position {
    /// Item `key` starts from its beginning again, from now on.
    fn ended(file: &str, size: u64) -> Self {
        Position { file: file.into(), at: 0.0, size, set: store::now() }
    }
}

/// A Review choice on one Photo (`decisions/2026/10/04/photos-take-no-marks-review-is-the-progress.md`): kept, or set aside for the move script. It holds for
/// the file of that size only, so a new photo at an old path waits for Review.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Choice {
    pub keep: bool,
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// One field of a Work record.
pub trait Field: Default {
    /// Joins the same field from a backup.
    fn merge(&mut self, other: Self);
    /// Joins the same field of a Work moved onto this one; what this Work has stays.
    fn carry(&mut self, other: Self) {
        if self.is_empty() {
            *self = other;
        }
    }
    fn is_empty(&self) -> bool;
    /// Drops what these Ticks end: anything set at or before the Tick of its item. Merge and carry
    /// call it on both sides, with the later of both sides' Tick dates, before the Ticks join.
    fn settle(&mut self, _ticks: &Ticks) {}
    /// Sets what it holds for these items to where they start again, dated now (a Tick set).
    fn end_items(&mut self, _keys: &[String]) {}
    /// Holding this keeps a Work gone from the catalog as an Orphaned Mark.
    const ORPHAN: bool = true;
}

/// For `skip_serializing_if`: a field that holds nothing is not written.
pub fn empty<F: Field>(f: &F) -> bool {
    f.is_empty()
}

/// The later Mark stays.
impl Field for Option<Mark> {
    fn merge(&mut self, other: Self) {
        if let Some(m) = other && self.as_ref().is_none_or(|mine| mine.at < m.at) {
            *self = Some(m);
        }
    }
    fn is_empty(&self) -> bool {
        self.is_none()
    }
}

/// A Tick both have keeps the earlier date from a backup, and this Work's own date when carried.
impl Field for Ticks {
    fn merge(&mut self, other: Self) {
        for (k, at) in other {
            let e = self.entry(k).or_insert(at);
            *e = (*e).min(at);
        }
    }
    fn carry(&mut self, other: Self) {
        for (k, at) in other {
            self.entry(k).or_insert(at);
        }
    }
    fn is_empty(&self) -> bool {
        HashMap::is_empty(self)
    }
}

/// The later time opened stays, either way. A time opened alone makes no Orphaned Mark.
impl Field for Option<Opened> {
    fn merge(&mut self, other: Self) {
        *self = (*self).max(other);
    }
    fn carry(&mut self, other: Self) {
        self.merge(other);
    }
    fn is_empty(&self) -> bool {
        self.is_none()
    }
    const ORPHAN: bool = false;
}

/// The later-set position of each item stays, either way; `settle` drops one a Tick ends. A
/// position alone makes no Orphaned Mark.
impl Field for Positions {
    fn merge(&mut self, other: Self) {
        for (k, p) in other {
            if self.get(&k).is_none_or(|mine| mine.set < p.set) {
                self.insert(k, p);
            }
        }
    }
    fn carry(&mut self, other: Self) {
        self.merge(other);
    }
    fn is_empty(&self) -> bool {
        HashMap::is_empty(self)
    }
    fn settle(&mut self, ticks: &Ticks) {
        self.retain(|k, p| ticks.get(k).is_none_or(|t| p.set > *t));
    }
    fn end_items(&mut self, keys: &[String]) {
        for k in keys {
            if let Some(p) = self.get_mut(k) {
                *p = Position::ended(&p.file, p.size);
            }
        }
    }
    const ORPHAN: bool = false;
}

/// Each item's later Tick date of the two: what a Tick ends is judged by it, before the dates join.
pub fn later_ticks(a: &Ticks, b: &Ticks) -> Ticks {
    let mut out = a.clone();
    for (k, at) in b {
        let e = out.entry(k.clone()).or_insert(*at);
        *e = (*e).max(*at);
    }
    out
}

/// A Work record as a whole: each of its fields joined by that field's own rules.
pub trait Record: Field + Clone + Serialize + DeserializeOwned {
    /// Holds a field that keeps it as an Orphaned Mark once its Work is gone.
    fn orphan(&self) -> bool;
    fn ticks_mut(&mut self) -> &mut Ticks;
}

/// Declares a Work record: the struct, with each field `#[serde(default)]` and left out when
/// empty, and its `Field` and `orphan` from its fields' own. Every field needs `Field`, and a
/// field named `ticks` of type `Ticks` is required.
macro_rules! work_record {
    ($(#[$m:meta])* pub struct $name:ident { $($(#[$fm:meta])* pub $f:ident: $t:ty,)* }) => {
        $(#[$m])*
        #[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
        pub struct $name {
            $($(#[$fm])* #[serde(default, skip_serializing_if = "crate::marks::empty")] pub $f: $t,)*
        }
        impl crate::marks::Field for $name {
            fn merge(&mut self, mut other: Self) {
                let ends = crate::marks::later_ticks(&self.ticks, &other.ticks);
                crate::marks::Field::settle(self, &ends);
                crate::marks::Field::settle(&mut other, &ends);
                $(crate::marks::Field::merge(&mut self.$f, other.$f);)*
            }
            fn carry(&mut self, mut other: Self) {
                let ends = crate::marks::later_ticks(&self.ticks, &other.ticks);
                crate::marks::Field::settle(self, &ends);
                crate::marks::Field::settle(&mut other, &ends);
                $(crate::marks::Field::carry(&mut self.$f, other.$f);)*
            }
            fn is_empty(&self) -> bool {
                true $(&& crate::marks::Field::is_empty(&self.$f))*
            }
            fn settle(&mut self, ticks: &crate::marks::Ticks) {
                $(crate::marks::Field::settle(&mut self.$f, ticks);)*
            }
            fn end_items(&mut self, keys: &[String]) {
                $(crate::marks::Field::end_items(&mut self.$f, keys);)*
            }
        }
        impl crate::marks::Record for $name {
            fn orphan(&self) -> bool {
                false $(|| (<$t as crate::marks::Field>::ORPHAN && !crate::marks::Field::is_empty(&self.$f)))*
            }
            fn ticks_mut(&mut self) -> &mut crate::marks::Ticks {
                &mut self.ticks
            }
        }
    };
}

work_record! {
    /// What the person keeps on one Work (Work record): its Mark, its Ticks, when it was last
    /// opened from the app and where the person stopped in its items. A new field is one line here, and it raises `VERSION` with an upgrade
    /// step in `stored.rs`: an app of the same version would drop a field it does not know at its
    /// next save (`the_record_fields_go_with_the_version`).
    pub struct WorkMarks {
        pub mark: Option<Mark>,
        pub ticks: Ticks,
        pub opened: Option<Opened>,
        pub positions: Positions,
    }
}

/// Marks: Work records by Work id, and Review choices by Photo, keyed `{Section id}/{path in the
/// Section}` (`shots.rs` `set_aside`, `review.ts` `photoKey`).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct MarksOf<R> {
    pub v: u32,
    /// Required: a file or backup without it holds no Marks and is refused.
    pub works: HashMap<String, R>,
    #[serde(default)]
    pub review: HashMap<String, Choice>,
}
pub type Marks = MarksOf<WorkMarks>;

impl<R> Default for MarksOf<R> {
    fn default() -> Self {
        MarksOf { v: VERSION, works: HashMap::new(), review: HashMap::new() }
    }
}

impl<R: Record> MarksOf<R> {
    /// No Work record and no Review choice.
    pub fn is_empty(&self) -> bool {
        self.works.is_empty() && self.review.is_empty()
    }

    /// Changes Work `id`'s record; a record left holding nothing is dropped.
    pub fn edit<T>(&mut self, id: &str, f: impl FnOnce(&mut R) -> T) -> T {
        let r = self.works.entry(id.to_string()).or_default();
        let out = f(r);
        if r.is_empty() {
            self.works.remove(id);
        }
        out
    }

    /// Changes every Work record, dropping those left holding nothing.
    pub fn edit_all(&mut self, f: impl Fn(&mut R)) {
        self.works.values_mut().for_each(f);
        self.works.retain(|_, r| !r.is_empty());
    }

    /// Ticks or unticks items of a Work. Ticking an item already ticked keeps its date, and sets
    /// the item's position, whenever it was set, to 0 s dated now, so no older one comes back even
    /// once the Tick is taken off.
    pub fn tick(&mut self, id: &str, keys: &[String], on: bool) {
        self.edit(id, |r| {
            if on {
                Field::end_items(r, keys);
            }
            let t = r.ticks_mut();
            for k in keys {
                if on {
                    t.entry(k.clone()).or_insert_with(store::now);
                } else {
                    t.remove(k);
                }
            }
        });
    }

    /// Adds a backup's Work records and Review choices, each field by its own rule; where both
    /// have a choice for a Photo, the later one stays.
    pub fn merge(&mut self, other: MarksOf<R>) {
        for (id, r) in other.works {
            self.edit(&id, |mine| mine.merge(r));
        }
        for (k, c) in other.review {
            if self.review.get(&k).is_none_or(|mine| mine.at < c.at) {
                self.review.insert(k, c);
            }
        }
    }

    /// Moves a Work's record to another Work, picked by the person (`decisions/2026/09/30/work-id-is-its-path.md`):
    /// what the other Work has stays, each field by its own rule.
    pub fn carry(&mut self, from: &str, to: &str) {
        if from == to {
            return;
        }
        if let Some(r) = self.works.remove(from) {
            self.edit(to, |mine| mine.carry(r));
        }
    }

    /// Forgets Works' whole records, and single Ticks as (Work id, item).
    pub fn forget(&mut self, ids: &[String], items: &[(String, String)]) {
        for id in ids {
            self.works.remove(id);
        }
        for (id, k) in items {
            if self.works.contains_key(id) {
                self.edit(id, |r| r.ticks_mut().remove(k));
            }
        }
    }

    /// Forgets the Review choices of these Photos, so they wait for Review again; returns the
    /// choices forgotten, for Undo.
    pub fn forget_review(&mut self, keys: &[String]) -> HashMap<String, Choice> {
        keys.iter().filter_map(|k| self.review.remove_entry(k)).collect()
    }

    /// Rewrites the Work records and Review choices kept by `{serial}:/path` (`store::rekey`): a
    /// record whose new key has one already is carried onto it. Returns how many it changed.
    pub fn rekey(&mut self, drives: &[String]) -> usize {
        let old: Vec<(String, String)> = self.works.keys().filter_map(|k| rekey(k, drives).map(|to| (k.clone(), to))).collect();
        for (from, to) in &old {
            self.carry(from, to);
        }
        old.len() + rekey_map(&mut self.review, drives)
    }
}

impl Marks {
    pub fn mark(&self, id: &str) -> Option<&Mark> {
        self.works.get(id)?.mark.as_ref()
    }

    /// Sets or clears a Work's Mark as given, its date too.
    pub fn put_mark(&mut self, id: &str, mark: Option<Mark>) {
        self.edit(id, |r| r.mark = mark);
    }

    /// How many Works have a Mark.
    #[cfg(test)]
    pub fn mark_count(&self) -> usize {
        self.works.values().filter(|r| r.mark.is_some()).count()
    }

    /// How many ticked items are kept, in every Work.
    pub fn tick_count(&self) -> usize {
        self.works.values().map(|r| r.ticks.len()).sum()
    }

    /// Notes Work `id` opened at `at`: never at or before the last Work opened, so two opened in
    /// one second keep the order they were opened in.
    pub fn open(&mut self, id: &str, at: u64) {
        let last = self.works.values().filter_map(|r| r.opened).max().map_or(0, |t| t.0 + 1);
        self.edit(id, |r| r.opened = Some(Opened(at.max(last))));
    }

    /// Forgets when each Work was opened: Home's Recently opened is empty.
    pub fn clear_opened(&mut self) {
        self.edit_all(|r| r.opened = None);
    }

    /// Sets where the person stopped in item `key` of Work `id`, in `file` of `size` bytes, at `at`
    /// seconds; in the first `KEPT_AFTER` seconds the item starts again (a position it had is set to 0 s).
    pub fn place(&mut self, id: &str, key: &str, file: &str, at: f64, size: u64) {
        self.edit(id, |r| {
            if at >= KEPT_AFTER && at.is_finite() {
                r.positions.insert(key.into(), Position { file: file.into(), at, size, set: store::now() });
            } else if r.positions.contains_key(key) {
                r.positions.insert(key.into(), Position::ended(file, size));
            }
        });
    }

    /// Item `key` of Work `id` was played to its end: ticked when `tick`, and set to 0 s with
    /// today's date, so no older position comes back, even for an item ticked before.
    pub fn finish(&mut self, id: &str, key: &str, tick: bool) {
        if tick {
            self.tick(id, &[key.to_string()], true);
        }
        self.edit(id, |r| {
            let (file, size) = r.positions.get(key).map_or((String::new(), 0), |p| (p.file.clone(), p.size));
            r.positions.insert(key.into(), Position::ended(&file, size));
        });
    }

    /// Remove from In progress: sets these Works' positions to 0 s, dated now; their Marks and Ticks stay.
    pub fn forget_positions(&mut self, ids: &[String]) {
        for id in ids {
            if let Some(r) = self.works.get_mut(id) {
                r.positions.values_mut().for_each(|p| *p = Position::ended(&p.file, p.size));
            }
        }
    }

    /// Adds a backup's Marks, as `MarksOf::merge`. Returns how many Marks it added or changed.
    pub fn add_backup(&mut self, other: Marks) -> usize {
        let added = other.works.iter().filter(|(id, r)| r.mark.as_ref().is_some_and(|m| self.mark(id).is_none_or(|mine| mine.at < m.at))).count();
        self.merge(other);
        added
    }
}

/// The Marks the app holds: the lock, the save to `marks.json` after each change, and the copy
/// handed to the page.
pub struct MarksStore {
    marks: Mutex<Marks>,
    path: PathBuf,
}

impl MarksStore {
    pub fn new(marks: Marks) -> Self {
        MarksStore { marks: Mutex::new(marks), path: store::marks_file() }
    }

    /// A copy of the Marks as they are.
    pub fn get(&self) -> Marks {
        self.marks.lock().unwrap().clone()
    }

    /// Reads the Marks under the lock, with no copy.
    pub fn read<T>(&self, f: impl FnOnce(&Marks) -> T) -> T {
        f(&self.marks.lock().unwrap())
    }

    /// Changes the Marks and saves them; returns what `f` returns and a copy of the Marks.
    pub fn change_with<T>(&self, f: impl FnOnce(&mut Marks) -> T) -> Result<(T, Marks), String> {
        let mut m = self.marks.lock().unwrap();
        let out = f(&mut m);
        store::save(&self.path, &*m)?;
        Ok((out, m.clone()))
    }

    /// Changes the Marks and saves them; returns only Work `id`'s record, so a change the player
    /// makes every 30 s sends no whole Marks to the page. A failed save is logged; the page tries again.
    pub fn change_work(&self, id: &str, f: impl FnOnce(&mut Marks)) -> Result<Option<WorkMarks>, String> {
        let mut m = self.marks.lock().unwrap();
        f(&mut m);
        store::save(&self.path, &*m).inspect_err(|e| log::warn!("could not save where the player stopped: {e}"))?;
        Ok(m.works.get(id).cloned())
    }

    /// Changes the Marks and saves them; returns a copy of them.
    pub fn change(&self, f: impl FnOnce(&mut Marks)) -> Result<Marks, String> {
        self.change_with(f).map(|(_, m)| m)
    }

    /// Changes the Marks, saving them only when `f` says it changed something; a failed save is
    /// logged. For a change made as the app starts or after Undo, which has no page to tell.
    pub fn change_quietly(&self, what: &str, f: impl FnOnce(&mut Marks) -> bool) {
        let mut m = self.marks.lock().unwrap();
        if f(&mut m) && let Err(e) = store::save(&self.path, &*m) {
            log::warn!("could not save the marks after {what}: {e}");
        }
    }
}

/// The JSON of a `marks.json` or backup of version 2 made version 3: one record per Work from its
/// `marks`, `ticks` and `opened`. Every other key (a backup's `kind` and `ui`, `review`) stays.
pub fn v2_to_v3(v: &mut serde_json::Value) {
    let Some(o) = v.as_object_mut() else { return };
    // One with no Marks, or a part that is not an object, stays without `works`: it is refused
    // (a backup) or set aside (`marks.json`) as before.
    let parts = ["marks", "ticks", "opened"];
    if !o.contains_key("marks") || parts.iter().any(|k| o.get(*k).is_some_and(|x| !x.is_object())) {
        return;
    }
    let mut works = serde_json::Map::new();
    for (part, field) in parts.into_iter().zip(["mark", "ticks", "opened"]) {
        let Some(serde_json::Value::Object(by)) = o.remove(part) else { continue };
        for (id, x) in by {
            if x.is_null() || x.as_object().is_some_and(|t| t.is_empty()) {
                continue;
            }
            let r = works.entry(id).or_insert_with(|| serde_json::json!({}));
            r[field] = x;
        }
    }
    o.insert("works".into(), works.into());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(json: serde_json::Value) -> Marks {
        serde_json::from_value(json).unwrap()
    }
    fn mark(m: &str, at: u64) -> Option<Mark> {
        Some(Mark { m: m.into(), at })
    }

    #[test]
    fn a_backup_adds_marks_and_the_later_mark_stays() {
        let mut m = marks(serde_json::json!({"v":3,"works":{"a":{"mark":{"m":"next","at":5},"ticks":{"x":7}},"b":{"mark":{"m":"done","at":9}}}}));
        let b = marks(serde_json::json!({"v":3,"works":{"a":{"mark":{"m":"done","at":8},"ticks":{"x":2,"y":4}},"b":{"mark":{"m":"next","at":3}},"c":{"mark":{"m":"next","at":1}}}}));
        assert_eq!(m.add_backup(b), 2, "a changed and c added");
        assert_eq!(m.mark("a").unwrap().m, "done");
        assert_eq!(m.mark("b").unwrap().m, "done");
        assert_eq!(m.mark("c").unwrap().m, "next");
        assert_eq!(m.works["a"].ticks, Ticks::from([("x".into(), 2), ("y".into(), 4)]));
    }

    #[test]
    fn two_works_opened_in_one_second_keep_their_order() {
        let mut m = Marks::default();
        m.open("a", 100);
        m.open("b", 100);
        assert!(m.works["b"].opened > m.works["a"].opened);
        m.open("a", 500);
        assert_eq!(m.works["a"].opened, Some(Opened(500)));
    }

    #[test]
    fn a_backup_adds_times_opened_and_the_later_one_stays() {
        let mut m = marks(serde_json::json!({"v":3,"works":{"a":{"opened":5},"b":{"opened":9}}}));
        m.merge(marks(serde_json::json!({"v":3,"works":{"a":{"opened":8},"b":{"opened":3},"c":{"opened":1}}})));
        let opened = |m: &Marks| m.works.iter().filter_map(|(id, r)| Some((id.clone(), r.opened?.0))).collect::<HashMap<_, _>>();
        assert_eq!(opened(&m), HashMap::from([("a".into(), 8), ("b".into(), 9), ("c".into(), 1)]));
        m.carry("c", "a");
        assert_eq!(opened(&m), HashMap::from([("a".into(), 8), ("b".into(), 9)]));
        m.forget(&["b".into()], &[]);
        assert_eq!(opened(&m), HashMap::from([("a".into(), 8)]));
        m.clear_opened();
        assert!(m.works.is_empty(), "a record left with nothing is dropped");
    }

    #[test]
    fn a_backup_adds_review_choices_and_the_later_one_stays() {
        let mut m = marks(serde_json::json!({"v":3,"works":{},"review":{"a":{"keep":true,"at":5},"b":{"keep":false,"at":9}}}));
        m.merge(marks(serde_json::json!({"v":3,"works":{},"review":{"a":{"keep":false,"at":8},"b":{"keep":true,"at":3},"c":{"keep":false,"at":1}}})));
        assert!(!m.review["a"].keep && !m.review["b"].keep && !m.review["c"].keep);
    }

    #[test]
    fn ticking_again_keeps_the_date() {
        let mut m = Marks::default();
        m.works.insert("w".into(), WorkMarks { ticks: Ticks::from([("1.mp4".into(), 7)]), ..Default::default() });
        m.tick("w", &["1.mp4".into(), "2.mp4".into()], true);
        assert_eq!(m.works["w"].ticks["1.mp4"], 7);
        assert_eq!(m.works["w"].ticks.len(), 2);
        m.tick("w", &["1.mp4".into(), "2.mp4".into()], false);
        assert!(!m.works.contains_key("w"));
    }

    #[test]
    fn carrying_keeps_what_the_other_work_has() {
        let mut m = Marks::default();
        m.works.insert("old".into(), WorkMarks { mark: mark("done", 1), ticks: Ticks::from([("a".into(), 1), ("b".into(), 1)]), opened: Some(Opened(4)), ..Default::default() });
        m.works.insert("new".into(), WorkMarks { ticks: Ticks::from([("a".into(), 9)]), opened: Some(Opened(2)), ..Default::default() });
        m.carry("old", "new");
        assert_eq!(m.works["new"], WorkMarks { mark: mark("done", 1), ticks: Ticks::from([("a".into(), 9), ("b".into(), 1)]), opened: Some(Opened(4)), ..Default::default() });
        assert!(!m.works.contains_key("old"));
        // A Mark the other Work has stays.
        m.put_mark("old", mark("next", 9));
        m.carry("old", "new");
        assert_eq!(m.mark("new").unwrap().m, "done");
        m.carry("new", "new");
        assert!(m.works.contains_key("new"), "onto itself it stays");
    }

    #[test]
    fn forgetting_one_tick_drops_an_empty_work() {
        let mut m = Marks::default();
        m.tick("w", &["a".into()], true);
        m.forget(&[], &[("w".into(), "a".into()), ("gone".into(), "a".into())]);
        assert!(m.works.is_empty());
    }

    #[test]
    fn a_time_opened_alone_makes_no_orphaned_mark() {
        let r = |x: WorkMarks| x.orphan();
        assert!(!r(WorkMarks { opened: Some(Opened(1)), ..Default::default() }));
        assert!(r(WorkMarks { mark: mark("next", 1), ..Default::default() }));
        assert!(r(WorkMarks { ticks: Ticks::from([("a".into(), 1)]), ..Default::default() }));
    }

    #[test]
    fn a_work_record_is_written_with_only_what_it_holds() {
        let mut m = Marks::default();
        m.put_mark("a", mark("next", 5));
        m.open("b", 7);
        assert_eq!(serde_json::to_value(&m).unwrap(), serde_json::json!({"v":4,"works":{"a":{"mark":{"m":"next","at":5}},"b":{"opened":7}},"review":{}}));
    }

    /// A field added to the Work record raises the file's version, with its upgrade step: an app
    /// of the same version would read the file and drop the field at its next save. Change the
    /// pair here only together.
    #[test]
    fn the_record_fields_go_with_the_version() {
        let full = WorkMarks { mark: mark("next", 1), ticks: Ticks::from([("a".into(), 1)]), opened: Some(Opened(1)), positions: Positions::from([("a".into(), Position { file: "a".into(), at: 40.0, size: 1, set: 2 })]) };
        let v = serde_json::to_value(full).unwrap();
        let mut fields: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        fields.sort();
        assert_eq!((VERSION, fields), (4, vec!["mark", "opened", "positions", "ticks"]));
    }

    #[test]
    fn version_2_becomes_one_record_per_work() {
        let mut v = serde_json::json!({"v":2,"kind":"filesviewhub-marks","ui":{"size":"compact"},
            "marks":{"a":{"m":"next","at":5},"b":{"m":"done","at":6}},
            "ticks":{"a":{"x":7},"c":{"y":8},"empty":{}},
            "review":{"S/p.jpg":{"keep":false,"at":9,"size":3}},
            "opened":{"b":10,"d":11}});
        crate::stored::upgrade_marks(&mut v);
        assert_eq!(v, serde_json::json!({"v":4,"kind":"filesviewhub-marks","ui":{"size":"compact"},
            "works":{"a":{"mark":{"m":"next","at":5},"ticks":{"x":7}},"b":{"mark":{"m":"done","at":6},"opened":10},"c":{"ticks":{"y":8}},"d":{"opened":11}},
            "review":{"S/p.jpg":{"keep":false,"at":9,"size":3}}}));
        let m: Marks = serde_json::from_value(v).unwrap();
        assert_eq!(m.works.len(), 4);
        assert_eq!(m.review["S/p.jpg"].size, Some(3));
    }

    #[test]
    fn version_1_reads_with_no_ticks() {
        let mut v = serde_json::json!({"v":1,"marks":{"a":{"m":"done","at":5}}});
        crate::stored::upgrade_marks(&mut v);
        let m: Marks = serde_json::from_value(v).unwrap();
        assert_eq!(m.mark("a").unwrap().at, 5);
        assert_eq!(m.tick_count(), 0);
    }

    // A Work record with one more field, as a note (#10) or a resume point (#7) would add.
    work_record! {
        pub struct NotedWork {
            pub mark: Option<Mark>,
            pub ticks: Ticks,
            pub opened: Option<Opened>,
            pub note: Option<Note>,
        }
    }
    /// A note: the later one stays, as a Mark does.
    #[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
    pub struct Note {
        text: String,
        at: u64,
    }
    impl Field for Option<Note> {
        fn merge(&mut self, other: Self) {
            if let Some(n) = other && self.as_ref().is_none_or(|mine| mine.at < n.at) {
                *self = Some(n);
            }
        }
        fn is_empty(&self) -> bool {
            self.is_none()
        }
    }

    /// The Done-when of #23: a field added to the Work record survives a rename (rekey), a merge,
    /// a carry and forgetting single Ticks, with no other change; forgetting the Work drops it.
    #[test]
    fn a_new_field_survives_rename_merge_carry_and_forget() {
        let note = |text: &str, at| Some(Note { text: text.into(), at });
        let mut m: MarksOf<NotedWork> = MarksOf::default();
        // Only a note: it alone keeps the Work as an Orphaned Mark.
        m.edit("000000AB:/Books/a", |r| r.note = note("read twice", 5));
        assert!(m.works["000000AB:/Books/a"].orphan());
        assert_eq!(m.rekey(&["000000AB:".into()]), 1);
        assert_eq!(m.works["000000AB:Books/a"].note, note("read twice", 5), "rename");
        let mut backup: MarksOf<NotedWork> = MarksOf::default();
        backup.edit("000000AB:Books/a", |r| r.note = note("older", 2));
        backup.edit("000000AB:Books/b", |r| r.note = note("from the backup", 3));
        m.merge(backup);
        assert_eq!(m.works["000000AB:Books/a"].note, note("read twice", 5), "merge keeps the later");
        assert_eq!(m.works["000000AB:Books/b"].note, note("from the backup", 3), "merge adds");
        m.carry("000000AB:Books/a", "000000AB:Books/a2");
        assert_eq!(m.works["000000AB:Books/a2"].note, note("read twice", 5), "carry");
        m.tick("000000AB:Books/a2", &["01".into()], true);
        m.forget(&[], &[("000000AB:Books/a2".into(), "01".into())]);
        assert_eq!(m.works["000000AB:Books/a2"].note, note("read twice", 5), "forgetting a Tick keeps the record");
        let text = serde_json::to_string(&m).unwrap();
        let back: MarksOf<NotedWork> = serde_json::from_str(&text).unwrap();
        assert_eq!(back.works["000000AB:Books/a2"].note, note("read twice", 5), "saved and read back");
        // A file written before the field was added reads, with none.
        let before: MarksOf<NotedWork> = serde_json::from_value(serde_json::to_value(Marks::default()).unwrap()).unwrap();
        assert!(before.works.is_empty());
        m.forget(&["000000AB:Books/a2".into()], &[]);
        assert!(!m.works.contains_key("000000AB:Books/a2"), "forgetting the Work forgets its note");
    }

    /// A single-file Work's position key (`progress.ts` `ONE_FILE`).
    const ONE_FILE: &str = "*";
    fn pos(at: f64, set: u64) -> Position {
        Position { file: "01.mp4".into(), at, size: 100, set }
    }
    fn positions(m: &Marks, id: &str) -> HashMap<String, (f64, u64)> {
        m.works.get(id).map(|r| r.positions.iter().map(|(k, p)| (k.clone(), (p.at, p.set))).collect()).unwrap_or_default()
    }

    /// Where the person stopped is kept only past the first 30 s; one set again under it is dropped.
    #[test]
    fn a_position_is_kept_only_past_the_first_30_s() {
        let mut m = Marks::default();
        m.place("w", "01", "01.mp4", 29.5, 100);
        assert!(m.works.is_empty());
        m.place("w", "01", "01.mp4", 760.0, 100);
        assert_eq!(m.works["w"].positions["01"].at, 760.0);
        assert!(m.works["w"].positions["01"].set > 0);
        m.place("w", "01", "01.mp4", 10.0, 100);
        assert_eq!(m.works["w"].positions["01"].at, 0.0, "back under 30 s, the item starts again, and an older one stays gone");
    }

    /// A finish, or Remove from In progress, leaves the item at 0 s with its date: a backup older
    /// than it brings no old position back, in a Work that takes no Ticks too.
    #[test]
    fn a_finish_or_a_removal_outlives_an_older_backup() {
        let backup = |id: &str, key: &str| {
            let mut b = Marks::default();
            b.works.insert(id.into(), WorkMarks { positions: Positions::from([(key.into(), pos(2400.0, 5))]), ..Default::default() });
            b
        };
        let mut m = Marks::default();
        m.place("film", ONE_FILE, "f.mkv", 2400.0, 100);
        m.finish("film", ONE_FILE, false);
        m.merge(backup("film", ONE_FILE));
        assert_eq!(m.works["film"].positions[ONE_FILE].at, 0.0, "a film played to its end");
        // A lesson watched again after its Tick, to its end: its Tick keeps the first date.
        m.works.insert("w".into(), WorkMarks { ticks: Ticks::from([("01".into(), 1)]), ..Default::default() });
        m.place("w", "01", "01.mp4", 500.0, 100);
        m.finish("w", "01", true);
        assert_eq!(m.works["w"].ticks["01"], 1);
        m.merge(backup("w", "01"));
        assert_eq!(m.works["w"].positions["01"].at, 0.0, "a lesson watched again");
        m.place("a", "01", "01.mp4", 500.0, 100);
        m.forget_positions(&["a".into()]);
        m.merge(backup("a", "01"));
        assert_eq!(m.works["a"].positions["01"].at, 0.0, "Remove from In progress");
        // Played to the end with no position before: still at 0 s, dated.
        m.finish("new", "01", true);
        assert!(m.works["new"].ticks.contains_key("01") && m.works["new"].positions["01"].at == 0.0);
    }

    #[test]
    fn a_position_alone_makes_no_orphaned_mark() {
        assert!(!WorkMarks { positions: Positions::from([("01".into(), pos(40.0, 1))]), ..Default::default() }.orphan());
    }

    /// Merge keeps the later-set position, and drops one set at or before the later of both sides'
    /// Tick dates, read before the Tick dates join: a backup older than a finish brings no old position.
    #[test]
    fn a_backup_keeps_the_later_position_and_no_position_older_than_a_finish() {
        let mut m = Marks::default();
        m.works.insert("w".into(), WorkMarks {
            ticks: Ticks::from([("01".into(), 50)]),
            positions: Positions::from([("02".into(), pos(40.0, 10)), ("03".into(), pos(40.0, 60))]),
            ..Default::default()
        });
        let mut b = Marks::default();
        b.works.insert("w".into(), WorkMarks {
            // An earlier Tick on 01: the dates join to 30, but the finish at 50 still ends 40.
            ticks: Ticks::from([("01".into(), 30)]),
            positions: Positions::from([("01".into(), pos(90.0, 40)), ("02".into(), pos(90.0, 20)), ("03".into(), pos(90.0, 55))]),
            ..Default::default()
        });
        m.merge(b);
        assert_eq!(m.works["w"].ticks["01"], 30);
        assert_eq!(positions(&m, "w"), HashMap::from([("02".into(), (90.0, 20)), ("03".into(), (40.0, 60))]));
        // A position set after the Tick (watched again) stays.
        let mut b = Marks::default();
        b.works.insert("w".into(), WorkMarks { positions: Positions::from([("01".into(), pos(70.0, 51))]), ..Default::default() });
        m.merge(b);
        assert_eq!(positions(&m, "w")["01"], (70.0, 51));
    }

    /// Carry joins positions as merge does: the later-set one stays, not the other Work's.
    #[test]
    fn carrying_keeps_the_later_position_and_none_a_tick_ends() {
        let mut m = Marks::default();
        m.works.insert("old".into(), WorkMarks { positions: Positions::from([(ONE_FILE.into(), pos(300.0, 9)), ("x".into(), pos(40.0, 5))]), ..Default::default() });
        m.works.insert("new".into(), WorkMarks { ticks: Ticks::from([("x".into(), 6)]), positions: Positions::from([(ONE_FILE.into(), pos(100.0, 3))]), ..Default::default() });
        m.carry("old", "new");
        assert_eq!(positions(&m, "new"), HashMap::from([(ONE_FILE.into(), (300.0, 9))]));
        // A renamed drive or folder (rekey) takes the position with it.
        m.works.insert("000000AB:/Films/f.mkv".into(), m.works["new"].clone());
        m.rekey(&["000000AB:".into()]);
        assert_eq!(positions(&m, "000000AB:Films/f.mkv")[ONE_FILE], (300.0, 9));
    }

    /// A Tick drops the item's position, even one set after an older Tick of it; an untick keeps it.
    #[test]
    fn a_tick_drops_the_items_position() {
        let mut m = Marks::default();
        m.works.insert("w".into(), WorkMarks {
            ticks: Ticks::from([("01".into(), 5)]),
            positions: Positions::from([("01".into(), pos(40.0, 9)), ("02".into(), pos(40.0, 9))]),
            ..Default::default()
        });
        m.tick("w", &["01".into()], true);
        m.tick("w", &["02".into()], false);
        assert_eq!(positions(&m, "w")["02"], (40.0, 9));
        assert_eq!(positions(&m, "w")["01"].0, 0.0, "at 0 s, dated");
        // Unticked again, a backup older than the Tick still brings no position back.
        m.forget(&[], &[("w".into(), "01".into())]);
        let mut b = Marks::default();
        b.works.insert("w".into(), WorkMarks { positions: Positions::from([("01".into(), pos(90.0, 20))]), ..Default::default() });
        m.merge(b);
        assert_eq!(positions(&m, "w")["01"].0, 0.0);
    }

    /// Remove from In progress: the Works' positions go, their Marks and Ticks stay.
    #[test]
    fn forgetting_positions_keeps_marks_and_ticks() {
        let mut m = Marks::default();
        m.works.insert("a".into(), WorkMarks { mark: mark("next", 1), positions: Positions::from([("01".into(), pos(40.0, 9))]), ..Default::default() });
        m.works.insert("b".into(), WorkMarks { positions: Positions::from([(ONE_FILE.into(), pos(40.0, 9))]), ..Default::default() });
        m.forget_positions(&["a".into(), "b".into()]);
        assert!(m.works.values().all(|r| r.positions.values().all(|p| p.at == 0.0 && p.set > 9)));
        assert!(m.mark("a").is_some());
    }

    #[test]
    fn version_3_reads_with_no_positions() {
        let mut v = serde_json::json!({"v":3,"works":{"a":{"ticks":{"x":7}}}});
        crate::stored::upgrade_marks(&mut v);
        assert_eq!(v["v"], 4);
        let m: Marks = serde_json::from_value(v).unwrap();
        assert!(m.works["a"].positions.is_empty());
    }
}
