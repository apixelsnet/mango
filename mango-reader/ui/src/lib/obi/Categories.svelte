<!-- The categories as words on a line, the open one underlined. As many as fit; the rest wait
     behind a little shelf that says how many, and opens all of them, with a search and the
     books last read in each. On a phone they come up from the bottom, where the thumb is. -->
<script lang="ts">
  import { tick, untrack } from 'svelte';
  import type { Category, LibraryItem } from '../api';
  import { display } from '../display.svelte';
  import Icon from '../Icon.svelte';
  import { backOf, level, wantBack } from './back.svelte';
  import LittleShelf from './LittleShelf.svelte';
  import { GLIDE, moves } from './moving';

  let {
    tree,
    items,
    current,
    onpick,
  }: {
    /** Every category after the one it sits inside, with how deep it is. */
    tree: { category: Category; depth: number }[];
    items: LibraryItem[];
    /** Null is all of them. */
    current: number | null;
    onpick: (id: number | null) => void;
  } = $props();

  type Entry = { id: number | null; name: string; depth: number; count: number; books: LibraryItem[] };

  /** Each category with what is in it, and in every category inside it, the title read last first. */
  const all = $derived.by<Entry[]>(() => {
    const parents = new Map(tree.map(({ category }) => [category.id, category.parent]));
    const held = new Map<number | null, LibraryItem[]>([[null, []]]);
    for (const id of parents.keys()) held.set(id, []);
    for (const item of [...items].sort((a, b) => b.lastReadAt - a.lastReadAt)) {
      const into = new Set<number>();
      for (let id of item.categories as (number | null | undefined)[]) {
        for (; id != null && parents.has(id) && !into.has(id); id = parents.get(id)) into.add(id);
      }
      held.get(null)?.push(item);
      for (const id of into) held.get(id)?.push(item);
    }
    const entry = (id: number | null, name: string, depth: number) => ({ id, name, depth, count: held.get(id)?.length ?? 0, books: held.get(id)?.slice(0, 4) ?? [] });
    return [entry(null, 'All', 0), ...tree.map(({ category, depth }) => entry(category.id, category.name, depth))];
  });

  // ---------- as many as fit ----------

  let line = $state<HTMLElement>();
  let gauge = $state<HTMLElement>();
  let room = $state(0);
  let wide = $state<number[]>([]);
  const gap = $derived(display.narrow ? 20 : 24);
  /** What the little shelf and its number take. */
  const BUTTON = 74;

  // Measured on a copy out of sight, so nothing on the line moves to be measured.
  $effect(() => {
    void [all, display.value.size];
    if (!gauge) return;
    const measure = () => gauge && (wide = [...gauge.children].map((one) => (one as HTMLElement).offsetWidth + 1));
    measure();
    // The names are wider or narrower once their font is there.
    document.fonts?.ready.then(measure);
  });

  const top = $derived(all.map((entry, i) => ({ entry, w: wide[i] ?? 90 })).filter(({ entry }) => entry.depth === 0));
  const shown = $derived.by(() => {
    if (!room) return top.slice(0, 3).map(({ entry }) => entry);
    const sum = top.reduce((total, { w }) => total + w + gap, -gap);
    if (sum <= room && top.length === all.length) return top.map(({ entry }) => entry);
    // The open one is always on the line, at its end when it would not be there by itself.
    const mine = all.findIndex((entry) => entry.id === current);
    const fits = (free: number) => {
      const out: Entry[] = [];
      for (const { entry, w } of top) {
        free -= w + gap;
        if (free < 0) break;
        out.push(entry);
      }
      return out;
    };
    const first = fits(room - BUTTON);
    if (mine < 0 || first.includes(all[mine])) return first;
    return [...fits(room - BUTTON - (wide[mine] ?? 90) - gap), all[mine]];
  });
  const rest = $derived(all.length - shown.length);
  /** Under the screen's name instead of beside it: they start where it does. */
  let alone = $state(false);
  $effect(() => {
    const head = line?.parentElement;
    if (!head || !room) return;
    const { paddingLeft, paddingRight } = getComputedStyle(head);
    alone = room >= head.clientWidth - parseFloat(paddingLeft) - parseFloat(paddingRight) - 1;
  });

  // ---------- all of them ----------

  let open = $state(false);
  let sought = $state('');
  let sheet = $state<HTMLDialogElement>();
  let opener = $state<HTMLButtonElement>();
  const found = $derived(all.filter((entry) => entry.name.toLowerCase().includes(sought.trim().toLowerCase())));

  /** How many books stand for a category: the ones read last, in their own colors, as tall as they are long. */
  const few = $derived(display.narrow ? 3 : 4);
  $effect(() => {
    if (!open) return;
    const books = found.flatMap((entry) => entry.books.slice(0, few));
    untrack(() => books.forEach((book) => wantBack(book.cover)));
  });

  async function show() {
    sought = '';
    open = true;
    await tick();
    if (!sheet) return;
    if (display.narrow) {
      sheet.showModal();
      // On the sheet itself: a field would bring up the keyboard over it.
      sheet.focus({ preventScroll: true });
      if (moves()) sheet.animate([{ transform: 'translateY(100%)' }, { transform: 'none' }], { duration: 320, easing: GLIDE });
    } else {
      sheet.show();
      sheet.querySelector('input')?.focus();
    }
  }

  let leaving = false;
  /** Lets the sheet slide away, from wherever a thumb has pulled it, then takes it out. */
  function shut() {
    if (!sheet || leaving) return;
    const done = () => {
      leaving = false;
      sheet?.close();
    };
    if (!display.narrow || !moves()) return done();
    leaving = true;
    const slide = sheet.animate([{ transform: `translateY(${pulled}px)` }, { transform: 'translateY(100%)' }], { duration: 240, easing: GLIDE, fill: 'forwards' });
    slide.onfinish = slide.oncancel = done;
  }

  function closed() {
    pulled = 0;
    open = false;
    opener?.focus({ preventScroll: true });
  }

  function pick(id: number | null) {
    onpick(id);
    if (open) shut();
  }

  // A press beside it closes it: outside the panel, or on the dark behind the sheet.
  $effect(() => {
    if (!open) return;
    const away = (event: PointerEvent) => {
      const at = event.target as Node;
      if (sheet && (at === sheet ? display.narrow : !sheet.contains(at) && !opener?.contains(at))) shut();
    };
    addEventListener('pointerdown', away);
    return () => removeEventListener('pointerdown', away);
  });

  // Pulled down by its head, it follows the thumb, and closes when let go far enough down.
  let pulled = $state(0);
  let held: { y: number; zoom: number } | null = null;
  function grab(event: PointerEvent & { currentTarget: HTMLElement }) {
    if (!display.narrow || (event.target as Element).closest('a, button')) return;
    held = { y: event.clientY, zoom: event.currentTarget.getBoundingClientRect().width / event.currentTarget.offsetWidth || 1 };
    event.currentTarget.setPointerCapture(event.pointerId);
  }
  function pull(event: PointerEvent) {
    if (held) pulled = Math.max(0, (event.clientY - held.y) / held.zoom);
  }
  function letGo() {
    if (!held) return;
    held = null;
    if (pulled > 90) shut();
    else pulled = 0;
  }
