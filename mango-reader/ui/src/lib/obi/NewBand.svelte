<!-- The band on Updates: how many chapters are new, and the one to start with, which is the
     oldest. The other titles stand beside it with what each of them got. -->
<script lang="ts">
  import type { UpdateItem } from '../api';
  import Cover from '../Cover.svelte';
  import { display } from '../display.svelte';
  import Icon from '../Icon.svelte';
  import Band from './Band.svelte';
  import { bulk } from './back.svelte';
  import Rolls from './Rolls.svelte';
  import Spine from './Spine.svelte';

  let { items, count }: { /** The unread ones, the newest first. */ items: UpdateItem[]; count: number } = $props();

  const first = $derived(items[items.length - 1]);
  /** Every title among them, the one waiting longest first. */
  const titles = $derived.by(() => {
    const held = new Map<number, { item: UpdateItem; n: number }>();
    for (const item of [...items].reverse()) held.set(item.mangaId, { item, n: (held.get(item.mangaId)?.n ?? 0) + 1 });
    return [...held.values()];
  });
  let room = $state(0);
  const beside = $derived(titles.filter(({ item }) => item.mangaId !== first.mangaId).slice(0, Math.max(0, Math.min(6, Math.floor((room - 190 - 36 - 400) / 57)))));
</script>

<Band label="Where to start" inset={display.narrow ? 12 : 32}>
  <div class="start" class:narrow={display.narrow} bind:clientWidth={room}>
    <a class="cover-link" href="#/title/{first.mangaId}" aria-label="{first.title}: its chapters"><Cover src={first.cover} title={first.title} /></a>
    <div class="words">
      <h2>
        <span class="display huge"><Rolls value={count.toLocaleString()} /></span>
        <span class="display">new {count === 1 ? 'chapter' : 'chapters'}<br />in {titles.length} {titles.length === 1 ? 'title' : 'titles'}</span>
      </h2>
      <div class="acts">
        <a class="btn big" href="#/read/{first.chapterId}">Start reading<Icon name="arrow" size={18} stroke={3} /></a>
        <p>{first.title}, {first.chapterName}</p>
      </div>
    </div>
    {#if !display.narrow && beside.length}
      <nav class="pile pulls" aria-label="Then">
        {#each beside as { item, n } (item.mangaId)}
          <a href="#/title/{item.mangaId}" aria-label="{item.title}, {n} new" title={item.title} style:height="{Math.round(250 + 26 * bulk(n * 24))}px"><Spine title={item.title} src={item.cover} {n} /></a>
        {/each}
      </nav>
    {/if}
  </div>
</Band>

<style>
  .start {
    display: flex;
    align-items: center;
    gap: 36px;
    min-height: 288px;
  }

  .cover-link {
    flex: 0 0 190px;
  }

  .words {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: flex-start;
    gap: 14px;
    min-width: 0;
  }

  h2 {
    display: flex;
    align-items: center;
    gap: 18px;
    font-size: clamp(20px, 2.3vw, 29px);
    font-weight: 400;
  }

  .huge {
    font-size: clamp(64px, 8vw, 104px);
    line-height: 0.86;
  }

  .acts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 18px;
  }

  p {
    font-size: 16px;
    font-weight: 700;
    overflow-wrap: anywhere;
  }

  .pile {
    display: flex;
    flex: none;
    align-items: flex-end;
    gap: 3px;
  }

  .pile a {
    width: 54px;
  }

  .narrow {
    gap: 16px;
    min-height: 0;
  }

  .narrow .cover-link {
    flex-basis: 116px;
  }

  .narrow .words {
    gap: 9px;
  }

  .narrow h2 {
    gap: 11px;
    font-size: 15px;
  }

  .narrow .huge {
    font-size: min(52px, 13vw);
  }

  .narrow .acts {
    flex-direction: column-reverse;
    align-items: stretch;
    gap: 9px;
    width: 100%;
  }

  .narrow .btn {
    min-height: 44px;
  }

  .narrow p {
    display: -webkit-box;
    overflow: hidden;
    font-size: 14px;
    line-height: 1.25;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
</style>
