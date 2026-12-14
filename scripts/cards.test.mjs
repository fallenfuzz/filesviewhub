// The cards a view shows (`src/lib/cards.ts`): shown Sections, Home's lists and their order,
// filters, search and counts. Run by `npm test`; Vite loads the module as the app does.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { runnerImport } from 'vite'

const { module: c } = await runnerImport(fileURLToPath(new URL('../src/lib/cards.ts', import.meta.url)))
const { module: p } = await runnerImport(fileURLToPath(new URL('../src/lib/progress.ts', import.meta.url)))

// Marks of version 3 from the maps of version 2: one record per Work.
const v3 = (marks = {}, ticks = {}, opened = {}) => {
  const works = {}
  const at = id => (works[id] ??= {})
  for (const [id, m] of Object.entries(marks)) at(id).mark = m
  for (const [id, t] of Object.entries(ticks)) at(id).ticks = t
  for (const [id, o] of Object.entries(opened)) at(id).opened = o
  return { v: 3, works }
}
const D = 'AAAA0001:Kids', E = 'BBBB0002:Kids', K = 'CCCC0003:Books'
// A course with `n` lessons: a folder Work that takes Ticks.
const course = (sec, rel, extra = {}) => ({ id: `${sec}/${rel}/`, title: rel.split('/').at(-1), path: '', folder: rel.split('/').slice(0, -1), is_folder: true,
  items: ['01', '02', '03'].map(k => ({ rel: `${k}.mp4`, name: `${k}.mp4`, key: k, ext: 'mp4', title: k })), media: ['Watching'], size: 30, added: 0, cloud: 0, year: null, ...extra })
const file = (sec, rel, extra = {}) => ({ id: `${sec}/${rel}`, title: rel.split('/').at(-1), path: '', folder: rel.split('/').slice(0, -1), is_folder: false,
  items: [{ rel: `${rel}.pdf`, name: `${rel}.pdf`, ext: 'pdf', title: rel }], media: ['Reading'], size: 10, added: 0, cloud: 0, year: null, ...extra })
const section = (id, works, extra = {}) => ({ id, name: id.split(':')[1], path: '', kind: 'Courses', drive: id.slice(0, 4), online: true, works, ...extra })
const marks = (m = {}, ticks = {}, opened = {}) => v3(m, ticks, opened)
const none = { medium: '', mark: '', query: '', sticky: new Set(), pinned: new Map() }
const titles = l => l.map(x => x.w.title)

test('a Section shown inside another lists its Works with that one, one card per copy on both drives', () => {
  const a = section(D, [course(D, 'Songs'), file(D, 'Zoo')], { unlisted: [{ rel: 'x.txt' }] })
  const b = section(E, [course(E, 'Songs'), file(E, 'Apes'), course(E, 'Big', { size: 99 })], { online: false, unlisted: [{ rel: 'y.txt' }] })
  const books = section(K, [file(K, 'Atlas')])
  const shown = c.shownSections({ sections: [a, b, books] }, { [E]: D }, () => marks())
  assert.deepEqual(shown.map(s => s.id), [D, K])
  const kids = shown[0]
  assert.equal(kids.name, 'Kids')
  assert.deepEqual(kids.works.map(w => w.title), ['Apes', 'Big', 'Songs', 'Zoo'])
  assert.deepEqual(kids.unlisted.map(u => u.rel), ['x.txt', 'y.txt'])
  const songs = kids.works.find(w => w.title === 'Songs')
  assert.equal(songs.id, `${D}/Songs/`)
  assert.deepEqual(songs.copies, [`${E}/Songs/`])
  assert.deepEqual(songs.drives, ['AAAA', 'BBBB'])
  // A Section on its own is passed as it is.
  assert.equal(shown[1], books)
})

test('the copy with the newest Mark is the card, opened from a connected drive', () => {
  const a = section(D, [course(D, 'Songs', { path: 'D' })], { online: false })
  const b = section(E, [course(E, 'Songs', { path: 'E' })])
  const [kids] = c.shownSections({ sections: [a, b] }, { [E]: D }, () => marks({ [D + '/Songs/']: { m: 'next', at: 1 } }))
  assert.equal(kids.works.length, 1)
  assert.equal(kids.works[0].id, `${D}/Songs/`)
  assert.equal(kids.works[0].path, 'E')
  assert.equal(kids.online, true)
  // A different file at the same place stays a card of its own.
  const big = section(E, [course(E, 'Songs', { size: 31 })])
  assert.equal(c.shownSections({ sections: [a, big] }, { [E]: D }, () => marks())[0].works.length, 2)
})

test('a merge into a Section that shows inside another is ignored: it shows on its own', () => {
  const a = section(D, [file(D, 'A')]), b = section(E, [file(E, 'B')]), k = section(K, [file(K, 'K')])
  const shown = c.shownSections({ sections: [a, b, k] }, { [E]: D, [K]: E }, () => marks())
  assert.deepEqual(shown.map(s => [s.id, s.works.map(w => w.title)]), [[D, ['A', 'B']], [K, ['K']]])
})

const kids = section(D, [course(D, 'Songs'), course(D, 'Shapes'), file(D, 'Atlas', { added: 5 }), file(D, 'Birds', { added: 9 }), course(D, 'Clocks', { added: 7 })])
const all = c.cardsIn([kids])

