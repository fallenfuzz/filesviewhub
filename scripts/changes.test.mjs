// The Section changes (`src/lib/changes.ts`) over the in-memory api (`src/lib/memory.ts`) and the
// catalog store: each change, its Undo, and a write or read that fails halfway put back whole.
// Run by `npm test`.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { runnerImport } from 'vite'

const load = async f => (await runnerImport(fileURLToPath(new URL(`../src/lib/${f}`, import.meta.url)))).module
const { Changes } = await load('changes.ts')
const { CatalogStore } = await load('store.ts')
const { MemoryApi } = await load('memory.ts')
const { relsOf } = await load('rels.ts')
const { S } = await load('strings.ts')
const { packed } = JSON.parse(readFileSync(new URL('./packed.fixture.json', import.meta.url), 'utf8'))

// One Courses folder checked on two drives, D (0000000D) and E (0000000E), and a Books folder.
const courses = packed.find(h => h.kind === 'Courses' && h.path === 'D:\\Lib')
const books = packed.find(h => h.kind === 'Books' && h.path === 'D:\\Lib')
const D = '0000000D:Lib', E = '0000000E:Lib', B = '0000000D:Books'
const SECTIONS = [{ ...courses, id: D, name: 'Lib' }, { ...courses, id: E, name: 'Lib', path: 'E:\\Lib', drive: 'E:\\' }, { ...books, id: B, name: 'Books' }]

/** Changes over a fresh in-memory api and store, with the window's settings and Show inside. */
async function setup({ merged = false, busy = false } = {}) {
  const api = new MemoryApi(SECTIONS)
  const store = new CatalogStore(api)
  await store.load()
  let settings = await api.settings()
  const ui = { merge: merged ? { [E]: D } : {}, views: {} }
  const saved = []
  const changes = new Changes({
    api, catalog: () => store.catalog,
    rules: () => ({ of: settings.folder_kinds ?? {}, caseKept: new Map(), caseDefault: false, inside: ui.merge, views: ui.views }),
    loadFolders: s => { settings = s },
    ui, saveUi: async () => { saved.push(structuredClone(ui)) },
    rename: (id, name) => store.rename(id, name),
    read: async (s, under) => { try { await store.read(s.id, under); return '' } catch (e) { return e.message } },
    busy: () => busy,
  })
  const sec = id => store.catalog.sections.find(s => s.id === id)
  /** The settings and Show inside as they are now, to compare after a failure or an Undo. */
  // The window keeps only the Folder kinds and the offers of what a command gives back (`loadFolders`).
  const state = () => structuredClone({ settings: api.settingsHeld, ui, held: { of: settings.folder_kinds, offered: settings.offered } })
  /** Takes the settings after a test wrote them straight to the api, as a window would. */
  const sync = async () => { settings = await api.settings() }
  return { api, store, ui, saved, changes, sec, state, sync }
}
/** The first top-level folder of Section `s`: its titles and its path there. */
function topOf(s) {
  const w = s.works.find(w => w.folder.length)
  const f = [w.folder[0]]
  return { f, rel: relsOf(s, f)[0] }
}
const change = c => ({ name: '', renamed: false, kind: null, rekind: false, merge: '', remerge: false, folders: {}, ...c })
const ok = r => { assert.ok(!('error' in r), `no error: ${r.error}`); return r }

test('a kind change writes it and reads the Section; Undo puts the kind back and reads again', async () => {
  const { api, changes, sec, state } = await setup()
  const before = state()
  const r = ok(await changes.applySection(sec(D), change({ kind: 'Books', rekind: true })))
  assert.equal(api.settingsHeld.folders[0].kind, 'Books')
  assert.deepEqual(api.calls, ['setSection', 'scan'])
  await r.undo()
  assert.deepEqual(state(), before)
  assert.deepEqual(api.calls, ['setSection', 'scan', 'setSection', 'scan'])
})

test('a name alone renames in place with no read; Undo gives the old name back', async () => {
  const { api, changes, sec } = await setup()
  const r = ok(await changes.applySection(sec(D), change({ name: 'Talks', renamed: true, kind: 'Courses' })))
  assert.equal(sec(D).name, 'Talks')
  assert.ok(!api.calls.includes('scan'))
  await r.undo()
  assert.equal(sec(D).name, D, 'the in-memory api names a Section without a name by its id')
})

test('a kind change whose read fails puts back the kind and Show inside, and says why', async () => {
  const { api, changes, sec, state, saved } = await setup()
  const before = state()
  api.failOn('scan')
  const r = await changes.applySection(sec(D), change({ kind: 'Books', rekind: true, merge: B, remerge: true }))
  assert.equal(r.error, S.notApplied('scan failed'))
  assert.deepEqual(state(), before)
  assert.deepEqual(saved.at(-1), before.ui, 'Show inside is saved as it was')
})

