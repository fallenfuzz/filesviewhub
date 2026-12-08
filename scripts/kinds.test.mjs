// The Folder kind rules (`src/lib/folders.ts`) and the views each level shows (`src/lib/views.ts`),
// run by `npm test`: Vite loads both as the app does, with the settings passed in.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { runnerImport } from 'vite'

const load = async f => (await runnerImport(fileURLToPath(new URL(`../src/lib/${f}`, import.meta.url)))).module
const F = await load('folders.ts')
const V = await load('views.ts')

const SEC = 'AAAA0001:Courses', OTHER = 'BBBB0002:Courses'
const work = (sec, rel, folder) => ({ id: `${sec}/${rel}`, title: rel, path: '', folder, is_folder: false, items: [{ rel: rel.split('/').at(-1), path: '' }], media: [], size: 0, added: 0, cloud: 0, year: null })
const section = (id, kind, works, extra = {}) => ({ id, name: id.split(':')[1], path: `X:\\${id}`, kind, works, drive: 'X:', online: true, ...extra })
// "01 Music" shows as the title "Music".
const home = section(SEC, 'Courses', [
  work(SEC, '01 Music/Guitar/lesson 1.mp4', ['Music', 'Guitar']),
  work(SEC, '01 Music/Piano/lesson 1.mp4', ['Music', 'Piano']),
  work(SEC, 'Books/a.pdf', ['Books']),
])
const rules = (over = {}) => ({ of: {}, caseKept: new Map(), caseDefault: false, inside: {}, views: {}, ...over })

test('a folder takes its own kind, else the nearest folder above, else its Section', () => {
  const r = rules({ of: { [`${SEC}/01 Music`]: { kind: 'Collections' }, [`${SEC}/01 Music/Piano`]: { kind: 'Files' } } })
  assert.deepEqual(F.kindFrom(r, home, '01 Music/Guitar', ['Music', 'Guitar']), { kind: 'Collections', from: 'Music', own: false })
  assert.deepEqual(F.kindFrom(r, home, '01 Music/Piano', ['Music', 'Piano']), { kind: 'Files', from: 'Piano', own: true })
  // Without itself: what it would be as Same as.
  assert.deepEqual(F.kindFrom(r, home, '01 Music/Piano', ['Music', 'Piano'], false), { kind: 'Collections', from: 'Music', own: false })
  assert.deepEqual(F.kindFrom(r, home, 'Books', ['Books']), { kind: 'Courses', from: 'Courses', own: false })
  assert.equal(F.kindAt(r, home, '01 Music/Guitar'), 'Collections')
  assert.equal(F.kindAt(rules(), home, '01 Music/Guitar'), 'Courses')
})

test('a setting is found case aside, unless its drive keeps the case of names', () => {
  const of = { [`${SEC}/01 music`]: { kind: 'Books' } }
  assert.equal(F.kindAt(rules({ of }), home, '01 Music'), 'Books')
  // The drive's serial starts the key; one listed as keeping case compares as written.
  assert.equal(F.kindAt(rules({ of, caseKept: new Map([['AAAA0001', true]]) }), home, '01 Music'), 'Courses')
  // A drive not listed takes the system's rule.
  assert.equal(F.kindAt(rules({ of, caseDefault: true }), home, '01 Music'), 'Courses')
  assert.equal(F.kindAt(rules({ of, caseDefault: true, caseKept: new Map([['AAAA0001', false]]) }), home, '01 Music'), 'Books')
})

test('a folder shows its own view, the nearest pick above, else the Section shown', () => {
  const r = rules({ of: { [`${SEC}/01 Music`]: { views: { folder: 'tiles' } } }, views: { [SEC]: { folder: 'flat' } } })
  assert.deepEqual(F.viewFrom(r, home, '01 Music/Guitar', 'folder', ['Music', 'Guitar']), { view: 'tiles', from: 'Music', own: false, key: `${SEC}/01 Music` })
  assert.deepEqual(F.viewFrom(r, home, 'Books', 'folder', ['Books']), { view: 'flat', from: 'Courses', own: false, key: '' })
  // A pick its kind does not offer is passed over; a level the kind lacks has no view.
  const bad = rules({ of: { [`${SEC}/Books`]: { views: { folder: 'calendar' } } } })
  assert.equal(F.viewFrom(bad, home, 'Books', 'folder', ['Books']).view, 'rows')
  assert.equal(F.viewFrom(r, home, 'Books', 'years', ['Books']).view, '')
  // The Section shown sets the default, not the folder's own Section.
  const shown = section(OTHER, 'Courses', [])
  assert.equal(F.viewFrom(rules({ views: { [OTHER]: { folder: 'tiles' } } }), home, 'Books', 'folder', ['Books'], true, 'Courses', shown).view, 'tiles')
  assert.deepEqual(F.ownOf(r, home, '01 Music'), { kind: null, views: { folder: 'tiles' } })
})

test('the views of a Section: its pick if its kind offers it, else the first', () => {
  assert.equal(V.viewOf({}, home, 'folder'), 'rows')
  assert.equal(V.viewOf({ [SEC]: { folder: 'flat' } }, home, 'folder'), 'flat')
  assert.equal(V.viewOf({ [SEC]: { folder: 'heat' } }, home, 'folder'), 'rows')
  assert.equal(V.viewOf({}, home, 'years'), '')
  assert.deepEqual(V.picksFor('Courses', { folder: 'rows', work: 'lessons', section: 'nope' }), {})
  assert.deepEqual(V.picksFor('Courses', { folder: 'tiles' }), { folder: 'tiles' })
})

test('a folder of a shown Section is that folder in each of its parts, its own first', () => {
  const other = section(OTHER, 'Courses', [work(OTHER, 'Music/Drums/lesson 1.mp4', ['Music', 'Drums'])])
  const catalog = { sections: [other, home] }
  const r = rules({ inside: { [OTHER]: SEC } })
  assert.deepEqual(F.homesOf(r, catalog, SEC, ['Music']).map(h => [h.home.id, h.rel]), [[SEC, '01 Music'], [OTHER, 'Music']])
  assert.deepEqual(F.homeOf(r, catalog, home, ['Music']).rel, '01 Music')
  // With no Show inside, only its own.
  assert.deepEqual(F.homesOf(rules(), catalog, SEC, ['Music']).map(h => h.home.id), [SEC])
})

test('a folder also in another part of the shown Section is not offered a kind', () => {
  const other = section(OTHER, 'Courses', [work(OTHER, 'Books/b.pdf', ['Books'])])
  const catalog = { sections: [home, other] }
  const list = [{ rel: 'Books', title: 'Books', kind: 'Books' }, { rel: '01 Music', title: 'Music', kind: 'Collections' }]
  assert.deepEqual(F.offerable(rules(), catalog, home, list).map(x => x.rel), ['Books', '01 Music'])
  assert.deepEqual(F.offerable(rules({ inside: { [OTHER]: SEC } }), catalog, home, list).map(x => x.rel), ['01 Music'])
  assert.deepEqual(F.offerable(rules({ inside: { [OTHER]: SEC } }), catalog, other, [{ rel: 'Books', title: 'Books', kind: 'Books' }]), [])
})
