// The catalog store's `CatalogApi` over Sections held in memory, for tests and samples: no Tauri,
// no core. Each Section is its head with its Works and unlisted files packed, as
// `scripts/packed.fixture.json` holds them, so the store makes them whole by the app's own rules.
// It holds the settings too, for the Section changes (`changes.ts`), and fails a command when told.
import { folderId, type ChangesApi } from './changes'
import { inside, type Kind, type Marks, type Settings, type Thumbs } from './model'
import { noMarks } from './progress'
import type { CUnlisted, CWork, Head, Heads } from './packed'
import { CHANGED, type CatalogApi } from './store'

/** A Section as the core keeps it: its head, its Works (`w`) and its unlisted files (`u`) packed. */
export type Packed = Omit<Head, 'w' | 'u' | 'stamp'> & { w: CWork[]; u: CUnlisted[] }

export class MemoryApi implements CatalogApi, ChangesApi {
  /** The text of every part sent, in bytes as JSON: what the page was sent for Works and unlisted files. */
  sent = 0
  /** The parts sent, as `{id}:{from}` for Works and `{id}:u{from}` for unlisted files. */
  parts: string[] = []
  /** Runs before each part is sent: a test changes a Section there. */
  beforePart: (id: string) => void = () => {}
  marksHeld: Marks = noMarks()
  thumbsHeld: Thumbs = { done: [], left: 0 }
  /** The Sections a read changes, put in place by `scan`. */
  onDisk = new Map<string, Packed>()
  private sections: { p: Packed; stamp: number }[]
  private stamp = 0
  /** The catalog's version: raised by every change, a read, a forget, a rename, a drive check that marks. */
  private changes = 0
  /** Sections whose Drive was taken away, and those a drive check marked not connected. */
  private away = new Set<string>()
  private marked = new Set<string>()
  /** The settings: a checked folder for each Section whose id is a checked folder's (`{serial}:{path}`). */
  settingsHeld: Settings = { v: 1, folders: [], cache_dir: null, ui: null, open_with: {}, photo_gap: 4, folder_kinds: {}, offered: [], play_next: true }
  /** The commands called, by name, in order. */
  calls: string[] = []
  private failAt = new Map<string, number>()

  /** `part`: the most Works or unlisted files in one part, small so a Section takes several. */
  constructor(sections: Packed[], private part = 4) {
    this.sections = sections.map(p => ({ p, stamp: 0 }))
    for (const p of sections) {
      const m = /^([0-9A-F]{8}):(.*)$/.exec(p.id)
      if (m) this.settingsHeld.folders.push({ serial: parseInt(m[1], 16), rel: m[2], last_path: p.path, unchecked: [], name: null, kind: p.guessed ? null : p.kind })
    }
  }

  /** Call `n` from now (0: the next) of command `name` fails. */
  failOn(name: string, n = 0) { this.failAt.set(name, n) }
  private call(name: string) {
    this.calls.push(name)
    const n = this.failAt.get(name)
    if (n === undefined) return
    if (n > 0) { this.failAt.set(name, n - 1); return }
    this.failAt.delete(name)
    throw new Error(`${name} failed`)
  }
  private now() { return structuredClone(this.settingsHeld) }

  /** Section `p.id` read again: a new stamp when its Works or unlisted files changed, as the core
   * gives (`decisions/2026/12/12/each-section-has-its-own-stamp.md`). A new id is a new Section. */
  put(p: Packed) {
    const at = this.sections.findIndex(x => x.p.id === p.id)
    const same = at >= 0 && JSON.stringify([this.sections[at].p.w, this.sections[at].p.u]) === JSON.stringify([p.w, p.u])
    const next = { p, stamp: same ? this.sections[at].stamp : ++this.stamp }
    this.changes++
    if (at < 0) this.sections.push(next)
    else this.sections[at] = next
  }
  /** Drive of Section `id` taken away: the next `drivesAway` marks it and names it. */
  unplug(id: string) { this.away.add(id) }

