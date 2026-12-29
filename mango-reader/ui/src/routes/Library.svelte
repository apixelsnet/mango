<script lang="ts">
  import { flushSync, untrack } from 'svelte';
  import Sure from '../lib/Sure.svelte';
  import { fail, offer, tell } from '../lib/undoing.svelte';
  import { get, message, send, type Category, type Library, type LibraryItem } from '../lib/api';
  import Cover from '../lib/Cover.svelte';
  import { display } from '../lib/display.svelte';
  import Icon from '../lib/Icon.svelte';
  import { keep, recall } from '../lib/keep';
  import Notice from '../lib/Notice.svelte';
  import Categories from '../lib/obi/Categories.svelte';
  import Flight, { MOST, type Move, type Seen } from '../lib/obi/Flight.svelte';
  import { moves } from '../lib/obi/moving';
  import Reading from '../lib/obi/Reading.svelte';
  import Spines from '../lib/obi/Spines.svelte';
  import { says } from '../lib/problems';
  import { pref, prefs, setPref } from '../lib/prefs.svelte';
  import { shortOf } from '../lib/queue';
  import { go, ownScroll, route } from '../lib/router.svelte';
  import { banded } from '../lib/theme.svelte';
  import TitleCard from '../lib/TitleCard.svelte';
  import { readAt, takesFocus } from '../lib/util';
  import { startTour, tour } from '../lib/guide.svelte';

  type Sort = 'lastRead' | 'latest' | 'unread' | 'title' | 'added' | 'rating';
  // `source` is a source's name; '' is every source.
  type View = {
    /** Spines stand only in Obi; Classic shows covers instead. */
    layout: 'grid' | 'spines' | 'list';
    sort: Sort;
    down: boolean;
    unread: boolean;
    downloaded: boolean;
    completed: boolean;
    /** Only titles with a chapter out in the last seven days. */
    recent: boolean;
    /** Only titles that cannot be checked for new chapters. */
    problem: boolean;
    source: string;
  };
  /** A view kept under a name: its filters, order, search and category, kept with the account. */
  type Saved = { name: string; view: Omit<View, 'layout'>; text: string; category: number | null };
  const WEEK = 7 * 86_400;

  const SORTS: [Sort, string][] = [
    ['lastRead', 'Last read'],
    ['latest', 'Last updated'],
    ['unread', 'Unread count'],
    ['title', 'Title'],
    ['added', 'Date added'],
    ['rating', 'My rating'],
  ];
  const KEYS: Record<Sort, (item: LibraryItem) => number | string> = {
    lastRead: (item) => item.lastReadAt,
    latest: (item) => item.latestAt,
    unread: (item) => item.unread,
    title: (item) => item.title.toLowerCase(),
    added: (item) => item.addedAt,
    rating: (item) => item.rating ?? 0,
  };
  const DEFAULT: View = { layout: 'grid', sort: 'lastRead', down: true, unread: false, downloaded: false, completed: false, recent: false, problem: false, source: '' };
  /** What a title is called when its extension is not installed, in the source filter. */
  const NO_SOURCE = 'Not installed';

  // What was here last time shows at once; the library is then asked for again.
  const kept = recall<Library>('library');
  let data = $state<Library | null>(kept);
  let loading = $state(!kept);
  let error = $state<string | null>(null);
  // Where the shelf was left, held for as long as the page lives: coming back from a title
  // finds the same category, search and page, and the router then puts the scroll back.
  // A title page's author and genre links open the library searched for them, from the top.
  type Place = { category: number | null; text: string; page: number };
  const asked = route.query.get('q');
  const left = asked === null ? recall<Place>('library.place') : null;
  // null is "All".
  let category = $state<number | null>(left?.category ?? null);
  let text = $state(asked ?? left?.text ?? '');
  let picking = $state(false);
  let picked = $state<Record<number, boolean>>({});
  let filters = $state(false);
  // In Obi on a phone the search waits behind its button, and stays while it holds words.
  let seeking = $state(false);
  // With the library a page at a time, the page on show, from 0.
  let page = $state(left?.page ?? 0);

  $effect(() => keep('library.place', { category, text, page } satisfies Place));

  // The title opened from the shelf: its place in the list and how far down the screen its card
  // was. Cards off screen are not laid out until they come near (lib/TitleCard.svelte), so on the
  // way back the rows above are only guessed at and the scroll the router keeps lands rows away.
  // The card is put back where it was instead, once, and only on the way back.
  type Spot = { id: number; at: number; top: number };
  const spot = route.returned ? recall<Spot>('library.spot') : null;
  keep('library.spot', null);
  let shelf = $state<HTMLElement>();

  // A new account lands here with an empty library: the tour starts by itself, once.
  // An account that has titles already found its way, and is not shown it unasked.
  $effect(() => {
    if (data && data.items.length === 0 && prefs.ready && !tour.open && !pref('tour.done', false)) startTour();
  });

  const view = $derived<View>({ ...DEFAULT, ...pref<Partial<View>>('library.view', {}) });

  /** The categories in their tree: each one after the one it sits inside, with how deep it is. */
  const tree = $derived.by(() => {
    const all = data?.categories ?? [];
    const out: { category: Category; depth: number }[] = [];
    const known = new Set(all.map((c) => c.id));
    const place = (parent: number | null, depth: number) => {
      for (const category of all.filter((c) => (c.parent !== null && known.has(c.parent) ? c.parent : null) === parent)) {
        if (out.some((entry) => entry.category.id === category.id)) continue;
        out.push({ category, depth });
        place(category.id, depth + 1);
      }
    };
    place(null, 0);
    return out;
  });

  /** A category and every category inside it, however deep: showing one shows what is inside. */
  const within = $derived.by(() => {
    if (category === null) return null;
    const ids = new Set([category]);
    for (let grown = true; grown; ) {
      grown = false;
      for (const c of data?.categories ?? []) {
        if (c.parent !== null && ids.has(c.parent) && !ids.has(c.id)) {
          ids.add(c.id);
          grown = true;
        }
      }
    }
    return ids;
  });

  /** The sources the library's titles come from, by name, for the source filter. */
  const sources = $derived([...new Set((data?.items ?? []).map((item) => item.sourceName ?? NO_SOURCE))].sort((a, b) => a.localeCompare(b)));
  // A source picked once and since gone from the library filters nothing.
  const source = $derived(sources.includes(view.source) ? view.source : '');

  /** The search finds a title by its name, who made it, or a genre. */
  const matches = (item: LibraryItem, needle: string) =>
    [item.title, item.author, item.artist, item.genre].some((field) => field?.toLowerCase().includes(needle));

  // Counted from when the library was last fetched, so the list does not shift while it is open.
  const weekAgo = $derived(data ? Math.floor(Date.now() / 1000) - WEEK : 0);

  const shown = $derived.by(() => {
    if (!data) return [];
    const needle = text.trim().toLowerCase();
    const list = data.items.filter(
      (item) =>
        (within === null || item.categories.some((id) => within.has(id))) &&
        (!needle || matches(item, needle)) &&
        (!source || (item.sourceName ?? NO_SOURCE) === source) &&
        (!view.unread || item.unread > 0) &&
        (!view.downloaded || item.downloaded > 0) &&
        (!view.completed || item.status === 2 || item.status === 4) &&
        (!view.recent || item.latestAt >= weekAgo) &&
        (!view.problem || !!item.problem),
    );
    const key = KEYS[view.sort];
    const turn = view.down ? -1 : 1;
    return list.sort((a, b) => {
      const [x, y] = [key(a), key(b)];
      return x === y ? a.title.localeCompare(b.title) : (x < y ? -1 : 1) * turn;
    });
  });
  // Only what is shown: a title picked, then hidden by narrowing the list, is left alone, as on the title page.
  const chosen = $derived(shown.filter((item) => picked[item.id]).map((item) => item.id));
  const filtering = $derived(view.unread || view.downloaded || view.completed || view.recent || view.problem || !!source);
  const size = $derived(display.value.pages);
  const pages = $derived(size ? Math.max(1, Math.ceil(shown.length / size)) : 1);
  const onPage = $derived(size ? shown.slice(Math.min(page, pages - 1) * size, (Math.min(page, pages - 1) + 1) * size) : shown);

  // Narrowing the list starts it from its first page; opening the screen keeps the page it was left on.
  let opened = false;
  $effect(() => {
    void [category, text, view];
    if (opened) page = 0;
    opened = true;
  });

  // A title read meanwhile may have moved in the list ("Last read"): then the router's scroll stays.
  $effect(() => {
    if (!spot || !shelf || untrack(() => onPage.findIndex((item) => item.id === spot.id)) !== spot.at) return;
    ownScroll();
    return putBack(shelf, spot);
  });

  /** Scrolls until the card is where it was, as the cards around it are laid out; a touch, the wheel or a key stops it. */
  function putBack(shelf: HTMLElement, spot: Spot) {
    let frame = 0;
    let still = 0;
    const until = performance.now() + 1500;
    const stop = () => cancelAnimationFrame(frame);
    const step = () => {
      const card = shelf.querySelector(`a[href="#/title/${spot.id}"]`);
      if (!card) return;
      const off = card.getBoundingClientRect().top - spot.top;
      if (Math.abs(off) > 1) {
        scrollBy(0, off);
        still = 0;
      } else still++;
      if (still < 3 && performance.now() < until) frame = requestAnimationFrame(step);
    };
    step();
    const kinds = ['touchstart', 'wheel', 'keydown'];
    for (const kind of kinds) addEventListener(kind, stop, { passive: true });
    return () => {
      stop();
      for (const kind of kinds) removeEventListener(kind, stop);
    };
  }

  /** Notes the title opened from the shelf, for the way back. */
  function leaving(event: MouseEvent) {
    if (picking || event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    const link = (event.target as Element).closest('a[href^="#/title/"]');
    const id = Number(link?.getAttribute('href')?.slice('#/title/'.length));
    const at = onPage.findIndex((item) => item.id === id);
    if (link && at >= 0) keep('library.spot', { id, at, top: link.getBoundingClientRect().top } satisfies Spot);
  }

  function turn(to: number) {
    page = Math.max(0, Math.min(pages - 1, to));
    scrollTo({ top: 0 });
  }

  async function load() {
    error = null;
    try {
      const fresh = await get<Library>('/library');
      keep('library', fresh);
      data = fresh;
      if (category !== null && !data.categories.some((c) => c.id === category)) category = null;
    } catch (e) {
      error = message(e);
    }
    loading = false;
  }
  load();

  function setView(patch: Partial<View>) {
    setPref('library.view', { ...view, ...patch }).catch(fail);
  }

  // ---------- views kept under a name ----------

  const saved = $derived(pref<Saved[]>('library.saved', []));
  let naming = $state(false);
  let newName = $state('');
  /** The kept view the shelf shows now, if it is one. */
  const current = $derived(
    saved.find(
      (one) =>
        one.text === text &&
        one.category === category &&
        (Object.keys(one.view) as (keyof Saved['view'])[]).every((key) => one.view[key] === view[key]),
    )?.name ?? null,
  );

  function saveView(event: SubmitEvent) {
    event.preventDefault();
    const name = newName.trim();
    if (!name) return;
    const { layout: _layout, ...rest } = view;
    const one: Saved = { name, view: rest, text, category };
    setPref('library.saved', [...saved.filter((other) => other.name !== name), one]).catch(fail);
    naming = false;
    newName = '';
  }

  function openSaved(one: Saved) {
    setView({ ...DEFAULT, ...one.view, layout: view.layout });
    text = one.text;
    category = one.category !== null && data?.categories.some((c) => c.id === one.category) ? one.category : null;
    page = 0;
  }

  function forgetSaved(name: string) {
    setPref('library.saved', saved.filter((one) => one.name !== name)).catch(fail);
  }

  // ---------- covers to spines and back ----------

  let flight = $state<{ moves: Move[]; faces: boolean } | null>(null);

  /** Where the books of a view are seen: by their cover, or by their back. */
  function seen(box: HTMLElement, spines: boolean): Map<number, Seen> {
    const zoom = box.getBoundingClientRect().width / box.offsetWidth || 1;
    const all = new Map<number, Seen>();
    for (const item of onPage) {
      const node = box.querySelector(spines ? `[data-book="${item.id}"]` : `a[href="#/title/${item.id}"] > .cover`);
      if (!node) continue;
      const at = node.getBoundingClientRect();
      all.set(item.id, { x: at.left / zoom, y: at.top / zoom, w: at.width / zoom, h: at.height / zoom });
    }
    return all;
  }

  /** Between covers and spines, the books on the screen turn to their other side. */
  function setLayout(layout: View['layout']) {
    const old = view.layout;
    if (layout === old) return;
    if (!shelf || flight || !moves() || layout === 'list' || old === 'list' || !shown.length) return setView({ layout });
    const from = seen(shelf, old === 'spines');
    flushSync(() => setView({ layout }));
    const to = seen(shelf, layout === 'spines');
    const high = innerHeight / display.value.size;
    const near = (at?: Seen) => !!at && at.y + at.h > 0 && at.y < high;
    const books = onPage.filter((item) => (near(from.get(item.id)) || near(to.get(item.id))) && from.has(item.id) && to.has(item.id)).slice(0, MOST);
    flight = { moves: books.map((item) => ({ item, from: from.get(item.id)!, to: to.get(item.id)! })), faces: layout === 'grid' };
  }

  function setSort(sort: Sort) {
    // Names read best from A; everything else from the newest or the most.
    setView({ sort, down: sort !== 'title' });
  }

  function stopPicking() {
    picking = false;
    picked = {};
  }

  async function act(body: Record<string, unknown>) {
    const count = chosen.length;
    try {
      const answer = await send<{ waiting?: number; fits?: number | null }>('POST', '/library/bulk', { ids: chosen, ...body });
      stopPicking();
      if (body.action === 'download') tell(`Unread chapters of ${many(count, 'title')} queued for download. ${shortOf(answer.waiting ?? 0, answer.fits)}`.trim());
      else if (body.action === 'categories') tell(`${many(count, 'title')} put in the category.`);
      await load();
    } catch (e) {
      fail(e);
    }
  }

  const many = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;

  /**
   * Taking titles out and marking them read or unread are held back for Undo (lib/undoing.svelte.ts):
   * the shelf shows the change at once and Mango is told a few seconds later.
   */
  function hold(action: 'remove' | 'read' | 'unread') {
    if (!data || !chosen.length) return;
    const ids = chosen;
    const before = $state.snapshot(data);
    if (action === 'remove') data.items = data.items.filter((item) => !ids.includes(item.id));
    else for (const item of data.items) if (ids.includes(item.id)) item.unread = action === 'read' ? 0 : item.total;
    stopPicking();
    const text = { remove: 'taken out of the library', read: 'marked read', unread: 'marked unread' }[action];
    offer(`${many(ids.length, 'title')} ${text}.`, {
      undo: () => (data = before),
      commit: () => send('POST', '/library/bulk', { ids, action }),
      then: load,
      failed: load,
    });
  }

  /** While picking, a click on a title selects it instead of opening it. */
  function pick(event: MouseEvent, id: number) {
    if (!picking) return;
    event.preventDefault();
    event.stopPropagation();
    picked[id] = !picked[id];
  }
</script>

{#snippet finding()}
  <label class="field find">
    <span class="sr">Search the library</span>
    <Icon name="search" size={18} />
    <input type="search" bind:value={text} placeholder="Search the library" use:takesFocus={seeking && !text} />
  </label>
{/snippet}

{#snippet ordering()}
  <label class="sorter">
    <span class="sr">Sort by</span>
    <select class="btn" value={view.sort} onchange={(e) => setSort(e.currentTarget.value as Sort)}>
      {#each SORTS as [value, label] (value)}<option {value}>{label}</option>{/each}
    </select>
  </label>
  <button class="btn icon" aria-label={view.down ? 'Sorted downwards. Sort upwards' : 'Sorted upwards. Sort downwards'} onclick={() => setView({ down: !view.down })}>
    <span class="way" class:up={!view.down}><Icon name="fall" size={18} /></span>
  </button>
{/snippet}

{#snippet layouts()}
  <button class="btn icon" aria-label="Grid view" title="Covers" aria-pressed={view.layout === 'grid'} onclick={() => setLayout('grid')}><Icon name="grid" size={18} /></button>
  <button class="btn icon" aria-label="Spine view" title="Spines" aria-pressed={view.layout === 'spines'} onclick={() => setLayout('spines')}><Icon name="spines" size={18} /></button>
  <button class="btn icon" aria-label="List view" title="List" aria-pressed={view.layout === 'list'} onclick={() => setLayout('list')}><Icon name="list" size={18} /></button>
{/snippet}

{#snippet selecting()}
  <button class="btn" aria-pressed={picking} onclick={() => (picking ? stopPicking() : (picking = true))}>Select</button>
{/snippet}

<div class="page" class:obi={banded()} class:narrow={display.narrow}>
  {#if banded()}
    <div class="page-head">
      <h1 class="display">Library</h1>
      {#if display.narrow && data?.items.length}
        <button class="btn icon seek" aria-label="Search the library" aria-expanded={seeking || !!text} onclick={() => (seeking = !seeking)}><Icon name="search" size={22} /></button>
      {/if}
      {#if data?.categories.length && !display.narrow}
        <Categories {tree} items={data.items} current={category} onpick={(id) => (category = id)} />
      {/if}
    </div>
    {#if data?.categories.length && display.narrow}
      <div class="stuck"><Categories {tree} items={data.items} current={category} onpick={(id) => (category = id)} /></div>
    {/if}
  {:else}
    <div class="page-head">
      <div class="heading">
        <h1 class="display caps">Library</h1>
        {#if data}
          <strong>{data.items.length} {data.items.length === 1 ? 'title' : 'titles'} · {data.categories.length} {data.categories.length === 1 ? 'category' : 'categories'}</strong>
        {/if}
        <a class="btn" href="#/stats">Stats</a>
      </div>
      {#if data?.categories.length}
        <div class="tools slide" role="group" aria-label="Category">
          <button class="btn pill" aria-pressed={category === null} onclick={() => (category = null)}>All</button>
          {#each tree as { category: c, depth } (c.id)}
            <button class="btn pill" aria-pressed={category === c.id} onclick={() => (category = c.id)}>{'› '.repeat(depth)}{c.name}</button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}

  <Notice {loading} {error} retry={load} />

  {#if data}
    {#if !pref('library.resume', true)}
      <!-- Switched off in Settings › Library. -->
    {:else if data.resume && banded()}
      <Reading list={[data.resume, ...(data.open ?? [])]} items={data.items} />
    {:else if data.resume}
      {@const r = data.resume}
      <section class="panel resume" aria-label="Continue reading">
        <span class="corner" aria-hidden="true"></span>
        <div class="art"><Cover src={r.cover} title={r.title} tilt /></div>
        <div class="words">
          <span class="tag ink">Continue reading</span>
          <h2 class="display">{r.title}</h2>
          <p>{r.chapterName}</p>
          {#if r.pageCount}
            <div class="progress">
              <span class="meter"><span style:transform="scaleX({(r.page + 1) / r.pageCount})"></span></span>
              <strong>{r.page + 1} / {r.pageCount}</strong>
            </div>
          {/if}
          <div class="tools">
            <a class="btn big spot" href={readAt(r.chapterId, r.group)}>Resume<Icon name="arrow" size={18} stroke={3} /></a>
            <a class="btn big" href="#/title/{r.mangaId}">Chapters</a>
          </div>
        </div>
      </section>
    {/if}

    {#if data.items.length === 0}
      <Notice>
        Nothing in the library yet. Find a title and add it.
        <a class="btn spot" href="#/browse">Browse</a>
      </Notice>
    {:else}
      <!-- Only notes which title a link opened; the links do the opening. -->
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <section class="shelf" bind:this={shelf} onclick={leaving}>
        {#if banded()}
          <div class="shelf-head">
            <div class="named">
              <h2 class="display">{category === null ? 'All titles' : data.categories.find((c) => c.id === category)?.name}</h2>
              <a class="stats" href="#/stats">Stats</a>
            </div>
            {#if display.narrow}
              <button class="btn icon" aria-label={filtering ? 'Filter and order, a filter is on' : 'Filter and order'} aria-expanded={filters} onclick={() => (filters = !filters)}>
                <Icon name="filter" size={22} />{#if filtering}<span class="lit"></span>{/if}
              </button>
              <div class="cut">{@render layouts()}</div>
            {:else}
              <div class="cut strip">
                {@render finding()}
                {@render ordering()}
                <button class="btn" aria-expanded={filters} onclick={() => (filters = !filters)}><Icon name="filter" size={18} />Filter{filtering ? ' on' : ''}</button>
                {@render layouts()}
                {@render selecting()}
              </div>
            {/if}
          </div>
          {#if display.narrow && (seeking || text)}<div class="cut">{@render finding()}</div>{/if}
          {#if display.narrow && filters}<div class="cut order">{@render ordering()}{@render selecting()}</div>{/if}
        {:else}
          <div class="section-head">
            <h2 class="display" class:caps={category === null}>{category === null ? 'All titles' : data.categories.find((c) => c.id === category)?.name}</h2>
            <div class="tools">
              <label class="field find">
                <span class="sr">Search the library</span>
                <Icon name="search" size={18} stroke={3} />
                <input type="search" bind:value={text} placeholder="Search the library" />
              </label>
              <!-- On a narrow screen the order and the layout wait behind the filter button, to keep this to one line. -->
              <div class="view" class:open={filters}>
                <label class="sorter">
                  <span class="sr">Sort by</span>
                  <select class="btn" value={view.sort} onchange={(e) => setSort(e.currentTarget.value as Sort)}>
                    {#each SORTS as [value, label] (value)}<option {value}>{label}</option>{/each}
                  </select>
                </label>
                <button class="btn icon" aria-label={view.down ? 'Sorted downwards. Sort upwards' : 'Sorted upwards. Sort downwards'} onclick={() => setView({ down: !view.down })}>
                  <Icon name={view.down ? 'down' : 'up'} />
                </button>
                <button class="btn icon late" aria-label="Grid view" aria-pressed={view.layout === 'grid'} onclick={() => setView({ layout: 'grid' })}><Icon name="grid" size={18} /></button>
                <button class="btn icon late" aria-label="List view" aria-pressed={view.layout === 'list'} onclick={() => setView({ layout: 'list' })}><Icon name="list" size={18} /></button>
              </div>
              <button class="btn" aria-expanded={filters} onclick={() => (filters = !filters)}>
                <Icon name="filter" size={18} />Filter{filtering ? ' on' : ''}
              </button>
              <button class="btn last" aria-pressed={picking} onclick={() => (picking ? stopPicking() : (picking = true))}>Select</button>
            </div>
          </div>
        {/if}

        {#if filters}
          <div class="tools" role="group" aria-label="Show only">
            <button class="btn pill" aria-pressed={view.unread} onclick={() => setView({ unread: !view.unread })}>Unread</button>
            <button class="btn pill" aria-pressed={view.downloaded} onclick={() => setView({ downloaded: !view.downloaded })}>Downloaded</button>
            <button class="btn pill" aria-pressed={view.completed} onclick={() => setView({ completed: !view.completed })}>Completed</button>
            <button class="btn pill" aria-pressed={view.recent} onclick={() => setView({ recent: !view.recent })}>Updated this week</button>
            {#if view.problem || data.items.some((item) => item.problem)}
              <button class="btn pill" aria-pressed={view.problem} onclick={() => setView({ problem: !view.problem })}>Has problems</button>
            {/if}
            {#if sources.length > 1}
              <label>
                <span class="sr">Source</span>
                <select class="btn" value={source} onchange={(e) => setView({ source: e.currentTarget.value })}>
                  <option value="">All sources</option>
                  {#each sources as name (name)}<option value={name}>{name}</option>{/each}
                </select>
              </label>
            {/if}
            {#if naming}
              <form class="naming" onsubmit={saveView}>
                <label class="field">
                  <span class="sr">Name for this view</span>
                  <!-- svelte-ignore a11y_autofocus -->
                  <input type="text" bind:value={newName} placeholder="Name, e.g. New this week" maxlength="40" autofocus />
                </label>
                <button class="btn ink" disabled={!newName.trim()}>Save</button>
                <button type="button" class="btn icon" aria-label="Don’t save" onclick={() => ((naming = false), (newName = ''))}><Icon name="close" /></button>
              </form>
            {:else}
              <button class="btn" onclick={() => (naming = true)}><Icon name="bookmark" size={18} />Save this view</button>
            {/if}
          </div>
        {/if}

        {#if saved.length}
          <div class="tools saved" role="group" aria-label="Saved views">
            {#each saved as one (one.name)}
              <span class="chip">
                <button class="btn pill" aria-pressed={current === one.name} onclick={() => openSaved(one)}>{one.name}</button>
                <button class="btn icon" aria-label="Forget the saved view {one.name}" onclick={() => forgetSaved(one.name)}><Icon name="close" size={14} /></button>
              </span>
            {/each}
          </div>
        {/if}

        {#if picking}
          <div class="panel bulk" role="group" aria-label="Selected titles">
            <strong>{chosen.length} selected</strong>
            <button class="btn" onclick={() => (picked = Object.fromEntries(shown.map((item) => [item.id, true])))}>All shown</button>
            <button class="btn" disabled={!chosen.length} onclick={() => hold('read')}>Mark read</button>
            <button class="btn" disabled={!chosen.length} onclick={() => hold('unread')}>Mark unread</button>
            <button class="btn" disabled={!chosen.length} onclick={() => act({ action: 'download' })}><Icon name="download" size={18} />Download unread</button>
            <button class="btn" disabled={!chosen.length} onclick={() => go(`/migrate/many?ids=${chosen.join(',')}`)}><Icon name="arrow" size={18} />Move to other sources</button>
            {#if data.categories.length}
              <label>
                <span class="sr">Add to a category</span>
                <select class="btn" disabled={!chosen.length} onchange={(e) => e.currentTarget.value && act({ action: 'categories', categories: [Number(e.currentTarget.value)] })}>
                  <option value="">Add to category…</option>
                  {#each tree as { category: c, depth } (c.id)}<option value={c.id}>{'› '.repeat(depth)}{c.name}</option>{/each}
                </select>
              </label>
            {/if}
            <Sure ask="Really remove?" disabled={!chosen.length} onsure={() => hold('remove')}><Icon name="trash" size={18} />Remove</Sure>
            <button class="btn icon" aria-label="Stop selecting" onclick={stopPicking}><Icon name="close" /></button>
          </div>
        {/if}

        {#if shown.length === 0}
          <Notice>No title matches.</Notice>
        {:else if view.layout === 'spines' && banded()}
          <div class="views" class:flying={flight}><Spines items={onPage} {picked} onpick={pick} /></div>
        {:else if view.layout !== 'list'}
          <div class="grid" class:flying={flight}>
            {#each onPage as item (item.id)}
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
              <div class="slot" class:picked={picked[item.id]} onclickcapture={(e) => pick(e, item.id)}>
                <TitleCard id={item.id} title={item.title} cover={item.cover} unread={item.unread} part={item.total ? (item.total - item.unread) / item.total : 0} problem={item.problem && says(item.problem)}>
                  {#snippet meta()}
                    <span>{item.total - item.unread} {banded() ? 'of' : '/'} {item.total}</span><span>{item.sourceName ?? ''}</span>
                  {/snippet}
                </TitleCard>
                {#if picked[item.id]}<span class="tick"><Icon name="check" stroke={4} /><span class="sr">Selected</span></span>{/if}
              </div>
            {/each}
          </div>
        {:else}
          <ul class="rows">
            {#each onPage as item (item.id)}
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
              <li class:picked={picked[item.id]} onclickcapture={(e) => pick(e, item.id)}>
                <a class="main" href="#/title/{item.id}">
                  <strong>{item.title}</strong>
                  <span>{item.total - item.unread} / {item.total}{item.sourceName ? ` · ${item.sourceName}` : ''}{item.downloaded ? ` · ${item.downloaded} saved` : ''}{item.problem ? ` · ${says(item.problem)}` : ''}</span>
                </a>
                {#if picked[item.id]}<span class="tag ink">Selected</span>{/if}
                {#if item.unread > 0}<span class="badge"><span class="sr">Unread chapters: </span>{item.unread}</span>{/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if flight}<Flight {...flight} done={() => (flight = null)} />{/if}
        {#if pages > 1}
          <nav class="pager" aria-label="Pages of the library">
            <button class="btn" disabled={page === 0} onclick={() => turn(page - 1)}><Icon name="back" size={18} stroke={3} />Previous</button>
            <strong>Page {Math.min(page, pages - 1) + 1} of {pages}</strong>
            <button class="btn" disabled={page >= pages - 1} onclick={() => turn(page + 1)}>Next<Icon name="forward" size={18} stroke={3} /></button>
          </nav>
        {/if}
      </section>
    {/if}
  {/if}
</div>

<style>
  .resume {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 28px;
    overflow: hidden;
    padding: 28px;
  }

  .corner {
    position: absolute;
    top: 0;
    right: 0;
    width: 220px;
    height: 220px;
    background-image: var(--dots);
    background-size: 9px 9px;
    clip-path: polygon(100% 0, 0 0, 100% 100%);
  }

  .art {
    position: relative;
    flex: 0 0 clamp(96px, 22vw, 150px);
  }

  .words {
    position: relative;
    display: flex;
    flex: 1 1 280px;
    flex-direction: column;
    align-items: flex-start;
    gap: 14px;
    min-width: 0;
  }

  .words h2 {
    font-size: clamp(24px, 4.5vw, 38px);
    overflow-wrap: anywhere;
  }

  .words p {
    font-size: 16px;
    font-weight: 700;
  }

  .progress {
    display: flex;
    align-items: center;
    gap: 12px;
    width: min(420px, 100%);
  }

  .progress .meter {
    flex: 1;
    height: 16px;
    border-width: 3px;
  }

  .progress strong {
    font-size: 13px;
    font-weight: 900;
  }

  .shelf {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .find {
    flex: 1 1 200px;
  }

  /* Beside each other on a wide screen, in the order they have always had. */
  .view {
    display: contents;
  }

  .late {
    order: 1;
  }

  .last {
    order: 2;
  }

  @media (max-width: 640px) {
    .section-head .tools {
      flex: 1 1 100%;
    }

    .find {
      flex-basis: 80px;
    }

    .view {
      display: none;
    }

    .view.open {
      display: flex;
      flex-basis: 100%;
      gap: 8px;
      order: 3;
    }

    .sorter {
      flex: 1;
    }

    .sorter select {
      width: 100%;
    }

    .late,
    .last {
      order: 0;
    }

    .resume {
      gap: 16px;
      padding: 16px;
    }

    .corner {
      width: 120px;
      height: 120px;
    }

    .art {
      flex-basis: 96px;
    }

    .words {
      flex-basis: 170px;
      gap: 10px;
    }

    .words .tools {
      align-self: stretch;
    }

    .words .btn {
      flex: 1;
    }
  }

  /* Stays in reach while titles far down the shelf are picked. */
  .bulk {
    position: sticky;
    top: calc(var(--safe-top) + 8px);
    z-index: 3;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 12px;
    box-shadow: var(--sh-4);
  }

  .bulk strong {
    margin-right: 6px;
  }

  .slot {
    position: relative;
  }

  .slot.picked {
    outline: 4px solid var(--ink);
    outline-offset: 6px;
  }

  .tick {
    position: absolute;
    top: 6px;
    left: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    border: var(--frame);
    background: var(--spot);
    color: var(--on-spot);
  }

  /* ---------- Obi ---------- */

  .obi .page-head {
    position: relative;
    z-index: 3;
  }

  .obi .shelf {
    gap: 22px;
  }

  .shelf-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px 24px;
    container: head / inline-size;
  }

  .named {
    display: flex;
    align-items: baseline;
    gap: 16px;
    min-width: 0;
  }

  .named h2 {
    font-size: 24px;
    overflow-wrap: anywhere;
  }

  .stats {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 44px;
    min-height: 44px;
    font-size: 15px;
    font-weight: 700;
    text-decoration: underline;
    text-underline-offset: 4px;
  }

  /* At the end of the heading's line, or the whole of a line of its own. */
  .obi:not(.narrow) .named {
    flex: 999 0 auto;
    max-width: 100%;
  }

  .strip {
    flex: 1 1 700px;
    min-width: 0;
  }

  /* Not room enough for one line: the search has the first, the buttons share the second. */
  @container head (max-width: 690px) {
    .cut.strip .find {
      flex-basis: 100%;
    }

    .strip > :not(.find) {
      flex: 1 1 auto;
    }
  }

  .way {
    display: flex;
    transition: rotate 0.26s var(--spring);
  }

  .way.up {
    rotate: -180deg;
  }

  .cut .find {
    flex: 1 1 190px;
  }

  .cut .sorter {
    flex: 0 1 auto;
  }

  .cut .icon {
    border: 0;
  }

  .obi .grid {
    gap: 32px 24px;
    padding-top: 2px;
  }

  /* The books over them are on their way. */
  .flying {
    opacity: 0;
  }

  .obi .tick {
    top: 0;
    left: 0;
    border: 0;
    background: var(--ink);
    color: var(--paper);
  }

  .obi.narrow .page-head {
    flex-wrap: nowrap;
    align-items: center;
    margin-right: -11px;
  }

  .obi.narrow .page-head h1 {
    margin: 0;
  }

  /* The categories stay while the shelf is scrolled. */
  .stuck {
    position: sticky;
    top: var(--safe-top);
    z-index: 4;
    margin: -14px calc(-1 * var(--gutter)) -4px;
    padding: 0 var(--gutter);
    background: var(--paper);
  }

  .obi.narrow .bulk {
    top: calc(var(--safe-top) + 56px);
  }

  /* Room for the strip with Resume over the tabs. */
  .obi.narrow {
    padding-bottom: 96px;
  }

  .obi.narrow .shelf {
    gap: 14px;
  }

  .obi.narrow .shelf-head {
    flex-wrap: nowrap;
    gap: 4px;
  }

  .obi.narrow .named {
    flex: 1;
    gap: 12px;
  }

  .obi.narrow .named h2 {
    overflow: hidden;
    font-size: 20px;
    line-height: 1.44;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .obi.narrow .shelf-head .cut {
    flex: none;
    flex-wrap: nowrap;
  }

  .obi.narrow .shelf-head > .btn {
    position: relative;
  }

  .lit {
    position: absolute;
    top: 8px;
    right: 8px;
    width: 9px;
    height: 9px;
    background: var(--ink);
  }

  .obi .order .sorter {
    display: flex;
    flex: 1;
  }

  .obi.narrow .grid {
    gap: 20px 14px;
  }

  .pager {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 16px;
  }
</style>
