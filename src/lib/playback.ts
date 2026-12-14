// What the players share (`decisions/2026/12/13/video-and-audio-play-inside-the-app.md`): the
// docked player and the Photos viewer's clip report a failure to App.svelte `playFailed` through
// `failed`; App and Settings reach the docked player through the rest. App and the player set them.
import type { Item } from './model'

export const playback: {
  /** `i` did not play: `chosen` when the person started it, `drive` when its drive or the network
   * failed. Only a chosen file whose format failed opens in a program by itself. `again` plays it
   * once more, after a download the person agreed to. */
  failed: (i: Item, why: string, chosen: boolean, drive: boolean, again?: () => void) => void
  /** Asks the person to download a file only in the cloud of `size` bytes; true once agreed. */
  download: (path: string, size: number) => Promise<boolean>
  /** Pauses the docked player, if one plays. */
  pause: () => void
  /** The Play next by itself switch changed in Settings. */
  setNext: (on: boolean) => void
} = { failed: () => {}, download: async () => false, pause: () => {}, setNext: () => {} }
