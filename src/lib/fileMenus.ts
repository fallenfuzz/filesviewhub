// The menus of a file and of a card, built from what they show and what a pick does, so tests
// check which items show and which are enabled. Open with (fallenfuzz/filesviewhub#9) is built
// here once and put on every file's menu: a card whose Work is one file, a photo, a file of a
// Work, an unlisted file and the Viewer's file.
import type { MenuItem } from './menus.svelte'
import { PLAYER, type Program, type ProgramList, type Work } from './model'
import { S } from './strings'

/** What Open with does: the core's open step and Settings, Programs. */
export interface OpenWithActs {
  /** The programs for the file's type (`programs_for`). */
  programs: (path: string) => Promise<ProgramList>
  /** Opens the file in `program` this once (`open` with a program). */
  open: (path: string, program: string) => void
  /** Asks for a program on this PC, then opens the file in it once. */
  pick: (path: string) => void
  /** Settings, Programs at this type, to change it for good; none in a window without Settings. */
  always?: (ext: string) => void
  /** The app's player is offered for a Video or Audio file; not in a window with no player. */
  player?: boolean
}

/** A file's type as the core reads it (`launch::type_of`): trailing dots and spaces dropped. */
export function typeOf(path: string) {
  const name = path.replace(/^.*[\\/]/, '').replace(/[. ]+$/, '')
  const dot = name.lastIndexOf('.')
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : ''
}

const same = (a: Program | null | undefined, b: Program | null | undefined) => !!a && !!b && (a.id || a.name).toLowerCase() === (b.id || b.name).toLowerCase()

/** Open with's own items, from the list for the file's type: the program it opens in now first
 * (none for a type shown in its folder), the others the system offers, then Choose another
 * program… and, for a file with a type, Always open .ext files in…. A default the system names
 * but offers no handler for (an empty id) is listed only as the one it opens in now. */
export function openWithItems(path: string, list: ProgramList | null, acts: OpenWithActs): MenuItem[] {
  const ext = typeOf(path), row = list?.rows[0]
  // Settings, Programs lists a type as written, up to 12 letters (`programs::ext_of`): Always
  // shows only for a type it has a row for.
  const listed = !!ext && ext.length <= 12 && !ext.includes(' ') && path.toLowerCase().endsWith(`.${ext}`)
  const player = acts.player === false ? undefined : row?.choices.find(p => p.id === PLAYER)
  const now = !row || (row.reveals && !row.yours) ? null : (row.inside ? player : null) ?? row.yours ?? row.default
  const programs = row ? [now, ...row.choices, row.yours].filter((p, i, all): p is Program => !!p && (p.id !== PLAYER || !!player) && all.findIndex(q => same(q, p)) === i) : []
  const item = (p: Program): MenuItem => ({
    label: p.name, img: list?.icons[p.id || p.name], icon: 'launch',
    hint: p.id === PLAYER ? S.playsHere : same(p, row?.default) ? S.systemDefault : undefined,
    run: () => acts.open(path, p.id),
  })
  return [
    ...programs.map(item),
    ...(programs.length ? [{ sep: true } as MenuItem] : []),
    { label: S.chooseAnotherProgram, icon: 'folder', run: () => acts.pick(path) },
    ...(listed && acts.always ? [{ label: S.alwaysOpenFilesIn(ext), icon: 'gear', run: () => acts.always!(ext) } as MenuItem] : []),
  ]
}

/** The Open with item of a file's menu: its programs are asked for as the menu opens. Off where
 * the file's drive is not connected. */
export function openWithItem(path: string, online: boolean, acts: OpenWithActs): MenuItem {
  return { label: S.openWith, icon: 'apps', disabled: !online, run: () => {}, sub: () => acts.programs(path).then(l => openWithItems(path, l, acts), () => openWithItems(path, null, acts)) }
}

