// A page that is leaving (a reload, the window closing) sends the core nothing more.
//
// Tauri's IPC client sends each command as a fetch to its `ipc` scheme and, when that fetch fails,
// sends the same command again by `postMessage` (tauri's `scripts/ipc-protocol.js`). A reload
// aborts every fetch still waiting, so each command the old page was waiting on ran twice: a
// read of the folders queued another full read behind the one running (#34). The client looks
// `fetch` up on the window at each call, so the page puts this one there: an `ipc` fetch that
// fails once the page is leaving never settles, and the client sends nothing again.
// Plain TypeScript, so `scripts/leaving.test.mjs` tests it with no web view.

type Fetch = (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>
/** The part of `window` this needs. */
export type Page = { fetch: Fetch; addEventListener(type: 'pagehide', f: () => void): void }

/** Wraps `page.fetch` so a fetch to `ipc` (the URL `convertFileSrc('', 'ipc')` gives) that fails
 *  after `pagehide` never settles. Any other fetch, and one that fails before, is left as it is. */
export function noResendOnLeave(page: Page, ipc: string) {
  let leaving = false
  page.addEventListener('pagehide', () => (leaving = true))
  const fetch = page.fetch.bind(page)
  page.fetch = (input, init) => {
    const sent = fetch(input, init)
    const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url
    if (!url.startsWith(ipc)) return sent
    return sent.catch(e => (leaving ? new Promise<Response>(() => {}) : Promise.reject(e)))
  }
}
