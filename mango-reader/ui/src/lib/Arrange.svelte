<!--
  A list put in order by hand. A row is dragged by its handle, with a finger, a pen or a mouse; a
  mouse may take it anywhere. A finger on the rest of a row scrolls the page, as everywhere else.

  Whoever cannot drag has two other ways: the arrow keys, Home and End move the row whose handle
  has the focus, and a press on the handle shows a button for each way.
-->
<script lang="ts">
  import { tick } from 'svelte';
  import Icon from './Icon.svelte';
  import { GLIDE, moves } from './obi/moving';

  /** `items` are names, each once. `label` is what the list is. */
  let { items = $bindable(), label }: { items: string[]; label: string } = $props();

  /** How far a press moves before it is a drag, and how near the screen's edge a drag scrolls the page. */
  const SLACK = 5;
  const EDGE = 90;

  const hint = $props.id();
  let list = $state<HTMLUListElement>();
  /** The row on its way: where it was, where it would land, how far it is from its place, and its height. */
  let drag = $state<{ from: number; to: number; by: number; high: number } | null>(null);
  /** The row whose buttons show. */
  let open = $state('');
  let said = $state('');

  /** What is held down, from before it is a drag; `rows` are the places they had when it became one. */
  let press: { pointer: number; at: number; start: number; now: number; grab: number; zoom: number; rows: { top: number; high: number }[] } | null = null;
  /** A drag just ended: the click that comes with it is not a press on the handle. */
  let dragged = false;

  function take(event: PointerEvent, at: number) {
    if (press || event.button !== 0 || items.length < 2) return;
    const on = event.target as Element;
    if (!on.closest('.handle') && (event.pointerType !== 'mouse' || on.closest('button'))) return;
    press = { pointer: event.pointerId, at, start: event.clientY, now: event.clientY, grab: 0, zoom: 1, rows: [] };
  }

  function move(event: PointerEvent) {
    if (!press || event.pointerId !== press.pointer) return;
    press.now = event.clientY;
    if (!drag && Math.abs(press.now - press.start) < SLACK) return;
    if (!drag) lift();
    follow();
  }

  function lift() {
    if (!press || !list) return;
    const boxes = [...list.children].map((row) => row.getBoundingClientRect());
    const top = list.getBoundingClientRect().top;
    // Inside Mango's frame everything is scaled by the size picked for the device.
    const zoom = boxes[0].height / (list.children[0] as HTMLElement).offsetHeight || 1;
    Object.assign(press, { zoom, grab: press.start - boxes[press.at].top, rows: boxes.map((box) => ({ top: (box.top - top) / zoom, high: box.height / zoom })) });
    drag = { from: press.at, to: press.at, by: 0, high: press.rows[press.at].high };
    open = '';
    list.setPointerCapture(press.pointer);
    requestAnimationFrame(creep);
  }

  /** Puts the row under the pointer, and finds the place it would land in: past a row once it covers half of it. */
  function follow() {
    if (!press || !drag || !list) return;
    const { at, rows, zoom, grab, now } = press;
    const last = rows.length - 1;
    const { top, high } = rows[at];
    const here = Math.max(0, Math.min((now - grab - list.getBoundingClientRect().top) / zoom, rows[last].top + rows[last].high - high));
    const middle = (i: number) => rows[i].top + rows[i].high / 2;
    let to = at;
    if (here > top) while (to < last && here + high > middle(to + 1)) to++;
    else while (to > 0 && here < middle(to - 1)) to--;
    drag = { from: at, to, by: here - top, high };
  }

  /** Near the top or the bottom of the screen the page goes on, as long as there is list to see there. */
  function creep() {
    if (!press || !drag || !list) return;
    const box = list.getBoundingClientRect();
    const [over, under] = [EDGE - press.now, press.now - (innerHeight - EDGE)];
    const step = under > 0 && box.bottom > innerHeight - EDGE ? under : over > 0 && box.top < EDGE ? -over : 0;
    if (step) {
      scrollBy({ top: step / 6, behavior: 'instant' });
      follow();
    }
    requestAnimationFrame(creep);
  }

  async function drop(event: PointerEvent) {
    if (!press || event.pointerId !== press.pointer) return;
    const [was, zoom] = [drag, press.zoom];
    press = null;
    if (!was || !list) return;
    dragged = true;
    setTimeout(() => (dragged = false));
    const row = list.children[was.from];
    const left = row.getBoundingClientRect().top;
    drag = null;
    put(was.from, was.to);
    await tick();
    const off = (left - row.getBoundingClientRect().top) / zoom;
    if (off && moves()) row.animate([{ transform: `translateY(${off}px)` }, { transform: 'none' }], { duration: 180, easing: GLIDE });
  }

  /** The row goes back to where it was. */
  function letGo() {
    if (press && list?.hasPointerCapture(press.pointer)) list.releasePointerCapture(press.pointer);
    press = null;
    drag = null;
  }

  function put(from: number, to: number) {
    if (from === to) return;
    const next = [...items];
    const [name] = next.splice(from, 1);
    next.splice(to, 0, name);
    items = next;
    said = `${name}: ${to + 1} of ${next.length}`;
  }

  /** Moves a row without dragging it. A row that changes places can lose the focus on the way: it gets it back. */
  async function step(from: number, to: number, button: HTMLButtonElement) {
    if (to < 0 || to >= items.length) return;
    const row = button.closest('li');
    put(from, to);
    await tick();
    (button.disabled ? row?.querySelector<HTMLElement>('.handle') : button)?.focus();
  }

  function key(event: KeyboardEvent & { currentTarget: HTMLButtonElement }, at: number) {
    const to = { ArrowUp: at - 1, ArrowDown: at + 1, Home: 0, End: items.length - 1 }[event.key];
    if (to === undefined || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    step(at, to, event.currentTarget);
  }

  function escape(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !drag) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    letGo();
  }

  /** How many places a row stands aside for the one on its way: one up, one down or none. */
  const aside = (at: number) => (!drag || at === drag.from ? 0 : at > drag.from && at <= drag.to ? -1 : at < drag.from && at >= drag.to ? 1 : 0);
  const place = (at: number) => (at === drag?.from ? drag.to : at + aside(at)) + 1;
  const shift = (at: number) => (at === drag?.from ? drag.by : aside(at) * (drag?.high ?? 0));
