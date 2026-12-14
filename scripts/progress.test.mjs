// A Work's progress (`src/lib/progress.ts`): items done, the next item, and what Marks hold. Run
// by `npm test`; Vite loads the module as the app does.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { runnerImport } from 'vite'

const { module: p } = await runnerImport(fileURLToPath(new URL('../src/lib/progress.ts', import.meta.url)))

const item = (key, extra = {}) => ({ rel: `${key}.mp4`, name: `${key}.mp4`, key, ext: 'mp4', title: key, ...extra })
const course = (items, extra = {}) => ({ id: 'AAAA0001:Kids/Songs/', title: 'Songs', path: '', folder: [], is_folder: true, items, media: ['Watching'], size: 30, added: 0, cloud: 0, year: null, ...extra })

test('items done count each Tick key once, and only on a Work that takes Ticks', () => {
  // A lesson's video and its handout share one key.
  const w = course([item('01'), item('01', { rel: '01.pdf', ext: 'pdf', role: 'doc' }), item('02'), item('03')])
  assert.deepEqual(p.doneOf(w, { '01': 1, '03': 2, gone: 3 }), { done: 2, of: 3 })
  assert.deepEqual(p.doneOf(w, undefined), { done: 0, of: 3 })
  // A file and a one-lesson folder take no Ticks.
  assert.deepEqual(p.doneOf({ ...w, is_folder: false }, { '01': 1 }), { done: 0, of: 0 })
  assert.deepEqual(p.doneOf(course([item('01')]), { '01': 1 }), { done: 0, of: 0 })
})

test('the next item is the first lesson with no Tick, in the Work order; none once all are ticked', () => {
  const w = course([item('01'), item('cc', { role: 'cc' }), item('02'), item('03')])
  assert.equal(p.nextItem(w, {}).key, '01')
  assert.equal(p.nextItem(w, { '01': 1, '03': 1 }).key, '02')
  assert.equal(p.nextItem(w, { '01': 1, '02': 1, '03': 1 }), undefined)
})

test('what Marks hold, and nothing at all', () => {
  const none = p.noMarks()
  assert.ok(p.isEmpty(none))
  assert.ok(!p.anyOpened(none))
  const m = { v: 3, works: { a: { mark: { m: 'next', at: 1 }, ticks: { '01': 1, '02': 2 } }, b: { ticks: { '01': 3 } }, c: { opened: 5 } }, review: { 'S/x.jpg': { keep: true, at: 1 } } }
  assert.deepEqual(p.held(m), { marks: 1, ticks: 3, review: 1 })
  assert.ok(!p.isEmpty(m) && p.anyOpened(m))
  assert.ok(!p.isEmpty({ ...p.noMarks(), works: { c: { opened: 5 } } }), 'a time opened alone is kept data')
  // The orphan rule: every field but the time opened keeps a gone Work.
  assert.deepEqual(p.keptIds(m), ['a', 'b'])
  assert.ok(!p.keepsOrphan({ opened: 5 }) && !p.keepsOrphan({ ticks: {} }) && p.keepsOrphan({ ticks: { '01': 1 } }))
  assert.ok(p.keepsOrphan({ opened: 5, note: { text: 'x', at: 1 } }), 'a field added later counts with no change')
  assert.deepEqual(p.marked(m), [['a', { m: 'next', at: 1 }]])
  assert.deepEqual(p.ticked(m).map(([id]) => id), ['a', 'b'])
  assert.deepEqual(p.ownTicks(m, 'a'), { '01': 1, '02': 2 })
  assert.equal(p.markOf(m, 'b'), undefined)
})

// Where the person stopped (`marks.rs` `Position`), as the player keeps it.
const at = (file, secs, set, size = 100) => ({ file, at: secs, size, set })
const sized = key => item(key, { size: 100, path: `C:/Kids/Songs/${key}.mp4` })
const film = { ...course([{ ...sized('Film'), rel: 'Film.mkv', name: 'Film.mkv', key: '' }]), id: 'AAAA0001:Films/Film.mkv', is_folder: false, items: [{ ...sized('Film'), rel: 'Film.mkv', key: '' }] }
const marksOf = works => ({ v: 4, works })

test('a position holds while its file is in the Work with that size, and set after its Tick', () => {
  const w = course([sized('01'), sized('02'), sized('03')])
  const m = marksOf({ [w.id]: { ticks: { '01': 50, '03': 10 }, positions: { '01': at('01.mp4', 90, 40), '02': at('02.mp4', 760, 60, 999), '03': at('03.mp4', 120, 20) } } })
  assert.deepEqual(Object.keys(p.positionsOf(w, m)), ['03'], 'one ended by its Tick, one of another size')
  const gone = marksOf({ [w.id]: { positions: { '02': at('02-old.mp4', 760, 60) } } })
  assert.deepEqual(p.positionsOf(w, gone), {}, 'a file no longer in the Work')
  // A single-file Work keeps it under the fixed key, whatever its file is named now.
  assert.equal(p.positionsOf(film, marksOf({ [film.id]: { positions: { '*': at('Old name.mkv', 300, 5) } } }))['*'].at, 300)
  assert.equal(p.placeKey(film, film.items[0]), '*')
  assert.equal(p.placeKey(w, w.items[1]), '02')
})

