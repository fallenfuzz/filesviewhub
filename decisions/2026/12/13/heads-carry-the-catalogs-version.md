# Heads carry the catalog's version, and the page drops older ones

## Context

The catalog store (`src/lib/store.ts`) applied heads in the order their replies arrived. Tauri does
not promise that replies to separate async commands (`catalog`, `scan`, `forget_folder`,
`rename_section`) arrive in the order the core made them, so older heads could be applied last and
undo a newer change. The 10 s drive check had the same hole: `away(ids)` greyed Sections, and an
`apply` already on its way with heads taken before `mark_away` put them back to connected. The core
had marked them already, so later drive checks named none, and they showed connected until the
next load (issue #32).

## Investigation

- The Keeper's catalog stamp is raised only when a read changes the Works; Section stamps are taken
  from it (`decisions/2026/12/12/each-section-has-its-own-stamp.md`). Raising it on a rename or a
  drive mark would not change a Section's stamp, but it would mix two meanings in one number.
- The store dropped an apply asked for before one already applied, by request order. That order
  is the page's, not the core's: a command asked for first can carry the newer heads.
- Dropping heads older than a drive check would lose the other changes they carry, such as a
  rename whose reply arrived after the check's.

## Decision

- The Keeper keeps a version of the catalog (`changes`), raised under the catalog's lock by every
  change to it: a read, a forget, a rename, a drive marked not connected. The heads carry it, and
  so does the drive check's reply (`Away`: the ids marked and the version after).
- The store drops heads older than the heads it applied last.
- A drive check newer than the heads applied greys its Sections at once and is kept until heads at
  its version or newer arrive; heads older than it are applied and its Sections greyed again.

## Risks

- A store whose catalog came from a Keeper started again (the app restarted with the page open)
  would hold a version the new Keeper is below. The page and the core start together, so this
  does not arise today.
- Heads at the same version are applied each time they arrive; they say the same.

## Alternatives considered

- The Keeper's stamp as the version: one number with two meanings.
- Dropping every heads older than a drive check: a rename made before it, replied to after it, is
  lost until the next load.
- The request order on the page, as before: the core's order is the one that counts.
