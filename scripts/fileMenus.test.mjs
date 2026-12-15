// The menus of files and cards (`src/lib/fileMenus.ts`): which items show, in what order, which
// are off, and what Open with's picks do. Run by `npm test`.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { runnerImport } from 'vite'

const load = async f => (await runnerImport(fileURLToPath(new URL(`../src/lib/${f}`, import.meta.url)))).module
const { openWithItems, openWithItem, fileItems, photoItems, cardItems, typeOf } = await load('fileMenus.ts')
const { PLAYER } = await load('model.ts')
const { S } = await load('strings.ts')

const labels = items => items.map(i => ('sep' in i ? '-' : 'head' in i ? `#${i.head}` : i.label))
const off = items => items.filter(i => i.disabled).map(i => i.label)
const edge = { id: 'C:\\Edge\\msedge.exe', name: 'Microsoft Edge' }
const acrobat = { id: 'C:\\Acrobat\\Acrobat.exe', name: 'Adobe Acrobat' }
const vlc = { id: 'C:\\VLC\\vlc.exe', name: 'VLC' }
const player = { id: PLAYER, name: 'FilesViewHub' }
const row = r => ({ ext: 'pdf', group: 'Books & documents', files: 1, reveals: false, yours: null, gone: false, default: null, choices: [], inside: false, ...r })
const list = (r, listed = true) => ({ rows: [row(r)], icons: { [edge.id]: 'data:image/png;base64,AA' }, listed })

function acts() {
  const did = []
  return { did, programs: async () => list({ default: edge, choices: [edge, acrobat] }), open: (p, id) => did.push(['open', p, id]),
    pick: p => did.push(['pick', p]), always: e => did.push(['always', e]) }
}

test("a file's type is read as the core reads it", () => {
  assert.equal(typeOf('E:\\Books\\A.Map.PDF'), 'pdf')
  assert.equal(typeOf('\\\\?\\UNC\\srv\\run.vbs.'), 'vbs', 'a trailing dot is dropped')
  assert.equal(typeOf('/home/a/notes'), '')
  assert.equal(typeOf('E:\\x.y\\.hidden'), '', 'a name that only starts with a dot has no type')
})

test('Open with lists the program it opens in now first, then the others, then the two ways to choose', () => {
  const a = acts()
  const items = openWithItems('E:\\Books\\a.pdf', list({ default: edge, choices: [acrobat, edge], yours: acrobat }), a)
  assert.deepEqual(labels(items), ['Adobe Acrobat', 'Microsoft Edge', '-', S.chooseAnotherProgram, S.alwaysOpenFilesIn('pdf')])
  assert.equal(items[1].hint, S.systemDefault)
  assert.equal(items[1].img, 'data:image/png;base64,AA', "a program's icon")
  items[1].run(); items[3].run(); items[4].run()
  assert.deepEqual(a.did, [['open', 'E:\\Books\\a.pdf', edge.id], ['pick', 'E:\\Books\\a.pdf'], ['always', 'pdf']])
})

test('a program picked for the type that the system does not offer is listed too', () => {
  const items = openWithItems('E:\\Books\\a.pdf', list({ default: edge, choices: [edge], yours: { id: 'D:\\Tools\\Sumatra.exe', name: 'Sumatra' } }), acts())
  assert.deepEqual(labels(items).slice(0, 2), ['Sumatra', 'Microsoft Edge'])
})

test("a Video file lists the app's player first where it plays there", () => {
  const items = openWithItems('E:\\Films\\a.mp4', list({ ext: 'mp4', inside: true, default: vlc, choices: [player, vlc] }), acts())
  assert.deepEqual(labels(items), ['FilesViewHub', 'VLC', '-', S.chooseAnotherProgram, S.alwaysOpenFilesIn('mp4')])
  assert.equal(items[0].hint, S.playsHere)
})

test('a program or script has no program it opens in now: every one offered is a choice', () => {
  const notepad = { id: 'C:\\Windows\\notepad.exe', name: 'Notepad' }
  const items = openWithItems('E:\\Books\\run.cmd', list({ ext: 'cmd', reveals: true, choices: [notepad] }), acts())
  assert.deepEqual(labels(items), ['Notepad', '-', S.chooseAnotherProgram, S.alwaysOpenFilesIn('cmd')])
})

test('a default the system names but offers no handler for shows only where a click opens in it', () => {
  const nameless = { id: '', name: 'Photos' }
  const items = openWithItems('E:\\a.jpg', list({ ext: 'jpg', default: nameless, choices: [edge] }), acts())
  assert.deepEqual(labels(items).slice(0, 2), ['Photos', 'Microsoft Edge'])
  assert.deepEqual(off(items), [])
  assert.ok(!labels(openWithItems('E:\\a.jpg', list({ ext: 'jpg', default: nameless, choices: [edge], yours: edge }), acts())).includes('Photos'))
})

test('with no list (Linux, or the list failed) only the two ways to choose show', () => {
  assert.deepEqual(labels(openWithItems('/media/a.pdf', { rows: [row({})], icons: {}, listed: false }, acts())), [S.chooseAnotherProgram, S.alwaysOpenFilesIn('pdf')])
  assert.deepEqual(labels(openWithItems('/media/a.pdf', null, acts())), [S.chooseAnotherProgram, S.alwaysOpenFilesIn('pdf')])
  assert.deepEqual(labels(openWithItems('/media/notes', null, acts())), [S.chooseAnotherProgram], 'no type, nothing to set for good')
})

