<!--
  A setting's name, with what it does out of the way until it is asked for: it shows beside a
  mouse that rests on the row, at a tap on the name, and when the keyboard reaches the row's
  control, which a screen reader hears it with. Nothing marks it for a mouse; for a finger,
  which has no hover to find it by, the name is underlined with dots. One is open at a time.

  The text is a popover, so it is drawn over everything and never cut off by a scrolling box.
  In a browser without popovers it simply stands under the name, as text.
-->
<script lang="ts" module>
  /** Closes the tip that is open now. */
  let closeOpen: (() => void) | null = null;
  /** How long a mouse rests on a row first, so that crossing the list opens nothing. */
  const REST = 280;
  /** Time to get from the row to the tip. */
  const LEAVE = 140;
  const GAP = 10;
  const EDGE = 12;
  /** The focus is being moved with the keyboard: a tap on a field gives it the focus too, and wants no tip. */
  let keyboard = false;
  addEventListener('keydown', (event) => (keyboard = event.key === 'Tab'), true);
  addEventListener('pointerdown', () => (keyboard = false), true);
</script>

<script lang="ts">
  import { onDestroy } from 'svelte';

  let { label, text }: { label: string; text: string } = $props();

  const id = $props.id();
  let mark = $state<HTMLButtonElement>();
  let bubble = $state<HTMLSpanElement>();
  let open = $state(false);
  /** The row has a control that carries the tip for the keyboard; the name then takes no stop of its own. */
  let carried = $state(false);
  /** Opened by a press: it then stays when the mouse leaves. */
  let pinned = false;
  /** How far everything around the name was scrolled when the tip opened. */
  let from = 0;

  function scrolledBy() {
    let sum = 0;
    for (let box: Element | null | undefined = mark; box; box = box.parentElement) sum += box.scrollTop;
    return sum;
  }
  let timer: ReturnType<typeof setTimeout> | undefined;

  function show() {
    clearTimeout(timer);
    if (open || !bubble?.showPopover) return;
    closeOpen?.();
    closeOpen = hide;
    bubble.showPopover();
    place();
    from = scrolledBy();
    open = true;
  }

  function hide() {
    clearTimeout(timer);
    pinned = false;
    if (closeOpen === hide) closeOpen = null;
    if (!open) return;
    open = false;
    if (bubble?.isConnected) bubble.hidePopover();
  }

  function press() {
    if (pinned) return hide();
    show();
    pinned = true;
  }

  /** Beside the name where the row has the room, so the rows around it stay free; else over it, or under it at the top of the screen. */
  function place() {
    if (!mark || !bubble) return;
    // Inside Mango's frame everything is scaled by the size picked for the device.
    const from = mark.getBoundingClientRect();
    const scale = from.width / mark.offsetWidth || 1;
    const [wide, high] = [document.documentElement.clientWidth, innerHeight];
    const row = mark.closest('[data-tips]');
    let end = wide - EDGE;
    let stacked = false;
    for (const part of row?.children ?? []) {
      if (part.contains(mark)) continue;
      const box = part.getBoundingClientRect();
      if (box.left > from.right && box.top < from.bottom + 30 && box.bottom > from.top - 30) end = Math.min(end, box.left - GAP);
      else if (box.top >= from.bottom) stacked = true;
    }
    const room = end - from.right - GAP;
    const beside = room >= 240 * scale;
    bubble.style.maxWidth = `${Math.min(340, (beside ? room : wide - 2 * EDGE) / scale)}px`;
    const { width, height } = bubble.getBoundingClientRect();
    const keep = (at: number, most: number) => Math.max(EDGE, Math.min(at, most));
    let [left, top] = [from.right + GAP, stacked ? from.bottom + 6 - height : (from.top + from.bottom - height) / 2];
    if (!beside) {
      left = from.left;
      top = from.top - GAP - height;
      if (top < EDGE) top = from.bottom + GAP;
    }
    bubble.style.left = `${keep(left, wide - EDGE - width) / scale}px`;
    bubble.style.top = `${keep(top, high - EDGE - height) / scale}px`;
  }

  // The whole row answers to the mouse. A finger has no hover: it uses the mark.
  $effect(() => {
    const row = mark?.closest<HTMLElement>('[data-tips]');
    if (!row) return;
    const enter = (event: PointerEvent) => {
      if (event.pointerType !== 'mouse') return;
      clearTimeout(timer);
      if (!open) timer = setTimeout(show, REST);
    };
    const leave = (event: PointerEvent) => {
      if (event.pointerType !== 'mouse') return;
      clearTimeout(timer);
      if (open && !pinned) timer = setTimeout(hide, LEAVE);
    };
    const reached = () => keyboard && show();
    const left = (event: FocusEvent) => {
      if (!(event.relatedTarget instanceof Node && row.contains(event.relatedTarget))) hide();
    };
    const control = [...row.querySelectorAll('button, select, input, a')].find((each) => each !== mark);
    carried = !!control;
    control?.setAttribute('aria-describedby', id);
    row.addEventListener('focusin', reached);
    row.addEventListener('focusout', left);
    row.addEventListener('pointerenter', enter);
    row.addEventListener('pointerleave', leave);
    return () => {
      row.removeEventListener('focusin', reached);
      row.removeEventListener('focusout', left);
      row.removeEventListener('pointerenter', enter);
      row.removeEventListener('pointerleave', leave);
    };
  });

  $effect(() => {
    if (!open) return;
    const outside = (event: Event) => {
      if (!(event.target instanceof Node) || !(mark?.contains(event.target) || bubble?.contains(event.target))) hide();
    };
    // Only once the row has moved for good: the tail of a flick may still be reported when a finger has tapped the mark.
    const scrolled = () => {
      if (Math.abs(scrolledBy() - from) > 4) hide();
    };
    // Taken before anyone else: in the reader Escape would close the panel the tip is in.
    const escape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.stopImmediatePropagation();
      event.preventDefault();
      hide();
    };
    addEventListener('pointerdown', outside, true);
    addEventListener('keydown', escape, true);
    addEventListener('scroll', scrolled, { capture: true, passive: true });
    addEventListener('resize', hide);
    return () => {
      removeEventListener('pointerdown', outside, true);
      removeEventListener('keydown', escape, true);
      removeEventListener('scroll', scrolled, true);
      removeEventListener('resize', hide);
    };
  });

  onDestroy(hide);
