<!-- The library as it stands on a shelf: every title by its back. Each row fills the shelf from
     end to end, a longer series wider and taller. -->
<script lang="ts">
  import type { LibraryItem } from '../api';
  import { display } from '../display.svelte';
  import Icon from '../Icon.svelte';
  import { says } from '../problems';
  import { bulk } from './back.svelte';
  import Spine from './Spine.svelte';

  let { items, picked = {}, onpick }: { items: LibraryItem[]; picked?: Record<number, boolean>; /** Sees each press first: while picking, it selects the title. */ onpick?: (event: MouseEvent, id: number) => void } = $props();

  let room = $state(0);
  const small = $derived(display.narrow);
  const [GAP, SIDE] = [2, 6];
  const scale = $derived({ small: 0.84, medium: 1, large: 1.2 }[display.value.covers]);

  /** Books are put on a shelf until it is full, then pressed together or apart to fill it. The last one ends where it ends. */
  const rows = $derived.by(() => {
    if (!room) return [];
    // Never thinner than a finger.
    const wide = (item: LibraryItem) => Math.max(44, (small ? 40 + Math.min(300, item.total) * 0.11 : 52 + Math.min(400, item.total) * 0.27) * scale);
    const high = (item: LibraryItem) => Math.round((small ? 214 + 42 * bulk(item.total) : 328 + 36 * bulk(item.total)) * scale);
    const out: { item: LibraryItem; w: number; h: number }[][] = [];
    let row: LibraryItem[] = [];
    const close = (last: boolean) => {
      const free = room - 2 * SIDE - GAP * (row.length - 1);
      const sum = row.reduce((total, item) => total + wide(item), 0);
      const k = last ? Math.min(1, free / sum) : free / sum;
      out.push(row.map((item) => ({ item, w: Math.floor(wide(item) * k * 10) / 10, h: high(item) })));
      row = [];
    };
    let used = 0;
    for (const item of items) {
      // Half a book over is pressed in, where books are wide; more goes to the next shelf.
      if (row.length && used + wide(item) / (small ? 1 : 2) > room - 2 * SIDE) {
        close(false);
        used = 0;
      }
      row.push(item);
      used += wide(item) + GAP;
    }
    if (row.length) close(true);
    return out;
  });
</script>

<div class="case" class:small bind:clientWidth={room}>
  {#each rows as row (row[0].item.id)}
    <div class="board pulls">
      {#each row as { item, w, h } (item.id)}
        <a
          class="stands"
          class:picked={picked[item.id]}
          href="#/title/{item.id}"
          title={item.problem ? `${item.title}. ${says(item.problem)}` : item.title}
          style:width="{w}px"
          style:height="{h}px"
          data-book={item.id}
          onclickcapture={(e) => onpick?.(e, item.id)}
        >
          <Spine title={item.title} src={item.cover} n={item.unread} />
          <span class="sr">{item.title}{item.unread ? `, ${item.unread} unread` : ''}{picked[item.id] ? ', selected' : ''}</span>
          {#if picked[item.id]}<span class="tick"><Icon name="check" size={18} stroke={4} /></span>{/if}
        </a>
      {/each}
    </div>
  {/each}
</div>

<style>
  .case {
    display: flex;
    flex-direction: column;
    gap: 22px;
    --name: 19px;
  }

  /* A shelf out of sight is not laid out or painted. That clips it to its box, so the box is
     grown by the room a book lifted under the mouse needs. */
  .board {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    box-sizing: border-box;
    padding: 12px 6px 0;
    border-bottom: 10px solid var(--ink);
    content-visibility: auto;
    contain-intrinsic-size: auto 386px;
  }

  .stands {
    position: relative;
    flex: none;
    display: block;
  }

  .stands:focus-visible {
    z-index: 1;
    outline-offset: 1px;
  }

  .picked {
    z-index: 1;
    outline: 4px solid var(--ink);
    outline-offset: -1px;
  }

  .tick {
    position: absolute;
    top: 0;
    left: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    background: var(--ink);
    color: var(--paper);
  }

  .small {
    gap: 8px;
    --name: 14px;
  }

  .small .board {
    padding-right: 5px;
    padding-left: 5px;
    border-bottom-width: 8px;
    contain-intrinsic-size: auto 276px;
  }
</style>
