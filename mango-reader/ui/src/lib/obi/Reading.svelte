<!-- The band on the Library: the title read last, and the others in progress as books beside it.
     Pressing a spine turns it to its cover; on a phone the books turn with the finger, and once
     the band is scrolled away its Resume comes down to the thumb. -->
<script lang="ts">
  import { tick } from 'svelte';
  import type { LibraryItem, Resume } from '../api';
  import Cover from '../Cover.svelte';
  import { display } from '../display.svelte';
  import Icon from '../Icon.svelte';
  import { bulk } from './back.svelte';
  import Band from './Band.svelte';
  import Book from './Book.svelte';
  import { GLIDE, moves } from './moving';

  let { list, items }: { /** The title read last first. */ list: Resume[]; items: LibraryItem[] } = $props();

  const lengths = $derived(new Map(items.map((item) => [item.id, item.total])));
  const longOf = (r: Resume) => lengths.get(r.mangaId) ?? 20;
  const partOf = (r: Resume) => (r.pageCount ? (r.page + 1) / r.pageCount : 0);

  // ---------- a wide screen: a pile at the right ----------

  const STAGE = 303;
  const FACE = 202;
  let room = $state(0);
  let first = $state<number | null>(null);
  let before = $state<number | null>(null);
  const front = $derived(list.find((r) => r.mangaId === first) ?? list[0]);
  let go = $state<HTMLAnchorElement>();

  /** Where each book stands. The ones that do not fit beside the words stay out. */
  const books = $derived.by(() => {
    const sized = list.map((r) => ({ r, w: Math.round(Math.min(74, 34 + longOf(r) * 0.17)), h: Math.round(246 + 34 * bulk(longOf(r))) }));
    const free = room - FACE - 36 - 380 - 36;
    let used = 0;
    const pile = sized.filter((book) => {
      if (book.r === front) return false;
      used += book.w + 3;
      return used <= free;
    });
    let x = room - pile.reduce((sum, book) => sum + book.w + 3, -3);
    const at = new Map<number, number>();
    for (const book of pile) {
      at.set(book.r.mangaId, x);
      x += book.w + 3;
    }
    return sized.filter((book) => book.r === front || at.has(book.r.mangaId)).map((book) => ({ ...book, x: at.get(book.r.mangaId) ?? 0 }));
  });

  /** How wide the words may get: up to the first book of the pile. */
  const wide = $derived(Math.min(620, Math.min(room + 24, ...books.filter((book) => book.r !== front).map((book) => book.x)) - FACE - 36 - 24));

  async function bring(event: MouseEvent, r: Resume) {
    before = front.mangaId;
    first = r.mangaId;
    // From the keyboard the spine that held the focus is gone: it moves on to what the press was for.
    if (event.detail === 0) {
      await tick();
      go?.focus({ preventScroll: true });
    }
  }

  // ---------- a phone: a reel ----------

  let now = $state(0);
  let low = $state(false);
  const HIGH = 183;
  const pitch = $derived(list.length > 1 ? Math.max(270, room - 40) : room);
  const current = $derived(list[Math.min(now, list.length - 1)]);
  let reel = $state<HTMLElement>();

  const slides = $derived(list.map((r) => ({ r, w: Math.round(33 + Math.min(300, longOf(r)) * 0.08), size: 0.86 + 0.12 * bulk(longOf(r)) })));

  /** Turns each book by how far its place is from the front: a spine on its way in, a cover once it is there. */
  function lay() {
    if (!reel) return;
    for (const [i, slide] of [...reel.children].entries()) {
      const book = slides[i];
      if (!book) continue;
      let off = (i * pitch - reel.scrollLeft) / pitch;
      if (!moves()) off = Math.round(off);
      const q = Math.max(0, Math.min(1, off));
      const size = 1 + (book.size - 1) * q;
      const solid = slide.querySelector<HTMLElement>('[data-book]');
      const turn = slide.querySelector<HTMLElement>('[data-turn]');
      const words = slide.querySelector<HTMLElement>('[data-words]');
      if (solid) solid.style.transform = `translateX(${(-book.w * size * (1 - q)).toFixed(1)}px) scale(${size.toFixed(3)})`;
      if (turn) turn.style.transform = `rotateY(${(-90 * (1 - q)).toFixed(1)}deg)`;
      if (words) words.style.opacity = Math.max(0, 1 - Math.abs(off) * 1.8).toFixed(2);
    }
    now = Math.max(0, Math.min(list.length - 1, Math.round(reel.scrollLeft / pitch)));
  }

  let frame = 0;
  function swiped() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(lay);
  }

  $effect(() => {
    void [slides, pitch, display.narrow];
    lay();
    return () => cancelAnimationFrame(frame);
  });

  const show = (i: number) => reel?.scrollTo({ left: i * pitch, behavior: moves() ? 'smooth' : 'auto' });

  /** Whether the band has gone off the top. */
  function watch(node: HTMLElement) {
    const observer = new IntersectionObserver(([entry]) => (low = !entry.isIntersecting && entry.boundingClientRect.top < 0));
    observer.observe(node);
    return { destroy: () => observer.disconnect() };
  }
