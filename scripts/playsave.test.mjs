// Saving where the player stopped (`src/lib/playsave.ts`). Run by `npm test`; Vite loads the
// module as the app does.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { runnerImport } from 'vite'

const { module: p } = await runnerImport(fileURLToPath(new URL('../src/lib/playsave.ts', import.meta.url)))

test('saves run one after another, and each record goes to the page', async () => {
  const got = [], order = []
  const s = new p.PlaceSaver((id, r) => got.push([id, r]), 5)
  const slow = (n, ms) => () => new Promise(res => setTimeout(() => { order.push(n); res({ n }) }, ms))
  s.put('w/01', 'w', slow(1, 20))
  await s.put('w/02', 'w', slow(2, 1))
  assert.deepEqual(order, [1, 2])
  assert.deepEqual(got, [['w', { n: 1 }], ['w', { n: 2 }]])
})

test('a failed save is tried again, unless a newer one of the same item replaced it', async () => {
  const got = []
  const s = new p.PlaceSaver((id, r) => got.push(r), 5)
  let fails = 1
  await s.put('w/01', 'w', async () => { if (fails-- > 0) throw new Error('disk full'); return { n: 'old' } })
  assert.deepEqual(got, [])
  await new Promise(res => setTimeout(res, 30))
  assert.deepEqual(got, [{ n: 'old' }], 'tried again by itself')
  fails = 1
  await s.put('w/01', 'w', async () => { if (fails-- > 0) throw new Error('disk full'); return { n: 'older' } })
  await s.put('w/01', 'w', async () => ({ n: 'newer' }))
  await new Promise(res => setTimeout(res, 30))
  assert.deepEqual(got, [{ n: 'old' }, { n: 'newer' }])
})

test('a failed finish is not replaced by a later save of the same item, and they run in order', async () => {
  const got = []
  const s = new p.PlaceSaver((id, r) => got.push(r.n), 5)
  let fails = 1
  await s.put('w/01', 'w', async () => { if (fails-- > 0) throw new Error('disk full'); return { n: 'end' } }, true)
  await s.put('w/01', 'w', async () => ({ n: 'position' }))
  await new Promise(res => setTimeout(res, 30))
  assert.deepEqual(got, ['end', 'position'])
})