</script>

{#snippet books(list: LibraryItem[])}
  <span class="few" aria-hidden="true">
    {#each list.slice(0, few) as item (item.id)}<i style:height="{Math.round(15 + 15 * level(item.total))}px" style:background={backOf(item.cover, item.title).back}></i>{/each}
  </span>
{/snippet}

<div class="cats" class:narrow={display.narrow} class:alone bind:this={line} bind:clientWidth={room}>
  <div class="gauge" aria-hidden="true" bind:this={gauge}>
    {#each all as entry (entry.id)}<span><b>{entry.name}</b> {entry.count}</span>{/each}
  </div>
  <div class="line" role="group" aria-label="Category" style:gap="{gap}px">
    {#each shown as entry (entry.id)}
      <button aria-pressed={entry.id === current} onclick={() => pick(entry.id)}><b>{entry.name}</b> {entry.count}</button>
    {/each}
  </div>
  {#if rest > 0}
    <button class="all" aria-haspopup="dialog" aria-expanded={open} aria-label="{rest} more categories" title="{rest} more categories" bind:this={opener} onclick={() => (open ? shut() : show())}>
      <LittleShelf {open} />+{rest}
    </button>
  {/if}

  {#if open}
    <dialog
      bind:this={sheet}
      aria-label="Categories"
      tabindex="-1"
      onclose={closed}
      oncancel={(e) => (e.preventDefault(), shut())}
      onkeydown={(e) => e.key === 'Escape' && !display.narrow && (e.preventDefault(), e.stopPropagation(), shut())}
      style:transform={pulled ? `translateY(${pulled}px)` : null}
    >
      <div class="inside">
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="head" onpointerdown={grab} onpointermove={pull} onpointerup={letGo} onpointercancel={letGo}>
          {#if display.narrow}
            <h2 class="display">Categories</h2>
            <a class="edit" href="#/settings/library">Edit</a>
            <button class="btn icon" aria-label="Close" onclick={shut}><Icon name="close" size={22} /></button>
          {:else}
            {@render search()}
            <a class="edit" href="#/settings/library">Edit categories</a>
          {/if}
        </div>
        <ul class="tiles">
          {#each found as entry (entry.id)}
            <li>
              <button class="tile" class:under={entry.depth > 0} style:--deep={Math.min(entry.depth, 3)} aria-pressed={entry.id === current} onclick={() => pick(entry.id)}>
                {@render books(entry.books)}
                <span class="name">{entry.name}</span>
                <span class="number">{entry.count}</span>
              </button>
            </li>
          {:else}
            <li class="none">No category by that name.</li>
          {/each}
        </ul>
        {#if display.narrow}<div class="foot">{@render search()}</div>{/if}
      </div>
    </dialog>
  {/if}
</div>

{#snippet search()}
  <label class="find">
    <Icon name="search" size={18} />
    <span class="sr">Find a category</span>
    <input type="search" bind:value={sought} placeholder="Find a category" />
  </label>
{/snippet}

<style>
  .cats {
    position: relative;
    display: flex;
    flex: 1 1 560px;
    align-items: center;
    justify-content: flex-end;
    gap: 24px;
    min-width: 0;
  }

  .cats.alone {
    justify-content: flex-start;
  }

  .cats.narrow {
    flex: none;
    justify-content: space-between;
    gap: 20px;
    height: 48px;
  }

  .line {
    display: flex;
    min-width: 0;
  }

  .line button,
  .all {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    gap: 5px;
    min-width: 44px;
    min-height: 44px;
    padding: 4px 0 0;
    border: 0;
    border-bottom: 4px solid transparent;
    background: none;
    color: var(--muted);
    font-size: 15px;
    font-weight: 500;
    white-space: nowrap;
  }

  /* One long name leaves room for the others. */
  .line b {
    max-width: 14em;
    overflow: hidden;
    font-weight: 700;
    text-overflow: ellipsis;
  }

  .line button[aria-pressed='true'] {
    border-bottom-color: currentColor;
    color: var(--ink);
  }

  .line button[aria-pressed='true'] b {
    font-weight: 900;
  }

  .all {
    gap: 7px;
    color: var(--ink);
    font-weight: 900;
  }

  .all[aria-expanded='true'] {
    border-bottom-color: currentColor;
  }

  /* As wide as they are when picked, the widest they get. */
  .gauge {
    position: absolute;
    display: flex;
    width: 0;
    height: 0;
    overflow: hidden;
    font-size: 15px;
    visibility: hidden;
    white-space: nowrap;
  }

  .gauge span {
    display: inline-flex;
    flex: none;
    gap: 5px;
    min-width: 44px;
  }

  .gauge b {
    max-width: 14em;
    overflow: hidden;
    font-weight: 900;
  }

  /* ---------- all of them ---------- */

  dialog {
    position: absolute;
    top: calc(100% + 10px);
    right: 0;
    left: auto;
    z-index: 7;
    width: min(880px, calc(100vw / var(--zoom) - 2 * var(--gutter)));
    max-width: none;
    margin: 0;
    padding: 0;
    border: var(--frame);
    background: var(--surface);
    color: var(--ink);
  }

  dialog:focus {
    outline: none;
  }

  .head {
    display: flex;
    align-items: stretch;
    border-bottom: 1px solid var(--ink);
  }

  .edit {
    display: inline-flex;
    flex: none;
    align-items: center;
    min-height: 46px;
    padding: 0 18px;
    border-left: 1px solid var(--ink);
    font-size: 14px;
    font-weight: 900;
  }

  .find {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 10px;
    min-width: 0;
    min-height: 46px;
    padding: 0 13px;
  }

  .find:focus-within {
    outline: 3px solid var(--ink);
    outline-offset: -3px;
  }

  .find input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: 0;
    background: none;
    font-size: 15px;
  }

  .tiles {
    max-height: min(60vh, 560px);
    padding: 10px;
    overflow-y: auto;
    overscroll-behavior: contain;
    columns: 240px 3;
    column-gap: 8px;
  }

  .tiles li {
    break-inside: avoid;
  }

  .none {
    padding: 14px 12px;
  }

  .tile {
    display: flex;
    align-items: center;
    gap: 11px;
    width: 100%;
    min-height: 52px;
    padding: 4px 12px;
    border: 0;
    background: none;
    font-size: 15px;
    font-weight: 900;
    text-align: left;
  }

  .tile.under {
    padding-left: calc(12px + 18px * var(--deep));
    font-weight: 700;
  }

  .tile[aria-pressed='true'] {
    background: var(--ink);
    color: var(--paper);
  }

  .tile:focus-visible {
    outline-offset: -4px;
  }

  .tile[aria-pressed='true']:focus-visible {
    outline-color: var(--paper);
  }

  .name {
    flex: 1;
    min-width: 0;
    line-height: 1.2;
    overflow-wrap: anywhere;
  }

  .number {
    font-weight: 500;
  }

  .few {
    display: flex;
    flex: none;
    align-items: flex-end;
    gap: 1px;
    width: 32px;
    height: 30px;
  }

  .few i {
    flex: 0 0 7px;
    border: 1px solid var(--hair);
  }

  /* A dark book on the ink of the picked one. */
  .tile[aria-pressed='true'] .few i {
    border-color: color-mix(in srgb, currentColor 50%, transparent);
  }

  @media (hover: hover) {
    .line button:hover {
      color: var(--ink);
    }

    .tile:not([aria-pressed='true']):hover {
      background: color-mix(in srgb, var(--ink) 8%, transparent);
    }
  }

  /* ---------- a phone ---------- */

  .narrow dialog {
    position: fixed;
    inset: auto 0 0;
    width: 100%;
    height: auto;
    max-height: min(84%, 720px);
    border: 0;
    border-top: 2px solid var(--ink);
    background: var(--paper);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.62);
  }

  .narrow .inside {
    display: flex;
    flex-direction: column;
    max-height: inherit;
    padding-bottom: var(--safe-bottom);
  }

  .narrow .head {
    flex: none;
    align-items: center;
    height: 60px;
    padding: 0 6px 0 16px;
    border-bottom: 0;
    touch-action: none;
  }

  .head h2 {
    flex: 1;
    font-size: 24px;
  }

  .narrow .edit {
    padding: 0 12px;
    border-left: 0;
  }

  .narrow .tiles {
    flex: 1 1 auto;
    min-height: 0;
    max-height: none;
    padding: 0 6px 10px;
    columns: 2;
    column-gap: 4px;
  }

  .narrow .tile {
    gap: 9px;
    min-height: 50px;
    padding-right: 10px;
    padding-left: calc(10px + 14px * var(--deep));
  }

  .narrow .few {
    width: 24px;
  }

  .foot {
    display: flex;
    flex: none;
    border-top: 2px solid var(--ink);
    background: var(--surface);
  }

  .foot .find {
    min-height: 54px;
  }

  @media (prefers-reduced-motion: no-preference) {
    dialog::backdrop {
      animation: appear 0.2s linear;
    }
  }
</style>
