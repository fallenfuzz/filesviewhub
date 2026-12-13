// A page that is leaving sends no command again (`src/lib/leaving.ts`, #34): Tauri's IPC client
// over a page whose fetches a reload aborts. Run by `npm test`.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { runnerImport } from 'vite'

const { noResendOnLeave } = (await runnerImport(fileURLToPath(new URL('../src/lib/leaving.ts', import.meta.url)))).module
const IPC = 'http://ipc.localhost/'

/** A page whose fetches wait until `abort()`, as a reload aborts them, and Tauri's IPC client on
 *  it: a command is a fetch, sent again by `postMessage` when the fetch fails
 *  (tauri's `scripts/ipc-protocol.js` `sendIpcMessage`). */
function page() {
  const waiting = [], hide = [], posted = []
  const p = {
    fetch: url => new Promise((_, no) => waiting.push(() => no(new TypeError(`Failed to fetch ${url}`)))),
    addEventListener: (type, f) => type === 'pagehide' && hide.push(f),
  }
  noResendOnLeave(p, IPC)
  const send = cmd => p.fetch(IPC + cmd).then(() => {}, () => posted.push(cmd))
  const settle = () => new Promise(r => setTimeout(r, 0))
  return {
    p, posted, send, settle,
    /** Every fetch still waiting fails, with the page staying. */
    fail: async () => { waiting.splice(0).forEach(f => f()); await settle() },
    /** A reload: `pagehide`, then every fetch still waiting fails. */
    reload: async () => { hide.forEach(f => f()); waiting.splice(0).forEach(f => f()); await settle() },
  }
}

test('a command waiting when the page reloads is not sent again', async () => {
  const pg = page()
  pg.send('scan')
  await pg.reload()
  assert.deepEqual(pg.posted, [], 'the scan the old page waited on is not sent again by postMessage')
})

test('a command whose fetch fails while the page stays goes again by postMessage', async () => {
  // A web view that blocks the scheme: Tauri's own fallback still works.
  const pg = page()
  pg.send('settings')
  await pg.fail()
  assert.deepEqual(pg.posted, ['settings'])
})

test('a failed fetch before the page leaves is rejected as it was, and others are left alone', async () => {
  let fail = () => {}
  const hide = []
  const p = {
    fetch: url => new Promise((_, no) => (fail = () => no(new TypeError(`Failed to fetch ${url}`)))),
    addEventListener: (type, f) => type === 'pagehide' && hide.push(f),
  }
  noResendOnLeave(p, IPC)
  const ipc = p.fetch(IPC + 'scan')
  fail()
  await assert.rejects(ipc, /Failed to fetch/)
  hide.forEach(f => f())
  const web = p.fetch(new URL('https://example.org/x'))
  fail()
  await assert.rejects(web, /Failed to fetch/, 'a fetch that is not to ipc fails as it would')
})
