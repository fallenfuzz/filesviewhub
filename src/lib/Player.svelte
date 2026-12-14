<script lang="ts" module>
  /** What the player plays: a Work's lessons or tracks (`playlist.ts`), or one file. */
  export interface Playing {
    queue: import('./model').Item[]; at: number; title: string; ticks: boolean
    /** The Work it plays, which keeps where the person stopped; none for an Event or a file not on a card. */
    work?: import('./model').Work
  }
</script>

<script lang="ts">
  // The player (`decisions/2026/12/13/video-and-audio-play-inside-the-app.md`), docked at the foot
  // of the window: a bar with the controls, and for a video a small picture above it, so the
  // catalog stays in use while it plays. One button makes the picture fill the window, with the
  // Work's lessons or tracks beside it. The file comes from the `media:` scheme (`media.rs`); one
  // the web view cannot play goes to `onfail`, which asks the core why. Each item starts where the
  // person stopped (`startAt`), and each stop goes to `onplace`: a pause, a close, the end, and
  // every 30 s while it plays.
  import { mediaSrc } from './api'
  import { glued, isAudio, type Item, type Work } from './model'
  import { playback } from './playback'
  import { goesOn } from './playlist'
  import { S } from './strings'
  import { watched } from './watch'
  import Icon from './Icon.svelte'

  let { playing = $bindable(), next = $bindable(), onfail, onclose, onstopped, startAt, onplace }: {
    playing: Playing; next: boolean
    /** `i` did not play (`playback.failed`). */
    onfail: (i: Item, why: string, chosen: boolean, drive: boolean) => void; onclose: () => void
    /** It stopped after `ALONE` items with no input. */
    onstopped: () => void
    /** Where item `i` starts, in seconds. */
    startAt: (i: Item) => number
    /** It stopped in `i` of Work `w` at `at` of `length` seconds; `ended` when it played to the end,
     * `playing` for a save while it plays on. */
    onplace: (w: Work, i: Item, at: number, length: number, ended: boolean, playing: boolean) => void
  } = $props()

  const it = $derived(playing.queue[playing.at])
  const audio = $derived(isAudio(it.ext))
  let v: HTMLVideoElement | undefined = $state()
  let big = $state(false)
  let paused = $state(true)
  let time = $state(0)
  let length = $state(0)
  let volume = $state(Number(localStorage.getItem('fvh-volume') ?? 1))
  let muted = $state(false)
  /** Items started by themselves since the person's last click or key (`playlist.ts` `ALONE`). */
  let alone = 0
  /** This item started by itself after the one before ended: if it cannot play, no program opens
   * it without a click. */
  let auto = false
  /** The next item waits for Play: the run of items started by themselves reached `ALONE`. */
  let hold = $state(false)

  $effect(() => { localStorage.setItem('fvh-volume', String(volume)) })
  $effect(() => { void it.path; time = 0; length = 0 })
  // The Photos viewer pauses this one when its clip starts.
  $effect(() => {
    playback.pause = () => v?.pause()
    return () => { playback.pause = () => {} }
  })

  const fail = (why: string, drive: boolean) => onfail(it, why, !auto, drive)
  /** Starts item `i` where the person stopped, and reports each stop of it. Only once it played: a
   * file that failed, or one closed while it loads, keeps its position as it was. */
  function keep(el: HTMLVideoElement, i: Item) {
    // Taken now: on close the window has let go of what played by the time this reports it.
    const w = playing.work
    let started = false
    const stop = (ended: boolean, playing = false) => { if (started && w) onplace(w, i, el.currentTime, el.duration, ended, playing) }
    const on: Record<string, () => void> = {
      loadedmetadata: () => { const s = startAt(i); if (s > 0 && s < el.duration - 1) el.currentTime = s },
      playing: () => { started = true },
      // At the end the pause comes just before `ended`, which reports it.
      pause: () => { if (!el.ended) stop(false) },
      ended: () => stop(true),
    }
    for (const [e, f] of Object.entries(on)) el.addEventListener(e, f)
    const every = setInterval(() => { if (!el.paused) stop(false, true) }, 30_000)
    return {
      destroy() {
        clearInterval(every)
        for (const [e, f] of Object.entries(on)) el.removeEventListener(e, f)
        if (!el.ended) stop(false)
      },
    }
  }
  function ended() {
    if (goesOn({ on: next, ticks: playing.ticks, at: playing.at, length: playing.queue.length, alone })) {
      alone++
      auto = true
      playing.at++
    } else if (next && playing.ticks && playing.at + 1 < playing.queue.length) {
      // The next one waits, paused, for Play.
      hold = true
      playing.at++
      onstopped()
    }
  }
  function go(at: number) {
    alone = 0
    auto = false
    hold = false
    playing.at = Math.max(0, Math.min(playing.queue.length - 1, at))
  }
  function toggle() {
    if (!v) return
    if (v.paused) v.play().catch(() => {}); else v.pause()
  }
  // Any click or key in the window is input, so the run of items started by themselves begins again.
  const input = () => { alone = 0 }
  function keys(e: KeyboardEvent) {
    const t = e.target as HTMLElement
    const seek = t.classList.contains('seekbar')
    // Space on a button or a switch is that control's own; on the seek bar it plays or pauses.
    if ((e.key === ' ' || e.key === 'k') && (seek || !t.closest('button, input, select, textarea'))) { e.preventDefault(); toggle(); return }
    if (e.key === 'Escape' && big) { e.preventDefault(); e.stopPropagation(); big = false; return }
    // Arrows on a slider move that slider.
    if (t instanceof HTMLInputElement) return
    if (e.key === 'ArrowRight' && v) { e.preventDefault(); v.currentTime = Math.min(length, v.currentTime + 10) }
    else if (e.key === 'ArrowLeft' && v) { e.preventDefault(); v.currentTime = Math.max(0, v.currentTime - 10) }
  }
  /** 75 s as "1:15", an hour and more as "1:02:03". */
  function clock(s: number) {
    if (!isFinite(s)) return '0:00'
    const t = Math.floor(s), h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), x = String(t % 60).padStart(2, '0')
    return h ? `${h}:${String(m).padStart(2, '0')}:${x}` : `${m}:${x}`
  }
