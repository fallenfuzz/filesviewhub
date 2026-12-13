// The catalog store (`src/lib/store.ts`) over the in-memory api (`src/lib/memory.ts`), seeded from
// the samples the core's tests wrote to packed.fixture.json. Run by `npm test`.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { runnerImport } from 'vite'

const load = async f => (await runnerImport(fileURLToPath(new URL(`../src/lib/${f}`, import.meta.url)))).module
const { CatalogStore, findWork } = await load('store.ts')
const { MemoryApi } = await load('memory.ts')
const { packed } = JSON.parse(readFileSync(new URL('./packed.fixture.json', import.meta.url), 'utf8'))

// Three Sections of distinct ids: a Courses folder, a whole drive of Books, and an empty one.
const pick = (kind, path, works) => {
  const p = packed.find(h => h.kind === kind && h.path === path && (works ? h.w.length > 3 : !h.w.length))
  assert.ok(p, `the fixture has a ${kind} Section at ${path}`)
  return p
}
const COURSES = pick('Courses', 'D:\\Lib', true), BOOKS = pick('Books', 'Q:\\', true), EMPTY = pick('Books', 'D:\\Empty', false)
const ids = [COURSES.id, BOOKS.id, EMPTY.id]
/** A store over a fresh in-memory api, and what it was told. */
function setup(sections = [COURSES, BOOKS, EMPTY]) {
  const api = new MemoryApi(sections)
  const store = new CatalogStore(api)
  const told = []
  store.onchange = c => told.push(c.what)
  return { api, store, told }
}
/** Section `p` with its last Work gone: the rows before it stand as they were. */
const lessOne = p => ({ ...p, w: p.w.slice(0, -1) })
/** The bytes the api sends for all of Section `p`, with no other. */
async function bytesOf(p) {
  const { api, store } = setup([p])
  await store.load()
  return api.sent
}

test('the first load asks for every Section in parts; a load with nothing changed asks for none', async () => {
  const { api, store, told } = setup()
  await store.load()
  assert.deepEqual(store.catalog.sections.map(s => s.id), ids)
  assert.equal(store.catalog.sections[0].works.length, COURSES.w.length)
  assert.equal(store.catalog.sections[1].unlisted.length, BOOKS.u.length)
  assert.ok(api.parts.length > 3, 'several parts each')
  const sent = api.sent, works = store.catalog.sections[0].works
  await store.load()
  assert.equal(api.sent, sent, 'no part sent again')
  assert.equal(store.catalog.sections[0].works, works, 'the Works held are kept')
  assert.deepEqual(told, ['catalog', 'catalog'])
})

