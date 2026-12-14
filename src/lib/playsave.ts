// Saves where the player stopped (`decisions/2026/12/14/the-player-keeps-where-the-person-stopped.md`):
// one save after another, so a pause saved just before an item's end never lands after it; a failed
// one waits and is tried again, with no toast (the core logs it), unless a newer save of the same
// item replaced it. No Tauri and no runes, so `scripts/playsave.test.mjs` loads it.
import type { WorkMarks } from './model'

type Save = () => Promise<WorkMarks | null>

export class PlaceSaver {
  private pending = new Map<string, { id: string; save: Save }>()
  private running: Promise<void> = Promise.resolve()
  private timer: ReturnType<typeof setTimeout> | undefined

  /** `done` takes the Work record each save gives back; a failed save is tried again after `wait` ms. */
  constructor(private done: (id: string, r: WorkMarks | null) => void, private wait = 10_000) {}

  /** Saves item `key` of Work `id` by `save`, after the saves before it. A newer save of the item
   * replaces one not yet made, but a position never replaces an `end`, which ticks the item. */
  put(key: string, id: string, save: Save, end = false): Promise<void> {
    const slot = end ? `${key}\nend` : key
    this.pending.delete(slot)
    this.pending.set(slot, { id, save })
    return this.flush()
  }

  private flush(): Promise<void> {
    this.running = this.running.then(() => this.run())
    return this.running
  }

  private async run() {
    for (const [k, p] of [...this.pending]) {
      try {
        const r = await p.save()
        if (this.pending.get(k) === p) this.pending.delete(k)
        this.done(p.id, r)
      } catch {
        this.timer ??= setTimeout(() => { this.timer = undefined; void this.flush() }, this.wait)
      }
    }
  }
}