test("Next up and Done: the newest Mark first", () => {
  const m = marks({ [`${D}/Atlas`]: { m: 'next', at: 3 }, [`${D}/Birds`]: { m: 'next', at: 8 }, [`${D}/Songs/`]: { m: 'done', at: 5 } })
  assert.deepEqual(titles(c.homeList(all, m, 'next', none)), ['Birds', 'Atlas'])
  assert.deepEqual(titles(c.homeList(all, m, 'done', none)), ['Songs'])
  // A card marked while the list is open stays at the place it had, until the list opens again.
  const later = marks({ [`${D}/Atlas`]: { m: 'next', at: 3 }, [`${D}/Birds`]: { m: 'done', at: 10 } })
  const f = { ...none, sticky: new Set([`${D}/Birds`]), pinned: new Map([[`${D}/Birds`, 8]]) }
  assert.deepEqual(titles(c.homeList(all, later, 'next', f)), ['Birds', 'Atlas'])
})

test('In progress: some items ticked and no Done mark, the latest Tick first', () => {
  const m = marks({ [`${D}/Shapes/`]: { m: 'done', at: 1 } }, {
    [`${D}/Songs/`]: { '01': 4 },
    [`${D}/Clocks/`]: { '01': 2, '02': 6, '03': 1 },
    [`${D}/Shapes/`]: { '01': 9 },
    // A file Work takes no Ticks.
    [`${D}/Atlas`]: { x: 9 },
  })
  assert.deepEqual(titles(c.homeList(all, m, 'progress', none)), ['Clocks', 'Songs'])
  assert.equal(p.inProgressAt(kids.works.find(w => w.title === 'Clocks'), m), 6)
  // Every item ticked (Clocks) stays until it is marked Done; then it leaves.
  const doneToo = marks({ [`${D}/Clocks/`]: { m: 'done', at: 7 } }, m.ticks)
  assert.equal(p.inProgressAt(kids.works.find(w => w.title === 'Clocks'), doneToo), -1)
  assert.equal(p.inProgressAt(kids.works.find(w => w.title === 'Shapes'), m), -1)
  assert.equal(p.inProgressAt(kids.works.find(w => w.title === 'Shapes'), m, false), 9)
  assert.deepEqual(c.homeCounts(all, m), { next: 0, done: 1, progress: 2 })
})

test('Recently added and Recently opened: newest first, at most 60', () => {
  assert.deepEqual(titles(c.homeList(all, marks(), 'added', none)).slice(0, 3), ['Birds', 'Clocks', 'Atlas'])
  const m = marks({}, {}, { [`${D}/Atlas`]: 4, [`${D}/Songs/`]: 7 })
  assert.deepEqual(titles(c.homeList(all, m, 'opened', none)), ['Songs', 'Atlas'])
  const many = c.cardsIn([section(D, Array.from({ length: 70 }, (_, i) => file(D, `w${i}`, { added: i })))])
  const added = c.homeList(many, marks(), 'added', none)
  assert.equal(added.length, 60)
  assert.equal(added[0].w.title, 'w69')
  assert.deepEqual(titles(c.newestOf(many, 3)), ['w69', 'w68', 'w67'])
})

test('a copy opened on another drive counts as the card opened', () => {
  const w = { ...course(D, 'Songs'), copies: [`${E}/Songs/`] }
  assert.equal(p.openedAt(w, marks({}, {}, { [`${E}/Songs/`]: 5, [`${D}/Songs/`]: 2 })), 5)
  assert.equal(p.openedAt(w, marks()), 0)
})

test('the filters narrow by Media and Mark; a card marked here stays', () => {
  const m = marks({ [`${D}/Atlas`]: { m: 'next', at: 1 } })
  const keep = l => l
  assert.deepEqual(titles(c.shownCards(all, all, m, { ...none, medium: 'Reading' }, keep)), ['Atlas', 'Birds'])
  assert.deepEqual(titles(c.shownCards(all, all, m, { ...none, mark: 'next' }, keep)), ['Atlas'])
  assert.deepEqual(titles(c.shownCards(all, all, m, { ...none, mark: 'next', sticky: new Set([`${D}/Songs/`]) }, keep)), ['Songs', 'Atlas'])
  // Without a search the order picked is applied.
  assert.deepEqual(titles(c.shownCards(all, all, m, none, l => [...l].reverse())), ['Clocks', 'Birds', 'Atlas', 'Shapes', 'Songs'])
})

test('a search ranks title matches first, then reading order, and ignores the order picked', () => {
  const lib = section(K, [file(K, 'Garden/Birds of Prey'), file(K, 'Birds/Owls'), file(K, 'Atlas of Birds'), file(K, 'Fish')])
  const every = c.cardsIn([lib])
  const r = c.shownCards(every, every, marks(), { ...none, query: 'birds' }, () => assert.fail('no sort on a search'))
  assert.deepEqual(titles(r), ['Birds of Prey', 'Atlas of Birds', 'Owls'])
  // Equal scores keep reading order, whatever order the list came in.
  const back = c.shownCards([...every].reverse(), every, marks(), { ...none, query: 'birds' }, l => l)
  assert.deepEqual(titles(back), ['Birds of Prey', 'Atlas of Birds', 'Owls'])
})
