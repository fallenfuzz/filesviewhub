// Show inside, the rule of which Section shows inside which (`src/lib/inside.ts`), run by
// `npm test`: Vite loads the module as the app does.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { runnerImport } from 'vite'

const { module: m } = await runnerImport(fileURLToPath(new URL('../src/lib/inside.ts', import.meta.url)))

const sec = (id, extra = {}) => ({ id, ...extra })
const A = sec('A'), B = sec('B'), C = sec('C'), D = sec('D')
const all = [A, B, C, D]
const ids = l => l.map(s => s.id)

test('a Section with no setting shows on its own', () => {
  assert.equal(m.insideOf(all, {}, 'A'), '')
  assert.equal(m.shownIdOf(all, {}, 'A'), 'A')
  assert.deepEqual(ids(m.partsOf(all, {}, 'A')), ['A'])
})

test('a Section shows inside the one its setting names', () => {
  const inside = { C: 'A', B: 'A' }
  assert.equal(m.insideOf(all, inside, 'B'), 'A')
  assert.equal(m.shownIdOf(all, inside, 'C'), 'A')
  // Its own first, then the others in the catalog's order, not the setting's.
  assert.deepEqual(ids(m.partsOf(all, inside, 'A')), ['A', 'B', 'C'])
  assert.deepEqual(m.partsOf(all, inside, 'B'), [])
  assert.equal(m.holdsOthers(all, inside, 'A'), true)
  assert.equal(m.holdsOthers(all, inside, 'D'), false)
})

test('a setting naming a Section not in the catalog, or itself, is ignored', () => {
  const inside = { A: 'X', B: 'B' }
  assert.equal(m.shownIdOf(all, inside, 'A'), 'A')
  assert.equal(m.shownIdOf(all, inside, 'B'), 'B')
  assert.deepEqual(ids(m.partsOf(all, inside, 'B')), ['B'])
})

test('a merge into a Section that shows inside another is ignored: never two steps inside', () => {
  // B shows inside A; C names B, so C shows on its own.
  const inside = { B: 'A', C: 'B' }
  assert.equal(m.insideOf(all, inside, 'C'), '')
  assert.equal(m.shownIdOf(all, inside, 'B'), 'A')
  assert.deepEqual(ids(m.partsOf(all, inside, 'A')), ['A', 'B'])
  assert.deepEqual(ids(m.partsOf(all, inside, 'C')), ['C'])
  // A chain of three: only the last step holds.
  const chain = { D: 'C', C: 'B', B: 'A' }
  assert.deepEqual(ids(m.partsOf(all, chain, 'A')), ['A', 'B'])
  assert.deepEqual(ids(m.partsOf(all, chain, 'C')), ['C'])
  assert.deepEqual(ids(m.partsOf(all, chain, 'D')), ['D'])
  // C's own setting is ignored, yet it names B, so D's setting naming C is ignored too.
  assert.equal(m.insideOf(all, chain, 'D'), '')
})

test('a target whose own setting is ignored still takes Sections inside it', () => {
  // B names a Section gone from the catalog, so B is on its own and A shows inside it.
  const inside = { A: 'B', B: 'X' }
  assert.equal(m.shownIdOf(all, inside, 'A'), 'B')
  assert.deepEqual(ids(m.partsOf(all, inside, 'B')), ['B', 'A'])
})

test('two Sections that name each other both show on their own, and a third naming one too', () => {
  const inside = { A: 'B', B: 'A', C: 'A' }
  assert.equal(m.shownIdOf(all, inside, 'A'), 'A')
  assert.equal(m.shownIdOf(all, inside, 'B'), 'B')
  assert.equal(m.shownIdOf(all, inside, 'C'), 'C')
})

test('a Section on an unplugged Drive still shows inside its Section', () => {
  const away = [A, sec('B', { online: false })]
  assert.deepEqual(ids(m.partsOf(away, { B: 'A' }, 'A')), ['A', 'B'])
})

test('a Section can show inside any other on its own, but not one it was split out of', () => {
  const S = sec('S', { split_from: 'B' }), T = sec('T', { split_from: 'S' })
  const cat = [A, B, C, S, T]
  assert.deepEqual(ids(m.placesFor(cat, {}, T)), ['A', 'C'])
  assert.deepEqual(ids(m.placesFor(cat, {}, S)), ['A', 'C', 'T'])
  // One already inside another is no place.
  assert.deepEqual(ids(m.placesFor(cat, { C: 'A' }, B)), ['A', 'S', 'T'])
  // A Section whose own setting names another is no place, applied or not: choosing it would be ignored.
  assert.deepEqual(ids(m.placesFor(all, { D: 'C', C: 'B', B: 'A' }, A)), [])
  assert.deepEqual(ids(m.placesFor(all, { A: 'B', B: 'A' }, C)), ['D'])
  // One naming a Section gone from the catalog is a place.
  assert.deepEqual(ids(m.placesFor(all, { B: 'X' }, A)), ['B', 'C', 'D'])
  // A split_from loop ends.
  const L1 = sec('L1', { split_from: 'L2' }), L2 = sec('L2', { split_from: 'L1' })
  assert.deepEqual(ids(m.placesFor([A, L1, L2], {}, L1)), ['A'])
})
