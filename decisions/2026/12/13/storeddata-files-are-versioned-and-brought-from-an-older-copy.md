# StoredData files are versioned, and a new copy brings the data of an older one

## Context

StoredData sits next to the app (`decisions/2026/10/07/app-data-in-storeddata-next-to-the-app.md`),
so an update keeps it only when the new app lands in the old folder. Windows' Extract All offers a
new folder named after the zip, so a new version unpacked there starts empty, and the Marks look
lost. Each StoredData file also checked its version its own way: a newer catalog was set aside as
damaged, the settings' `v` was never read, the Marks were forced to version 2, so fields a newer
app wrote were dropped at the next save, and only `moves.json` was flushed to disk.

## Investigation

- An updater means a network call (`decisions/2026/10/05/nothing-hidden-no-network-by-default.md`)
  and a download to trust. Copying the old StoredData needs neither.
- Finder's Replace on a folder dragged over the old one deletes the old folder, StoredData with
  it. No code in the app runs before that, so only the README can prevent it.
- A file a newer app wrote holds fields this app does not know. Saving it again drops them, so
  the only safe answers are to not open it, or to leave it as it is.
- The catalog and the caches are made again by reading the folders. The settings, the Marks, the
  chosen covers and Review's move journal are not.

## Decision

- Every StoredData file has a version `v`; a file with none is version 1, and a `v` that is not a
  whole number is read as newer than any. The version goes up on any change to the file's shape.
  An app opens only versions up to its own, so it never has to keep fields it does not know.
- One module (`stored.rs`) owns each file's version and its upgrade steps, in order. `run()` calls
  its one open step. Before a file is upgraded, the old one is kept as `<name>.v<N>.json` next to
  it, never overwritten. The catalog keeps no such copy: reading the folders makes it again.
- A settings, Marks, covers or moves file of a newer version stops the app: it says which file and
  which version wrote it, saves nothing (the cache indexes neither), and closes. A newer catalog is parked as
  `catalog.v<N>.json` and the folders are read again. A cache index of another version is made
  again, as before.
- One FilesViewHub at a time uses a StoredData folder: it holds `app.lock` while it runs, and a
  second one says so and closes. A restart after a bring waits for the old process to let go.
- The settings, the Marks, `covers.json`, the cover pictures and `moves.json` are flushed to disk
  at every save, the folder too on Linux and macOS. One of them missing while its whole `.tmp`
  is there (a save cut short on FAT) takes the `.tmp`. The catalog and the caches are not
  flushed: they are large, saved often, and made again.
- While the new copy has no checked folder and no Mark, its first screen offers "Bring my data
  from an older copy". The person picks the old app folder or its StoredData. The app shows the
  size and the programs its settings open types in, copies only the data files, `Covers` and
  `Cache` (names in any case; never the window's files, the log or a lock) into `Brought/`, drops
  a cache folder on a network share or a drive not here, and restarts; the open step
  then moves it into place before anything else reads StoredData, setting aside what each name
  held in `Replaced-<time>`, kept for the person to delete. If this copy has data of its own by then, the copy is kept as
  `Brought-not-used-<time>` and nothing is replaced. An older copy that runs or has a move not
  finished is not brought. The old folder is never changed and stays as a backup. Once the new
  copy has data, Add from a backup in Settings, Marks takes the older copy's `marks.json`.
- The README says to unpack over the old folder, and on a Mac to replace only `FilesViewHub.app`.

## Risks

- A copy cut short (power, a full disk) leaves `Brought/` without its done marker; the next start
  deletes it and offers the copy again. Moving into place cut short is finished at the next start.
- A build before this one honours no `v` and takes no lock, so running it on data a later version
  wrote can still drop fields.
- An older copy whose window is open is seen on Windows only (WebView2's lockfile); on Linux and
  macOS a running build before this one is not, and the confirm asks to close it first.
- Bringing a large cache takes as long as copying it; the size shown first says so.
- Going back to an older version after an upgrade stops at the message until the person uses the
  newer version again or puts back a kept `<name>.v<N>.json` by hand.

## Alternatives considered

- An updater that downloads the new version: a network call to ask for, a download to check, and
  a running app to replace on three systems.
- README text alone: leaves the Extract All trap in place.
- Park a newer file and start empty: never blocks, but looks exactly like lost Marks.
- Keep the fields a newer app wrote (a catch-all map in each file): every type carries it, and an
  older app still cannot keep what those fields mean in step.
