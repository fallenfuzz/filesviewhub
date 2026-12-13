# One Job queue plans each Section

## Context

The thumbnail, details and shots workers (`thumbs.rs`, `details.rs`, `shots.rs`) each had their
own copy of one shape: load and save an index in the cache, a timed loop that sends results and
saves, worker threads, and a `plan(&Catalog)` that emptied the to-do list and filled it again from
the whole catalog. The Keeper told all three after every read and every Drive marked not
connected, so a read of one folder planned the whole catalog three times. A Folder watcher (issue
#5) reads one Section on each file change (issue #27).

## Investigation

- A plan reads every Work of every Section and looks each file key up in the index; with a
  watcher that cost repeats per file change, for Sections the change cannot touch.
- What differs between the three is only what one Section's files give (which jobs, which keys to
  keep, what is ready to show) and what one job does. The index, the order jobs are taken in, the
  busy set, the timed send and save, and dropping entries no file uses are the same code.
- Dropping an index entry when no plan uses its key needs to know whether another Section still
  uses it. A count of plans per key does that in the Section's own keys; a set made from every plan
  would read the whole catalog again.
- A Section read again with no change still has its plan made again: a job that failed for now
  (a tool missing, a file only in the cloud) is tried again on the next read of its Section, as
  before.

## Decision

- `src-tauri/src/queue.rs` is the Job queue: the Index (file key to what it gave, with a version;
  an Index of another version is not used), a plan per Section and one for what belongs to no
  Section (a folder tile's chosen cover), the jobs left with the ones on screen first and the lazy
  ones done only when asked, the busy set, and the threads that do the jobs and send and save on a
  timer. A worker implements `Worker`: its plan for one Section and what one job does.
- The Keeper's `Workers::changed(&Catalog, only)` names the Sections to plan again: those a read
  read, or those a Drive check marked not connected. None plans every Section, at start, after the
  cache moved, and for a cover chosen or a thumbnail made again.
- A plan of some Sections drops the plans of Sections gone from the catalog, and an Index entry
  when no plan uses its file key any more.
- The cache folder is one path every queue shares, so moving the cache moves it for all.

## Risks

- A wrong plan for one Section shows as missing thumbnails, lengths or Similar shots for that
  Section until a whole plan; the queue's tests plan one Section, a file changed, a file gone and
  a Section gone, and check the other Sections' jobs and entries stay.
- Section ids must be unique in the catalog, since plans are kept by Section id; they are, as a
  Section's id is its Checked folder's. A job id (a Work id, or a file's path) must be unique too: a
  job belongs to the last plan that listed it. A Split-out Section is left out of the one it came
  from, so no file is in two Sections.

## Alternatives considered

- Keep three copies and pass each the Sections to plan: three places to fix each bug.
- A set of every key in use, made on each plan: the whole catalog read again on every change.
- One generic job type for all three with no worker trait: the thumbnails' jobs (a Work's sources,
  best first) and the details' (one file) differ in what they hold.
