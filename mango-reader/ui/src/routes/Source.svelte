<script lang="ts">
  import { name } from '../lib/named.svelte';
  import { get, message, send, type Card, type FilterChange, type Listing, type Source } from '../lib/api';
  import { onDestroy } from 'svelte';
  import Icon from '../lib/Icon.svelte';
  import { keep, recall } from '../lib/keep';
  import Notice from '../lib/Notice.svelte';
  import { pref, setPref } from '../lib/prefs.svelte';
  import { route } from '../lib/router.svelte';
  import SourceFilters from '../lib/SourceFilters.svelte';
  import TitleCard from '../lib/TitleCard.svelte';
  import { langName, whenVisible } from '../lib/util';

  type Tab = 'popular' | 'latest' | 'search';
  type Kept = { id: string; tab: Tab; typed: string; query: string; changes: FilterChange[]; items: Card[]; page: number; more: boolean };

  let { id }: { id: string } = $props();

  /** Come back to, the list is as it was left: the same search, as many pages down. Opened anew, it starts over. */
  function before(): Kept | null {
    const was = route.returned ? recall<Kept>('source') : null;
    return was?.id === id ? was : null;
  }
  const kept = before();

  let source = $state<Source | null>(null);
  $effect(() => name(source?.name));
  let tab = $state<Tab>(kept?.tab ?? 'popular');
  let typed = $state(kept?.typed ?? '');
  let query = $state(kept?.query ?? '');
  // The source's filters that are set to something else, as the last search sent them.
  let changes = $state<FilterChange[]>(kept?.changes ?? []);
  // The filters are asked for when they are first opened, and kept while the page stays.
  let filtering = $state(false);
  let filtersSeen = $state(false);
  let items = $state<Card[]>(kept?.items ?? []);
  let page = kept?.page ?? 0;
  let more = $state(kept?.more ?? false);
  let loading = $state(false);
  let error = $state<string | null>(null);
  // Answers to a list the user has already left are dropped.
  let current = 0;

  async function load(fresh: boolean) {
    if (fresh) {
      items = [];
      page = 0;
      more = false;
    }
    const mine = ++current;
    loading = true;
    error = null;
    try {
      const narrowed = changes.length ? `&filters=${encodeURIComponent(JSON.stringify(changes))}` : '';
      const search = tab === 'search' ? `&q=${encodeURIComponent(query)}${narrowed}` : '';
      const list = await get<Listing>(`/sources/${id}/${tab}?page=${page + 1}${search}`);
      if (mine !== current) return;
      const seen = new Set(items.map((card) => card.id));
      items.push(...list.items.filter((card) => !seen.has(card.id)));
      page += 1;
      more = list.hasNextPage;
    } catch (e) {
      if (mine !== current) return;
      error = message(e);
    }
    loading = false;
  }

  function open(next: Tab) {
    tab = next;
    load(true);
  }

  function search(event: SubmitEvent) {
    event.preventDefault();
    query = typed.trim();
    if (query || changes.length) open('search');
  }

  /** A search by the filters, with the words typed if there are any. */
  function narrow(next: FilterChange[]) {
    changes = next;
    query = typed.trim();
    open(query || changes.length ? 'search' : 'popular');
  }

  // ---------- searches kept under a name ----------

  /** The words and filters of a search. Kept for each source by itself, with the account's settings. */
  type Saved = { name: string; query: string; changes: FilterChange[] };

  const key = $derived(`searches.${id}`);
  const saved = $derived(pref<Saved[]>(key, []));
  let naming = $state(false);
  let newName = $state('');
  /** The kept search on show, if it is one. */
  const shownAs = $derived(
    tab === 'search' ? (saved.find((one) => one.query === query && JSON.stringify(one.changes) === JSON.stringify(changes))?.name ?? null) : null,
  );

  function saveSearch(event: SubmitEvent) {
    event.preventDefault();
    const name = newName.trim();
    if (!name) return;
    const one: Saved = { name, query, changes: $state.snapshot(changes) as FilterChange[] };
    setPref(key, [...saved.filter((other) => other.name !== name), one]).catch((e) => (error = message(e)));
    naming = false;
  }

  function openSaved(one: Saved) {
    typed = query = one.query;
    changes = $state.snapshot(one.changes) as FilterChange[];
    naming = false;
    open('search');
  }

  function forgetSaved(name: string) {
    const rest = saved.filter((one) => one.name !== name);
    setPref(key, rest.length ? rest : null).catch((e) => (error = message(e)));
  }

  function toggleFilters() {
    filtering = !filtering;
    filtersSeen = true;
  }

  async function toggle(card: Card) {
    card.inLibrary = !card.inLibrary;
    try {
      await send('PUT', `/manga/${card.id}/library`, { inLibrary: card.inLibrary });
    } catch (e) {
      card.inLibrary = !card.inLibrary;
      error = message(e);
    }
  }

  get<{ sources: Source[] }>('/sources')
    .then((all) => (source = all.sources.find((s) => s.id === id) ?? null))
    .catch(() => {});
  if (!kept) load(true);
  onDestroy(() => keep('source', $state.snapshot({ id, tab, typed, query, changes, items, page, more })));
