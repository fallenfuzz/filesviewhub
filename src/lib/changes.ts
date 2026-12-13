// Section changes: what changes a Section's name, kind, Show inside, its folders' kinds and views,
// and which folders are Split-out Sections (`decisions/2026/10/14/a-folder-takes-its-own-kind-or-becomes-a-section.md`).
// Each change writes the settings, reads the Section again when the cards depend on it, and puts
// every setting back when that read fails, so the settings never claim what the cards do not
// show. Each returns its Undo, or the error it ended with. Plain TypeScript, no runes: a window
// hands it its settings store and its read (`App.svelte`); tests hand it the in-memory api.
import { keyIn, relIn, type Catalog, type Kind, type Section, type Settings, type Suggestion } from './model'
import { homesOf, ownOf, type FolderRules } from './folders'
import { shownIdOf } from './inside'
import { picksFor } from './views'
import { S } from './strings'
import type { FolderChange, SectionChange } from './SectionSettings.svelte'

/** The core's commands a change calls (src-tauri/src/lib.rs). */
export interface ChangesApi {
  settings(): Promise<Settings>
  /** Sets a Section's kind, and its name only with `rename`. */
  setSection(id: string, name: string | null, kind: Kind | null, rename: boolean): Promise<Settings>
  /** Sets a folder's own kind and views, by its key. */
  setFolder(id: string, kind: Kind | null, views: Record<string, string>): Promise<Settings>
  /** Makes a folder, by its key, a Split-out Section; its id. */
  splitFolder(id: string, kind: Kind, at?: number | null): Promise<string>
  /** Puts a Split-out Section back as a folder with this kind and views. */
  putBack(id: string, kind: Kind, views: Record<string, string>): Promise<string>
  setOffered(id: string, offered: boolean): Promise<Settings>
}

/** What a change needs of the window. */
export interface Deps {
  api: ChangesApi
  /** The catalog as the window holds it now. */
  catalog: () => Catalog
  /** The settings' Folder kinds, Show inside and views, as `folders.ts` reads them. */
  rules: () => FolderRules
  /** Takes the settings a command gave back. */
  loadFolders: (s: Settings) => void
  /** Show inside and each Section's views, changed in place, and their save. */
  ui: { merge: Record<string, string>; views: Record<string, Record<string, string>> }
  saveUi: () => Promise<unknown>
  /** Renames a Section in place, with no read. */
  rename: (id: string, name: string | null) => Promise<unknown>
  /** Reads Section `s` again, or its folder `under`: the error's text, or '' when it worked. */
  read: (s: Section, under: string[]) => Promise<string>
  /** True while folders are read: a change that reads waits. */
  busy: () => boolean
}

export type Undo = () => Promise<void>
/** A change made, with its Undo and what it gives the caller, or the error it ended with. */
export type Done<T = object> = ({ undo: Undo } & T) | { error: string }

/** A folder's own setting: its kind (null: Same as the folder above) and its views. */
export type Own = { kind: Kind | null; views: Record<string, string> }
/** A folder in one Section: on each drive of a merged Section there is one. */
export type Place = { home: Section; rel: string }
/** A Section's name, kind and the Section it shows inside, as kept in the settings. */
type Kept = { name: string | null; kind: Kind | null; merge: string }
/** What changes: a kind is read again; a name alone is changed in place, as is Show inside,
 * which only redraws. */
type What = { read: boolean; rename: boolean; ui: boolean }
/** A folder as a Split-out Section: the Section it is in, its path there, its kind, its views,
 * its name, the Section it shows inside and those shown inside it, and its own setting as a
 * folder, which a failed read or Undo puts back. */
export type Split = { home: Section; rel: string; kind: Kind; views: Record<string, string>; name: string | null; merge: string; inside: string[]; own: Own
  /** Its place among the Sections, kept by Undo so the others keep their order and colours. */
  at?: number }
