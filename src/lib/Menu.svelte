<script lang="ts">
  // The context menu, as Windows 11 draws one: rounded, raised, a light acrylic tint, icons in a
  // column and hints on the right. It opens on its ticked choice, if any. Up and Down, Home and
  // End move, Enter picks; Esc, Tab, a press outside, the wheel or leaving the window closes it.
  // In the top layer, so nothing clips it. An item with a submenu (Open with) asks for it as the
  // menu opens and shows it beside the item, as File Explorer does: on hover, a click, Enter or
  // Right; Left or Esc goes back to the item.
  import { tick } from 'svelte'
  import { closeMenu, menu, type MenuItem } from './menus.svelte'
  import { S } from './strings'
  import Icon from './Icon.svelte'

  type Item = Exclude<MenuItem, { sep: true } | { head: string }>
  let box: HTMLDivElement
  let fly: HTMLDivElement
  let x = $state(0), y = $state(0)
  /** Where the menu lives when no modal dialog is open. */
  let home: Node | null = null
  /** Each submenu once it came, by its item; an item missing here is still being asked for. */
  let subs = $state.raw(new Map<Item, MenuItem[]>())
  /** The submenu shown, under its item's button. */
  let open = $state<{ it: Item; at: HTMLElement } | null>(null)
  let fx = $state(0), fy = $state(0)
  let hover = 0
  $effect(() => {
    const m = menu.open
    home ??= box.parentNode
    // A modal dialog makes the rest of the page inert, so a menu opened in one goes inside it to
    // take the pointer and keys; it closes with the dialog and goes back after.
    const modal = m ? [...document.querySelectorAll('dialog')].findLast(d => d.matches(':modal')) : undefined
    const into = modal ?? home
    if (into && box.parentNode !== into) {
      if (box.matches(':popover-open')) box.hidePopover()
      if (fly.matches(':popover-open')) fly.hidePopover()
      into.appendChild(box)
      into.appendChild(fly)
      modal?.addEventListener('close', () => closeMenu(), { once: true })
    }
    open = null
    clearTimeout(hover)
    if (!m) { if (box.matches(':popover-open')) box.hidePopover(); return }
    // Each submenu is asked for now, so it is there, or on its way, when the pointer reaches it.
    subs = new Map()
    for (const it of m.items) {
      if (!('sub' in it) || !it.sub || it.disabled) continue
      it.sub().catch(() => [] as MenuItem[]).then(list => { if (menu.open === m) subs = new Map(subs).set(it, list) })
    }
    x = m.x; y = m.y
    if (!box.matches(':popover-open')) box.showPopover()
    tick().then(() => {
      if (menu.open !== m) return
      // It stays inside the window: beside the pointer or under its button where there is room,
      // else turned to the other side.
      const w = box.offsetWidth, h = box.offsetHeight
      const r = m.under
      if (x + w > innerWidth - 8) x = Math.max(8, (r ? r.right : x) - w)
      if (y + h > innerHeight - 8) y = Math.max(8, (r ? r.top - 4 : y) - h)
      box.scrollTop = 0
      // A menu with a ticked choice opens on it, as Windows 11's dropdowns do; with a ring only
      // when opened from the keyboard. Any other opens on its first item from the keyboard.
      const ticked = items(box).find(e => e.getAttribute('role') === 'menuitemradio' && e.getAttribute('aria-checked') === 'true')
      if (ticked) ticked.focus({ focusVisible: m.keyboard } as FocusOptions)
      else if (m.keyboard) (items(box)[0] ?? box).focus()
      else box.focus()
    })
  })
  // The submenu goes beside its item, on the side with room, and moves up to stay in the window.
  // It is placed again when its items come, as they change its size.
  $effect(() => {
    const o = open
    void subs
    if (!o) { if (fly.matches(':popover-open')) fly.hidePopover(); return }
    const r = o.at.getBoundingClientRect()
    fx = r.right + 2; fy = r.top - 5
    if (!fly.matches(':popover-open')) fly.showPopover()
    tick().then(() => {
      if (open !== o) return
      const w = fly.offsetWidth, h = fly.offsetHeight
      if (fx + w > innerWidth - 8) fx = Math.max(8, r.left - w - 2)
      if (fy + h > innerHeight - 8) fy = Math.max(8, innerHeight - 8 - h)
    })
  })
  const items = (from: HTMLElement) => [...from.querySelectorAll<HTMLElement>('[role^="menuitem"]:not(:disabled)')]
  const within = (t: EventTarget | null) => t instanceof Node && (box.contains(t) || fly.contains(t))
  // Focus goes back with a ring only to a menu opened from the keyboard: Esc after a right-click
  // or a click leaves none.
  function close() {
    const from = menu.open?.from, keyboard = !!menu.open?.keyboard
    closeMenu()
    if (from?.isConnected) from.focus({ focusVisible: keyboard } as FocusOptions)
  }
  function pick(it: Item, e: MouseEvent) {
    if (it.sub) return show(it, e.currentTarget as HTMLElement, e.detail === 0)
    close(); it.run()
  }
  /** Shows the submenu of `it`; from the keyboard its first item takes the focus once it is there. */
  async function show(it: Item, at: HTMLElement, keyboard: boolean) {
    clearTimeout(hover)
    if (open?.it !== it) open = { it, at }
    if (!keyboard) return
    await tick()
    ;(items(fly)[0] ?? fly).focus({ focusVisible: true } as FocusOptions)
  }
  /** The pointer on an item: after a moment its submenu shows, or another item's goes. */
  function onitem(it: Item, at: HTMLElement) {
    at.focus()
    clearTimeout(hover)
    if (open?.it === it) return
    hover = window.setTimeout(() => (it.sub && !it.disabled ? show(it, at, false) : (open = null)), 250)
  }
  // Esc and the arrows are kept from Library's and Photos' own keys by preventDefault, which
  // both check: keep it on every key handled here.
  function keys(e: KeyboardEvent) {
    if (!menu.open || !within(document.activeElement)) return
    const inFly = fly.contains(document.activeElement)
    const all = items(inFly ? fly : box), i = all.indexOf(document.activeElement as HTMLElement)
    const to = (k: number) => { e.preventDefault(); all[(k + all.length) % all.length]?.focus() }
    const back = () => { e.preventDefault(); e.stopPropagation(); const at = open?.at; open = null; at?.focus({ focusVisible: true } as FocusOptions) }
    const it = !inFly && i >= 0 ? flat()[i] : undefined
    if (e.key === 'ArrowDown') to(i + 1)
    else if (e.key === 'ArrowUp') to(i < 0 ? -1 : i - 1)
    else if (e.key === 'Home') to(0)
    else if (e.key === 'End') to(-1)
    else if (inFly && (e.key === 'ArrowLeft' || e.key === 'Escape')) back()
    else if (e.key === 'Escape' || e.key === 'Tab') { e.preventDefault(); e.stopPropagation(); close() }
    else if (e.key === 'ArrowRight' && it?.sub) { e.preventDefault(); show(it, all[i], true) }
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') e.preventDefault()
  }
  /** The main menu's items that can take the focus, in order, as `items(box)` finds their buttons. */
  const flat = () => groups.flatMap(g => g.items).filter(it => !it.disabled)
  /** A label cut short shows in full on hover. */
  function named(e: PointerEvent, label: string) {
    const b = e.currentTarget as HTMLElement, l = b.querySelector<HTMLElement>('.l')
    b.title = l && l.scrollWidth > l.clientWidth ? label : ''
  }
  const outside = (e: Event) => menu.open && !within(e.target)
  /** The items between separators, each set under its heading as one group, so a screen reader
   * reads a tick as one choice of its set. */
  function grouped(list: MenuItem[]) {
    const out: { head: string; items: Item[] }[] = [{ head: '', items: [] }]
    for (const it of list) {
      if ('sep' in it) out.push({ head: '', items: [] })
      else if ('head' in it) { if (out.at(-1)!.items.length || out.at(-1)!.head) out.push({ head: '', items: [] }); out.at(-1)!.head = it.head }
      else out.at(-1)!.items.push(it)
    }
    return out.filter(g => g.items.length)
  }
  const groups = $derived(grouped(menu.open?.items ?? []))
  const subGroups = $derived(open ? grouped(subs.get(open.it) ?? [{ label: S.findingPrograms, disabled: true, run: () => {} }]) : [])
  const leave = (e: FocusEvent) => menu.open && e.relatedTarget && !within(e.relatedTarget) && closeMenu()
