# Marks keep one record per Work

Superseded in part on 2026-12-14 by `decisions/2026/12/14/the-player-keeps-where-the-person-stopped.md`:
the Work record has a fourth field, the positions, and `marks.json` is version 4; merge and carry
drop a position a Tick on either side ends before the Tick dates join.

## Context

`marks.json` version 2 kept a Work's Mark, Ticks and time opened in three maps keyed by Work id.
Each operation that moves or joins Marks (adding a backup, moving an Orphaned Mark, forgetting one,
rewriting old whole-drive keys) listed the maps by hand, and about a dozen commands repeated the
lock, the change, the save and the copy. A note on a Work (#10) or a place to resume (#7) would be
a fourth map and edits in each of those places; a missed one loses that field after a rename. The
orphan rule (which Works a gone Work's Marks keep as an Orphaned Mark) was written in both the Rust
core and the page.

## Investigation

- Review's choices belong to a Photo, keyed by its Section and path. An Event's Work id changes
  when the Photos gap changes, so a choice kept under the Event would need carrying on every read.
- Fields differ in how they join. From a backup the later Mark stays, a Tick both have keeps the
  earlier date, and the later time opened stays; moved onto another Work, that Work's own Mark and
  Tick dates stay. So each field needs its own rule for both, written once.
- A feature the person can switch off (`seq:138`, planned) still owns its data. If moving,
  merging, renaming and forgetting skipped a switched-off feature's field, its data would stay
  under the old Work id and be lost to the Work.
- Versioned data files (`decisions/2026/12/13/storeddata-files-are-versioned-and-brought-from-an-older-copy.md`)
  give the upgrade: the old file is kept as `marks.v2.json` before the step runs, and a newer file
  stops the app.
- The upgrade writes `marks.json` at the first start, where a program holding the file (a sync
  client, a virus checker) can stop the write. The file is then read as version 2 and upgraded in
  memory, so a failed write never sets the Marks aside.

## Decision

- `marks.json` version 3 is `{v: 3, works: {<Work id>: {mark?, ticks?, opened?}}, review}`. A Work
  record holds what the person keeps on one Work; a field holding nothing is left out, and a record
  holding nothing is dropped. Review's choices stay their own map, by Photo.
- Each field of the record says how it joins a backup's (`merge`), how it joins a Work moved onto
  this one (`carry`), when it is empty, and whether it alone keeps a gone Work as an Orphaned Mark.
  The record's own merge, carry and orphan rule are made from its fields' (`marks.rs`
  `work_record!`), so a new field is one line there. Every field is moved, merged, rekeyed and
  forgotten, whether a feature that uses it is switched on or off.
- The orphan rule: every field but the time opened keeps a gone Work as an Orphaned Mark.
- A Marks backup carries the same version. An older backup, or an older copy's own `marks.json`,
  is upgraded by the same steps before it is added; a newer one is refused.
- One Marks store (`MarksStore`) owns the lock, the save after each change and the copy handed to
  the page. The page reads the record only through `src/lib/progress.ts`.

## Risks

- Marks cannot be made again. The upgrade keeps the version 2 file; an app older than this one
  refuses the version 3 file rather than reading it in part.
- Rewriting old whole-drive keys onto a key that has a record already now carries the old record
  onto it, field by field, where version 2 kept the new key's map entry and dropped the old one.
  Only Ticks the new key did not have are added, and the later time opened stays.
- An app of the same version reads a field it does not know and drops it at its next save. So a
  field added to the record raises the file's version with an upgrade step, and an older app
  refuses the file instead (`the_record_fields_go_with_the_version` in `marks.rs`).

## Alternatives considered

- Keep the three maps on disk and make one record only in memory: no upgrade, but each later field
  is a file change again, and the file and the code describe different shapes.
- Review's choices inside the Work record: rejected for the Event id reason above.
- A time opened alone counted as an Orphaned Mark: more rows on the Marks page for Works that were
  only looked at.