</script>

<div class="page">
  <div class="page-head">
    <div>
      <a class="crumb" href="#/browse"><Icon name="back" size={16} stroke={3} />Browse</a>
      <h1 class="display">{source?.name ?? 'Source'}</h1>
      {#if source}<span class="tag">{langName(source.lang)}</span>{/if}
    </div>
    <form class="field" role="search" onsubmit={search}>
      <Icon name="search" size={18} stroke={3} />
      <input type="search" bind:value={typed} placeholder="Search this source" aria-label="Search this source" />
    </form>
  </div>

  <div class="section-head">
    <div class="tools slide" role="group" aria-label="List">
      <button class="btn pill" aria-pressed={tab === 'popular'} onclick={() => open('popular')}>Popular</button>
      {#if source?.supportsLatest}
        <button class="btn pill" aria-pressed={tab === 'latest'} onclick={() => open('latest')}>Latest</button>
      {/if}
      {#if tab === 'search'}
        <button class="btn pill" aria-pressed="true" onclick={() => open('search')}>{query ? `“${query}”` : 'Filtered'}</button>
      {/if}
    </div>
    <div class="tools">
      {#if id !== '0'}
        <button class="btn" aria-expanded={filtering} onclick={toggleFilters}>
          <Icon name="filter" size={18} />Filter{tab === 'search' && changes.length ? ' on' : ''}
        </button>
      {/if}
      <button class="btn icon" aria-label="Load this list again" onclick={() => load(true)}><Icon name="refresh" /></button>
    </div>
  </div>

  {#if filtersSeen}
    <div hidden={!filtering}><SourceFilters {id} set={changes} onapply={narrow} /></div>
  {/if}

  {#if saved.length || tab === 'search'}
    <div class="tools" role="group" aria-label="Saved searches">
      {#each saved as one (one.name)}
        <span class="chip">
          <button class="btn pill" aria-pressed={shownAs === one.name} onclick={() => openSaved(one)}>{one.name}</button>
          <button class="btn icon" aria-label="Forget the saved search {one.name}" onclick={() => forgetSaved(one.name)}><Icon name="close" size={14} /></button>
        </span>
      {/each}
      {#if naming}
        <form class="naming" onsubmit={saveSearch}>
          <label class="field">
            <span class="sr">Name for this search</span>
            <!-- svelte-ignore a11y_autofocus -->
            <input type="text" bind:value={newName} placeholder="Name, e.g. Finished romance" maxlength="40" autofocus />
          </label>
          <button class="btn ink" disabled={!newName.trim()}>Save</button>
          <button type="button" class="btn icon" aria-label="Don't save" onclick={() => (naming = false)}><Icon name="close" /></button>
        </form>
      {:else if tab === 'search' && !shownAs}
        <button class="btn" onclick={() => ((newName = query), (naming = true))}><Icon name="bookmark" size={18} />Save this search</button>
      {/if}
    </div>
  {/if}

  <div class="grid">
    {#each items as card (card.id)}
      <TitleCard {...card} onLibrary={() => toggle(card)} />
    {/each}
  </div>

  <Notice {loading} {error} retry={() => load(items.length === 0)} />
  {#if !loading && !error && items.length === 0}
    <Notice>Nothing here.</Notice>
  {/if}
  {#if more && !loading && !error}
    <div class="more" use:whenVisible={() => more && !loading && load(false)}>
      <button class="btn" onclick={() => load(false)}>Load more</button>
    </div>
  {/if}
</div>

<style>
  .page-head > div {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
  }

  .page-head h1 {
    font-size: clamp(30px, 6vw, 52px);
    overflow-wrap: anywhere;
  }

  .crumb {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 32px;
    font-size: 13px;
    font-weight: 900;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  form[role='search'] {
    flex: 0 1 340px;
  }

  .chip {
    display: inline-flex;
    gap: 4px;
  }

  .naming {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .more {
    display: flex;
    justify-content: center;
  }
</style>