test('folder kinds whose second write fails take back the first and the Section kind', async () => {
  const { api, changes, sec, state } = await setup()
  const { rel } = topOf(sec(D))
  const before = state()
  api.failOn('setFolder', 1)
  const r = await changes.applySection(sec(D), change({ kind: 'Books', rekind: true, folders: { [rel]: 'Books', Other: 'Files' } }))
  assert.equal(r.error, 'setFolder failed')
  assert.deepEqual(state(), before)
})

test('folder kinds whose read fails halfway are all put back', async () => {
  const { api, changes, sec, state } = await setup()
  const { rel } = topOf(sec(D))
  const before = state()
  api.failOn('scan')
  const r = await changes.answerOffer(sec(D), [{ rel, kind: 'Books' }, { rel: 'Other', kind: 'Files' }], 'kinds')
  assert.equal(r.error, S.notApplied('scan failed'))
  assert.deepEqual(state(), before)
  assert.ok(!api.settingsHeld.offered.includes(D), 'the offer stays when nothing changed')
})

test('a folder kind is set on each drive of a merged Section; Undo puts back both', async () => {
  const { api, changes, sec, state } = await setup({ merged: true })
  const { f, rel } = topOf(sec(D))
  const before = state()
  const r = ok(await changes.applyFolder(sec(D), f, rel, { kind: 'Books', rekind: true }))
  assert.deepEqual(Object.keys(api.settingsHeld.folder_kinds).sort(), [`${D}/${rel}`, `${E}/${rel}`])
  assert.deepEqual(api.calls, ['setFolder', 'setFolder', 'scan', 'scan'])
  await r.undo()
  assert.deepEqual(state(), before)
})

test('a folder kind whose read fails on the second drive is put back on both, and the first read again', async () => {
  const { api, changes, sec, state } = await setup({ merged: true })
  const { f, rel } = topOf(sec(D))
  const before = state()
  api.failOn('scan', 1)
  const r = await changes.applyFolder(sec(D), f, rel, { kind: 'Books', rekind: true })
  assert.equal(r.error, S.notApplied('scan failed'))
  assert.deepEqual(state(), before)
  assert.deepEqual(api.calls, ['setFolder', 'setFolder', 'scan', 'scan', 'setFolder', 'setFolder', 'scan'])
})

test('a folder view whose second write fails leaves the first drive as it was', async () => {
  const { api, changes, sec, state } = await setup({ merged: true })
  const { f } = topOf(sec(D))
  const before = state()
  api.failOn('setFolder', 1)
  const r = await changes.setFolderView(D, f, 'tiles')
  assert.equal(r.error, 'setFolder failed')
  assert.deepEqual(state(), before)
  const r2 = ok(await changes.setFolderView(D, f, 'tiles'))
  assert.ok(Object.values(api.settingsHeld.folder_kinds).every(x => x.views.folder === 'tiles'))
  await r2.undo()
  assert.deepEqual(state(), before)
})

test('Make it a Section splits the folder out and reads; Undo puts it back with its own setting', async () => {
  const { api, changes, sec, state, sync } = await setup()
  const { rel } = topOf(sec(D))
  const key = `${D}/${rel}`
  await api.setFolder(key, 'Files', { folder: 'rows' })
  await sync()
  const before = state()
  const r = ok(await changes.makeSection(sec(D), rel, 'Books', {}))
  assert.equal(r.id, key)
  assert.equal(sec(key)?.split_from, D, 'the new Section is in the catalog')
  await r.undo()
  assert.equal(sec(key), undefined)
  assert.deepEqual(api.settingsHeld.folder_kinds[key], { kind: 'Files', views: { folder: 'rows' } })
  assert.deepEqual(state().ui, before.ui)
})

test('Make it a Section whose read fails leaves the folder and the views as they were', async () => {
  const { api, changes, sec, state } = await setup()
  const { rel } = topOf(sec(D))
  const before = state()
  api.failOn('scan')
  const r = await changes.makeSection(sec(D), rel, 'Books', {})
  assert.equal(r.error, S.notApplied('scan failed'))
  assert.deepEqual(state(), before)
  assert.equal(sec(`${D}/${rel}`), undefined, 'read again, the catalog has no such Section')
})

test('Put back whose read fails splits it out again, with its name, place and what showed inside it', async () => {
  const { api, changes, sec, state, ui, sync } = await setup()
  const { rel } = topOf(sec(D))
  const id = ok(await changes.makeSection(sec(D), rel, 'Books', {})).id
  await api.setSection(id, 'Mine', 'Books', true)
  await sync()
  ui.merge[B] = id
  const before = state()
  api.failOn('scan')
  const r = await changes.putBackSection(sec(id))
  assert.equal(r.error, S.notApplied('scan failed'))
  assert.deepEqual(state(), before)
  const back = ok(await changes.putBackSection(sec(id)))
  assert.equal(back.home.id, D)
  assert.equal(ui.merge[B], undefined)
  await back.undo()
  assert.deepEqual(state(), before)
})

