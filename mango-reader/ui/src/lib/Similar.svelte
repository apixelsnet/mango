<script lang="ts">
  import { fail } from './undoing.svelte';
  // "More like this" on a title's page. Nothing is asked for until it is opened: the library
  // answers from Mango, and the title's source is searched by its own filters.
  import { get, message, send, type Card, type FilterChange, type Library, type LibraryItem, type Listing, type SourceFilter, type Title } from './api';
  import Icon from './Icon.svelte';
  import Notice from './Notice.svelte';
  import { alike, changesFor, genrePlaces, makerChange, plain, telling } from './similar';
  import TitleCard from './TitleCard.svelte';

  let { title }: { title: Title } = $props();

  type Row = { name: string; cards: Card[] };

  const MOST = 6;
  /** The genres a source is asked for at once; fewer when that finds too little. */
  const GENRES_AT_ONCE = 3;

  let open = $state(false);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let own = $state<LibraryItem[]>([]);
  let rows = $state<Row[]>([]);

  const online = $derived(title.sourceId !== '0' && title.sourceName !== null);

  async function search(changes: FilterChange[]): Promise<Card[]> {
    const found = await get<Listing>(`/sources/${title.sourceId}/search?page=1&q=&filters=${encodeURIComponent(JSON.stringify(changes))}`);
    const name = plain(title.title);
    return found.items.filter((card) => card.id !== title.id && plain(card.title) !== name);
  }

  async function load() {
    open = loading = true;
    error = null;
    rows = [];
    try {
      const library = (await get<Library>('/library')).items;
      own = alike(title, library, MOST);
      if (online) {
        const { filters } = await get<{ filters: SourceFilter[] }>(`/sources/${title.sourceId}/filters`);
        const maker = title.author?.split(',')[0].trim() || title.artist?.split(',')[0].trim();
        const byMaker = maker ? makerChange(filters, maker) : null;
        if (byMaker) {
          const cards = await search(byMaker);
          if (cards.length) rows.push({ name: `By ${maker}`, cards: cards.slice(0, MOST) });
        }
        const places = genrePlaces(filters, telling(title, library));
        for (let n = Math.min(GENRES_AT_ONCE, places.length); n > 0; n--) {
          const cards = await search(changesFor(places.slice(0, n)));
          if (cards.length < 3 && n > 1) continue;
          const seen = new Set(rows.flatMap((row) => row.cards.map((card) => card.id)));
          const fresh = cards.filter((card) => !seen.has(card.id)).slice(0, MOST);
          if (fresh.length) rows.push({ name: places.slice(0, n).map((place) => place.genre).join(', '), cards: fresh });
          break;
        }
      }
    } catch (e) {
      error = message(e);
    }
    loading = false;
  }

  async function toggle(card: Card) {
    card.inLibrary = !card.inLibrary;
    await send('PUT', `/manga/${card.id}/library`, { inLibrary: card.inLibrary }).catch((e) => {
      card.inLibrary = !card.inLibrary;
      fail(e);
    });
  }
</script>

{#if title.genres.length || title.author || title.artist}
  {#if !open}
    <button class="btn show" onclick={load}><Icon name="search" size={18} />More like this</button>
  {:else}
    <section class="similar" aria-label="More like this">
      <h2 class="display caps">More like this</h2>
      {#if own.length}
        <h3>In your library</h3>
        <div class="grid">
          {#each own as item (item.id)}<TitleCard id={item.id} title={item.title} cover={item.cover} unread={item.unread} />{/each}
        </div>
      {/if}
      {#each rows as row (row.name)}
        <h3>{row.name} <span class="tag">{title.sourceName}</span></h3>
        <div class="grid">
          {#each row.cards as card (card.id)}<TitleCard {...card} onLibrary={() => toggle(card)} />{/each}
        </div>
      {/each}
      <Notice {loading} {error} retry={load} />
      {#if !loading && !error && !own.length && !rows.length}<Notice>Nothing like it was found.</Notice>{/if}
    </section>
  {/if}
{/if}

<style>
  .show {
    align-self: flex-start;
  }

  .similar {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  h2 {
    padding-bottom: 10px;
    border-bottom: 3px solid var(--ink);
    font-size: 20px;
  }

  h3 {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    font-size: 15px;
  }

  .grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
</style>