</script>

<!-- The wheel closes it, not any scroll: the page also scrolls itself, as Back restores a place. -->
<svelte:window onkeydowncapture={keys} onpointerdowncapture={e => outside(e) && closeMenu(true)} onblur={() => menu.open && closeMenu()}
  onresize={() => menu.open && closeMenu()} onwheelcapture={e => outside(e) && closeMenu()} ontouchmovecapture={e => outside(e) && closeMenu()} />

{#snippet list(gs: { head: string; items: Item[] }[], side: string)}
  {#each gs as g, gi (gi)}
    {#if gi}<div class="sep" role="separator"></div>{/if}
    <div role="group" aria-labelledby={g.head ? `menu-head-${side}${gi}` : undefined}>
    {#if g.head}<div class="head" id="menu-head-{side}{gi}">{g.head}</div>{/if}
    {#each g.items as it, i (`${i}|${it.label}`)}
      <button role={it.checked === undefined ? 'menuitem' : it.toggle ? 'menuitemcheckbox' : 'menuitemradio'} aria-checked={it.checked} class:danger={it.danger}
        aria-haspopup={it.sub ? 'menu' : undefined} aria-expanded={it.sub ? open?.it === it : undefined} class:on={!!it.sub && open?.it === it}
        disabled={it.disabled} tabindex="-1" onclick={e => pick(it, e)} onpointermove={e => side === 'm' ? onitem(it, e.currentTarget as HTMLElement) : (e.currentTarget as HTMLElement).focus()}
        onpointerenter={e => named(e, it.label)}>
        <span class="ic" class:sec={!!it.section} style={it.section ? `--c:${it.section}` : undefined}>{#if it.checked}<Icon name="check" />{:else if it.img}<img src={it.img} alt="" />{:else if it.icon}<Icon name={it.icon} />{/if}{#if it.section}<span class="sc"><Icon name="shortcut" size={9} /></span>{/if}</span>
        <span class="l">{it.label}</span>
        {#if it.hint}<span class="k">{it.hint}</span>{/if}
        {#if it.sub}<span class="sub"><Icon name="chev" size={12} /></span>{/if}
      </button>
    {/each}
    </div>
  {/each}
{/snippet}

<div class="menu" popover="manual" role="menu" tabindex="-1" aria-label={menu.open?.label} bind:this={box} style="left:{x}px;top:{y}px" oncontextmenu={e => e.preventDefault()} onfocusout={leave}>
  {@render list(groups, 'm')}
</div>
<div class="menu" popover="manual" role="menu" tabindex="-1" aria-label={open?.it.label} bind:this={fly} style="left:{fx}px;top:{fy}px" oncontextmenu={e => e.preventDefault()} onfocusout={leave}
  onpointerenter={() => clearTimeout(hover)}>
  {@render list(subGroups, 's')}
</div>

<style>
  .menu { position: fixed; inset: auto; margin: 0; width: max-content; min-width: 220px; max-width: min(440px, calc(100vw - 16px)); max-height: calc(100vh - 16px); overflow: auto;
    padding: 4px; border-radius: 8px; color: var(--ink); outline: none;
    background: color-mix(in srgb, var(--field) 86%, transparent); backdrop-filter: blur(24px) saturate(1.5);
    border: 1px solid color-mix(in srgb, var(--line) 85%, transparent); box-shadow: 0 8px 28px rgba(0,0,0,.2), 0 2px 6px rgba(0,0,0,.08); }
  .menu:popover-open { animation: pop .14s cubic-bezier(.1, .9, .2, 1); }
  @keyframes pop { from { opacity: 0; transform: translateY(-4px) } }
  button { display: flex; align-items: center; gap: 10px; width: 100%; border: 0; background: none; padding: 6px 10px; border-radius: 5px; text-align: left; font-size: 13.5px; white-space: nowrap; }
  button:focus, button:hover:not(:disabled), button.on { background: var(--hover); outline: none; }
  button:focus-visible { box-shadow: inset 0 0 0 2px var(--focus); }
  button:disabled { color: var(--muted); cursor: default; opacity: .7; }
  .ic { width: 16px; display: inline-grid; place-items: center; color: var(--soft); flex: none; }
  .ic img { width: 16px; height: 16px; object-fit: contain; }
  [aria-checked='true'] .ic { color: var(--link); }
  .ic.sec { position: relative; color: var(--c); }
  .ic .sc { position: absolute; right: -5px; bottom: -4px; display: grid; place-items: center; width: 12px; height: 12px; border-radius: 3px; background: var(--field); color: var(--c);
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--c) 45%, var(--line)); }
  .l { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .k { flex: none; color: var(--muted); font-size: 12px; padding-left: 16px; max-width: 220px; overflow: hidden; text-overflow: ellipsis; }
  .sub { flex: none; display: inline-grid; place-items: center; color: var(--muted); margin-right: -4px; }
  .danger, .danger .ic { color: var(--danger); }
  .sep { height: 1px; background: var(--line); margin: 4px 6px; }
  .head { padding: 7px 10px 3px; font-size: 12px; font-weight: 600; color: var(--muted); }
</style>