test('Make each a Section whose second split fails puts back the first and the guessed kind', async () => {
  const { api, changes, sec, state } = await setup()
  const { rel } = topOf(sec(D))
  // A guessed kind is none in the settings.
  const s = { ...sec(D), guessed: true }
  api.settingsHeld.folders[0].kind = null
  const before = state()
  api.failOn('splitFolder', 1)
  const r = await changes.answerOffer(s, [{ rel, kind: 'Books' }, { rel: 'Other', kind: 'Files' }], 'sections')
  assert.equal(r.error, 'splitFolder failed')
  assert.deepEqual(state(), before)
  assert.deepEqual(api.calls, ['setSection', 'splitFolder', 'splitFolder', 'putBack', 'setFolder', 'setSection'])
})

test('Make each a Section: the offer is answered; Undo puts the folders back and makes the offer again', async () => {
  const { api, changes, sec, state } = await setup()
  const { rel } = topOf(sec(D))
  const before = state()
  const r = ok(await changes.answerOffer(sec(D), [{ rel, kind: 'Books' }], 'sections'))
  assert.deepEqual(r.made.map(m => m.id), [`${D}/${rel}`])
  assert.deepEqual(api.settingsHeld.offered, [D])
  await r.undo()
  assert.deepEqual(state(), before)
})

test('the offer put away is answered; Undo makes it again', async () => {
  const { api, changes, sec } = await setup()
  const r = ok(await changes.answerOffer(sec(D), [], 'away'))
  assert.deepEqual(api.settingsHeld.offered, [D])
  await r.undo()
  assert.deepEqual(api.settingsHeld.offered, [])
})

test('while folders are read, a change that reads changes nothing', async () => {
  const { api, changes, sec } = await setup({ busy: true })
  const { rel } = topOf(sec(D))
  for (const r of [await changes.applySection(sec(D), change({ kind: 'Books', rekind: true })), await changes.makeSection(sec(D), rel, 'Books', {})])
    assert.equal(r.error, S.waitForRead)
  assert.deepEqual(api.calls, [])
})

test('an answer whose offer cannot be kept as answered is taken back', async () => {
  const { api, changes, sec, state } = await setup()
  const { rel } = topOf(sec(D))
  const before = state()
  api.failOn('setOffered')
  const r = await changes.answerOffer(sec(D), [{ rel, kind: 'Books' }], 'kinds')
  assert.equal(r.error, 'setOffered failed')
  assert.deepEqual(state(), before)
})

test('a read that fails, then a put-back write that fails too: the others are put back and the read error is said', async () => {
  const { api, changes, sec, state } = await setup()
  const { rel } = topOf(sec(D))
  const before = state()
  api.failOn('scan')
  api.failOn('setFolder', 3) // two writes forward, then the second put-back write (last first: the first folder's) fails
  const r = await changes.answerOffer(sec(D), [{ rel, kind: 'Books' }, { rel: 'Other', kind: 'Files' }], 'kinds')
  assert.equal(r.error, S.notApplied('scan failed'))
  assert.deepEqual(Object.keys(api.settingsHeld.folder_kinds), [`${D}/${rel}`], 'only the write whose put-back failed is left')
  assert.notDeepEqual(state(), before)
})

test('a folder kind whose second drive refuses the write leaves the first as it was, with no read', async () => {
  const { api, changes, sec, state } = await setup({ merged: true })
  const { f, rel } = topOf(sec(D))
  const before = state()
  api.failOn('setFolder', 1)
  const r = await changes.applyFolder(sec(D), f, rel, { kind: 'Books', rekind: true })
  assert.equal(r.error, 'setFolder failed')
  assert.deepEqual(state(), before)
  assert.ok(!api.calls.includes('scan'))
})

test('Undo of Make each a Section whose read fails splits them out again', async () => {
  const { api, changes, sec } = await setup()
  const { rel } = topOf(sec(D))
  const r = ok(await changes.answerOffer(sec(D), [{ rel, kind: 'Books' }], 'sections'))
  const key = `${D}/${rel}`
  api.failOn('scan')
  await assert.rejects(r.undo(), { message: S.notApplied('scan failed') })
  assert.ok(api.settingsHeld.folders.some(x => `0000000D:${x.rel}` === key), 'split out again')
  assert.equal(api.settingsHeld.folder_kinds[key], undefined)
})
