// The checks a player runs on its `<video>` (the docked one and the Photos viewer's clip): an
// error, a picture the web view cannot draw, and a stall, each reported once to `onfail`.
import { api } from './api'
import { failure } from './playlist'

export interface Watch {
  path: string
  /** A Video file, so its picture is checked; an Audio file has none. */
  video: boolean
  /** `drive` when the drive or the network failed (a stall, or the web view's network error), not
   * the file's format. */
  onfail: (why: string, drive: boolean) => void
}

/** A stall is 20 s of waiting for data while playing: the drive or the network stopped answering. */
const STALL = 20_000

/** Svelte action on a `<video>`. Frames are counted only while the window shows: a hidden or
 * minimized window draws none, so the count starts again when it shows. Where the web view cannot
 * count frames (WebKitGTK), only width 0 tells a picture it cannot draw. */
export function watched(el: HTMLVideoElement, w: Watch) {
  const counts = 'requestVideoFrameCallback' in el
  let frames = 0
  let from = -1
  let gaveUp = false
  /** Whether the file has a picture stream: asked of the core once, when the width is 0. */
  let picture: boolean | null = null
  let stall: ReturnType<typeof setTimeout> | undefined
  let id = 0
  const count = () => { frames++; id = el.requestVideoFrameCallback(count) }
  if (w.video && counts) id = el.requestVideoFrameCallback(count)

  function give(why: string, drive = false) {
    if (gaveUp) return
    gaveUp = true
    clearTimeout(stall)
    el.pause()
    w.onfail(why, drive)
  }
  function check() {
    if (gaveUp) return
    const loaded = el.readyState >= 1
    if (w.video && loaded && el.videoWidth === 0 && picture === null) {
      picture = true
      api.mediaHasVideo(w.path).then(p => { picture = p; check() }, () => check())
      return
    }
    const played = from < 0 || document.hidden || !counts ? 0 : el.currentTime - from
    const why = failure({ error: el.error?.code ?? null, video: w.video, picture: picture ?? true, width: el.videoWidth, loaded, played, frames })
    // MEDIA_ERR_NETWORK: the drive or the network stopped answering.
    if (why) give(why, el.error?.code === MediaError.MEDIA_ERR_NETWORK)
  }
  /** The frame check starts again from here: a seek before any frame, or the window showing. */
  const restart = () => { frames = 0; from = el.paused ? -1 : el.currentTime }
  const calm = () => clearTimeout(stall)
  function waiting() {
    clearTimeout(stall)
    if (!el.paused) stall = setTimeout(() => { if (!el.paused && el.readyState < 3) give('stalled for 20 s', true) }, STALL)
  }
  const on: [string, () => void][] = [
    ['error', check], ['loadedmetadata', check], ['timeupdate', () => { calm(); check() }], ['waiting', waiting],
    ['playing', () => { calm(); if (from < 0) from = el.currentTime }], ['pause', () => { calm(); from = -1; frames = 0 }],
    ['canplay', calm], ['seeked', () => { if (!frames) restart() }],
  ]
  const shown = () => { if (!document.hidden) restart() }
  for (const [e, f] of on) el.addEventListener(e, f)
  document.addEventListener('visibilitychange', shown)
  return {
    destroy() {
      clearTimeout(stall)
      if (counts) el.cancelVideoFrameCallback(id)
      for (const [e, f] of on) el.removeEventListener(e, f)
      document.removeEventListener('visibilitychange', shown)
    },
  }
}
