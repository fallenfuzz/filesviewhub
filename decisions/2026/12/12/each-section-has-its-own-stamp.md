# Each Section has its own stamp

## Context

The page asks for the catalog in two steps: the heads of every Section, then each Section's Works
and unlisted files in parts (`src-tauri/src/packed.rs`). One stamp numbered the whole catalog: each
part named it, and a read of any Section refused every part asked for after it. So the page took
every Section again after each read, even a read of one folder, and a Folder watcher (issue #5)
that reads one Section would send the whole catalog each time (issue #24).

## Investigation

- A stamp per Section raised on every read would still send every Section after Refresh, since
  Refresh reads them all.
- Comparing a Section's new Works and unlisted files with the ones it replaces costs one pass over
  them, after the read has walked every file on disk; the read is the slow part by far.
- A hash per Section sent in the heads would cost the same pass on every heads request, not once
  per read.

## Decision

- The Keeper keeps a stamp per Section, beside the catalog's. A read gives a Section the catalog's
  new stamp only when its Works or unlisted files differ from the ones it replaces; otherwise the
  Section keeps its stamp. A Section no read has changed since the app started is at 0.
- Forget, rename and a Drive marked not connected change only a Section's head (or drop it), so
  they leave the Sections' stamps as they are.
- The heads carry each Section's stamp (`stamp`, never written to `catalog.json`). A part names
  its Section's stamp and is refused when that Section changed since; a change to another Section
  no longer refuses it.
- The page asks again only for the Sections whose stamp it does not hold.

## Risks

- A read compares each Section's Works once more: 8 ms for 150,000 equal Works in a release
  build, in the read's own thread, never the page's.
- The page must keep the Works it holds with the stamp they came with; a Section it holds under a
  wrong stamp would show old cards until the next change to it.

## Alternatives considered

- One stamp for the catalog, as before: every read sends every Section.
- A hash of each Section in the heads: the same pass on every heads request.
- A stamp raised on every read of a Section: Refresh sends everything though nothing changed.
