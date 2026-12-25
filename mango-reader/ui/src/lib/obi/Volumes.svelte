<!-- A title's volumes on a shelf: pale when read, banded with what waits inside. Pressing one
     shows its chapters alone, pressing it again shows them all. -->
<script lang="ts">
  import type { Chapter } from '../api';
  import { display } from '../display.svelte';
  import { backOf } from './back.svelte';
  import { shelf } from './moving';
  import Spine from './Spine.svelte';

  type Volume = number | null;

  let {
    title,
    cover,
    chapters,
    now,
    picked,
    onpick,
  }: {
    title: string;
    cover: string | null;
    chapters: Chapter[];
    /** The volume reading goes on in: the shelf opens on it. */
    now?: Volume;
    /** Undefined while every volume shows. */
    picked: Volume | undefined;
    onpick: (volume: Volume | undefined) => void;
  } = $props();

  /** The volumes from the first, then what is not in one yet. */
  const books = $derived.by(() => {
    const held = new Map<Volume, Chapter[]>();
    for (const chapter of chapters) held.set(chapter.volume, [...(held.get(chapter.volume) ?? []), chapter]);
    return [...held].sort(([a], [b]) => (a === null ? 1 : b === null ? -1 : a - b)).map(([volume, list]) => {
      const numbers = list.map((c) => c.number).filter((n) => n >= 0);
      const [low, high] = [Math.min(...numbers), Math.max(...numbers)];
      return { volume, span: !numbers.length ? '' : low === high ? `${low}` : `${low}–${high}`, unread: list.filter((c) => !c.read).length };
    });
  });
  const back = $derived(backOf(cover, title));
  const nameOf = (volume: Volume) => (volume === null ? 'Not in a volume' : `Volume ${volume}`);

  /** Opens the shelf where reading is, once. */
  function open(node: HTMLElement) {
    const book = node.querySelector<HTMLElement>('[data-now]');
    if (book) node.scrollLeft = book.offsetLeft - (node.clientWidth - book.offsetWidth) / 2;
  }
</script>

<div class="board" class:small={display.narrow} role="group" aria-label="Volumes" use:shelf use:open>
  <div class="row leans pulls">
    {#each books as { volume, span, unread }, i (volume)}
      <button
        aria-pressed={picked === volume}
        aria-label="{nameOf(volume)}{span ? `, chapters ${span}` : ''}{unread ? `, ${unread} unread` : ', read'}"
        style:--i={i % 12}
        data-now={volume === now ? '' : null}
        onclick={() => onpick(picked === volume ? undefined : volume)}
      >
        <Spine {title} {back} label={volume === null && !display.narrow ? (span ? `New: Ch. ${span}` : 'New') : display.narrow || !span ? span : `Ch. ${span}`} volume={volume === null ? '+' : `${+volume.toFixed(2)}`} n={unread} read={!unread} picture={false} />
      </button>
    {/each}
  </div>
</div>

<style>
  .board {
    overflow-x: auto;
    overflow-y: hidden;
    border-bottom: 8px solid var(--ink);
    scrollbar-width: none;
    --name: 13px;
    --sunk: 16px;
  }

  .row {
    position: relative;
    display: flex;
    align-items: flex-end;
    gap: 4px;
    width: max-content;
    min-width: 100%;
    padding: 20px 4px 0;
    /* Cut here and not by the shelf, which would scroll down to a foot that has the focus. */
    overflow-y: clip;
  }

  /* Each stands a little deeper than the shelf shows, so that it can come up and leave no gap. */
  button {
    flex: 0 0 78px;
    height: calc(196px + var(--sunk));
    margin-bottom: calc(-1 * var(--sunk));
    padding: 0;
    border: 0;
    background: none;
    font-size: inherit;
    text-align: center;
  }

  .row > button[aria-pressed='true'] {
    translate: 0 calc(-1 * var(--sunk));
  }

  button:focus-visible {
    outline-offset: -4px;
  }

  .small {
    border-bottom-width: 7px;
    --sunk: 12px;
  }

  .small .row {
    gap: 3px;
    padding: 14px 3px 0;
  }

  .small button {
    flex: 1 0 44px;
    max-width: 64px;
    height: calc(146px + var(--sunk));
  }
</style>
