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