test('a read of the folder under some titles asks the core for its paths on disk', async () => {
  const { api, store } = setup()
  await store.load()
  const home = store.catalog.sections[0]
  const w = home.works.find(w => w.folder.length)
  assert.ok(w, 'a Work in a folder')
  const rel = w.id.slice(home.id.length).replace(/^\//, '')
  await store.read(home.id, w.folder.slice(0, 1))
  assert.deepEqual(api.readUnder.at(-1), [rel.split('/')[0]])
  await store.read(home.id, ['No such folder'])
  assert.equal(api.readUnder.at(-1), null, 'none found: the whole Section')
  await store.read(home.id, [])
  assert.equal(api.readUnder.at(-1), null)
})

test('one Section changed by a read sends that Section only', async () => {
  const { api, store } = setup()
  await store.load()
  const books = store.catalog.sections[1].works
  api.sent = 0; api.parts = []
  api.onDisk.set(COURSES.id, lessOne(COURSES))
  await store.read(COURSES.id)
  assert.equal(store.catalog.sections[0].works.length, COURSES.w.length - 1)
  assert.ok(api.parts.every(p => p.startsWith(COURSES.id + ':')), api.parts.join(' '))
  assert.equal(api.sent, await bytesOf(lessOne(COURSES)), 'the bytes of that Section alone')
  assert.equal(store.catalog.sections[1].works, books, 'the other Section keeps its Works')
})

test('a Section changes while a Work is open: the Work is found again by its id, or is gone', async () => {
  const { api, store } = setup()
  await store.load()
  const works = store.catalog.sections[0].works
  const kept = works[0], dropped = works.at(-1)
  const openKept = store.find(kept.id, COURSES.id), openDropped = store.find(dropped.id, COURSES.id)
  assert.equal(openKept.w, kept)
  assert.equal(openDropped.w, dropped)
  api.onDisk.set(COURSES.id, lessOne(COURSES))
  await store.read()
  const again = store.find(kept.id, COURSES.id)
  assert.notEqual(again.w, kept, 'a new Work, from the new catalog')
  assert.deepEqual(again.w, kept, 'with the same fields')
  assert.equal(again.s, store.catalog.sections[0])
  assert.equal(store.find(dropped.id, COURSES.id), undefined, 'gone with its file')
})

test('a Work is found in any Section when the one named is not there', () => {
  const w = { id: 'X/a' }, s = { id: 'X', works: [w] }
  assert.deepEqual(findWork([s], ['X/a'], 'Gone'), { w, s })
  assert.equal(findWork([s], ['X/b'], 'X'), undefined)
})

test('a merged card is found again when another copy took the newest Mark and the card its id', () => {
  // A merged card's id is the copy with the newest Mark; its other copies are in `copies`.
  const before = { id: 'A:K/Songs/', copies: ['B:K/Songs/'] }
  const after = { id: 'B:K/Songs/', copies: ['A:K/Songs/'] }
  const s = { id: 'A:K', works: [after] }
  assert.deepEqual(findWork([s], [before.id, ...before.copies], 'A:K'), { w: after, s })
  // Copies split into two cards: the one opened is found, not the other.
  const a = { id: 'A:K/Songs/' }, b = { id: 'B:K/Songs/' }, split = { id: 'A:K', works: [b, a] }
  assert.equal(findWork([split], [before.id, ...before.copies], 'A:K').w, a)
})

test('a read that changes nothing sends no part', async () => {
  const { api, store } = setup()
  await store.load()
  api.sent = 0
  api.onDisk.set(COURSES.id, { ...COURSES })
  await store.read()
  assert.equal(api.sent, 0)
})

test('a Drive goes away: its Sections grey, nothing is sent, the Works stay', async () => {
  const { api, store, told } = setup()
  await store.load()
  const works = store.catalog.sections[1].works
  api.sent = 0
  api.unplug(BOOKS.id)
  assert.deepEqual(await store.drivesAway(), [BOOKS.id])
  assert.equal(store.catalog.sections[1].online, false)
  assert.equal(store.catalog.sections[1].works, works)
  assert.equal(store.catalog.sections[0].online, true)
  // Asked again, nothing changes: no new catalog.
  const n = told.length
  await store.drivesAway()
  assert.equal(told.length, n)
  // The next heads say the same, and send nothing.
  await store.load()
  assert.equal(store.catalog.sections[1].online, false)
  assert.equal(api.sent, 0)
})

test('a Section changed while it is sent starts again from new heads, keeping the Sections taken', async () => {
  const { api, store } = setup()
  let once = true
  api.beforePart = id => { if (id === BOOKS.id && once) { once = false; api.put(lessOne(BOOKS)) } }
  await store.load()
  assert.equal(store.catalog.sections[1].works.length, BOOKS.w.length - 1)
  const courses = api.parts.filter(p => p.startsWith(COURSES.id + ':'))
  assert.equal(new Set(courses).size, courses.length, 'Courses was sent once')
})

test('a change asked for later and applied first is not undone by an older one', async () => {
  const { api, store } = setup([COURSES, EMPTY])
  // The load waits at its first part while Forget runs and is applied.
  let release, first = true
  const gate = new Promise(r => (release = r)), part = api.catalogPart.bind(api)
  api.catalogPart = async (...a) => { if (first) { first = false; await gate } return part(...a) }
  const slow = store.load()
  await new Promise(r => setTimeout(r, 0))
  assert.equal(await store.forget(EMPTY.id), true)
  release()
  assert.equal(await slow, false)
  assert.deepEqual(store.catalog.sections.map(s => s.id), [COURSES.id], 'the forgotten Section stays gone')
})

test('heads that arrive out of order: the newer are kept', async () => {
  const { api, store } = setup()
  await store.load()
  const older = await api.catalog()
  const newer = await api.renameSection(COURSES.id, 'Shelf')
  assert.ok(newer.changes > older.changes)
  assert.equal(await store.apply(newer), true)
  assert.equal(await store.apply(older), false, 'the older reply, arriving last, is dropped')
  assert.equal(store.catalog.sections[0].name, 'Shelf')
})

test('a drive marked away while a read is applied stays grey', async () => {
  const { api, store } = setup()
  await store.load()
  // The read's heads are taken before the drive check marks Books; its parts wait.
  let release
  const gate = new Promise(r => (release = r)), part = api.catalogPart.bind(api)
  api.catalogPart = async (...a) => { await gate; return part(...a) }
  api.onDisk.set(COURSES.id, lessOne(COURSES))
  const slow = store.read()
  await new Promise(r => setTimeout(r, 0))
  api.unplug(BOOKS.id)
  assert.deepEqual(await store.drivesAway(), [BOOKS.id])
  assert.equal(store.catalog.sections[1].online, false)
  release()
  assert.equal(await slow, true)
  assert.equal(store.catalog.sections[0].works.length, COURSES.w.length - 1, 'the read is applied')
  assert.equal(store.catalog.sections[1].online, false, 'Books stays grey')
  // Heads at the drive check's version or newer show it themselves.
  await store.load()
  assert.equal(store.catalog.sections[1].online, false)
})

test('forget and rename change the heads alone and send no part', async () => {
  const { api, store } = setup()
  await store.load()
  api.sent = 0
  await store.rename(COURSES.id, 'Shelf')
  assert.equal(store.catalog.sections[0].name, 'Shelf')
  await store.forget(BOOKS.id)
  assert.deepEqual(store.catalog.sections.map(s => s.id), [COURSES.id, EMPTY.id])
  assert.equal(api.sent, 0)
})

test('Marks and thumbnails: taken whole, or a batch added in place', async () => {
  const { api, store, told } = setup()
  api.marksHeld = { v: 3, works: { a: { mark: { m: 'next', at: 1 } } } }
  api.thumbsHeld = { done: [{ id: 'a', key: 'k', w: 1, h: 1, n: 1 }], left: 2 }
  await store.loadMarks()
  await store.loadThumbs()
  assert.equal(store.marks.works.a.mark.m, 'next')
  const held = store.thumbs
  store.gotThumbs({ done: [{ id: 'b', key: 'k2', w: 1, h: 1, n: 1 }], left: 0 })
  assert.equal(store.thumbs, held, 'added in place')
  assert.deepEqual(Object.keys(store.thumbs), ['a', 'b'])
  assert.equal(store.thumbsLeft, 0)
  assert.deepEqual(told, ['marks', 'thumbs', 'thumbs'])
})