</script>

<svelte:window onpointermove={move} onpointerup={drop} onpointercancel={letGo} onkeydowncapture={escape} />

<span class="sr" id={hint}>Drag it, or use the arrow keys. Press it for buttons.</span>
<ul class="rows queue" class:dragging={drag} aria-label={label} bind:this={list}>
  {#each items as name, at (name)}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <li class:held={at === drag?.from} style:transform={shift(at) ? `translateY(${shift(at)}px)` : null} onpointerdown={(e) => take(e, at)}>
      <span class="main"><strong>{place(at)}. {name}</strong></span>
      <span class="tools">
        {#if open === name}
          <button class="btn icon" aria-label="Move {name} up" disabled={at === 0} onclick={(e) => step(at, at - 1, e.currentTarget)}><Icon name="up" /></button>
          <button class="btn icon" aria-label="Move {name} down" disabled={at === items.length - 1} onclick={(e) => step(at, at + 1, e.currentTarget)}><Icon name="down" /></button>
        {/if}
        <button
          class="btn icon handle"
          aria-label="Move {name}"
          aria-describedby={hint}
          aria-expanded={open === name}
          title="Drag to move"
          onclick={() => dragged || (open = open === name ? '' : name)}
          onkeydown={(e) => key(e, at)}><Icon name="grip" /></button
        >
      </span>
    </li>
  {/each}
</ul>
<p class="sr" role="status">{said}</p>

<style>
  li {
    position: relative;
    user-select: none;
    -webkit-touch-callout: none;
  }

  /* The page does not scroll under a finger that is on the handle. */
  .handle {
    cursor: grab;
    touch-action: none;
  }

  @media (hover: hover) {
    li {
      cursor: grab;
    }
  }

  .dragging,
  .dragging :is(li, .handle) {
    cursor: grabbing;
  }

  /* Lifted off the others, with room between its words and the frame. */
  li.held {
    z-index: 1;
    margin: 0 -8px;
    padding-right: 8px;
    padding-left: 8px;
    outline: var(--frame-thin);
    background: var(--surface);
    box-shadow: none;
  }

  @media (prefers-reduced-motion: no-preference) {
    .dragging li:not(.held) {
      transition: transform 0.18s ease-out;
    }
  }
</style>