</script>

<svelte:window onpointerdowncapture={input} onkeydowncapture={input} />

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="player" class:big aria-label={S.playerOf(it.title)} onkeydown={keys}>
  <div class="screen" class:audio class:big class:whole={playing.queue.length < 2}>
    {#key it.path}
      <!-- svelte-ignore a11y_media_has_caption -->
      <video bind:this={v} src={mediaSrc(it.path)} autoplay={!hold} onplay={() => { if (hold) { hold = false; auto = false } }} bind:paused bind:currentTime={time} bind:duration={length} bind:volume bind:muted
        use:watched={{ path: it.path, video: !audio, onfail: fail }} use:keep={it} onended={ended} onclick={toggle} ondblclick={() => (big = !big)}></video>
    {/key}
  </div>
  {#if big && playing.queue.length > 1}
    <ol class="list" aria-label={playing.title}>
      {#each playing.queue as q, n (q.path)}
        <li><button class:on={n === playing.at} aria-current={n === playing.at} onclick={() => go(n)}><span class="no">{n + 1}</span><span dir="auto">{glued(q.title)}</span></button></li>
      {/each}
    </ol>
  {/if}
  <div class="bar">
    <div class="keys">
      <button onclick={() => go(playing.at - 1)} disabled={playing.at === 0} title={S.previous} aria-label={S.previous}><Icon name="prev" size={18} /></button>
      <button class="main" onclick={toggle} title={paused ? S.play : S.pause} aria-label={paused ? S.play : S.pause}><Icon name={paused ? 'go' : 'pause'} size={20} /></button>
      <button onclick={() => go(playing.at + 1)} disabled={playing.at + 1 >= playing.queue.length} title={S.next} aria-label={S.next}><Icon name="next" size={18} /></button>
    </div>
    <div class="what">
      <b dir="auto">{glued(it.title)}</b>
      <span dir="auto">{#if playing.title !== it.title}{playing.title}{/if}{#if playing.queue.length > 1}<span class="of">{S.playingOf(playing.at + 1, playing.queue.length)}</span>{/if}</span>
    </div>
    <div class="seek">
      <span class="t">{clock(time)}</span>
      <input class="seekbar" type="range" min="0" max={length || 0} step="any" bind:value={time} oninput={() => { if (v) v.currentTime = time }} aria-label={S.seek} aria-valuetext={`${clock(time)} / ${clock(length)}`}
        style="--p:{length ? (time / length) * 100 : 0}%" />
      <span class="t">{clock(length)}</span>
    </div>
    <div class="side">
      <button onclick={() => (muted = !muted)} title={muted ? S.unmute : S.mute} aria-label={muted ? S.unmute : S.mute} aria-pressed={muted}><Icon name={muted || !volume ? 'mute' : 'sound'} size={18} /></button>
      <input class="vol" type="range" min="0" max="1" step="0.05" bind:value={volume} aria-label={S.volume} style="--p:{volume * 100}%" />
      {#if playing.ticks}
        <label class="auto" title={S.playNextWhat}><input type="checkbox" bind:checked={next} />{S.playNextShort}</label>
      {/if}
      {#if !audio}<button onclick={() => (big = !big)} title={big ? S.smaller : S.bigger} aria-label={big ? S.smaller : S.bigger} aria-pressed={big}><Icon name={big ? 'shrink' : 'enlarge'} size={18} /></button>{/if}
      <button onclick={onclose} title={S.closePlayer} aria-label={S.closePlayer}><Icon name="clear" size={18} /></button>
    </div>
  </div>
</section>

<style>
  .player { position: relative; border-top: 1px solid var(--line); background: var(--bar); color: var(--ink); }
  .bar { height: 64px; display: grid; grid-template-columns: auto minmax(120px, 1fr) minmax(200px, 2fr) auto; align-items: center; gap: 16px; padding: 0 14px; }
  .bar button { border: 0; background: none; color: inherit; width: 34px; height: 34px; border-radius: 8px; display: grid; place-items: center; cursor: pointer; }
  .bar button:hover:not(:disabled) { background: var(--hover); }
  .bar button:disabled { color: var(--off); cursor: default; }
  .keys { display: flex; align-items: center; gap: 2px; }
  .keys .main { width: 40px; height: 40px; border-radius: 50%; background: var(--focus); color: var(--on-focus); }
  .keys .main:hover:not(:disabled) { background: color-mix(in srgb, var(--focus) 85%, var(--ink)); }
  .what { display: flex; flex-direction: column; min-width: 0; line-height: 1.3; }
  .what b, .what > span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .what > span { font-size: 12px; color: var(--soft); }
  .of::before { content: "·"; margin: 0 0.4em; }
  .seek { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .t { font-size: 12px; color: var(--soft); font-variant-numeric: tabular-nums; min-width: 4ch; text-align: center; }
  .seek input { flex: 1; min-width: 0; }
  .side { display: flex; align-items: center; gap: 4px; }
  .vol { width: 80px; }
  .auto { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--soft); margin: 0 8px; white-space: nowrap; cursor: pointer; }
  input[type=range] { appearance: none; height: 4px; border-radius: 2px; cursor: pointer;
    background: linear-gradient(to right, var(--focus) var(--p), var(--line) var(--p)); }
  input[type=range]::-webkit-slider-thumb { appearance: none; width: 14px; height: 14px; border-radius: 50%; background: var(--focus); border: 2px solid var(--field); box-shadow: 0 0 0 1px var(--line); }
  input[type=range]:focus-visible { outline: 2px solid var(--focus); outline-offset: 4px; }

  .screen { position: fixed; z-index: 40; right: 16px; bottom: calc(30px + 64px + 14px); width: 400px; aspect-ratio: 16 / 9; border-radius: 10px; overflow: hidden; background: #000;
    box-shadow: 0 10px 32px rgb(0 0 0 / 0.35), 0 0 0 1px rgb(0 0 0 / 0.2); }
  .screen.audio { display: none; }
  .screen video { width: 100%; height: 100%; display: block; object-fit: contain; cursor: pointer; }
  .screen.big { inset: 44px 320px calc(30px + 64px + 1px) 0; width: auto; aspect-ratio: auto; border-radius: 0; box-shadow: none; }
  .screen.big.whole { right: 0; }
  .list { position: fixed; z-index: 40; top: 44px; right: 0; width: 320px; bottom: calc(30px + 64px + 1px); margin: 0; padding: 8px; list-style: none; overflow: auto;
    background: var(--pane); border-left: 1px solid var(--line); }
  .list button { display: flex; gap: 10px; width: 100%; text-align: left; padding: 8px 10px; border: 0; border-radius: 6px; background: none; color: inherit; font: inherit; cursor: pointer; }
  .list button:hover { background: var(--hover); }
  .list button.on { background: var(--sel); box-shadow: inset 3px 0 0 var(--focus); font-weight: 600; }
  .no { color: var(--soft); min-width: 2ch; text-align: right; font-variant-numeric: tabular-nums; }
  @media (max-width: 1100px) { .bar { grid-template-columns: auto minmax(100px, 1fr) minmax(160px, 1.5fr) auto; } .vol { display: none; } }
</style>
