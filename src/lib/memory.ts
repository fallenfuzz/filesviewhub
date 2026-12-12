// The catalog store's `CatalogApi` over Sections held in memory, for tests and samples: no Tauri,
// no core. Each Section is its head with its Works and unlisted files packed, as
// `scripts/packed.fixture.json` holds them, so the store makes them whole by the app's own rules.
import type { Marks, Thumbs } from './model'
import type { CUnlisted, CWork, Head, Heads } from './packed'
import { CHANGED, type CatalogApi } from './store'

/** A Section as the core keeps it: its head, its Works (`w`) and its unlisted files (`u`) packed. */
export type Packed = Omit<Head, 'w' | 'u' | 'stamp'> & { w: CWork[]; u: CUnlisted[] }

export class MemoryApi implements CatalogApi {
  /** The text of every part sent, in bytes as JSON: what the page was sent for Works and unlisted files. */
  sent = 0
  /** The parts sent, as `{id}:{from}` for Works and `{id}:u{from}` for unlisted files. */
  parts: string[] = []
  /** Runs before each part is sent: a test changes a Section there. */
  beforePart: (id: string) => void = () => {}
  marksHeld: Marks = { v: 2, marks: {}, ticks: {} }
  thumbsHeld: Thumbs = { done: [], left: 0 }
  /** The Sections a read changes, put in place by `scan`. */
  onDisk = new Map<string, Packed>()
  private sections: { p: Packed; stamp: number }[]
  private stamp = 0
  private away = new Set<string>()

  /** `part`: the most Works or unlisted files in one part, small so a Section takes several. */
  constructor(sections: Packed[], private part = 4) {
    this.sections = sections.map(p => ({ p, stamp: 0 }))
  }

  /** Section `p.id` read again: a new stamp when its Works or unlisted files changed, as the core
   * gives (`decisions/2026/12/12/each-section-has-its-own-stamp.md`). A new id is a new Section. */
  put(p: Packed) {
    const at = this.sections.findIndex(x => x.p.id === p.id)
    const same = at >= 0 && JSON.stringify([this.sections[at].p.w, this.sections[at].p.u]) === JSON.stringify([p.w, p.u])
    const next = { p, stamp: same ? this.sections[at].stamp : ++this.stamp }
    if (at < 0) this.sections.push(next)
    else this.sections[at] = next
  }
  /** Drive of Section `id` taken away: the next `drivesAway` names it. */
  unplug(id: string) { this.away.add(id) }

  async catalog(): Promise<Heads> {
    return { v: 3, sections: this.sections.map(({ p, stamp }) => {
      const { w, u, ...rest } = p
      return { ...rest, online: rest.online && !this.away.has(p.id), w: w.length, u: u.length, stamp }
    }) }
  }
  private at(stamp: number, id: string) {
    this.beforePart(id)
    const x = this.sections.find(x => x.p.id === id)
    if (!x || x.stamp !== stamp) throw CHANGED
    return x.p
  }
  private send<T>(tag: string, part: T[]): T[] {
    this.parts.push(tag)
    this.sent += JSON.stringify(part).length
    return part
  }
  async catalogPart(stamp: number, id: string, from: number) {
    return this.send(`${id}:${from}`, this.at(stamp, id).w.slice(from, from + this.part))
  }
  async catalogUnlisted(stamp: number, id: string, from: number) {
    return this.send(`${id}:u${from}`, this.at(stamp, id).u.slice(from, from + this.part))
  }
  /** A read: every Section in `onDisk` (only `only`'s, when given) takes its place. */
  async scan(only: string | null = null) {
    for (const [id, p] of this.onDisk) if (only === null || only === id) { this.put(p); this.onDisk.delete(id) }
    return this.catalog()
  }
  async forgetFolder(id: string) {
    this.sections = this.sections.filter(x => x.p.id !== id)
    return this.catalog()
  }
  async renameSection(id: string, name: string | null) {
    const x = this.sections.find(x => x.p.id === id)
    if (x) x.p = { ...x.p, name: name ?? x.p.id }
    return this.catalog()
  }
  async drivesAway() { return this.sections.filter(x => this.away.has(x.p.id)).map(x => x.p.id) }
  async marks() { return this.marksHeld }
  async thumbs() { return this.thumbsHeld }
}
