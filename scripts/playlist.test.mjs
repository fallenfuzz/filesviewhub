// What the player goes through and when it moves on by itself (`src/lib/playlist.ts`). Run by
// `npm test`; Vite loads the module as the app does.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { runnerImport } from 'vite'

const { module: p } = await runnerImport(fileURLToPath(new URL('../src/lib/playlist.ts', import.meta.url)))

const item = (key, extra = {}) => ({ rel: `${key}.mp4`, name: `${key}.mp4`, path: `D:\\C\\${key}.mp4`, key, ext: 'mp4', title: key, group: '', role: 'main', ...extra })
const course = (items, extra = {}) => ({ id: 'S/C', title: 'C', path: 'D:\\C', folder: [], is_folder: true, items, media: [], size: 1, added: 0, cloud: 0, year: null, ...extra })

test('the queue is one Video or Audio file per lesson, the Work\'s own folder first', () => {
  const w = course([
    item('b1', { group: 'Part 2' }), item('01'), item('01', { rel: '01.mkv', path: 'D:\\C\\01.mkv', ext: 'mkv' }),
    item('02', { ext: 'pdf', rel: '02.pdf', path: 'D:\\C\\02.pdf' }), item('03', { role: 'doc' }), item('04'),
  ])
  assert.deepEqual(p.queueOf(w).map(i => i.rel), ['01.mp4', '04.mp4', 'b1.mp4'])
})

test('a click starts at its lesson, as the format clicked; a file of no lesson plays alone', () => {
  const mkv = item('01', { rel: '01.mkv', path: 'D:\\C\\01.mkv', ext: 'mkv' })
  const w = course([item('01'), mkv, item('02'), item('x', { role: 'doc', path: 'D:\\C\\x.mp4' })])
  const s = p.startAt(w, mkv.path)
  assert.equal(s.at, 0)
  assert.equal(s.queue[0].path, mkv.path)
  assert.equal(s.queue.length, 2)
  assert.deepEqual(p.startAt(w, 'D:\\C\\x.mp4').queue.map(i => i.path), ['D:\\C\\x.mp4'])
  assert.equal(p.startAt(undefined, 'D:\\a.mp4'), null)
})

test('the next one starts by itself only in a Work that takes Ticks, with the switch on, three in a row at most', () => {
  const base = { on: true, ticks: true, at: 0, length: 5, alone: 0 }
  assert.equal(p.goesOn(base), true)
  assert.equal(p.goesOn({ ...base, alone: 2 }), true)
  assert.equal(p.goesOn({ ...base, alone: p.ALONE }), false)
  assert.equal(p.goesOn({ ...base, on: false }), false)
  assert.equal(p.goesOn({ ...base, ticks: false }), false)
  assert.equal(p.goesOn({ ...base, at: 4 }), false)
})

test('a file gives up on an error, or a video with no picture', () => {
  const ok = { error: null, video: true, picture: true, width: 640, loaded: true, played: 2, frames: 30 }
  assert.equal(p.failure(ok), null)
  assert.match(p.failure({ ...ok, error: 4 }), /error 4/)
  assert.match(p.failure({ ...ok, width: 0 }), /width 0/)
  assert.equal(p.failure({ ...ok, width: 0, loaded: false }), null)
  assert.match(p.failure({ ...ok, frames: 0 }), /no frame/)
  assert.equal(p.failure({ ...ok, frames: 0, played: 0.5 }), null)
  // Audio has no picture to miss.
  assert.equal(p.failure({ ...ok, video: false, width: 0, frames: 0 }), null)
  // A lesson of sound only in a video file, or with a cover picture, has no picture stream to miss.
  assert.equal(p.failure({ ...ok, picture: false, width: 0, frames: 0 }), null)
  assert.match(p.failure({ ...ok, picture: false, error: 4 }), /error 4/)
})

test('a stop is the end: ended, or in the last 10 s of an item over a minute', () => {
  assert.ok(p.atEnd({ at: 12, length: 12, ended: true }))
  assert.ok(p.atEnd({ at: 591, length: 600, ended: false }))
  assert.ok(!p.atEnd({ at: 589, length: 600, ended: false }))
  assert.ok(!p.atEnd({ at: 55, length: 60, ended: false }), 'a minute or less ends only by playing to its end')
  assert.ok(!p.atEnd({ at: 0, length: NaN, ended: false }))
})

test('a save while it plays is never the end', () => {
  assert.ok(!p.atEnd({ at: 595, length: 600, ended: false, playing: true }))
  assert.ok(p.atEnd({ at: 595, length: 600, ended: false, playing: false }))
})
