// Open with's actions over the core (fileMenus.ts builds its items): the programs for a file's
// type, a program picked on this PC, and opening once in a window with no player (Review).
import { api } from './api'
import { ask } from './ask.svelte'
import type { OpenWithActs } from './fileMenus'
import { size } from './model'
import { S } from './strings'
import { hideError, showError } from './toast.svelte'

/** Open with for a window: `open` opens a file in a program once; `always` goes to Settings,
 * Programs, where the window has it. */
export function openWithActs(open: (path: string, program: string) => void, always?: (ext: string) => void, player = true): OpenWithActs {
  return {
    programs: api.programsFor, open, always, player,
    pick: async path => {
      try { const p = await api.pickProgram(); if (p) open(path, p) } catch (e) { showError(e) }
    },
  }
}

/** Opens a file in `program` once, asking first for a file only in the cloud, for a window with
 * no player: the app's player is not offered there (`player` false above). */
export async function openOnce(path: string, program: string) {
  hideError()
  try {
    const r = await api.open(path, false, false, program)
    if (r.cloud !== null && await ask(S.downloadSure(path.replace(/^.*[\\/]/, ''), size(r.cloud)), S.downloadOpen)) await api.open(path, true, false, program)
  } catch (e) { showError(e) }
}