test('resume: the latest position, else the first item with no Tick, else the first item', () => {
  const w = course([sized('01'), sized('02'), sized('03')])
  const r = p.resumeOf(w, marksOf({ [w.id]: { ticks: { '01': 1 }, positions: { '02': at('02.mp4', 760, 5), '03': at('03.mp4', 40, 9) } } }))
  assert.deepEqual([r.item.key, r.at], ['03', 40])
  assert.deepEqual([p.resumeOf(w, marksOf({ [w.id]: { ticks: { '01': 1 } } })).item.key, p.resumeOf(w, marksOf({})).at], ['02', 0])
  assert.equal(p.resumeOf(w, marksOf({ [w.id]: { ticks: { '01': 1, '02': 1, '03': 1 } } })).item.key, '01')
  assert.equal(p.startOf(w, w.items[1], marksOf({ [w.id]: { positions: { '02': at('02.mp4', 760, 5) } } })), 760, 'a lesson stopped at 12:40 starts at 12:40')
  assert.equal(p.startOf(w, w.items[0], marksOf({ [w.id]: { positions: { '02': at('02.mp4', 760, 5) } } })), 0)
})

test('time left: each item with no Tick once, its length less its position; unknown with a length unknown', () => {
  const w = course([sized('01'), sized('02'), item('02', { rel: '02.pdf', ext: 'pdf', role: 'doc' }), sized('03')])
  const details = Object.fromEntries(w.items.map(i => [i.path, { s: 600 }]))
  const m = marksOf({ [w.id]: { ticks: { '01': 1 }, positions: { '02': at('02.mp4', 100, 5) } } })
  assert.equal(p.timeLeft(w, m, details), 500 + 600)
  assert.equal(p.timeLeft(w, m, { ...details, [w.items[3].path]: {} }), undefined)
  assert.equal(p.timeLeft(film, marksOf({ [film.id]: { positions: { '*': at('Film.mkv', 100, 5) } } }), { [film.items[0].path]: { s: 5400 } }), 5300)
})

test('In progress: a position counts as a Tick does, and sorts by the later of the two', () => {
  const w = course([sized('01'), sized('02')])
  assert.equal(p.inProgressAt(film, marksOf({ [film.id]: { positions: { '*': at('Film.mkv', 2400, 70) } } })), 70, 'a half-watched film')
  assert.equal(p.inProgressAt(w, marksOf({ [w.id]: { ticks: { '01': 50 }, positions: { '02': at('02.mp4', 40, 60) } } })), 60)
  assert.equal(p.inProgressAt(w, marksOf({ [w.id]: { mark: { m: 'done', at: 1 }, positions: { '02': at('02.mp4', 40, 60) } } })), -1)
  assert.equal(p.inProgressAt(w, marksOf({ [w.id]: { positions: { '02': at('02.mp4', 40, 60, 5) } } })), -1, 'a position that no longer holds')
  // Remove from In progress writes to each copy with a position.
  const two = { ...w, copies: ['BBBB0002:Kids/Songs/'] }
  assert.deepEqual(p.positionIds(two, marksOf({ [w.id]: { ticks: { '01': 1 } }, 'BBBB0002:Kids/Songs/': { positions: { '02': at('02.mp4', 40, 60) } } })), ['BBBB0002:Kids/Songs/'])
  assert.ok(!p.keepsOrphan({ positions: { '01': at('01.mp4', 40, 1) } }), 'a position alone makes no Orphaned Mark')
})

test('a Work record the core gives back replaces only its own', () => {
  const m = marksOf({ a: { ticks: { '01': 1 } }, b: { opened: 2 } })
  const n = p.withRecord(m, 'a', { positions: { '01': at('01.mp4', 40, 1) } })
  assert.deepEqual(Object.keys(n.works.a), ['positions'])
  assert.equal(n.works.b, m.works.b)
  assert.ok(!('a' in p.withRecord(m, 'a', null).works), 'a record left with nothing')
  assert.equal(m.works.a.ticks['01'], 1, 'the old Marks stay as they were')
})

test('a position at 0 s (a finish or a removal) holds nothing', () => {
  const w = course([sized('01'), sized('02')])
  const m = marksOf({ [w.id]: { positions: { '01': at('01.mp4', 0, 90) } } })
  assert.deepEqual(p.positionsOf(w, m), {})
  assert.equal(p.inProgressAt(w, m), -1)
  assert.equal(p.resumeOf(w, m).at, 0)
})

test('time left and resume read the playable file of each lesson, not a handout before it', () => {
  const w = course([item('01', { rel: '01.pdf', ext: 'pdf', path: 'C:/01.pdf' }), sized('01'), sized('02')])
  assert.equal(p.timeLeft(w, marksOf({}), { [w.items[1].path]: { s: 60 }, [w.items[2].path]: { s: 90 } }), 150)
  assert.equal(p.resumeOf(w, marksOf({})).item.ext, 'mp4')
  assert.equal(p.resumeOf(w, marksOf({ [w.id]: { ticks: { '01': 1, '02': 1 } } })).item.ext, 'mp4')
})

test('only a main item of the Work keeps a position and takes a Tick from the player', () => {
  const w = course([sized('01'), sized('02'), item('01', { rel: '01.pdf', ext: 'pdf', role: 'doc', path: 'C:/01.pdf' })])
  assert.ok(p.keepsPlace(w, w.items[0]))
  assert.ok(!p.keepsPlace(w, w.items[2]), 'a handout')
  assert.ok(!p.keepsPlace(w, { ...sized('stray'), path: 'C:/Kids/Songs/extra/stray.mp4' }), 'a file not on a card')
  assert.ok(!p.keepsPlace({ ...w, event: true }, w.items[0]), 'a Photos Event')
  assert.ok(!p.keepsPlace(undefined, w.items[0]))
})