</script>

{#snippet progress(r: Resume)}
  <span class="meter"><span style:transform="scaleX({partOf(r)})"></span></span>
{/snippet}

{#if display.narrow}
  <div use:watch>
    <Band label="Continue reading" inset={14}>
      <div class="hold" bind:clientWidth={room}>
        <div class="reel" class:one={list.length === 1} bind:this={reel} onscroll={swiped} style:--pitch="{pitch}px">
          {#each slides as { r, w }, i (r.mangaId)}
            <div class="leaf">
              <span class="solid" data-book style:width="{w}px"><Book title={r.title} src={r.cover} wide={w} high={HIGH} turn={i ? 0 : -90} /></span>
              {#if i === now}
                <a class="over" href="#/title/{r.mangaId}" aria-label="{r.title}: its chapters"></a>
              {:else}
                <button class="over side" aria-label="Show {r.title}" onclick={() => show(i)}></button>
              {/if}
              <div class="words" data-words inert={i !== now}>
                <h2 class="display">{r.title}</h2>
                <p>{r.chapterName}{r.pageCount ? `, page ${r.page + 1} of ${r.pageCount}` : ''}</p>
                {#if r.pageCount}{@render progress(r)}{/if}
                <a class="btn" href="#/read/{r.chapterId}">Resume<Icon name="arrow" size={18} stroke={3} /></a>
              </div>
            </div>
          {/each}
        </div>
      </div>
    </Band>
  </div>

  <!-- Further down the shelf, near the thumb. -->
  <div class="low-band on-band" class:on={low} inert={!low}>
    <span class="tiny" aria-hidden="true"><Cover src={current.cover} title={current.title} /></span>
    <div class="line">
      <strong>{current.chapterName}</strong>
      {#if current.pageCount}{@render progress(current)}{/if}
    </div>
    <a class="btn" href="#/read/{current.chapterId}" aria-label="Resume {current.title}">Resume<Icon name="arrow" size={18} stroke={3} /></a>
  </div>
{:else}
  <Band label="Continue reading" turn={front.mangaId} inset={34}>
    <div class="stage" bind:clientWidth={room} style:height="{STAGE + 1}px">
      {#if room}
        {#each books as { r, w, h, x } (r.mangaId)}
          {@const on = r === front}
          {@const big = STAGE / h}
          <div
            class="solid stood"
            class:on
            class:was={r.mangaId === before}
            style:width="{w}px"
            style:height="{h}px"
            style:transform={on ? `translate(${(-w * big).toFixed(1)}px, 14px) scale(${big.toFixed(3)})` : `translate(${x}px, 0)`}
          >
            <Book title={r.title} src={r.cover} wide={w} high={h} turn={on ? -90 : 0} glide={moves() ? `transform 0.42s ${GLIDE}` : ''} />
            {#if on}
              <a class="over face" href="#/title/{r.mangaId}" aria-label="{r.title}: its chapters" style:width="{(h * 2) / 3}px"></a>
            {:else}
              <button class="over" aria-label="Go on with {r.title}" title={r.title} onclick={(e) => bring(e, r)}></button>
            {/if}
          </div>
        {/each}
      {/if}
      {#key front.mangaId}
        <div class="words" class:later={before !== null} style:width="{wide}px">
          <h2 class="display" class:long={front.title.length > 22}>{front.title}</h2>
          <p>{front.chapterName}</p>
          {#if front.pageCount}
            <div class="progress">
              {@render progress(front)}
              <span>page {front.page + 1} of {front.pageCount}</span>
            </div>
          {/if}
          <div class="acts">
            <a class="btn big" href="#/read/{front.chapterId}" bind:this={go}>Resume<Icon name="arrow" size={18} stroke={3} /></a>
            <a class="more-of" href="#/title/{front.mangaId}">Chapters</a>
          </div>
        </div>
      {/key}
    </div>
  </Band>
{/if}

<style>
  .solid {
    position: absolute;
    left: 0;
    display: block;
    transform-origin: 0 100%;
  }

  .over {
    position: absolute;
    inset: 0;
    z-index: 1;
    padding: 0;
    border: 0;
    background: none;
  }

  /* ---------- a wide screen ---------- */

  .stage {
    position: relative;
  }

  .stood {
    bottom: 14px;
  }

  .stood.was {
    z-index: 1;
  }

  .stood.on {
    z-index: 2;
  }

  .face {
    right: auto;
    left: 100%;
  }

  .stage .words {
    position: absolute;
    top: 34px;
    bottom: 34px;
    left: 238px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    justify-content: center;
    gap: 11px;
    pointer-events: none;
  }

  .stage .words > * {
    pointer-events: auto;
  }

  h2 {
    display: -webkit-box;
    /* What hangs under the last line, a "p" or a "g", is inside the box too. */
    padding-bottom: 0.14em;
    margin-bottom: -0.14em;
    overflow: hidden;
    font-size: clamp(26px, 3.3vw, 42px);
    line-height: 1.16;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  p {
    font-size: 17px;
    font-weight: 700;
  }

  .progress {
    display: flex;
    align-items: center;
    gap: 12px;
    width: min(400px, 100%);
    font-size: 14px;
    font-weight: 700;
  }

  .progress .meter {
    flex: 1;
    height: 9px;
  }

  .acts {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 5px;
  }

  .more-of {
    display: inline-flex;
    align-items: center;
    min-height: 48px;
    padding: 0 14px;
    font-size: 15px;
    font-weight: 900;
    text-decoration: underline;
    text-underline-offset: 4px;
  }

  /* ---------- a phone ---------- */

  .hold {
    height: 183px;
  }

  .reel {
    display: flex;
    height: 100%;
    margin: 0 calc(-1 * var(--gutter));
    padding-left: var(--gutter);
    overflow: auto hidden;
    scroll-snap-type: x mandatory;
    scroll-padding-left: var(--gutter);
    scrollbar-width: none;
  }

  .leaf {
    position: relative;
    flex: none;
    width: var(--pitch);
    scroll-snap-align: start;
  }

  /* So the last one can come to the front too. */
  .leaf:last-child {
    margin-right: 40px;
  }

  .one .leaf {
    margin-right: 0;
  }

  .leaf .over {
    right: auto;
    width: 122px;
  }

  .leaf .side {
    width: 60px;
  }

  .leaf .words {
    position: absolute;
    top: 14px;
    right: 8px;
    bottom: 14px;
    left: 136px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 7px;
  }

  /* Two lines of it, and the button still stands clear of the band's edge. */
  .stage .long {
    font-size: clamp(24px, 2.7vw, 34px);
  }

  .leaf h2 {
    font-size: 18px;
  }

  .leaf p {
    display: -webkit-box;
    overflow: hidden;
    font-size: 14px;
    line-height: 1.25;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .leaf .meter {
    height: 7px;
  }

  .leaf .btn {
    margin-top: 2px;
    font-weight: 900;
  }

  .low-band {
    position: fixed;
    right: 0;
    bottom: calc(var(--tabs) - 1px);
    left: 0;
    z-index: 5;
    display: flex;
    visibility: hidden;
    align-items: center;
    gap: 12px;
    height: 64px;
    padding: 0 calc(10px + var(--safe-right)) 0 calc(14px + var(--safe-left));
    border-top: 2px solid var(--edge);
    background: var(--spot);
    transform: translateY(110%);
  }

  .low-band.on {
    visibility: visible;
    transform: none;
  }

  /* It stands on the tabs, and is taller than the band. */
  .tiny {
    flex: none;
    align-self: flex-end;
    width: 50px;
  }

  .tiny :global(.glyph) {
    font-size: 24px;
  }

  .line {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .line strong {
    overflow: hidden;
    font-size: 15px;
    font-weight: 900;
    line-height: 1.3;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .line .meter {
    height: 6px;
  }

  .low-band .btn {
    font-weight: 900;
  }

  @media (prefers-reduced-motion: no-preference) {
    .stood {
      transition: transform 0.42s var(--glide);
    }

    .later {
      animation: appear 0.18s linear 0.16s backwards;
    }

    .low-band {
      transition:
        transform 0.24s var(--glide),
        visibility 0s linear 0.24s;
    }

    .low-band.on {
      transition-delay: 0s;
    }
  }

  @media (hover: hover) and (prefers-reduced-motion: no-preference) {
    :global(:root:not([data-still='on'])) .stood:not(.on):hover {
      translate: 0 -10px;
    }

    .stood {
      transition:
        transform 0.42s var(--glide),
        translate 0.16s var(--glide);
    }
  }
</style>