/** A folder made a Section by Make each a Section: the new Section's id, the folder's path, its kind and its own setting before. */
export type Made = { id: string; rel: string; kind: Kind; own: Own }
/** One folder setting to write, and the one a failure puts back. */
type Write = { key: string; to: Own; from: Own }

/** A checked folder's id: its drive's serial and its path there. */
export const folderId = (f: { serial: number; rel: string }) => `${f.serial.toString(16).toUpperCase().padStart(8, '0')}:${f.rel}`
const message = (e: unknown) => (e instanceof Error ? e.message : String(e))

export class Changes {
  constructor(private d: Deps) {}

  private get sections() { return this.d.catalog().sections }
  private own(s: Section, rel: string) { return ownOf(this.d.rules(), s, rel) }
  private setMerge(id: string, into: string) { if (into) this.d.ui.merge[id] = into; else delete this.d.ui.merge[id] }
  private setViews(id: string, picks: Record<string, string>) { if (Object.keys(picks).length) this.d.ui.views[id] = { ...picks }; else delete this.d.ui.views[id] }
  private waitForRead() { if (this.d.busy()) throw new Error(S.waitForRead) }
  /** The Section shown that a Section shows inside, or its own id. */
  shownOf(s: Section) { return shownIdOf(this.sections, this.d.ui.merge, s.id) }

  /** Runs a change: its Undo and what it gives, or the error it ended with. */
  private async run<T extends object>(f: () => Promise<{ undo: Undo } & T>): Promise<Done<T>> {
    try { return await f() } catch (e) { return { error: message(e) } }
  }
  /** Reads `s` again; when that fails, runs `back` and throws why. */
  private async readOrBack(s: Section, under: string[], back: () => Promise<unknown>) {
    const why = await this.d.read(s, under)
    if (!why) return
    await back()
    throw new Error(S.notApplied(why))
  }

  /** Writes every folder setting in `at`; when one write fails, puts back those written and
   * throws, so the places a setting lives never disagree. */
  private async writeAll(at: Write[]) {
    const done: Write[] = []
    try {
      for (const x of at) { this.d.loadFolders(await this.d.api.setFolder(x.key, x.to.kind, x.to.views)); done.push(x) }
    } catch (e) { await this.unwrite(done); throw e }
  }
  /** Puts back what `writeAll` wrote, last first; a write that fails here leaves the rest to go on. */
  private async unwrite(done: Write[]) {
    for (const x of [...done].reverse()) await this.d.api.setFolder(x.key, x.from.kind, x.from.views).then(this.d.loadFolders).catch(() => {})
  }

  /** Puts a Section's name, kind and Show inside to `to`; when the read a kind change needs
   * fails it puts back `from`. */
  private async putSection(s: Section, to: Kept, from: Kept, w: What) {
    // While folders are read, a read or a rename of this Section would be refused: nothing changes yet.
    if (w.read || w.rename) this.waitForRead()
    if (w.read) await this.d.api.setSection(s.id, to.name, to.kind, true)
    else if (w.rename) await this.d.rename(s.id, to.name)
    if (w.ui) { this.setMerge(s.id, to.merge); await this.d.saveUi() }
    if (w.read) await this.readOrBack(s, [], async () => {
      await this.d.api.setSection(s.id, from.name, from.kind, true)
      if (w.ui) { this.setMerge(s.id, from.merge); await this.d.saveUi() }
    })
  }

