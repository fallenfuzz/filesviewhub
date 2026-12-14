// Work progress: what the person keeps on each Work in Marks, its Work record (its Mark, Ticks,
// time opened and where the person stopped), and what they add up to (items done, the next item,
// where to resume, the time left, In progress). The only
// page module that reads the Marks' shape: the cards, the dialog, Home's lists and Settings read
// it through here.
// A plain module (no runes), so `npm test` loads it (`scripts/progress.test.mjs`).
import { keyOf, mains, playable, tickable, tickKeys, type Detail, type Item, type Mark, type Marks, type Position, type Work, type WorkMarks } from './model'

/** Marks with nothing kept. */
export const noMarks = (): Marks => ({ v: 4, works: {} })

const has = (t: Record<string, number> | undefined): t is Record<string, number> => !!t && Object.keys(t).length > 0
/** A Work's own Mark, by its id. */
export const markOf = (m: Marks, id: string): Mark | undefined => m.works[id]?.mark
/** A Work's own Ticks, by its id: each ticked item's Tick key with when it was ticked. */
export const ownTicks = (m: Marks, id: string): Record<string, number> | undefined => { const t = m.works[id]?.ticks; return has(t) ? t : undefined }
/** Every Work with a Mark, as [Work id, Mark]. */
export const marked = (m: Marks): [string, Mark][] => Object.entries(m.works).flatMap(([id, r]) => r.mark ? [[id, r.mark] as [string, Mark]] : [])
/** Every Work with Ticks, as [Work id, Ticks]. */
export const ticked = (m: Marks): [string, Record<string, number>][] =>
  Object.entries(m.works).flatMap(([id, r]) => has(r.ticks) ? [[id, r.ticks] as [string, Record<string, number>]] : [])
/** The orphan rule (`marks.rs` `Record::orphan`): a Work record that keeps its Work, once gone, as
 * an Orphaned Mark. Every field but the time opened and the positions does, so a field added later
 * counts with no change here. */
export const keepsOrphan = (r: WorkMarks | undefined) => !!r && Object.entries(r).some(([k, v]) =>
  k !== 'opened' && k !== 'positions' && v != null && (typeof v !== 'object' || Object.keys(v).length > 0))
/** Every Work whose record would keep it as an Orphaned Mark. */
export const keptIds = (m: Marks) => Object.entries(m.works).filter(([, r]) => keepsOrphan(r)).map(([id]) => id)
/** Some Work was opened from the app: Home's Recently opened has something to clear. */
export const anyOpened = (m: Marks) => Object.values(m.works).some(r => r.opened)
/** How many Marks, ticked items and Review choices are kept. */
export const held = (m: Marks) => ({
  marks: marked(m).length,
  ticks: ticked(m).reduce((n, [, t]) => n + Object.keys(t).length, 0),
  review: Object.keys(m.review ?? {}).length,
})
/** Nothing kept at all: no Work record and no Review choice. */
export const isEmpty = (m: Marks) => !Object.keys(m.works).length && !Object.keys(m.review ?? {}).length

/** Of copies of one Work in a merged Section, the id a card keeps: the copy with the newest Mark,
 * else the first, so the last Mark the person set is the one it shows. */
export function keptOf(ids: string[], m: Marks): string {
  let kept = ids[0], at = -Infinity
  for (const id of ids) { const x = markOf(m, id); if (x && x.at > at) { kept = id; at = x.at } }
  return kept
}
/** A Work's Ticks: in a merged Section, those of every copy of it, each at its earliest date as
 * a backup's are. A Work with no copies gets its own record, not a new one. */
export function ticksOf(w: Work, m: Marks): Record<string, number> | undefined {
  if (!w.copies?.length) return ownTicks(m, w.id)
  let out: Record<string, number> | undefined
  for (const id of [w.id, ...w.copies]) for (const [k, at] of Object.entries(ownTicks(m, id) ?? {})) {
    out ??= {}
    out[k] = k in out ? Math.min(out[k], at) : at
  }
  return out
}
/** The ids clearing a Work's Mark writes to: its own, and each copy with a Mark. */
export const markedIds = (w: Work, m: Marks) => [w.id, ...(w.copies ?? []).filter(c => markOf(m, c))]
/** The items a Tick writes to a Work's own id: those it and its copies have not ticked yet. */
export const tickAdds = (w: Work, keys: string[], m: Marks) => { const t = ticksOf(w, m) ?? {}; return keys.filter(k => !(k in t)) }
/** The ids an untick of these items writes to: the Work's own, and each copy that has any of them. */
export const untickIds = (w: Work, keys: string[], m: Marks) =>
  [w.id, ...(w.copies ?? []).filter(c => keys.some(k => k in (ownTicks(m, c) ?? {})))]

/** When a Work, or a copy of it on another drive, was last opened from the app; 0 for never. */
export function openedAt(w: Work, m: Marks) {
  let t = m.works[w.id]?.opened ?? 0
  for (const c of w.copies ?? []) t = Math.max(t, m.works[c]?.opened ?? 0)
  return t
}

/** In progress: a Work with some of its items ticked, or a position that holds, and no Done mark;
 * one with every item ticked stays until it is marked Done. The time of its latest Tick or
 * position, or -1 when it is not in progress; `done` false leaves the Done mark out. */
export function inProgressAt(w: Work, m: Marks, done = true) {
  if (done && markOf(m, w.id)?.m === 'done') return -1
  const t = ticksOf(w, m)
  const ticks = t && tickable(w) ? tickKeys(w).filter(k => k in t).map(k => t[k] ?? 0) : []
  const sets = Object.values(positionsOf(w, m)).map(p => p.set)
  return ticks.length || sets.length ? Math.max(...ticks, ...sets) : -1
}