</script>

<button
  type="button"
  class="mark"
  bind:this={mark}
  tabindex={carried ? -1 : 0}
  aria-describedby={id}
  aria-expanded={open}
  onclick={press}>{label}</button
><span class="bubble" {id} bind:this={bubble} role="tooltip" popover="manual">{text}</span>

<style>
  .mark {
    position: relative;
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    letter-spacing: inherit;
    text-align: left;
    text-transform: inherit;
    overflow-wrap: anywhere;
    cursor: help;
    user-select: text;
  }

  /* A finger's worth of room around the name. */
  .mark::after {
    content: '';
    position: absolute;
    inset: -11px -8px;
  }

  .mark:focus-visible {
    outline-color: currentColor;
  }

  @media (hover: none) {
    .mark {
      text-decoration: underline dotted color-mix(in srgb, currentColor 32%, transparent);
      text-decoration-thickness: 1px;
      text-underline-offset: 5px;
    }
  }

  .bubble {
    color: var(--ink);
    font-size: 13px;
    font-weight: 500;
    line-height: 1.45;
    letter-spacing: normal;
    text-align: left;
    text-transform: none;
    white-space: normal;
    overflow-wrap: break-word;
  }

  .bubble:popover-open {
    position: fixed;
    inset: auto;
    width: max-content;
    margin: 0;
    padding: 10px 14px;
    overflow: visible;
    border: 2px solid var(--ink);
    background: var(--surface);
    box-shadow: var(--sh-4);
  }

  @media (prefers-reduced-motion: no-preference) {
    .bubble:popover-open {
      animation: appear 0.14s ease-out;
    }
  }
</style>