  /** Applies Section settings; only a kind change reads the Section again. Undo puts back the
   * name, kind, Show inside and folder kinds it had. */
  applySection(s: Section, c: SectionChange): Promise<Done> {
    return this.run(async () => {
      const cf = (await this.d.api.settings()).folders.find(f => folderId(f) === s.id)
      // Without it, Undo could not put back the name and kind kept now.
      if (!cf) throw new Error(S.notApplied(S.sectionGoneNow))
      const old: Kept = { name: cf.name, kind: cf.kind, merge: this.d.ui.merge[s.id] ?? '' }
      // An emptied name gives the Section its folder's name again.
      const want: Kept = { name: c.renamed ? c.name || null : old.name, kind: c.kind, merge: c.merge }
      const w: What = { read: c.rekind, rename: c.renamed && !c.rekind, ui: c.remerge }
      const kinds = c.folders, before = Object.fromEntries(Object.keys(kinds).map(r => [r, this.own(s, r).kind]))
      const refold = Object.keys(kinds).length > 0
      await this.putSection(s, want, old, w)
      // Folder kinds that cannot be used take back the rest, so nothing is left half done without Undo.
      if (refold) try { await this.putKinds(s, kinds, before) } catch (e) { await this.putSection(s, old, want, w).catch(() => {}); throw e }
      return { undo: async () => { if (refold) await this.putKinds(s, before, kinds); await this.putSection(s, old, want, w) } }
    })
  }

  /** Gives a Section's top-level folders the kinds `to` (null: Same as the Section), their views
   * kept, and reads it again; when a write or that read fails it puts back `from`. */
  private async putKinds(s: Section, to: Record<string, Kind | null>, from: Record<string, Kind | null>) {
    this.waitForRead()
    const at = Object.entries(to).map(([rel, k]): Write => {
      const views = this.own(s, rel).views
      return { key: keyIn(s.id, rel), to: { kind: k, views }, from: { kind: from[rel] ?? null, views } }
    })
    await this.writeAll(at)
    await this.readOrBack(s, [], () => this.unwrite(at))
  }

  /** Puts a folder's own kind and views to `to`, on each drive of a merged Section (`at`); a kind
   * change reads again the top folder holding it, which is all a Folder kind can change
   * (scan.rs `holds_kind`; the core reads the whole Section when the folder above takes its
   * files). When a read fails it puts back `from` and reads the others again. */
  private async putFolder(at: Place[], f: string[], to: (p: Place) => Own, from: (p: Place) => Own, read: boolean) {
    if (read) this.waitForRead()
    const writes = at.map(p => ({ key: keyIn(p.home.id, p.rel), to: to(p), from: from(p) }))
    await this.writeAll(writes)
    // Each Section once: two folders under one title are read by one whole read.
    const homes = [...new Map(at.map(p => [p.home.id, p])).values()]
    for (const p of read ? homes : []) await this.readOrBack(p.home, f.slice(0, 1), async () => {
      await this.unwrite(writes)
      for (const q of homes.filter(q => q !== p)) await this.d.read(q.home, f.slice(0, 1))
    })
  }

  /** Applies Folder settings, a kind change, which reads again; the folder keeps its views, on
   * each drive of a merged Section. Undo puts back the kind it had. */
  applyFolder(s: Section, f: string[], rel: string, c: FolderChange): Promise<Done> {
    return this.run(async () => {
      const at = homesOf(this.d.rules(), this.d.catalog(), this.shownOf(s), f)
      if (!at.some(p => p.home.id === s.id)) at.unshift({ home: s, rel })
      const olds = new Map(at.map(p => [p, this.own(p.home, p.rel)]))
      // Views come from the View menu: each write keeps the ones the folder has then, so Undo puts back only the kind.
      const old = (p: Place): Own => ({ kind: olds.get(p)!.kind, views: this.own(p.home, p.rel).views })
      const want = (p: Place): Own => ({ kind: c.kind, views: this.own(p.home, p.rel).views })
      await this.putFolder(at, f, want, old, c.rekind)
      return { undo: () => this.putFolder(at, f, old, want, c.rekind) }
    })
  }

  /** Sets what folder `f` of the Section shown `shown` shows inside, on each drive of a merged
   * Section: `v`, or with '' the view of the folder above. No read; Undo puts back the views it had. */
  setFolderView(shown: string, f: string[], v: string): Promise<Done> {
    return this.run(async () => {
      const at = homesOf(this.d.rules(), this.d.catalog(), shown, f).map((h): Write => {
        const mine = this.own(h.home, h.rel), views = { ...mine.views }
        if (v) views.folder = v
        else delete views.folder
        return { key: keyIn(h.home.id, h.rel), to: { kind: mine.kind, views }, from: mine }
      })
      await this.writeAll(at)
      return { undo: () => this.writeAll(at.map(x => ({ key: x.key, to: x.from, from: x.to }))) }
    })
  }

