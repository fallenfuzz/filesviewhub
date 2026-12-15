<script lang="ts">
  import { flushSync, onMount, untrack } from 'svelte'
  import { api, newRound } from './lib/api'
  import { held, store } from './lib/store.svelte'
  import { findWork } from './lib/store'
  import { shownSections } from './lib/cards'
  import { ago, firstFile, hasDialog, keyIn, place, size, doneWord, COLORS, tickable, type Kind, type Detail, type Item, type Mark, type Marks, type Section, type Suggestion, type Work, type Info, type PhotoPlace, type MoveScope, type Thumbs, type Tab, type CoverTarget, type Chosen } from './lib/model'
  import { KINDS, S } from './lib/strings'
  import TitleBar from './lib/TitleBar.svelte'
  import FolderTree from './lib/FolderTree.svelte'
  import Library from './lib/Library.svelte'
  import WorkDialog from './lib/WorkDialog.svelte'
  import CoverPicker from './lib/CoverPicker.svelte'
  import Settings from './lib/Settings.svelte'
  import MoveAside from './lib/MoveAside.svelte'
  import { inReview, photoKey, placeOf, waitsAgain, type Notes } from './lib/review'
  import { orphansOf } from './lib/orphans'
  import { isEmpty, keepsPlace, markOf, markedIds, placeKey, positionIds, startOf, tickAdds, ticksOf, untickIds } from './lib/progress'
  import { adoptFolders, loadUi, saveUi, ui } from './lib/ui.svelte'
  import { ask } from './lib/ask.svelte'
  import AskBox from './lib/AskBox.svelte'
  import Menu from './lib/Menu.svelte'
  import SectionSettings, { type FolderChange, type SectionChange } from './lib/SectionSettings.svelte'
  import { shownIdOf } from './lib/inside'
  import { homesOf, kindAt, loadFolders, rules, setCaseDefault, setCaseKept } from './lib/folders.svelte'
  import { Changes, folderId } from './lib/changes'
  import ToastBox from './lib/ToastBox.svelte'
  import Player, { type Playing } from './lib/Player.svelte'
  import { atEnd, startAt, takesTicks } from './lib/playlist'
  import { PlaceSaver } from './lib/playsave'
  import { openWithActs } from './lib/openWith'
  import { playback } from './lib/playback'
  import { hideError, hideToast, showError, showToast } from './lib/toast.svelte'

  let ready = $state(false)
  let hasFolders = $state(false)
  // The catalog, the Marks and the thumbnails are the catalog store's (`lib/store.ts`): every
  // change goes through `store`, and this window reads them from `held`.
  const catalog = $derived(held.catalog)
  const marks = $derived(held.marks)
  const thumbs = $derived(held.thumbs)
  /** What Choose a cover… is open for (`decisions/2026/10/22/covers-are-chosen-never-fetched-by-themselves.md`). */
  let coverFor = $state<CoverTarget | null>(null)
  let details = $state<Record<string, Detail>>({})
  let lib = $state<ReturnType<typeof Library>>()
  const thumbsLeft = $derived(held.thumbsLeft)
  let info = $state<Info | null>(null)
  let query = $state('')
  let reading = $state('')
  let opened = $state<{ w: Work; s: Section } | null>(null)
  // After a new catalog the open Work is found again by its id, in its Section as shown; when it
  // is gone its dialog closes.
  $effect(() => {
    const c = catalog
    untrack(() => {
      if (opened) opened = findWork(shownSections(c, ui.merge, () => marks), [opened.w.id, ...(opened.w.copies ?? [])], opened.s.id) ?? null
    })
  })
  let settingsTab = $state<Tab | null>(null)
  /** The Section whose settings are open. */
  let sectionOpen = $state<Section | null>(null)
  function sectionSettings(s: Section) { sectionOpen = s }
  /** The folder whose Folder settings are open (`decisions/2026/10/14/a-folder-takes-its-own-kind-or-becomes-a-section.md`): its checked folder's Section, its titles and its path there. */
  let folderOpen = $state<{ s: Section; f: string[]; rel: string } | null>(null)
  function folderSettings(s: Section, f: string[], rel: string) { folderOpen = { s, f, rel } }
  let picks = $state(new Map<string, 'on' | 'off'>())
  /** Review's notes on Photos, and pictures still to be read for it. */
  let notes = $state<Notes>({})
  let shotsLeft = $state(0)
  /** The Photos Section whose set-aside photos the Move dialog is open for (`decisions/2026/10/09/review-moves-set-aside-photos-itself-with-undo.md`). */
  let movingAside = $state<{ place: PhotoPlace; scope?: MoveScope } | null>(null)
  /** Opens Review in its own window on these events, of the files `only` keeps, at `start`. */
  async function review(works: Work[], label: string, only?: (i: Item) => boolean, start?: Item) {
    const files = only ? works.flatMap(w => w.items).filter(only).map(i => i.path) : undefined
    try { await api.openReview({ works: works.map(w => w.id), label, files, start: start?.path }) } catch (e) { showError(e) }
  }
  let sortedAt = 0
  async function sort() {
    sortedAt = Date.now()
    const s = await api.photoSort()
    notes = s.notes
    shotsLeft = s.left
  }

  onMount(() => {
    const un = api.onScanProgress(p => (reading = S.reading(p.section, p.files)))
    const unThumbs = api.onThumbs(got)
    const unDetails = api.onDetails(d => Object.assign(details, d))
    // Notes are worked out again as pictures are read: often at first, then every few seconds.
    // A read dropped the kind of folders renamed or moved on disk: said once, as they are gone from the settings.
    const unLost = api.onKindsLost(async lost => {
      showToast(S.kindsLost(lost))
      loadFolders(await api.settings())
    })
    // The Review window's news: choices made, a move, or Review closed with photos marked.
    const unReview = api.onReviewNews(async news => {
      await store.loadMarks()
      // Review's read of the folder said its progress here too: it is over. Only that Section is sent.
      if (news.what === 'moved') { reading = ''; await store.load(); await store.loadThumbs(); await sort() }
      const w = news.what === 'closed' && news.n ? catalog.sections.flatMap(s => s.works).find(x => x.id === news.work) : undefined
      const p = w && placeOf(catalog, w)
      if (news.what === 'closed' && p) showToast(S.reviewKept(news.n), undefined, { label: S.moveShort, run: () => (movingAside = { place: p }) })
    })
    const unShots = api.onShots(left => {
      shotsLeft = left
      if (!left || Date.now() - sortedAt > 8000) sort()
    })
    ;(async () => {
      const st = await api.settings()
      hasFolders = st.folders.length > 0
      loadUi(st.ui)
      loadFolders(st)
      // How each drive compares folder names, for the folder settings; never waited on.
      api.drives().then(setCaseKept).catch(() => {})
      // A failed save must not stop the app opening: the views apply for this session anyway.
      if (adoptFolders(st.folders.map(folderId))) saveUi().catch(() => {})
      await store.load()
      await store.loadMarks()
      await store.loadThumbs()
      details = await api.details()
      await sort()
      info = await api.info()
      setCaseDefault(info.keeps_case)
      ready = true
      // A data file that could not be read at start is said once, with the way to its line in the log.
      const aside = await api.setAside()
      // A bring finished at this start is said too, in the same toast (one shows at a time).
      const brought = await api.broughtFrom()
      const said = brought ? (brought.unused ? S.broughtUnused(brought.unused) : S.brought(brought.from)) : ''
      if (aside.length) showToast([said, S.damagedAtStart(aside)].filter(Boolean).join(' '), undefined, { label: S.seeLog, run: () => (settingsTab = 'log') })
      else if (said) showToast(said)
      if (hasFolders) await rescan()
    })()
    // The read state's "N min ago" moves on with time.
    const clockTimer = setInterval(() => (clock = Date.now()), 30_000)
    // A drive unplugged while the app is open greys its Sections at once: the drives are
    // listed, no folder read, when the window gets focus and every 10 s while it is shown.
    const awayTimer = setInterval(() => { if (!document.hidden) drivesAway() }, 10_000)
    window.addEventListener('focus', drivesAway)
    return () => { clearInterval(clockTimer); clearInterval(awayTimer); window.removeEventListener('focus', drivesAway); un.then(f => f()); unThumbs.then(f => f()); unDetails.then(f => f()); unShots.then(f => f()); unLost.then(f => f()); unReview.then(f => f()) }
  })

  function got(t: Thumbs) {
    if (!t.left && thumbsLeft) api.info().then(i => (info = i)) // the cache grew
    store.gotThumbs(t)
  }

  /** Reads every checked folder again, or one Section or folder: the error's text, or '' when it
   *  worked. A `quiet` read leaves the error to the change that asked for it, which says it once. */
  async function rescan(only: Section | null = null, under: string[] = [], quiet = false) {
    hideError()
    reading = S.reading(under.at(-1) ?? only?.name ?? 'folders', 0)
    let why = ''
    try { await store.read(only?.id ?? null, under) } catch (e) { why = e instanceof Error ? e.message : String(e); if (!quiet) showError(why) }
    const ok = !why
    if (ok) api.tellCatalog()
    // A read of one folder leaves the Sections' read times as they were: the status bar names it.
    if (ok) partRead = under.length ? { name: place(under.at(-1)!), at: Date.now() / 1000 } : null
    await store.loadThumbs()
    await sort()
    reading = ''
    info = await api.info()
    return why
  }
  async function rethumb(ids: string[]) {
    await api.rebuildThumbs(ids)
    newRound()
    await store.loadThumbs()
  }
  /** Removes a chosen cover (Remove this cover, Not this cover): the card or tile shows what its
   *  files give again, and Undo puts it back. */
  async function removeCover(ids: string[]) {
    try {
      const gone = await api.removeCover(ids)
      await store.loadThumbs()
      if (Object.keys(gone).length) showToast(S.coverRemoved, () => restoreCover(gone))
    } catch (e) { showError(e) }
  }
  async function restoreCover(gone: Record<string, Chosen>) {
    try {
      await api.restoreCover(gone)
      await store.loadThumbs()
    } catch (e) { showError(e) }
  }
  /** A cover was chosen in the picker: its thumbnail arrives with the next batch. */
  async function coverChosen() {
    coverFor = null
    await store.loadThumbs()
    showToast(S.coverSet)
  }
  async function firstSave() {
    const on = [...picks].filter(([, v]) => v === 'on').map(([k]) => k)
    const off = [...picks].filter(([, v]) => v === 'off').map(([k]) => k)
    hasFolders = (await api.setFolders(on, off)).folders.length > 0
    await rescan()
    // The first new Section opens, so the person sees what was read rather than an empty Next up.
    const first = catalog.sections.find(s => s.works.length) ?? catalog.sections[0]
    if (first) lib?.go({ t: 'section', id: first.id, folder: [] })
  }
  // Bringing an older copy's data (`decisions/2026/12/13/storeddata-files-are-versioned-and-brought-from-an-older-copy.md`):
  // offered while this copy has no folder and no mark; the app restarts once it is copied.
  const fresh = $derived(!hasFolders && isEmpty(marks))
  let bringing = $state(false)
  let copying = $state(false)
  async function bring() {
    // The whole first screen waits while the copy runs: folders saved meanwhile would stop it being used.
    bringing = true
    try {
      const from = await api.bringPick()
      if (!from || !(await ask(S.bringSure(from.path, size(from.bytes), from.programs), S.bringGo))) { bringing = false; return }
      copying = true
      await api.bringData(from.path)
    } catch (e) {
      bringing = copying = false
      showError(e)
    }
  }
  async function changed(again: boolean) {
    const st = await api.settings()
    hasFolders = st.folders.length > 0
    loadFolders(st)
    // A cache move plans the thumbnails again.
    if (again) await rescan()
    else await store.loadThumbs()
  }
  async function mark(m: 'next' | 'done' | null) {
    if (opened) await markWork(opened.w, m)
  }
  // A folder Work with more than one file opens its dialog; any other opens its file (`decisions/2026/09/29/folder-shows-own-works-and-one-box-shape.md`'s Hub cards).
  function openWork(w: Work, s: Section) {
    if (hasDialog(w)) opened = { w, s }
    else { const f = firstFile(w); if (f) openFile(f.path, w) }
  }
  function openById(id: string) {
    for (const s of catalog.sections) {
      const w = s.works.find(w => w.id === id)
      if (w) { opened = { w, s }; return }
    }
  }
  /** `path` is in folder `dir`, by its text; a Windows path in any case. */
  function isUnder(path: string, dir: string) {
    const win = dir.includes('\\')
    const [p, d] = win ? [path.toLowerCase(), dir.toLowerCase()] : [path, dir]
    const end = win ? '\\' : '/'
    return p === d || p.startsWith(d.endsWith(end) ? d : d + end)
  }
  /** A file or folder on a drive that is not connected cannot open: a toast says so, and true. A
   * connected Section with the same path (another drive given its letter) opens it. */
  function awayToast(path: string) {
    if (catalog.sections.some(s => s.online && isUnder(path, s.path))) return false
    const away = catalog.sections.find(s => !s.online && !s.gone && isUnder(path, s.path))
    if (away) showToast(S.openAway(away.drive))
    return !!away
  }
  async function drivesAway() {
    if (!ready || reading) return
    // Only those Sections change, so a rename or a removal made meanwhile stays.
    await store.drivesAway().catch(() => {})
  }
  /** Opens a file; a file of Work `w` puts the Work first on Home's Recently opened. */
  /** What the player plays, or null (`Player.svelte`). */
  let playing: Playing | null = $state(null)
  let playNext = $state(true)
  async function openFile(path: string, w?: Work, program: string | null = null) {
    hideError()
    if (awayToast(path)) return
    try {
      // A file only in the cloud downloads as it opens, so the person is asked first.
      let r = await api.open(path, false, false, program)
      if (r.cloud !== null) {
        if (!await ask(S.downloadSure(path.replace(/^.*[\\/]/, ''), size(r.cloud)), S.downloadOpen)) return
        r = await api.open(path, true, false, program)
      }
      if (r.play) await play(path, w)
      if (w) store.setMarks(await api.setOpened(w.id))
    } catch (e) { showError(e) }
  }
  /** The Work a file is in, for Recently opened and the player's queue. */
  const workOfFile = (path: string) => opened?.w ?? catalog.sections.flatMap(s => s.works).find(w => w.items.some(i => i.path === path))
  /** Settings, Programs opened at one type, from Open with's Always open .ext files in…. */
  let programsAt = $state<string | null>(null)
  /** Open with (fileMenus.ts), on every file's menu: once in a program, or its type for good. */
  const openWith = openWithActs((p, program) => openFile(p, workOfFile(p), program), ext => { programsAt = ext; settingsTab = 'programs' })
  /** Plays a file in the player, with the rest of its Work's lessons or tracks after it. The Work
   * dialog closes, so the catalog and the player are in use while it plays. */
  async function play(path: string, w?: Work) {
    const name = path.replace(/^.*[\\/]/, '')
    const alone: Item = { name, rel: name, path, ext: name.replace(/^.*\./, '').toLowerCase(), size: 0, mtime: 0, cloud: false, key: name, title: name.replace(/\.[^.]*$/, ''), group: '', role: 'main' }
    const s = startAt(w, path) ?? { queue: [alone], at: 0 }
    playNext = (await api.settings()).play_next
    opened = null
    playing = { ...s, title: w?.title ?? s.queue[0].title, ticks: takesTicks(w) && s.queue.length > 1, work: w && !w.event ? w : undefined }
  }
  const places = new PlaceSaver((id, r) => store.setRecord(id, r))
  /** The player stopped in item `i` of Work `w` (`decisions/2026/12/14/the-player-keeps-where-the-person-stopped.md`):
   * at its end the item is ticked in a Work that takes Ticks, never marked; elsewhere its position is kept. */
  function keepPlace(w: Work, i: Item, at: number, length: number, ended: boolean, playing: boolean) {
    if (!keepsPlace(w, i)) return
    const key = placeKey(w, i)
    const end = atEnd({ at, length, ended, playing })
    places.put(`${w.id}\n${key}`, w.id, end ? () => api.endItem(w.id, key, tickable(w)) : () => api.setPosition(w.id, key, i.rel, at, i.size), end)
  }
  /** The player could not play `i`: a drive away or a file gone says so and opens nothing; a file
   * that can be read opens in the system's program when the person `chosen` it and its format
   * failed, with a toast that keeps it there for its type, and is offered there otherwise. A file
   * only in the cloud is downloaded and played `again` only once the person agrees. */
  async function playFailed(i: Item, why: string, chosen: boolean, drive: boolean, again?: () => void) {
    const st = await api.mediaState(i.path, why).catch(() => 'unreadable' as const)
    if (st === 'away') return showToast(S.playAway(catalog.sections.find(s => isUnder(i.path, s.path))?.drive ?? ''))
    if (st === 'gone') return showToast(S.playGone(i.name))
    if (st === 'unreadable') return showToast(S.playUnreadable(i.name))
    if (st === 'outside') return
    try {
      if (st === 'cloud') {
        const r = await api.open(i.path)
        if (r.cloud !== null && again && (await download(i.path, r.cloud))?.play) again()
        return
      }
      const open = async () => {
        // Only a file only in the cloud the person agreed to play is downloaded for the program.
        const r = await api.open(i.path, false, true)
        if (r.cloud !== null && await askDownload(i.path, r.cloud)) await api.open(i.path, true, true)
      }
      // The drive read the first byte but failed the player: it is offered, never opened, as asking
      // the drive for the program's name can wait as long as the read did.
      if (drive) return showToast(S.playUnreadable(i.name), undefined, { label: S.openInProgram, run: () => open().catch(showError) })
      const program = await api.mediaProgram(i.path)
      if (!chosen) return showToast(S.playCannot(i.name), undefined, { label: S.openInNamed(program), run: () => open().catch(showError) })
      await open()
      showToast(S.playOutside(i.name, program), undefined, { label: S.alwaysOpenIn(i.ext, program), run: async () => {
        try { await api.setOpenWith(i.ext, null); showToast(S.alwaysSet(i.ext)) } catch (e) { showError(e) }
      } })
    } catch (e) { showError(e) }
  }
  const askDownload = (path: string, bytes: number) => ask(S.downloadSure(path.replace(/^.*[\\/]/, ''), size(bytes)), S.downloadOpen)
  /** Asks before a file only in the cloud of `bytes` downloads, then opens it, which lets it play
   * here; null when the person says no. */
  const download = async (path: string, bytes: number) => await askDownload(path, bytes) ? api.open(path, true) : null
  playback.failed = playFailed
  playback.download = async (path, bytes) => !!(await download(path, bytes))?.play
  playback.setNext = on => { playNext = on }
  async function clearOpened() {
    if (!await ask(S.clearOpenedSure, S.clear, true)) return
    try { store.setMarks(await api.clearOpened()) } catch (e) { showError(e) }
  }
  async function reveal(path: string, open = false) {
    hideError()
    if (awayToast(path)) return
    try { await api.reveal(path, open) } catch (e) { showError(e) }
  }
  /** Forgets a photo's Review choice, so it waits for Review again; Undo puts it back. */
  async function reviewAgain(w: Work, i: Item) {
    const key = photoKey(i, w), old = marks.review?.[key]
    if (!old) return
    // The toast says what the counts will: it waits for Review, or it stays, and only offers Not
    // needed when a step of Review shows it (a lone Junk photo is in none, `decisions/2026/10/21/junk-alone-never-waits-for-review.md`).
    const waits = waitsAgain(i, w, notes, marks), shown = inReview(i, w, notes, marks)
    try { store.setMarks(await api.forgetReview([key])) } catch (e) { showError(e); return }
    showToast((waits ? S.reviewAgainDone : shown ? S.reviewAgainKept : S.reviewAgainStays)(i.name), async () => { store.setMarks(await api.restoreReview({ [key]: old })) })
  }
  async function forget(s: Section) {
    // The Sections split out of it, at any depth, go with it (`decisions/2026/10/14/a-folder-takes-its-own-kind-or-becomes-a-section.md`).
    const inside = (id: string): string[] => catalog.sections.filter(x => x.split_from === id).flatMap(x => [x.name, ...inside(x.id)])
    if (!await ask(S.removeSure(s.name, inside(s.id)), S.removeFolder, true)) return
    await store.forget(s.id)
    hasFolders = (await api.settings()).folders.length > 0
  }
  /** A Mark lands on the Work's own id; clearing one on a merged card clears every copy, so the
   * card is left unmarked. A write that fails says so and reloads the Marks. */
  async function markWork(w: Work, m: 'next' | 'done' | null) {
    try {
      for (const id of m ? [w.id] : markedIds(w, marks)) store.setMarks(await api.setMark(id, m))
    } catch (e) {
      showError(e)
      await store.loadMarks()
    }
  }
  /** One Mark on several cards at once, as `markWork` sets it on each, saved in one write;
   * one toast's Undo puts back every Mark as it was, its date too. */
  async function markWorks(ws: Work[], m: 'next' | 'done' | null) {
    const at = Math.floor(Date.now() / 1000), now: Record<string, Mark | null> = {}, old: Record<string, Mark | null> = {}
    for (const w of ws) for (const id of m ? [w.id] : markedIds(w, marks)) {
      const was = markOf(marks, id) ?? null
      if (m ? was?.m === m : !was) continue
      now[id] = m ? { m, at } : null; old[id] = was
    }
    hideToast()
    if (!Object.keys(now).length) return
    // Cards, not ids: a merged card's copies count once.
    const n = m ? ws.length : ws.filter(w => markedIds(w, marks).some(id => id in now)).length
    const word = new Set(ws.map(doneWord)).size === 1 ? doneWord(ws[0]) : S.done
    try {
      store.setMarks(await api.putMarks(now))
      showToast(m ? S.markedMany(n, m === 'next' ? S.next : word) : S.clearedMany(n), async () => {
        // Only the Marks still as this change left them: one changed since keeps its new Mark.
        const back = Object.fromEntries(Object.entries(old).filter(([id]) => {
          const is = markOf(marks, id), was = now[id]
          return was ? is?.m === was.m && is.at === was.at : !is
        }))
        try { store.setMarks(await api.putMarks(back)) } catch (e) { showError(e); await store.loadMarks() }
      })
    } catch (e) {
      showError(e)
      await store.loadMarks()
    }
  }
  /** A Tick lands on the Work's own id, for the items no copy has ticked yet; an untick on a
   * merged card takes the items off every copy that has them. A write that fails says so
   * and reloads the Marks, so the dialog shows what is stored. */
  async function tick(keys: string[], on: boolean) {
    if (!opened) return
    const w = opened.w
    try {
      if (on) {
        const add = tickAdds(w, keys, marks)
        if (add.length) store.setMarks(await api.setTicks(w.id, add, true))
      } else for (const id of untickIds(w, keys, marks)) store.setMarks(await api.setTicks(id, keys, false))
    } catch (e) {
      showError(e)
      await store.loadMarks()
    }
  }
  /** The Section changes (`lib/changes.ts`): each returns its Undo, or its error, which shows as a toast. */
  const changes = new Changes({
    api, catalog: () => held.catalog, rules, loadFolders, ui, saveUi,
    rename: (id, name) => store.rename(id, name),
    read: (s, under) => rescan(s, under, true),
    busy: () => !!reading,
  })
  /** Applies Section settings; the toast's Undo puts back the name, kind and Show inside it had. */
  async function applySection(s: Section, c: SectionChange) {
    hideError()
    const r = await changes.applySection(s, c)
    if ('error' in r) return showError(r.error)
    const now = catalog.sections.find(x => x.id === s.id)
    // A Section whose drive is not connected keeps what was read last time until it is read.
    const text = !now?.online && c.rekind ? S.sectionSavedAway(now?.name ?? s.name)
      : S.sectionSaved(now?.name ?? s.name, c.rekind ? KINDS[now?.kind ?? s.kind].name : null)
    showToast(text, r.undo)
  }
  /** The Section shown that a Section shows inside, or its own id (`decisions/2026/10/05/checked-folders-on-any-drive.md`). */
  const shownOf = (s: Section) => shownIdOf(catalog.sections, ui.merge, s.id)
  /** The same folder in the other Sections of a merged one, for the dry run. */
  const alsoOf = (o: { s: Section; f: string[]; rel: string }) => homesOf(catalog, shownOf(o.s), o.f).filter(p => p.home.id !== o.s.id || p.rel !== o.rel).map(p => ({ id: p.home.id, rel: p.rel }))
  /** Applies Folder settings, a kind change; the toast's Undo puts back the kind it had (`decisions/2026/10/14/a-folder-takes-its-own-kind-or-becomes-a-section.md`). */
  async function applyFolder(s: Section, f: string[], rel: string, c: FolderChange) {
    hideError()
    const r = await changes.applyFolder(s, f, rel, c)
    if ('error' in r) return showError(r.error)
    const now = catalog.sections.find(x => x.id === s.id) ?? s
    const name = place(f.at(-1) ?? '')
    const text = !now.online && c.rekind ? S.sectionSavedAway(name) : S.sectionSaved(name, c.rekind ? KINDS[kindAt(now, rel)].name : null)
    showToast(text, r.undo)
  }
  /** Folder settings' Make it a Section: the folder becomes a Section of its own and opens; the
   * toast's Undo puts it back as it was. */
  async function makeSection(s: Section, rel: string, kind: Kind, views: Record<string, string>) {
    hideError()
    const r = await changes.makeSection(s, rel, kind, views)
    if ('error' in r) return showError(r.error)
    const made = catalog.sections.find(x => x.id === r.id)
    lib?.go({ t: 'section', id: r.id, folder: [] })
    showToast(S.madeSection(made?.name ?? rel), r.undo)
  }
  /** Section settings' Suggest kinds for its folders: the offer is made again, at the top of the Section shown. */
  async function suggestAgain(s: Section) {
    hideError()
    const r = await changes.suggestAgain(s)
    if ('error' in r) return showError(r.error)
    lib?.go({ t: 'section', id: shownOf(s), folder: [] })
  }
  const orphans = $derived.by(() => { const o = orphansOf(catalog, marks); return o.gone.length + o.items.length })
  const gone = $derived(catalog.sections.filter(s => s.gone).length)
  const works = $derived(catalog.sections.reduce((a, s) => a + s.works.length, 0))
  const lastRead = $derived(Math.max(0, ...catalog.sections.filter(s => s.online).map(s => s.scanned_at)))
  const cacheSize = $derived(info?.places.find(p => p.path === info?.cache_dir)?.size ?? 0)
  /** The last read of one folder (its Read this folder again, a kind change, a move): newer than a whole read, the status bar says it. */
  let partRead = $state<{ name: string; at: number } | null>(null)
  let clock = $state(Date.now())
  const wholeState = $derived.by(() => { void clock; return lastRead ? S.readAgo(ago(lastRead)) : '' })
  const partAgo = $derived.by(() => { void clock; return partRead && partRead.at > lastRead ? ago(partRead.at) : '' })
  const partState = $derived(partAgo && partRead ? S.folderReadAgo(partRead.name, partAgo) : '')
  const readState = $derived(reading || partState || wholeState)
  /** Its hover gives both when a folder was read after the rest. */
  const readTip = $derived(reading || [partState, wholeState].filter(Boolean).join('\n'))

  /** How far the status bar gives way so the read state stays whole: 1 shortens the
   *  network line, 2 also leaves out Cache, 3 also the version. */
  let squeeze = $state(0)
  let bar = $state<HTMLElement>()
  let fitting = 0
  const netShort = $derived(squeeze > 0)
  const cut = (e: Element) => e.scrollWidth > e.clientWidth
  function fitBar() {
    cancelAnimationFrame(fitting)
    fitting = requestAnimationFrame(() => {
      const left = bar?.querySelector('.left')
      if (!left) return
      for (let n = 0; n <= 3; n++) {
        squeeze = n
        flushSync()
        // A folder name in the read state is cut inside it: that counts too.
        if (!cut(left) && ![...left.children, ...left.querySelectorAll('.pn')].some(cut)) break
      }
    })
  }
  $effect(() => {
    void [readState, hasFolders, gone, orphans, thumbsLeft, info, cacheSize]
    fitBar()
  })
  $effect(() => {
    if (!bar) return
    const ro = new ResizeObserver(fitBar)
    ro.observe(bar)
    return () => ro.disconnect()
  })
  // F1 opens Settings, Help, unless another dialog is open.
  function help(e: KeyboardEvent) {
    if (e.key !== 'F1' || document.querySelector('dialog[open]:not([aria-labelledby="settings-title"])')) return
    e.preventDefault()
    settingsTab = 'help'
  }
