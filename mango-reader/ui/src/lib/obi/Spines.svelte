<!-- The library as it stands on a shelf: every title by its back. All are of one size, or,
     where the reader wants it so, taller the longer the series. -->
<script lang="ts">
  import type { LibraryItem } from '../api';
  import { display } from '../display.svelte';
  import Icon from '../Icon.svelte';
  import { says } from '../problems';
  import { stand } from './back.svelte';
  import Spine from './Spine.svelte';

  let { items, picked = {}, onpick }: { items: LibraryItem[]; picked?: Record<number, boolean>; /** Sees each press first: while picking, it selects the title. */ onpick?: (event: MouseEvent, id: number) => void } = $props();

  let room = $state(0);
  const small = $derived(display.narrow);
  const [GAP, SIDE] = [2, 6];
  const scale = $derived({ small: 0.84, medium: 1, large: 1.2 }[display.value.covers]);

  /** As many to a shelf as fit, all of one thickness, which fills the shelf from end to end. The last shelf ends where it ends. */
  const rows = $derived.by(() => {
    if (!room) return [];
    const free = room - 2 * SIDE + GAP;
    // Never thinner than a finger.
    const each = Math.max(1, Math.floor(free / (Math.max(44, (small ? 46 : 58) * scale) + GAP)));
    const w = Math.floor((free / each - GAP) * 10) / 10;
    const high = (item: LibraryItem) => Math.round((small ? 204 + 56 * stand(item.total) : 312 + 84 * stand(item.total)) * scale);
    return Array.from({ length: Math.ceil(items.length / each) }, (_, k) => items.slice(k * each, (k + 1) * each).map((item) => ({ item, w, h: high(item) })));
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
    contain-intrinsic-size: auto 376px;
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
    contain-intrinsic-size: auto 252px;
  }
</style>