  /** Makes a folder a Section of its own and reads again the Section it is in, which reads the new
   * one too; when that read fails the folder is put back as it was. The new Section's id. */
  private async split(x: Split): Promise<string> {
    this.waitForRead()
    const key = keyIn(x.home.id, x.rel)
    const id = await this.d.api.splitFolder(key, x.kind, x.at ?? null)
    if (x.name) await this.d.api.setSection(id, x.name, x.kind, true)
    this.setViews(id, picksFor(x.kind, x.views)); this.setMerge(id, x.merge)
    for (const m of x.inside) this.d.ui.merge[m] = id
    await this.d.saveUi()
    this.d.loadFolders(await this.d.api.settings())
    await this.readOrBack(x.home, [], async () => {
      await this.d.api.putBack(id, x.kind, {})
      this.d.loadFolders(await this.d.api.setFolder(key, x.own.kind, x.own.views))
      this.setViews(id, {}); this.setMerge(id, '')
      for (const m of x.inside) delete this.d.ui.merge[m]
      await this.d.saveUi()
      await this.d.read(x.home, [])
    })
    return id
  }

  /** Puts a Split-out Section back into the Section it came from as a folder, with its kind and views
   * as its Folder kind, or with `own` (Undo's: the setting it had before), and reads that Section
   * again; when that read fails it is split out again. What Undo needs to split it again. */
  private async putBack(id: string, own?: Own): Promise<Split> {
    this.waitForRead()
    const sec = this.sections.find(x => x.id === id)
    const home = this.sections.find(x => x.id === sec?.split_from)
    if (!sec || !home) throw new Error(S.notApplied(S.sectionGoneNow))
    const fs = (await this.d.api.settings()).folders, cf = fs.find(f => folderId(f) === id)
    const views = { ...(this.d.ui.views[id] ?? {}) }
    const x: Split = { home, rel: relIn(id, home.id), kind: sec.kind, views, name: cf?.name ?? null, merge: this.d.ui.merge[id] ?? '',
      inside: Object.keys(this.d.ui.merge).filter(k => this.d.ui.merge[k] === id), at: fs.findIndex(f => folderId(f) === id),
      own: { kind: sec.kind, views: Object.fromEntries(Object.entries(views).filter(([k]) => k !== 'section')) } }
    await this.d.api.putBack(id, x.kind, x.own.views)
    if (own) await this.d.api.setFolder(id, own.kind, own.views)
    this.setViews(id, {}); this.setMerge(id, '')
    for (const m of x.inside) delete this.d.ui.merge[m]
    await this.d.saveUi()
    this.d.loadFolders(await this.d.api.settings())
    await this.readOrBack(home, [], () => this.split(x))
    return x
  }

  /** Folder settings' Make it a Section: the folder becomes a Section of its own; Undo puts it
   * back as it was. The new Section's id. */
  makeSection(s: Section, rel: string, kind: Kind, views: Record<string, string>): Promise<Done<{ id: string }>> {
    return this.run(async () => {
      const own = this.own(s, rel)
      const id = await this.split({ home: s, rel, kind, views, name: null, merge: '', inside: [], own })
      return { id, undo: async () => { await this.putBack(id, own) } }
    })
  }

  /** Put back into <Section>: the Section it came from shows its folder again; Undo makes it a
   * Section again. The Section it went into. */
  putBackSection(sec: Section): Promise<Done<{ home: Section }>> {
    return this.run(async () => {
      const x = await this.putBack(sec.id)
      return { home: x.home, undo: async () => { await this.split(x) } }
    })
  }