</script>

<!-- WebView2's own menu (Back, Refresh, Print) is no part of the app: a right-click with no menu
     of the app's own shows nothing, except in a text box or on selected text, for Cut, Copy and Paste. -->
<svelte:window oncontextmenu={e => !(e.target as Element).closest?.('input, textarea, [contenteditable]') && !getSelection()?.toString() && e.preventDefault()}
  onkeydown={help} />
{#if hasFolders}<a class="skip" href="#works">{S.skipToWorks}</a>{/if}
<div class="app">
  <TitleBar bind:query search={ready && hasFolders && works > 0} onhome={() => lib?.home()} onsettings={() => (settingsTab = 'folders')} />
  {#if !ready}
    <div></div>
  {:else if !hasFolders}
    <div class="welcome" inert={bringing} class:busy={bringing}>
      <h1>{S.welcome}</h1>
      <p class="muted">{S.welcomeWhat}</p>
      {#if fresh}<p class="bring">{S.bringAsk} <button class="link" disabled={bringing} onclick={bring}>{copying ? S.bringing : S.bringFrom}</button></p>{/if}
      <FolderTree bind:picks />
      <div class="go"><button class="btn primary" disabled={![...picks.values()].includes('on')} onclick={firstSave}>{S.saveAndRead}</button></div>
    </div>
  {:else}
    <Library bind:this={lib} {catalog} {marks} {thumbs} {details} bind:query onopen={openWork} onmark={markWork} onmarkmany={markWorks} onfile={openFile} {openWith} onclearopened={clearOpened} onreveal={reveal} onkind={sectionSettings}
      {notes} {shotsLeft} onreview={review} onmove={(p, scope) => (movingAside = { place: p, scope })}
      onfolder={folderSettings} reading={!!reading} onreread={rescan} onrethumb={rethumb} onchoosecover={t => (coverFor = t)} onremovecover={removeCover} onsettings={t => (settingsTab = t)} onforget={forget} onwork={openById} {changes} onagain={reviewAgain}
      onunplace={async w => { try { store.setMarks(await api.forgetPositions(positionIds(w, marks))) } catch (e) { showError(e) } }} />
  {/if}
  {#if playing}
    {#key playing}
      <Player bind:playing bind:next={() => playNext, v => { playNext = v; api.setPlayNext(v).catch(showError) }} onclose={() => (playing = null)}
        onfail={(i, why, chosen, drive) => { const was = playing; playing = null; playFailed(i, why, chosen, drive, () => { if (was) playing = { ...was } }) }}
        onstopped={() => showToast(S.playedStopped)}
        startAt={i => (playing?.work ? startOf(playing.work, i, marks) : 0)}
        onplace={keepPlace} />
    {/key}
  {/if}
  <footer bind:this={bar}>
    <div class="left">
    <span class="state" class:live={!!reading} title={readTip}>{#if !reading && partAgo && partRead}<!-- A long folder name is cut, never the time. --><span class="pn" dir="auto">{partRead.name}</span><span class="pa">{S.folderReadAgo('', partAgo)}</span>{:else}{readState}{/if}</span>
    {#if hasFolders}<button onclick={() => rescan()} disabled={!!reading}>{S.refresh}</button>{/if}
    {#if gone && !reading}<button class="warn" onclick={() => (settingsTab = 'folders')}>{S.goneBar(gone)}</button>{/if}
    {#if orphans && !reading}<button class="warn" onclick={() => (settingsTab = 'marks')}>{S.orphansBar(orphans)}</button>{/if}
    {#if thumbsLeft}<span class="live">{S.thumbsLeft(thumbsLeft)}</span>{/if}
    <button onclick={() => (settingsTab = 'about')} title={netShort ? S.network : undefined}>{netShort ? S.networkShort : S.network}</button>
    </div>
    {#if info && squeeze < 2}<span title={info.cache_dir}>{S.cache(size(cacheSize))}</span>{/if}
    {#if info && squeeze < 3}<span class="ver">{S.versionBar(info.version, info.build)}</span>{/if}
  </footer>
</div>

{#if coverFor}
  <CoverPicker target={coverFor} onchosen={coverChosen} onremove={async ids => { coverFor = null; await removeCover(ids) }} onclose={() => (coverFor = null)} />
{/if}
{#if opened}
  <WorkDialog work={opened.w} section={opened.s} color={COLORS[Math.max(0, catalog.sections.findIndex(s => s.id === opened!.s.id)) % COLORS.length]}
    {thumbs} {details} mark={markOf(marks, opened.w.id)} ticks={ticksOf(opened.w, marks) ?? {}} onmark={mark} ontick={tick}
    {notes} {marks} onreview={() => { if (opened) review([opened.w], opened.w.title) }}
    onfile={p => openFile(p, opened?.w)} {openWith} onreveal={reveal} onclose={() => (opened = null)} />
{/if}
<AskBox />
<Menu />
{#if movingAside}
  <MoveAside section={movingAside.place} scope={movingAside.scope} {catalog} {thumbs} onmoved={async () => { await store.loadMarks(); if (movingAside) await rescan(movingAside.place.home, movingAside.place.under) }} onreveal={reveal} onclose={() => (movingAside = null)} />
{/if}
{#if settingsTab}
  <Settings bind:tab={settingsTab} bind:programsAt {catalog} bind:marks={() => marks, m => store.setMarks(m)} onchanged={changed} onforget={forget} onrethumb={rethumb} onsection={s => sectionSettings(s)} onclose={() => { settingsTab = null; api.info().then(i => (info = i)) }} />
{/if}

{#if sectionOpen}
  {#key sectionOpen.id}
    <SectionSettings section={sectionOpen} {catalog} reading={!!reading} onapply={c => sectionOpen && applySection(sectionOpen, c)}
      onsplittop={(rel, k, v) => sectionOpen && makeSection(sectionOpen, rel, k, v)} onsuggest={() => sectionOpen && suggestAgain(sectionOpen)} onclose={() => (sectionOpen = null)} />
  {/key}
{/if}
{#if folderOpen}
  {#key keyIn(folderOpen.s.id, folderOpen.rel)}
    <SectionSettings section={folderOpen.s} shown={catalog.sections.find(x => x.id === shownOf(folderOpen!.s)) ?? folderOpen.s} {catalog} folder={{ f: folderOpen.f, rel: folderOpen.rel, also: alsoOf(folderOpen) }} reading={!!reading}
      onfolder={c => folderOpen && applyFolder(folderOpen.s, folderOpen.f, folderOpen.rel, c)} onsplit={(k, v) => folderOpen && makeSection(folderOpen.s, folderOpen.rel, k, v)} onclose={() => (folderOpen = null)} />
  {/key}
{/if}
<ToastBox />

<style>
  .skip { position: absolute; left: -9999px; top: 6px; z-index: 10; background: var(--field); padding: 6px 10px; border-radius: 6px; }
  .skip:focus { left: 8px; }
  .app { height: 100%; display: grid; grid-template-rows: 44px 1fr auto 30px; }
  .app > footer { grid-row: 4; }
  .welcome { padding: 28px 40px 20px; display: flex; flex-direction: column; min-height: 0; max-width: 820px; width: 100%; margin: 0 auto; }
  .welcome h1 { margin: 0 0 6px; font-size: 26px; }
  .welcome p { margin: 0 0 16px; max-width: 70ch; }
  .bring { margin: -6px 0 14px; }
  .welcome.busy { opacity: 0.6; cursor: progress; }
  .bring .link { border: 0; background: none; padding: 0; color: var(--link); font: inherit; cursor: pointer; }
  .bring .link:hover { text-decoration: underline; }
  .go { display: flex; justify-content: flex-end; margin-top: 12px; }
  /* The read state gives way last: fitBar shortens the network line, then leaves out Cache and
     the version, before the state is cut. */
  footer { display: flex; gap: 18px; align-items: center; padding: 0 14px; font-size: 12px; color: var(--soft); background: var(--bar); border-top: 1px solid var(--line); white-space: nowrap; overflow: hidden; }
  footer .left { flex: 1; min-width: 0; display: flex; gap: 18px; align-items: center; overflow: hidden; }
  footer .left > * { flex: none; }
  footer .left .state { flex: 0 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  footer .left .state:has(.pn) { display: flex; }
  .state .pn { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .state .pa { flex: none; white-space: pre; }
  footer button { border: 0; background: none; color: var(--link); padding: 0 2px; min-height: 24px; font-size: 12px; flex: none; }
  footer button:disabled { color: var(--muted); }
  .live::before { content: ""; display: inline-block; width: 7px; height: 7px; border-radius: 50%; background: var(--done); margin-right: 6px; }
  footer .ver { color: var(--muted); }
  footer button.warn { color: var(--next-ink); background: var(--next); border-radius: 4px; padding: 0 6px; }
</style>
