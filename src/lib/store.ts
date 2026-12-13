// The catalog store: the page's copy of the catalog, the Marks and the thumbnails, one for each
// window, and the only code that asks the core for the catalog. It takes the core's commands as a
// `CatalogApi`: the Tauri one in the app (`api.ts`), an in-memory one in tests (`memory.ts`). It
// asks again only for the Sections whose stamp it does not hold
// (`decisions/2026/12/12/each-section-has-its-own-stamp.md`). Plain TypeScript, no runes: a
// window mirrors it in `store.svelte.ts`.
import type { Catalog, Marks, Section, Thumb, Thumbs, Unlisted, Work } from './model'
import { noMarks } from './progress'
import { sectionOf, unpack, unpackUnlisted, type CUnlisted, type CWork, type Head, type Heads } from './packed'
import { relsOf } from './rels'

/** The core's commands the store calls (src-tauri/src/lib.rs). */
export interface CatalogApi {
  /** Every Section's head, with its stamp. */
  catalog(): Promise<Heads>
  /** Section `id`'s Works from `from`, packed; refused with `CHANGED` when it is no longer at `stamp`. */
  catalogPart(stamp: number, id: string, from: number): Promise<CWork[]>
  /** Section `id`'s unlisted files from `from`, packed; refused as `catalogPart` is. */
  catalogUnlisted(stamp: number, id: string, from: number): Promise<CUnlisted[]>
  /** Reads every checked folder again, or Section `only`, or its folders at `under` (paths from
   * its folder, scan.rs `scan_under`); the heads after. */
  scan(only: string | null, under: string[] | null): Promise<Heads>
  forgetFolder(id: string): Promise<Heads>
  renameSection(id: string, name: string | null): Promise<Heads>
  /** Marks the Sections on a Drive unplugged since they were read not connected; their ids. */
  drivesAway(): Promise<string[]>
  marks(): Promise<Marks>
  thumbs(): Promise<Thumbs>
}

/** What a part asked of a Section changed since says (lib.rs `CHANGED`). */
export const CHANGED = 'The catalog changed while it was sent.'

/** What changed, told to the window: the catalog, the Marks, or the thumbnails (`added` when
 * they were added to those held, none when they were all replaced). */
export type Change = { what: 'catalog' } | { what: 'marks' } | { what: 'thumbs'; added?: Thumb[] }

/** A Work and the Section it is in. */
export interface Found { w: Work; s: Section }

/** The Work with an id in `ids` in Section `sid` of `sections`, or in any of them when it is not
 * there: how an open Work is found again in a new catalog. In a merged Section a card's id is
 * that of the copy with the newest Mark, so a Work listing one of `ids` among its copies counts.
 * None when it is gone. */
export function findWork(sections: Section[], ids: string[], sid?: string): Found | undefined {
  const want = new Set(ids)
  const s = sid === undefined ? undefined : sections.find(x => x.id === sid)
  // The first id first: copies split into cards of their own leave the one opened as it was.
  for (const match of [(w: Work) => w.id === ids[0], (w: Work) => want.has(w.id) || !!w.copies?.some(c => want.has(c))])
    for (const x of s ? [s] : sections) {
      const w = x.works.find(match)
      if (w) return { w, s: x }
    }
  return s ? findWork(sections, ids) : undefined
}

export class CatalogStore {
  catalog: Catalog = { v: 1, sections: [] }
  marks: Marks = noMarks()
  thumbs: Record<string, Thumb> = {}
  thumbsLeft = 0
  /** Called after each change. */
  onchange: (c: Change) => void = () => {}
  /** The stamp of each Section held, by id. */
  private stamps = new Map<string, number>()
  /** Catalog changes asked for, and the newest one applied: an older one done later is dropped. */
  private asked = 0
  private applied = 0

  constructor(private api: CatalogApi) {}

  /** Takes the catalog as the core holds it: at the start, and when another window changed it. */
  async load() { return this.apply(await this.api.catalog()) }
  /** Reads every checked folder again, or one Section or the folder shown under titles `under`:
   * the core reads the folders on disk those titles stand for (`relsOf`), all of the Section
   * when it finds none. */
  async read(only: string | null = null, under: string[] | null = null) {
    const home = only === null ? undefined : this.catalog.sections.find(s => s.id === only)
    const rels = home && under?.length ? relsOf(home, under) : null
    return this.apply(await this.api.scan(only, rels?.length ? rels : null))
  }
  async forget(id: string) { return this.apply(await this.api.forgetFolder(id)) }
  async rename(id: string, name: string | null) { return this.apply(await this.api.renameSection(id, name)) }