  /** The offer of a kind per folder, answered: each folder takes the kind guessed for it, or
   * becomes a Section of that kind, or the offer is put away. Either way it is not made again,
   * and Undo puts back the folders and the offer as they were. With 'sections', the Sections
   * made, and whether the Section's guessed kind was kept as its own (`pin`). */
  answerOffer(s: Section, list: Suggestion[], how: 'kinds' | 'sections' | 'away'): Promise<Done<{ made: Made[]; pin: boolean }>> {
    return this.run(async () => {
      let back: () => Promise<unknown> = async () => {}
      let made: Made[] = [], pin = false
      if (how === 'kinds') {
        const to = Object.fromEntries(list.map(x => [x.rel, x.kind])), before = Object.fromEntries(list.map(x => [x.rel, this.own(s, x.rel).kind]))
        await this.putKinds(s, to, before)
        back = () => this.putKinds(s, before, to)
      } else if (how === 'sections') {
        // A guessed kind is kept while the folders leave: guessed from what is left, it could change.
        pin = s.guessed
        made = await this.splitEach(s, list, pin)
        back = () => this.putBackEach(s, made, pin)
      }
      // A change whose offer cannot be kept as answered is taken back, so none is left without Undo.
      try { await this.setOffered(s, true) } catch (e) { await back().catch(() => {}); throw e }
      return { made, pin, undo: async () => { await back(); await this.setOffered(s, false) } }
    })
  }
  /** Section settings' Suggest kinds for its folders: the offer is made again. */
  suggestAgain(s: Section): Promise<Done> {
    return this.run(async () => {
      await this.setOffered(s, false)
      return { undo: () => this.setOffered(s, true) }
    })
  }
  private async setOffered(s: Section, on: boolean) { this.d.loadFolders(await this.d.api.setOffered(s.id, on)) }

  /** Makes each folder a Section of the kind guessed, then reads the Section they were in once,
   * which reads them too; when a split or that read fails, every one is put back as it was. With
   * `pin`, the Section's guessed kind is kept as its own first. */
  private async splitEach(s: Section, list: { rel: string; kind: Kind }[], pin: boolean): Promise<Made[]> {
    this.waitForRead()
    const made: Made[] = []
    try {
      if (pin) await this.d.api.setSection(s.id, null, s.kind, false)
      for (const x of list) {
        const own = this.own(s, x.rel)
        const id = await this.d.api.splitFolder(keyIn(s.id, x.rel), x.kind)
        made.push({ id, rel: x.rel, kind: x.kind, own })
        this.setViews(id, picksFor(x.kind, {}))
      }
      await this.d.saveUi()
    } catch (e) { await this.unsplit(s, made, pin); throw e }
    this.d.loadFolders(await this.d.api.settings())
    await this.readOrBack(s, [], async () => {
      await this.unsplit(s, made, pin)
      await this.d.read(s, [])
    })
    return made
  }
  /** Puts Sections made by `splitEach` back as the folders they were, with their own settings, and
   * with `pin` lets the app guess the Section's kind again. */
  private async unsplit(s: Section, made: Made[], pin: boolean) {
    for (const m of [...made].reverse()) {
      await this.d.api.putBack(m.id, m.kind, {})
      this.d.loadFolders(await this.d.api.setFolder(m.id, m.own.kind, m.own.views))
      this.setViews(m.id, {}); this.setMerge(m.id, '')
      for (const k of Object.keys(this.d.ui.merge)) if (this.d.ui.merge[k] === m.id) delete this.d.ui.merge[k]
    }
    if (pin) await this.d.api.setSection(s.id, null, null, false)
    await this.d.saveUi()
  }
  /** Undo of Make each a Section: the folders go back into `s`, which is read again; when that read fails they are split out again. */
  private async putBackEach(s: Section, made: Made[], pin: boolean) {
    this.waitForRead()
    await this.unsplit(s, made, pin)
    this.d.loadFolders(await this.d.api.settings())
    await this.readOrBack(s, [], () => this.splitEach(s, made, pin))
  }
}
