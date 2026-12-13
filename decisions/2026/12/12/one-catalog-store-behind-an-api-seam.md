# One catalog store in each window, behind an api seam

Superseded on 2026-12-13 by `decisions/2026/12/13/heads-carry-the-catalogs-version.md`: heads carry the catalog's version and the store drops older ones, so heads applied last no longer win.

## Context

Each window held its own catalog, Marks and thumbnails and asked the core for them itself:
`App.svelte` in about ten places, `ReviewWindow.svelte` in its own `fresh()`, through `api.ts`,
whose roughly 100 `invoke` wrappers sat in one file with the catalog's types and the Work rules. A
read sent the whole catalog again. After a new catalog the open Work's dialog kept the old Work,
and the 10 s drive check was a second path that changed the catalog. A live update from the Folder
watcher (issue #5) had no one place to land, and no test could drive the page's catalog without
Tauri (issue #24).

## Investigation

- **The seam.** An interface over all of `api` would need an in-memory version of every command,
  a fake of the whole core that no test needs. The store needs nine: the heads, the two kinds of
  part, the three commands that return heads (read, forget, rename), the drive check, the Marks and
  the thumbnails. Two versions make it real: the Tauri `api` object, which has them among its other
  commands, and `MemoryApi`, which serves Sections packed as the core packs them, seeded from
  `scripts/packed.fixture.json`.
- **The store.** One class per window with a rune mirror, against a store per kind of data
  (catalog, Marks, thumbnails). One class keeps the order of a catalog change and what follows it
  in one place; the mirror keeps runes out of it, so `node --test` loads it.
- **An open Work.** `sel` and `pinned` in `Library.svelte` already hold Work ids. Only the dialog's
  `opened` held a Work object; it is found again by id in its Section as shown (merged Sections
  included), and closes when the Work is gone.

## Decision

- `src/lib/model.ts` holds the catalog's shapes and the Work rules; it loads no Tauri.
- `src/lib/store.ts` holds `CatalogApi` and `CatalogStore`. The store takes these changes: `load`
  (the catalog as the core holds it, at the start and when the other window changed it), `read`,
  `forget`, `rename`, `apply(heads)`, `drivesAway`/`away(ids)`, `setMarks`/`loadMarks`,
  `setThumbs`/`loadThumbs`/`gotThumbs`. A Section held at the stamp the heads give keeps its Works
  and unlisted files (`decisions/2026/12/12/each-section-has-its-own-stamp.md`); only the others
  are asked for. A Section changed while it is sent starts again from new heads, the Sections
  already taken kept. A catalog change asked for earlier and done later than another is dropped.
- `src/lib/store.svelte.ts` makes each window's store over the Tauri `api` and mirrors it in
  `held`: the catalog and the Marks `$state.raw`, the thumbnails added in place. Both windows read
  `held` and change these only through `store`.
- `src/lib/memory.ts` is the in-memory `CatalogApi`; `scripts/store.test.mjs` drives the store on it.

## Risks

- A window that writes its own copy of the catalog or the Marks would be overwritten at the next
  change from the store; the runbook in `AGENTS.md` says to go through `store`.
- The thumbnails are held twice in each window, the store's record and the mirror's proxy:
  one more record of up to one key per Work, the Thumb objects shared.
- Replies to separate commands can arrive out of the order the core made them; heads applied
  last win, as the whole catalog did before. Issue #32 gives heads a version to drop older ones.
- Finding the open Work again runs the shown Sections once per catalog change while a dialog is
  open: one pass over the catalog, as each view's cards already are.

## Alternatives considered

- One interface over every command, with an in-memory version of each: a fake core, no test for it.
- A store per kind of data: the order between a read and its Marks and thumbnails split three ways.
- One store shared by both windows in the core: the windows have their own pages, so each needs
  its own copy; sharing it is what the core's catalog already is.