test('the Open with item asks for its list only when the menu asks, and is off on a drive away', async () => {
  let asked = 0
  const a = { ...acts(), programs: async () => { asked++; return list({ default: edge, choices: [edge] }) } }
  const it = openWithItem('E:\\Books\\a.pdf', true, a)
  assert.equal(it.label, S.openWith)
  assert.equal(asked, 0)
  assert.deepEqual(labels(await it.sub()), ['Microsoft Edge', '-', S.chooseAnotherProgram, S.alwaysOpenFilesIn('pdf')])
  assert.equal(asked, 1)
  assert.equal(openWithItem('E:\\Books\\a.pdf', false, a).disabled, true)
  const failing = { ...a, programs: async () => { throw new Error('no') } }
  assert.deepEqual(labels(await openWithItem('E:\\Books\\a.pdf', true, failing).sub()), [S.chooseAnotherProgram, S.alwaysOpenFilesIn('pdf')])
})

test("a file's own menu: Open, Open with, Show in File Explorer", () => {
  const items = fileItems('E:\\Work\\extra.txt', false, { open() {}, reveal() {}, openWith: acts() })
  assert.deepEqual(labels(items), [S.open, S.openWith, '-', S.showInExplorer])
  assert.deepEqual(off(items), [S.openWith, S.showInExplorer], 'a drive away')
})

test("a photo's menu has Open with after Open, Review again for a choice made, and Go to its day away from it", () => {
  const a = { open() {}, again() {}, reveal() {}, goToDay() {}, openWith: acts() }
  assert.deepEqual(labels(photoItems({ path: 'E:\\P\\a.jpg', online: true, choice: false, toDay: false }, a)), [S.open, S.openWith, '-', S.showInExplorer])
  assert.deepEqual(labels(photoItems({ path: 'E:\\P\\a.jpg', online: true, choice: true, toDay: true }, a)), [S.open, S.openWith, S.reviewAgain, '-', S.showInExplorer, S.goToDay])
})

const work = (w = {}) => ({ id: 'w', title: 'A Map', event: null, ...w })
const card = (c = {}) => ({ w: work(), online: true, mark: undefined, doneWord: S.done, placed: false, shownHere: false, review: [], ...c })
const cardActs = { open() {}, mark() {}, unplace() {}, reveal() {}, goToFolder() {}, rethumb() {}, chooseCover() {}, openWith: acts() }

test('a card whose Work is one file has Open with; a Work of several files has none', () => {
  assert.deepEqual(labels(cardItems(card({ file: 'E:\\Books\\a.pdf' }), cardActs)),
    [S.open, S.openWith, '-', S.next, S.done, '-', S.showInExplorer, S.goToFolder, S.rethumbOne, S.chooseCover])
  assert.ok(!labels(cardItems(card(), cardActs)).includes(S.openWith))
})

test("a card's Mark items follow its Mark and its place in the player", () => {
  const items = cardItems(card({ mark: 'next', placed: true, shownHere: true }), cardActs)
  assert.deepEqual(labels(items), [S.open, '-', S.next, S.done, S.clearMark, S.removeFromProgress, '-', S.showInExplorer, S.rethumbOne, S.chooseCover])
  assert.equal(items[2].checked, true)
})

test('a card on a drive away keeps Open and Choose a cover, the rest that reads the drive is off', () => {
  assert.deepEqual(off(cardItems(card({ online: false, file: 'E:\\Books\\a.pdf' }), cardActs)), [S.openWith, S.showInExplorer, S.rethumbOne])
})

test('an event in Photos offers Review, no Mark, no Open with and no Go to its folder', () => {
  const review = [{ label: S.reviewN(3, 'photos'), run() {} }]
  const items = cardItems(card({ w: work({ event: { place: '' } }), file: 'E:\\P\\a.jpg', review, inPhotos: { open() {}, enter: true } }), cardActs)
  assert.deepEqual(labels(items), [S.open, review[0].label, '-', S.showInExplorer, S.rethumbOne, S.chooseCover])
  assert.deepEqual(labels(cardItems(card({ w: work({ event: { place: '' } }), review: [], inPhotos: {} }), cardActs))[0], '-', 'open already: no Open')
})

test("a window with no player and no Settings offers neither", () => {
  const items = openWithItems('E:\\Clips\\a.mp4', list({ ext: 'mp4', inside: true, default: vlc, choices: [player, vlc] }), { ...acts(), always: undefined, player: false })
  assert.deepEqual(labels(items), ['VLC', '-', S.chooseAnotherProgram])
})

test('Always shows only for a type Settings, Programs has a row for', () => {
  assert.ok(!labels(openWithItems('E:\\Share\\run.vbs.', null, acts())).includes(S.alwaysOpenFilesIn('vbs')), 'listed there without the dot it ends in')
  assert.ok(!labels(openWithItems('E:\\a.averyveryverylongtype', null, acts())).some(l => l.startsWith('Always')))
})