  async catalog(): Promise<Heads> {
    return { v: 3, changes: this.changes, sections: this.sections.map(({ p, stamp }) => {
      const { w, u, ...rest } = p
      return { ...rest, online: rest.online && !this.marked.has(p.id), w: w.length, u: u.length, stamp }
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
  /** The folders each read was asked to read (`under`), in order. */
  readUnder: (string[] | null)[] = []
  /** A read: every Section in `onDisk` (only `only`'s, when given) takes its place. */
  async scan(only: string | null = null, under: string[] | null = null) {
    this.call('scan')
    this.readUnder.push(under)
    for (const [id, p] of this.onDisk) if (only === null || only === id) { this.put(p); this.onDisk.delete(id) }
    return this.catalog()
  }
  async forgetFolder(id: string) {
    this.sections = this.sections.filter(x => x.p.id !== id)
    this.changes++
    return this.catalog()
  }
  async renameSection(id: string, name: string | null) {
    const x = this.sections.find(x => x.p.id === id)
    if (x) x.p = { ...x.p, name: name ?? x.p.id }
    this.changes++
    return this.catalog()
  }
  /** Marks the Sections whose Drive was taken away, once, as the core does (`Keeper::mark_away`). */
  async drivesAway() {
    const ids = this.sections.filter(x => this.away.has(x.p.id) && !this.marked.has(x.p.id)).map(x => x.p.id)
    if (!ids.length) return { ids, changes: 0 }
    for (const id of ids) this.marked.add(id)
    return { ids, changes: ++this.changes }
  }
  async marks() { return this.marksHeld }
  async thumbs() { return this.thumbsHeld }

  async settings() { return this.now() }
  async setSection(id: string, name: string | null, kind: Kind | null, rename: boolean) {
    this.call('setSection')
    const f = this.settingsHeld.folders.find(f => folderId(f) === id)
    if (!f) throw new Error(`no folder ${id}`)
    f.kind = kind
    if (rename) f.name = name
    return this.now()
  }
  async setFolder(id: string, kind: Kind | null, views: Record<string, string>) {
    this.call('setFolder')
    const of = this.settingsHeld.folder_kinds!
    if (kind === null && !Object.keys(views).length) delete of[id]
    else of[id] = { kind, views: { ...views } }
    return this.now()
  }
  /** A folder made a Section: a checked folder of its own, and a Section with no Works until it is read. */
  async splitFolder(id: string, kind: Kind, at: number | null = null) {
    this.call('splitFolder')
    const home = this.sections.find(x => id.startsWith(inside(x.p.id)))?.p
    const m = /^([0-9A-F]{8}):(.*)$/.exec(id)
    if (!home || !m) throw new Error(`no Section holds ${id}`)
    const f = { serial: parseInt(m[1], 16), rel: m[2], last_path: '', unchecked: [], name: null, kind }
    this.settingsHeld.folders.splice(at ?? this.settingsHeld.folders.length, 0, f)
    delete this.settingsHeld.folder_kinds![id]
    this.put({ ...home, id, name: m[2].slice(m[2].lastIndexOf('/') + 1), kind, guessed: false, split_from: home.id, w: [], u: [] })
    return id
  }
  async putBack(id: string, kind: Kind, views: Record<string, string>) {
    this.call('putBack')
    const x = this.sections.find(x => x.p.id === id)
    if (!x?.p.split_from) throw new Error(`${id} is not split out`)
    this.settingsHeld.folders = this.settingsHeld.folders.filter(f => folderId(f) !== id)
    this.settingsHeld.folder_kinds![id] = { kind, views: { ...views } }
    this.sections = this.sections.filter(y => y !== x)
    return x.p.split_from
  }
  async setOffered(id: string, offered: boolean) {
    this.call('setOffered')
    const o = this.settingsHeld.offered!.filter(x => x !== id)
    this.settingsHeld.offered = offered ? [...o, id] : o
    return this.now()
  }
}
