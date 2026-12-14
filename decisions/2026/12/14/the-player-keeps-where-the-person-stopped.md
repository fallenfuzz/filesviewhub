# The player keeps where the person stopped; playing to the end ticks the item

## Context

The player (#36, `decisions/2026/12/13/video-and-audio-play-inside-the-app.md`) knows the position
in each file it plays, so a lesson can resume where it stopped, a course can show the time left,
and an item played to its end can take its Tick. Marks keep one record per Work
(`decisions/2026/12/13/marks-keep-one-record-per-work.md`), which takes a new field in one line.
The Tick is set only by hand so far (`decisions/2026/09/29/ticks-offer-the-mark-never-set-it.md`).

## Investigation

- A position is written often while something plays. Sending the whole Marks back to the page on
  each save, as the other Marks commands do, costs in proportion to the library on every save.
- The web view fires `pause` just before `ended` at an item's end, and a closed player's element
  can still be read as it goes. The window lets go of what it played before the player's last
  report on close, so the report must carry its Work.
- A backup can hold a position older than a Tick the app has now. Ticks merge to the earlier date,
  so a rule checked after the merge would bring back an old position once the backup's Tick is
  older than the position.
- A single-file Work's file name is part of its id; a renamed film keeps its record only through a
  carry, and its file's path changes with it.

## Decision

- The Work record gets `positions`, by Tick key: the file (its path from the Work's folder), the
  time in it in seconds, its size and when it was set. A single-file Work's is under `*`.
  `marks.json` is version 4; version 3 reads with none.
- A position is kept only past the first 30 s. A finish, Remove from In progress, or a stop
  under 30 s in an item that had a position sets it to 0 s with that date: it holds nothing to
  resume, and as the later-set one it wins over an older position from a backup, in a Work that
  takes no Ticks and for a lesson ticked before too. A position holds only while its file is in
  the Work with the same size (a single-file Work's one file, whatever its name) and it was set
  after the item's latest Tick.
- Merge and carry keep the later-set position, and first drop one set at or before the later of
  both sides' Tick dates for its item, before the Tick dates join. Ticking an item sets its
  position to 0 s, dated, so none comes back once the Tick is taken off. A position alone makes no
  Orphaned Mark.
- The player keeps a position, and ticks, only for a lesson, track or file of the Work playing; a
  file not on a card or a handout played from the Work's dialog keeps none.
- The player saves on pause, on close, on moving to another item and every 30 s while it plays,
  once the item has played: a file that failed or was closed while loading keeps its position.
  `set_position` and `end_item` run off the main thread and return only the Work's record. Saves
  run one after another; a failed one is logged by the core and tried again after 10 s, no toast.
- The end is `ended`, or a pause or close in the last 10 s of an item over a minute; a save every
  30 s while it plays is never the end. It ticks the item in a Work that takes Ticks and sets its
  position to 0 s; it never sets a Mark.
- Photos Events, their clips and Files not on a card keep no position and set no Tick.
- Resume: the latest position that holds, else the first item with no Tick, else the first item.
  Time left: over the items with no Tick, each Tick key once, the length less the position.
- In progress counts a position that holds and sorts by the later of the latest Tick and position.
  Remove from In progress, in a card's menu, sets the Work's positions to 0 s; its Ticks stay.
- The page reads all of it only through `src/lib/progress.ts`.

## Risks

- An app older than this one refuses `marks.json` version 4.
- A crash or a closed window loses at most the last 30 s of a position.
- A Work's positions at 0 s, and those of Works gone from the catalog, stay in `marks.json` until
  Clear all marks; they make no Orphaned Mark, so Settings, Marks does not list them.
- A Work kept In progress by its Ticks stays there after Remove from In progress.
- A file changed in place to the same size keeps a position that may no longer fit it.

## Alternatives considered

- Send the whole Marks on each save: simple, but its cost grows with the library on every save.
- Check the Tick rule after the merge: brings back an old position from a backup older than a
  finish.
- Remove a finished or removed position: a backup older than the finish of a film, or of a lesson
  watched again after its Tick, brings it back.
- Key a single-file Work's position by its file name: a renamed film would lose it on carry.
- Save on every `timeupdate`: a write several times a second for no gain over 30 s.
