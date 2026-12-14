// What the player goes through and when it moves on by itself
// (`decisions/2026/12/13/video-and-audio-play-inside-the-app.md`). No Tauri and no runes, so
// `scripts/playlist.test.mjs` loads it.
import { keyOf, mains, playable, tickable, type Item, type Work } from './model'

/** Items started by themselves in a row, with no input from the person, before the player stops:
 * an audiobook left on overnight does not tick every track. */
export const ALONE = 3

/** A Work's lessons or tracks as the player goes through them: in the Work dialog's order (the
 * Work's own folder first), one per Tick key, the first Video or Audio file of each. */
export function queueOf(w: Work): Item[] {
  const own = (i: Item) => (i.group ?? '') === ''
  const ordered = [...mains(w).filter(own), ...mains(w).filter(i => !own(i))]
  const seen = new Set<string>()
  return ordered.filter(i => playable(i.ext) && !seen.has(keyOf(i)) && seen.add(keyOf(i)))
}

/** The queue a click on `path` plays, and where in it: the Work's queue with the file clicked in
 * its place (another format of the same lesson plays as clicked), or the file alone. */
export function startAt(w: Work | undefined, path: string): { queue: Item[]; at: number } | null {
  const item = w?.items.find(i => i.path === path)
  if (!w || !item) return null
  const queue = queueOf(w)
  const at = queue.findIndex(i => keyOf(i) === keyOf(item))
  if (at < 0) return { queue: [item], at: 0 }
  queue[at] = item
  return { queue, at }
}

/** Whether the item after `at` starts by itself when one ends: the switch is on, the Work takes
 * Ticks, there is a next one, and fewer than `ALONE` started by themselves since the last input. */
export function goesOn(p: { on: boolean; ticks: boolean; at: number; length: number; alone: number }): boolean {
  return p.on && p.ticks && p.at + 1 < p.length && p.alone < ALONE
}

/** A Work takes Ticks, so its player goes on by itself. */
export const takesTicks = (w: Work | undefined) => !!w && tickable(w)

/** Why the player gives up on a file, from what the web view shows, or none while it plays. A
 * Video file whose picture stream the web view cannot draw (width 0, or no frame drawn once a
 * second has played while the window shows) cannot play its picture here, though its sound may.
 * One with no picture stream (`picture` false: sound only, or a cover picture) is no failure. */
export function failure(v: { error: number | null; video: boolean; picture: boolean; width: number; loaded: boolean; played: number; frames: number }): string | null {
  if (v.error) return `error ${v.error}`
  if (!v.video || !v.picture) return null
  if (v.loaded && v.width === 0) return 'no picture (width 0)'
  if (v.played >= 1 && v.frames === 0) return 'no frame drawn after 1 s'
  return null
}

/** Whether the player stopped at an item's end: it played to the end, or it was paused or closed
 * in the last 10 s of an item over a minute; a save while it still `playing` is never the end. The
 * end ticks the item in a Work that takes Ticks (`marks.rs` `finish`). */
export function atEnd(s: { at: number; length: number; ended: boolean; playing?: boolean }): boolean {
  return s.ended || (!s.playing && s.length > 60 && s.length - s.at <= 10)
}
