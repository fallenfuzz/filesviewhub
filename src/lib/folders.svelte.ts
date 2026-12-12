// The Folder kinds as the window holds them: the rune store over `folders.ts`, whose rules it
// calls with the settings read last (`decisions/2026/10/14/a-folder-takes-its-own-kind-or-becomes-a-section.md`).
import type { Catalog, Drive, FolderSetting, Section, Settings, Suggestion } from './model'
import * as F from './folders'
import { ui } from './ui.svelte'
import type { LevelId } from './views'

/** `offered`: the Sections whose offer of a kind per folder was answered or put away. */
export const folderKinds = $state<{ of: Record<string, FolderSetting>; offered: string[] }>({ of: {}, offered: [] })

/** Takes the settings' Folder kinds after they are read or changed. */
export function loadFolders(s: Settings) { folderKinds.of = s.folder_kinds ?? {}; folderKinds.offered = s.offered ?? [] }

/** Whether each listed drive's folder names keep their case (Linux), by serial as keys start
 * (`{serial}:`); a drive not listed (not connected, plugged in later) takes the system's, `caseDefault`. */
let caseKept = $state.raw(new Map<string, boolean>())
let caseDefault = $state(false)
/** Takes the drives listed, for `F.settingOf`. */
export function setCaseKept(drives: Drive[]) {
  caseKept = new Map(drives.map(d => [d.serial.toString(16).toUpperCase().padStart(8, '0'), d.keeps_case]))
}
/** Takes the system's rule (`Info.keeps_case`), for a drive not listed. */
export function setCaseDefault(keeps: boolean) { caseDefault = keeps }

/** The settings as they are now, for the rules in `folders.ts`. */
export const rules = (): F.FolderRules => ({ of: folderKinds.of, caseKept, caseDefault, inside: ui.merge, views: ui.views })

export { diskOf, relsOf, relOf, photoFolderOf, ownEvent, othersOf, yearLike, topFoldersOf } from './folders'
export const homesOf = (catalog: Catalog, shown: string, f: string[]) => F.homesOf(rules(), catalog, shown, f)
export const homeOf = (catalog: Catalog, s: Section, f: string[]) => F.homeOf(rules(), catalog, s, f)
export const kindFrom = (home: Section, rel: string, f: string[] = [], self = true) => F.kindFrom(rules(), home, rel, f, self)
export const kindAt = (home: Section, rel: string) => F.kindAt(rules(), home, rel)
export const viewFrom = (home: Section, rel: string, level: LevelId, f: string[] = [], self = true, kind = kindAt(home, rel), shown = home) =>
  F.viewFrom(rules(), home, rel, level, f, self, kind, shown)
export const ownOf = (home: Section, rel: string) => F.ownOf(rules(), home, rel)
export const offerable = (catalog: Catalog, s: Section, list: Suggestion[]) => F.offerable(rules(), catalog, s, list)
