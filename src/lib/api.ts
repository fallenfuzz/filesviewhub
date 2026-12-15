// The Rust core's commands and the shapes they return (src-tauri/src/lib.rs, scan.rs, store.rs).
import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { emit, listen } from '@tauri-apps/api/event'
import type { Away, CUnlisted, CWork, Heads } from './packed'
import type { BackupFile, Choice, Chosen, CoverResults, Detail, Drive, Folder, Imported, Info, Kind, KindPreview, LastMove, LogEntry, Mark, Marks, MovePlan, Moved, Picked, ProgramList, ReviewNews, ReviewRequest, Section, Settings, Sorting, Suggestion, Thumbs, Ui, WorkMarks } from './model'
export const api = {
  drives: () => invoke<Drive[]>('drives'),
  /** The app's own licence, and notices.json as text when it is there. */
  notices: () => invoke<{ licence: string; notices: string | null; file: string }>('notices'),
  openWeb: (url: string) => invoke<void>('open_web', { url }),
  folders: (path: string) => invoke<Folder[]>('folders', { path }),
  settings: () => invoke<Settings>('settings'),
  setUi: (ui: Ui) => invoke<void>('set_ui', { ui }),
  picked: () => invoke<Picked>('picked'),
  setFolders: (checked: string[], unchecked: string[]) => invoke<Settings>('set_folders', { checked, unchecked }),
  // The catalog's commands are the catalog store's (`store.ts`): a window asks it, never these.
  catalog: () => invoke<Heads>('catalog'),
  catalogPart: (stamp: number, id: string, from: number) => invoke<CWork[]>('catalog_part', { stamp, id, from }),
  catalogUnlisted: (stamp: number, id: string, from: number) => invoke<CUnlisted[]>('catalog_unlisted', { stamp, id, from }),
  scan: (only: string | null = null, under: string[] | null = null) => invoke<Heads>('scan', { only, under }),
  /** Marks the Sections on a drive unplugged since they were read not connected; their ids and the catalog's version after. */
  drivesAway: () => invoke<Away>('drives_away'),
  forgetFolder: (id: string) => invoke<Heads>('forget_folder', { id }),
  /** Sets a Section's kind, and its name only with `rename`. */
  setSection: (id: string, name: string | null, kind: Kind | null, rename: boolean) => invoke<Settings>('set_section', { id, name, kind, rename }),
  /** A Section's cards as `kind`, or as the kind the app would guess with null; reads no folder, saves nothing. */
  previewKind: (id: string, kind: Kind | null, show: number) => invoke<KindPreview>('preview_kind', { id, kind, show }),
  stopPreview: () => invoke<void>('stop_preview'),
  /** A folder's cards with `kind` as its own (null: Same as the folder above), and `more` folders of the Section with theirs: the cards in them and the Marks set aside in the Section. Reads no folder, saves nothing. */
  previewFolder: (id: string, rel: string, kind: Kind | null, more: Record<string, Kind | null> | null = null) => invoke<KindPreview>('preview_folder', { id, rel, kind, more }),
  /** Sets a folder's own kind and views, by its id: its Section's id, `/`, its path in the Section. */
  setFolder: (id: string, kind: Kind | null, views: Record<string, string>) => invoke<Settings>('set_folder', { id, kind, views }),
  /** Makes a folder, by its key, a Split-out Section; returns its id (`decisions/2026/10/14/a-folder-takes-its-own-kind-or-becomes-a-section.md`). */
  splitFolder: (id: string, kind: Kind, at: number | null = null) => invoke<string>('split_folder', { id, kind, at }),
  /** Puts a Split-out Section back as a folder with this kind and views; returns the Section it went into. */
  putBack: (id: string, kind: Kind, views: Record<string, string>) => invoke<string>('put_back', { id, kind, views }),
  /** A Section's top-level folders that look like another kind, from the last read: none once the offer was answered or put away, unless `again`. */
  suggestKinds: (id: string, again = false) => invoke<Suggestion[]>('suggest_kinds', { id, again }),
  /** Keeps that a Section's offer of a kind per folder was answered or put away, or makes it again. */
  setOffered: (id: string, offered: boolean) => invoke<Settings>('set_offered', { id, offered }),
  /** Folders whose own kind was dropped at a read, renamed or moved on disk: (Section name, folder name). */
  onKindsLost: (f: (lost: [string, string][]) => void) => listen<[string, string][]>('kinds-lost', e => f(e.payload)),
  renameSection: (id: string, name: string | null) => invoke<Heads>('rename_section', { id, name }),
  marks: () => invoke<Marks>('marks'),
  setMark: (id: string, mark: 'next' | 'done' | null) => invoke<Marks>('set_mark', { id, mark }),
  /** Many Marks at once, each as given or none. */
  putMarks: (marks: Record<string, Mark | null>) => invoke<Marks>('put_marks', { marks }),
  setTicks: (id: string, keys: string[], on: boolean) => invoke<Marks>('set_ticks', { id, keys, on }),
  /** Where the player stopped in item `key` of Work `id`: `file` (its path from the Work's folder) of `size` bytes, at `at` s. The Work's record back. */
  setPosition: (id: string, key: string, file: string, at: number, size: number) => invoke<WorkMarks | null>('set_position', { id, key, file, at, size }),
  /** The player reached the end of item `key`: ticked when `tick`, its position dropped. The Work's record back. */
  endItem: (id: string, key: string, tick: boolean) => invoke<WorkMarks | null>('end_item', { id, key, tick }),
  /** Remove from In progress: drops these Works' positions. */
  forgetPositions: (ids: string[]) => invoke<Marks>('forget_positions', { ids }),
  moveMark: (from: string, to: string) => invoke<Marks>('move_mark', { from, to }),
  forgetMarks: (ids: string[], items: [string, string][]) => invoke<Marks>('forget_marks', { ids, items }),
  /** Opens a file, or says it is only in the cloud (its size) or plays in the app's player; `outside` opens it in its program all the same,
   * `program` in that program this once (Open with). A file only in the cloud opens only with `download`. */
  open: (path: string, download = false, outside = false, program: string | null = null) => invoke<{ cloud: number | null; play: boolean }>('open', { path, download, outside, program }),
  /** Why a file the player stopped on for `why` did not play: its drive is away, it is gone, its drive refuses to read it, or it can be read. The log keeps both. */
  mediaState: (path: string, why: string) => invoke<'away' | 'gone' | 'unreadable' | 'outside' | 'cloud' | 'readable'>('media_state', { path, why }),
  mediaHasVideo: (path: string) => invoke<boolean>('media_has_video', { path }),
  /** The name of the system's program for a file's type, which the player could not play. */
  mediaProgram: (path: string) => invoke<string | null>('media_program', { path }),
  setPlayNext: (on: boolean) => invoke<Settings>('set_play_next', { on }),
  /** Shows a file or folder selected in its parent folder; `open` opens a folder itself. */
  reveal: (path: string, open = false) => invoke<void>('reveal', { path, open }),
  info: () => invoke<Info>('info'),
  pickFolder: () => invoke<string | null>('pick_folder'),
  setCacheDir: (path: string | null, carry: boolean) => invoke<string>('set_cache_dir', { path, carry }),
  setAside: () => invoke<string[]>('set_aside'),
  /** Asks for an older copy's folder; its StoredData and the bytes a bring copies, or null when cancelled. */
  bringPick: () => invoke<{ path: string; bytes: number; programs: string[] } | null>('bring_pick'),
  /** Copies that data in and restarts the app. */
  bringData: (path: string) => invoke<void>('bring_data', { path }),
  /** What a bring finished at this start did, once: where from, and where it was kept if not used. */
  broughtFrom: () => invoke<{ from: string; unused: string | null } | null>('brought_from'),
  readLog: () => invoke<string>('read_log'),
  readNetworkLog: () => invoke<string>('read_network_log'),
  logEntries: (which: 'app' | 'network') => invoke<LogEntry[]>('log_entries', { which }),
  programList: () => invoke<ProgramList>('program_list'),
  /** Open with: the programs for one file's type, one row. */
  programsFor: (path: string) => invoke<ProgramList>('programs_for', { path }),
  details: () => invoke<Record<string, Detail>>('details'),
  onDetails: (f: (d: Record<string, Detail>) => void) => listen<Record<string, Detail>>('details', e => f(e.payload)),
  exportMarks: () => invoke<BackupFile | null>('export_marks'),
  importMarks: () => invoke<Imported | null>('import_marks'),
  clearMarks: () => invoke<Marks>('clear_marks'),
  setOpened: (id: string) => invoke<Marks>('set_opened', { id }),
  clearOpened: () => invoke<Marks>('clear_opened'),
  setOpenWith: (ext: string, program: string | null) => invoke<Settings>('set_open_with', { ext, program }),
  pickProgram: () => invoke<string | null>('pick_program'),
  thumbs: () => invoke<Thumbs>('thumbs'),
  rebuildThumbs: (ids: string[]) => invoke<void>('rebuild_thumbs', { ids }),
  // Choose a cover… (`decisions/2026/10/22/covers-are-chosen-never-fetched-by-themselves.md`): only findCovers, coverPreview and useWebCover go online.
  coverWords: (name: string) => invoke<string>('cover_words', { name }),
  findCovers: (words: string) => invoke<CoverResults[]>('find_covers', { words }),
  coverRound: () => invoke<number>('cover_round'),
  coverPreview: (url: string, round: number) => invoke<string>('cover_preview', { url, round }),
  useWebCover: (ids: string[], url: string, from: string) => invoke<void>('use_web_cover', { ids, url, from }),
  pickCoverFile: () => invoke<string | null>('pick_cover_file'),
  readCover: (data: string) => invoke<string>('read_cover', { data }),
  keepCover: (ids: string[], data: string) => invoke<void>('keep_cover', { ids, data }),
  hasCover: (ids: string[]) => invoke<boolean>('has_cover', { ids }),
  removeCover: (ids: string[]) => invoke<Record<string, Chosen>>('remove_cover', { ids }),
  restoreCover: (covers: Record<string, Chosen>) => invoke<void>('restore_cover', { covers }),
  wantThumbs: (ids: string[]) => invoke<void>('want_thumbs', { ids }),
  onThumbs: (f: (t: Thumbs) => void) => listen<Thumbs>('thumbs', e => f(e.payload)),
  photoSort: () => invoke<Sorting>('photo_sort'),
  onShots: (f: (left: number) => void) => listen<number>('shots', e => f(e.payload)),
  setReview: (photos: [string, number][], keep: boolean) => invoke<Marks>('set_review', { photos, keep }),
  forgetReview: (keys: string[]) => invoke<Marks>('forget_review', { keys }),
  restoreReview: (choices: Record<string, Choice>) => invoke<Marks>('restore_review', { choices }),
  saveMoveScript: (id: string, files: string[]) => invoke<string | null>('save_move_script', { id, files }),
  movePlan: (id: string) => invoke<MovePlan>('move_plan', { id }),
  setMoveTo: (id: string, path: string | null) => invoke<MovePlan>('set_move_to', { id, path }),
  moveSetAside: (id: string, files: string[]) => invoke<Moved>('move_set_aside', { id, files }),
  undoMove: (moveId: number) => invoke<Moved>('undo_move', { moveId }),
  lastMove: (id: string) => invoke<LastMove | null>('last_move', { id }),
  onMoveProgress: (f: (p: { done: number; total: number }) => void) => listen<{ done: number; total: number }>('move-progress', e => f(e.payload)),
  setPhotoGap: (hours: number) => invoke<Settings>('set_photo_gap', { hours }),
  openReview: (request: ReviewRequest) => invoke<void>('open_review', { request }),
  reviewRequest: () => invoke<ReviewRequest | null>('review_request'),
  onReviewRequest: (f: () => void) => listen('review-request', () => f()),
  tellReview: (news: ReviewNews) => emit('review-news', news),
  onReviewNews: (f: (news: ReviewNews) => void) => listen<ReviewNews>('review-news', e => f(e.payload)),
  /** The main window read folders again: the Review window takes its steps again when it comes back. */
  tellCatalog: () => emit('catalog-news'),
  onCatalogNews: (f: () => void) => listen('catalog-news', () => f()),
  onScanProgress: (f: (p: { section: string; files: number }) => void) => listen<{ section: string; files: number }>('scan-progress', e => f(e.payload)),
}

// Thumbnails are served as never changing; one made again under the same key needs a new address.
let round = 0
export const newRound = () => { round++ }

/** A thumbnail from the cache, served by the app's `thumb` protocol. */
export const thumbSrc = (key: string) => convertFileSrc(key, 'thumb') + (round ? `?r=${round}` : '')

/** The address the player reads a Video or Audio file from (`media.rs`). */
export const mediaSrc = (path: string) => convertFileSrc(path, 'media')
