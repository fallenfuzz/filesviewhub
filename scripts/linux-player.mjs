// Plays each file of tests/media in the Linux app and fails on any that does not play (#38): the
// check that the AppImage's GStreamer plugins are enough. It starts `tauri-driver` (cargo install
// tauri-driver), which starts the app given, checks a copy of tests/media in a fresh data folder,
// and plays each file through the player's `media:` scheme in a <video> element of the app's own
// page, waiting for its time to pass 0.5 s (and, for a video, for a picture). WebKitGTK 2.52 and
// older play no media from a custom scheme (WebKit bug 146351), so there every file fails with
// error 4 or NotSupportedError whatever plugins are there.
//   node scripts/linux-player.mjs <AppImage or app binary> [port]
// Under WSL, run it with WSLg's DISPLAY, WAYLAND_DISPLAY and XDG_RUNTIME_DIR set, and
// APPIMAGE_EXTRACT_AND_RUN=1 for an AppImage (WSL has no FUSE 2).
import { spawn } from 'node:child_process'
import { cpSync, mkdirSync, mkdtempSync, readdirSync, rmSync } from 'node:fs'
import { homedir } from 'node:os'
import { join, resolve } from 'node:path'

const [app, port = '4444'] = process.argv.slice(2)
if (!app) { console.error('usage: node scripts/linux-player.mjs <AppImage or app binary> [port]'); process.exit(2) }
const media = resolve('tests', 'media')
const files = readdirSync(media).filter(f => !f.endsWith('.sh')).sort()
// The folder checked: under the home folder, since the app reads no system folder such as /tmp.
const root = mkdtempSync(join(homedir(), '.fvh-player-check-'))
const folder = join(root, 'Media')
const data = join(root, 'data')
mkdirSync(join(data, 'Logs'), { recursive: true })
cpSync(media, folder, { recursive: true })

const driver = spawn('tauri-driver', ['--port', port], { env: { ...process.env, FVH_DATA_DIR: data }, stdio: ['ignore', 'inherit', 'inherit'] })
const done = (code) => { driver.kill(); rmSync(root, { recursive: true, force: true }); process.exit(code) }
const base = `http://127.0.0.1:${port}`
const call = async (method, path, body) => {
  const r = await fetch(base + path, { method, headers: { 'content-type': 'application/json' }, body: body && JSON.stringify(body) })
  const j = await r.json()
  if (!r.ok) throw new Error(`${method} ${path}: ${JSON.stringify(j.value ?? j)}`)
  return j.value
}
let session
try {
  for (let i = 0; ; i++) {
    try { await fetch(`${base}/status`); break } catch { if (i === 50) throw new Error('tauri-driver did not start') }
    await new Promise(r => setTimeout(r, 200))
  }
  session = (await call('POST', '/session', { capabilities: { alwaysMatch: { 'tauri:options': { application: resolve(app) } } } })).sessionId
  const run = (script, args = []) => call('POST', `/session/${session}/execute/async`, { script, args })
  await call('POST', `/session/${session}/timeouts`, { script: 60000 })
  // Check the folder and read it, as the folder tree's OK does.
  const read = await run(`const [folder, done] = arguments, t = window.__TAURI_INTERNALS__
    t.invoke('set_folders', { checked: [folder], unchecked: [] }).then(() => t.invoke('scan', { only: null, under: null }))
      .then(() => done('ok'), e => done(String(e)))`, [folder])
  if (read !== 'ok') throw new Error(`checking ${folder}: ${read}`)
  let failed = 0
  for (const f of files) {
    const result = await run(`const [path, done] = arguments, video = !/\\.(mp3|m4a|opus|ogg|flac|wav)$/.test(path)
      const v = document.createElement('video')
      v.muted = true
      let over = false
      const end = (r) => { if (over) return; over = true; clearTimeout(timer); v.pause(); v.removeAttribute('src'); v.load(); v.remove(); done(r) }
      const timer = setTimeout(() => end('no play in 15 s (readyState ' + v.readyState + ', networkState ' + v.networkState + ')'), 15000)
      v.addEventListener('error', () => end('error ' + v.error?.code + ' ' + (v.error?.message ?? '')))
      v.addEventListener('timeupdate', () => {
        if (v.currentTime < 0.5) return
        end(video && !v.videoWidth ? 'played with no picture' : 'played')
      })
      document.body.append(v)
      v.src = window.__TAURI_INTERNALS__.convertFileSrc(path, 'media')
      v.play().catch(e => end('play() refused: ' + e))`, [join(folder, f)])
    if (result !== 'played') failed++
    console.log(`${result === 'played' ? 'ok  ' : 'FAIL'} ${f}${result === 'played' ? '' : `: ${result}`}`)
  }
  await call('DELETE', `/session/${session}`)
  console.log(failed ? `\n${failed} of ${files.length} files did not play.` : `\nAll ${files.length} files played.`)
  done(failed ? 1 : 0)
} catch (e) {
  console.error(String(e?.message ?? e))
  if (session) await call('DELETE', `/session/${session}`).catch(() => {})
  done(1)
}