/** A position under this many seconds holds nothing to resume (`marks.rs` `KEPT_AFTER`): one at 0 s
 * is a finish or a removal, kept so an older one from a backup does not come back. */
const KEPT_AFTER = 30
/** The key of a single-file Work's position (`marks.rs` `ONE_FILE`). */
export const ONE_FILE = '*'
/** The key item `i`'s position is kept under: its Tick key, or the fixed one in a single-file Work,
 * so the position stays when the file is renamed and the person moves its Mark. */
export const placeKey = (w: Work, i: Item) => w.is_folder ? keyOf(i) : ONE_FILE
/** A position that holds, with the item it is in. */
export type Held = Position & { item: Item }
/** The positions of a Work and its copies that hold, by key (`marks.rs` `Position`): its file is
 * still in the Work with the same size (a single-file Work's one file, whatever its name), and it
 * was set after the latest Tick of its item. Of copies, the later-set one. An Event has none. */
export function positionsOf(w: Work, m: Marks): Record<string, Held> {
  const out: Record<string, Held> = {}
  if (w.event) return out
  const ids = [w.id, ...(w.copies ?? [])]
  const ended = (k: string) => Math.max(-1, ...ids.map(id => m.works[id]?.ticks?.[k] ?? -1))
  for (const id of ids) for (const [k, p] of Object.entries(m.works[id]?.positions ?? {})) {
    const item = w.is_folder ? mains(w).find(i => keyOf(i) === k && i.rel === p.file) : k === ONE_FILE ? mains(w)[0] : undefined
    if (!item || p.at < KEPT_AFTER || item.size !== p.size || ended(k) >= p.set || (out[k] && out[k].set >= p.set)) continue
    out[k] = { ...p, item }
  }
  return out
}
/** Each key's file as the player plays it (`playlist.ts` `queueOf`): its first Video or Audio
 * file, else its first main item, in the Work's order. */
function filesOf(w: Work): Map<string, Item> {
  const files = new Map<string, Item>()
  for (const i of mains(w)) {
    const k = placeKey(w, i)
    if (!files.has(k) || (!playable(files.get(k)!.ext) && playable(i.ext))) files.set(k, i)
  }
  return files
}
/** Where a Work resumes: its latest position that holds, else its first item with no Tick, else
 * its first item, at 0 s; a lesson's playable file, never a handout before it. */
export function resumeOf(w: Work, m: Marks): { item: Item; at: number } | undefined {
  const last = Object.values(positionsOf(w, m)).sort((a, b) => b.set - a.set)[0]
  if (last) return { item: last.item, at: last.at }
  const files = [...filesOf(w)]
  const t = tickable(w) ? ticksOf(w, m) ?? {} : {}
  const item = (files.find(([k]) => !(k in t)) ?? files[0])?.[1]
  return item && { item, at: 0 }
}
/** Where item `i` starts when played: its position, when one holds in that very file, else 0. */
export function startOf(w: Work, i: Item, m: Marks) {
  const p = positionsOf(w, m)[placeKey(w, i)]
  return p && p.item.path === i.path ? p.at : 0
}
/** The time left in a Work, in seconds: over its items with no Tick, each key once, the length less
 * the position that holds. Unknown while any of their lengths is. */
export function timeLeft(w: Work, m: Marks, details: Record<string, Detail>): number | undefined {
  const t = tickable(w) ? ticksOf(w, m) ?? {} : {}
  const held = positionsOf(w, m)
  let left = 0
  for (const [k, i] of filesOf(w)) {
    if (k in t) continue
    const p = held[k]
    const s = details[(p?.item ?? i).path]?.s
    if (s == null) return undefined
    left += Math.max(0, s - (p?.at ?? 0))
  }
  return left
}
/** Whether the player keeps where it stopped in `i` and ticks it at its end: `i` is a lesson, track
 * or the file of Work `w`, and `w` is no Photos Event. A file not on a card, or a handout, keeps none. */
export const keepsPlace = (w: Work | undefined, i: Item) => !!w && !w.event && mains(w).some(x => x.path === i.path)
/** The ids Remove from In progress writes to: the Work's own and each copy's that keep a position. */
export const positionIds = (w: Work, m: Marks) => [w.id, ...(w.copies ?? [])].filter(id => Object.keys(m.works[id]?.positions ?? {}).length)
/** Marks with Work `id`'s record as the core gave it back (none: it holds nothing now); the rest
 * stay the same objects. */
export function withRecord(m: Marks, id: string, r: WorkMarks | null): Marks {
  const works = { ...m.works }
  if (r && Object.keys(r).length) works[id] = r
  else delete works[id]
  return { ...m, works }
}

/** A Work's items done: its Tick keys ticked, of how many. Only a folder Work's lessons, tracks
 * or titles take Ticks (`decisions/2026/09/29/ticks-offer-the-mark-never-set-it.md`); any other
 * Work has none. */
export function doneOf(w: Work, ticks: Record<string, number> | undefined) {
  const keys = tickable(w) ? tickKeys(w) : []
  return { done: ticks ? keys.filter(k => k in ticks).length : 0, of: keys.length }
}
/** The next item: a Work's first main item with no Tick, in its own order; none once all are ticked. */
export const nextItem = (w: Work, ticks: Record<string, number>): Item | undefined =>
  mains(w).find(i => !(keyOf(i) in ticks))
