// The cards a view shows: the shown Sections with the Works of their parts made one list, Home's
// lists by Mark, by date added and by date opened, the filters, search and the counts. A plain
// module (`scripts/cards.test.mjs`): `Library.svelte` passes the catalog, the Marks and the view
// in and draws what comes out.
import type { Catalog, Marks, Section, Work } from './model'
import { relIn } from './model'
import { keptOf, inProgressAt, markOf, openedAt } from './progress'
import { insideOf, partsOf, type Inside } from './inside'
import { byPlace, score, words } from './search'

/** A card: a Work and the shown Section it is in. */
export type Card = { w: Work; s: Section }
/** Home's lists. */
export type HomeList = 'next' | 'progress' | 'done' | 'added' | 'opened'
/** Recently added and Recently opened show this many cards at most. */
export const RECENT = 60

/** The shown Sections (`decisions/2026/10/05/checked-folders-on-any-drive.md`), in the catalog's
 * order: each Section on its own, or with the Works, files and links of those shown inside it,
 * under its own name. `marks` is read only for copies of one Work on two drives, so a Mark set
 * elsewhere does not make the list again. */
export function shownSections(catalog: Catalog, inside: Inside, marks: () => Marks): Section[] {
  const cs = catalog.sections
  return cs.filter(s => !insideOf(cs, inside, s.id)).map(s => {
    const more = partsOf(cs, inside, s.id).slice(1)
    return more.length ? { ...s, online: s.online || more.some(m => m.online), works: joined([s, ...more], marks),
      unlisted: [...s.unlisted ?? [], ...more.flatMap(m => m.unlisted ?? [])], links: [...s.links ?? [], ...more.flatMap(m => m.links ?? [])] } : s
  })
}

/** The Works of a shown Section's parts, the first one's first. Copies of one Work, at the same
 * place with the same size, are one card on both drives. It keeps the id of the copy with the
 * newest Mark, else the first Section's, so a Mark or Tick set on the card lands where it did; it
 * shows the Ticks of every copy, and opens the copy on a connected drive. A different file at the
 * same place stays a card of its own, with its drive shown. */
function joined(home: Section[], marks: () => Marks): Work[] {
  const at = new Map<string, { w: Work; s: Section }[]>()
  for (const s of home) for (const w of s.works) {
    const k = relIn(w.id, s.id)
    at.set(k, [...(at.get(k) ?? []), { w, s }])
  }
  const out: Work[] = []
  for (const here of at.values()) {
    if (here.length === 1) { out.push(here[0].w); continue }
    const bySize = new Map<number, typeof here>()
    for (const x of here) bySize.set(x.w.size, [...(bySize.get(x.w.size) ?? []), x])
    for (const c of bySize.values()) {
      const drives = [...new Set(c.map(x => x.s.drive))]
      if (c.length === 1) { out.push({ ...c[0].w, drives }); continue }
      const id = keptOf(c.map(x => x.w.id), marks())
      const keep = c.find(x => x.w.id === id)!
      const open = keep.s.online ? keep : c.find(x => x.s.online) ?? keep
      out.push({ ...open.w, id: keep.w.id, drives, copies: c.filter(x => x !== keep).map(x => x.w.id) })
    }
  }
  return out.sort(byPlace)
}

/** Every card of the shown Sections, Section by Section in reading order. */
export const cardsIn = (sections: Section[]): Card[] => sections.flatMap(s => s.works.map(w => ({ w, s })))

/** What narrows the cards: a Media, a Mark, the search (trimmed). `sticky`: Works marked while the
 * view is open, which stay in it; `pinned`: the time each of those keeps its place by. */
export interface Filters {
  medium: string; mark: '' | 'next' | 'done'; query: string
  sticky: ReadonlySet<string>; pinned: ReadonlyMap<string, number>
}

/** Whether a card passes the Media and Mark filters. */
export const passes = (w: Work, marks: Marks, f: Filters) =>
  (!f.medium || w.media.includes(f.medium)) && (!f.mark || markOf(marks, w.id)?.m === f.mark || f.sticky.has(w.id))

/** Home's list `t` before the filters, in its own order: newest Mark, latest Tick, newest added
 * or last opened first. A card marked here keeps the place it had (`pinned`) and stays on its
 * list (`sticky`) until the list is opened again. */
export function homeList(all: Card[], marks: Marks, t: HomeList, f: Pick<Filters, 'sticky' | 'pinned'>): Card[] {
  const newestFirst = (rows: { x: Card; t: number }[]) => rows.sort((a, b) => b.t - a.t).map(r => r.x)
  if (t === 'next' || t === 'done')
    return newestFirst(all.filter(({ w }) => markOf(marks, w.id)?.m === t || f.sticky.has(w.id)).map(x => ({ x, t: f.pinned.get(x.w.id) ?? markOf(marks, x.w.id)?.at ?? 0 })))
  if (t === 'progress')
    return newestFirst(all.map(x => ({ x, t: f.pinned.get(x.w.id) ?? inProgressAt(x.w, marks) })).filter(r => r.t >= 0 || f.sticky.has(r.x.w.id)))
  if (t === 'added') return [...all].sort((a, b) => b.w.added - a.w.added).slice(0, RECENT)
  if (t === 'opened') return newestFirst(all.map(x => ({ x, t: openedAt(x.w, marks) })).filter(r => r.t > 0)).slice(0, RECENT)
  return []
}

/** Each card's place in reading order, kept per list of cards: the tiebreak of a search. */
const ranks = new WeakMap<Card[], Map<Work, number>>()
function rankIn(all: Card[]) {
  let r = ranks.get(all)
  if (!r) { r = new Map(all.map(({ w }, i) => [w, i])); ranks.set(all, r) }
  return r
}

/** The cards a list shows. `base` is the list before the filters: the open folder's own Works,
 * Home's list, or with a search from Home every card (`all`). Without a search the filtered
 * list goes through `sort`, the order picked; with one, the best match comes first, then
 * reading order. */
export function shownCards(base: Card[], all: Card[], marks: Marks, f: Filters, sort: (l: Card[]) => Card[]): Card[] {
  const ok = base.filter(({ w }) => passes(w, marks, f))
  if (!f.query) return sort(ok)
  const rank = rankIn(all), ws = words(f.query)
  return ok.map(x => ({ x, r: score(x.w, ws) })).filter(r => r.r > 0)
    .sort((a, b) => b.r - a.r || rank.get(a.x.w)! - rank.get(b.x.w)!).map(r => r.x)
}

/** The counts the library column shows beside Home's lists. */
export function homeCounts(all: Card[], marks: Marks) {
  let next = 0, done = 0, progress = 0
  for (const { w } of all) {
    const m = markOf(marks, w.id)?.m
    if (m === 'next') next++
    else if (m === 'done') done++
    if (inProgressAt(w, marks) >= 0) progress++
  }
  return { next, done, progress }
}

/** The `n` newest cards by date added, in one pass over all of them. */
export function newestOf(all: Card[], n: number): Card[] {
  const top: Card[] = []
  if (n <= 0) return top
  for (const x of all) {
    if (top.length === n && x.w.added <= top[n - 1].w.added) continue
    let i = top.length
    while (i > 0 && top[i - 1].w.added < x.w.added) i--
    top.splice(i, 0, x)
    if (top.length > n) top.pop()
  }
  return top
}