  /** Takes `heads`: a Section held at its stamp keeps its Works and unlisted files, every other is
   * asked for in parts. A Section changed while it is sent starts it again from new heads, the
   * Sections already taken kept. False when a change asked for later was applied first. */
  async apply(heads: Heads): Promise<boolean> {
    const ticket = ++this.asked
    const got = new Map<string, { stamp: number; works: Work[]; unlisted: Unlisted[] }>()
    for (let tries = 0; ; tries++) {
      try {
        const sections: Section[] = []
        for (const h of heads.sections) {
          const stamp = h.stamp ?? 0
          const had = this.held(h.id, stamp) ?? got.get(h.id)
          if (had && had.stamp === stamp) { sections.push(sectionOf(h, had.works, had.unlisted)); continue }
          const fetched = { stamp, ...(await this.fetch(h, stamp)) }
          got.set(h.id, fetched)
          sections.push(sectionOf(h, fetched.works, fetched.unlisted))
        }
        if (ticket < this.applied) return false
        this.applied = ticket
        this.catalog = { v: heads.v, sections }
        this.stamps = new Map(heads.sections.map(h => [h.id, h.stamp ?? 0]))
        this.onchange({ what: 'catalog' })
        return true
      } catch (e) {
        if (String(e) !== CHANGED || tries >= 5) throw e
        heads = await this.api.catalog()
      }
    }
  }

  /** The Works and unlisted files held for Section `id`, when held at `stamp`. */
  private held(id: string, stamp: number) {
    if (this.stamps.get(id) !== stamp) return undefined
    const s = this.catalog.sections.find(x => x.id === id)
    return s && { stamp, works: s.works, unlisted: s.unlisted }
  }

  private async fetch(h: Head, stamp: number) {
    const works: Work[] = [], unlisted: Unlisted[] = []
    while (works.length < h.w) {
      const part = await this.api.catalogPart(stamp, h.id, works.length)
      if (!part.length) throw CHANGED
      unpack(h, part, works)
    }
    while (unlisted.length < h.u) {
      const part = await this.api.catalogUnlisted(stamp, h.id, unlisted.length)
      if (!part.length) throw CHANGED
      unpackUnlisted(h, part, unlisted)
    }
    return { works, unlisted }
  }

  /** Asks which Drives went away and greys their Sections, with no folder read; their ids. */
  async drivesAway(): Promise<string[]> {
    const ids = await this.api.drivesAway()
    this.away(ids)
    return ids
  }

  /** Sections `ids` are not connected: only they change, so a rename or a removal made meanwhile stays. */
  away(ids: string[]) {
    if (!this.catalog.sections.some(s => s.online && ids.includes(s.id))) return
    this.catalog = { ...this.catalog, sections: this.catalog.sections.map(s => (ids.includes(s.id) ? { ...s, online: false } : s)) }
    this.onchange({ what: 'catalog' })
  }

  /** Work `id`, in Section `sid` when it is there. */
  find(id: string, sid?: string) { return findWork(this.catalog.sections, [id], sid) }

  /** Takes the Marks a command gave back. */
  setMarks(m: Marks) {
    this.marks = m
    this.onchange({ what: 'marks' })
  }
  async loadMarks() { this.setMarks(await this.api.marks()) }

  /** Takes every thumbnail made so far, in place of those held. */
  setThumbs(t: Thumbs) {
    this.thumbs = Object.fromEntries(t.done.map(x => [x.id, x]))
    this.thumbsLeft = t.left
    this.onchange({ what: 'thumbs' })
  }
  async loadThumbs() { this.setThumbs(await this.api.thumbs()) }
  /** Adds a batch of thumbnails just made. */
  gotThumbs(t: Thumbs) {
    for (const x of t.done) this.thumbs[x.id] = x
    this.thumbsLeft = t.left
    this.onchange({ what: 'thumbs', added: t.done })
  }
}