/** A file's own menu, where it has no other: Open, Open with, Show in File Explorer. */
export function fileItems(path: string, online: boolean, acts: { open: () => void; reveal: () => void; openWith: OpenWithActs }): MenuItem[] {
  return [
    { label: S.open, icon: 'launch', run: acts.open },
    openWithItem(path, online, acts.openWith),
    { sep: true },
    { label: S.showInExplorer, icon: 'open', disabled: !online, run: acts.reveal },
  ]
}

/** A photo's menu (Photos); `toDay` adds Go to its day where the photo is away from its day, and
 * a photo with a Review choice offers Review again. */
export function photoItems(p: { path: string; online: boolean; choice: boolean; toDay: boolean },
  acts: { open: () => void; again: () => void; reveal: () => void; goToDay: () => void; openWith: OpenWithActs }): MenuItem[] {
  return [
    { label: S.open, icon: 'launch', hint: S.enterKey, run: acts.open },
    openWithItem(p.path, p.online, acts.openWith),
    ...(p.choice ? [{ label: S.reviewAgain, icon: 'review', run: acts.again } as MenuItem] : []),
    { sep: true },
    { label: S.showInExplorer, icon: 'open', disabled: !p.online, run: acts.reveal },
    ...(p.toDay ? [{ label: S.goToDay, icon: 'folder', run: acts.goToDay } as MenuItem] : []),
  ]
}

/** What a card's menu shows. `file` is the path of the one file a Work opens, for Open with; an
 * event in Photos (`inPhotos`) is in its place, so Open is how that place opens it (none where it
 * is open already), `enter` says Enter opens it there too, and there is no Go to its folder. */
export interface CardState {
  w: Work; online: boolean; mark: 'next' | 'done' | undefined; doneWord: string
  /** It has a position kept by the player: Remove from In progress. */
  placed: boolean
  /** Its folder is the one shown: no Go to its folder. */
  shownHere: boolean
  file?: string
  /** An event's Review item, when any of its files wait. */
  review: MenuItem[]
  inPhotos?: { open?: () => void; enter?: boolean }
}
export interface CardActs {
  open: () => void; mark: (m: 'next' | 'done' | null) => void; unplace: () => void; reveal: () => void
  goToFolder: () => void; rethumb: () => void; chooseCover: () => void; openWith: OpenWithActs
}

/** A card's menu. Events in Photos take no Mark (`decisions/2026/10/04/photos-take-no-marks-review-is-the-progress.md`); they offer Review instead. */
export function cardItems(c: CardState, acts: CardActs): MenuItem[] {
  const open = c.inPhotos ? c.inPhotos.open : acts.open
  const m = c.mark
  return [
    ...(open ? [{ label: S.open, icon: 'launch', hint: !c.inPhotos || c.inPhotos.enter ? S.enterKey : undefined, run: open } as MenuItem] : []),
    ...(c.file && !c.w.event ? [openWithItem(c.file, c.online, acts.openWith)] : []),
    ...(c.w.event ? c.review : [{ sep: true }, { label: S.next, icon: 'star', checked: m === 'next', run: () => acts.mark(m === 'next' ? null : 'next') },
      { label: c.doneWord, icon: 'done', checked: m === 'done', run: () => acts.mark(m === 'done' ? null : 'done') },
      ...(m ? [{ label: S.clearMark, icon: 'clear', run: () => acts.mark(null) }] : []),
      ...(c.placed ? [{ label: S.removeFromProgress, icon: 'clear', run: acts.unplace }] : [])] as MenuItem[]),
    { sep: true },
    { label: S.showInExplorer, icon: 'open', disabled: !c.online, run: acts.reveal },
    ...(c.inPhotos || c.shownHere ? [] : [{ label: S.goToFolder, icon: 'folder', run: acts.goToFolder } as MenuItem]),
    { label: S.rethumbOne, icon: 'image', disabled: !c.online, run: acts.rethumb },
    { label: S.chooseCover, icon: 'image', run: acts.chooseCover },
  ]
}
