# The Keeper owns the catalog, the settings and their lock order

Its part on the stamp is superseded on 2026-12-12 by
`decisions/2026/12/12/each-section-has-its-own-stamp.md`: a read raises the stamp of only the
Sections it changed, and a part names its Section's stamp.

Its part on the workers is superseded on 2026-12-13 by
`decisions/2026/12/13/one-job-queue-plans-each-section.md`: `changed` names the Sections to plan
again, and the three workers share one Job queue.

## Context

About seven commands in `src-tauri/src/lib.rs` repeated the same steps by hand: take the
catalog's lock, then the settings' lock, refuse while a read runs, save, raise the stamp and plan
the thumbnails, details and shots again (`scan`, `drives_away`, `forget_folder`, `rename_section`,
`split_folder`, `put_back`). A source-text test guarded the lock rule and could not see a lock
taken in a called function. No test built the app's state or called a command. A second read was
refused with "A scan is already running.", so the Folder watcher (issue #5) would have been an
eighth copy and would have been refused where it should wait its turn (issue #21).

## Investigation

Three interfaces were drawn side by side: one `apply(Change)` entry point; one method per
change with a settings guard; ports with locks reached only through closures. All three put the
lock order, the saves, the stamp, the queue and what follows a change behind one seam, with the
data folder, the drives and the workers as inputs.

## Decision

`src-tauri/src/keeper.rs` holds the catalog, the settings, the catalog's stamp and the read
queue. Commands read their arguments and call it.

- **Changes:** `read(only, under)`, `forget(id)`, `rename(id, name)`, `split(key, kind, at)`,
  `put_back(id, kind, views)`, and `mark_away(present, reads_before)` with `read_count()` for the
  drive check. Each takes the catalog's lock before the settings', lets the settings go before
  the catalog is saved, and saves the catalog under its lock, so the file never holds an older
  catalog than the app shows and two changes reach it in the order they were made. A read is the
  exception: it saves the catalog it made before it takes the lock and shows it, so no reader
  waits for that save; while a read runs or waits every other change is refused, so nothing else
  writes the file. A read that cannot save changes nothing the app shows.
- **What each change does**, as the commands did before:

  | Change | Settings saved | Catalog saved | Stamp raised | Workers told |
  |---|---|---|---|---|
  | read | when a Folder kind was lost | yes | yes | yes |
  | mark_away | no | when a Section was marked | no | when a Section was marked |
  | forget | yes | yes | yes | no |
  | rename | yes | yes | no | no |
  | split, put_back | yes | no | no | no |

- **Drives** are listed before any lock is taken, so a drive slow to answer holds up no command.
- **Reads queue:** a read asked for while another runs or waits waits its turn, first come
  first served, and runs as asked. Different reads are never merged; a read asked for exactly as
  one still waiting (the same Section and folder) joins it and gets its result, so a page
  reloaded during a read, which asks twice, costs one read after it, not two. Forget, rename,
  split and put back are still refused while a read runs or waits, with the same words.
- **Inputs:** the data folder, a function that lists the drives (called again for a folder not
  found, so a drive taken away mid-read is not connected, not gone), and the workers:
  `changed(&Catalog)` plans the thumbnails, details and shots; `progress` and `kinds_lost` are
  the page's events; `cache()` is the cache folder a read leaves out.
- **Everyone else:** `settings()` gives the settings' guard; `with_catalog(|catalog, stamp| ...)`
  lends the catalog, read-only. Taking the catalog, or calling a change, on a thread that holds the
  settings' guard panics in tests and the dev app, since the other order can deadlock; a package
  logs it instead, as a panic would leave the settings' lock poisoned. The workers are told with
  no lock of the Keeper's held.
- A command that calls `with_catalog` or a change may wait for a catalog save of about 1 s, so
  it is `#[tauri::command(async)]` or an `async fn`; `the_keeper_is_called_off_the_main_thread`
  in `lib.rs` checks a command's own body for that.

## Risks

- A read waiting in the queue holds one thread of the blocking pool, and forget and rename stay
  refused until the queue is empty. The page sends no read while one runs; the Folder watcher
  (issue #5) must not send one per file it sees, or it needs a cap on the queue.
- A second read the page sends while one runs, which only a race at start allows, now runs after
  it where it used to fail with an error. A page reloaded during a read used to fail its read
  with that error and stay on "Reading" for good; now it waits and then reads.
- Two reads in a row can reply with their heads out of order; the stamp `catalog_part` checks
  sends the page back to the newer heads.
- A command that held the settings' guard and then took the catalog used to wait; now it panics
  in tests and the dev app. The tests and the gate find such a command.
- The check that commands calling the Keeper are async reads the source text: a call through a
  helper it does not list is not seen.

## Alternatives considered

- **Refuse a second read, as before:** the Folder watcher would fail where it should wait.
- **Merge different waiting reads:** fewer reads, more rules; it fits inside the Keeper later.
- **A copy-on-write snapshot for readers:** no reader waits for a save, but two catalogs at peak
  and a whole-catalog copy on a forget or rename; its own change, measured on its own.
- **One `apply(Change)` entry point:** six change types and a sealed trait for the same calls.
