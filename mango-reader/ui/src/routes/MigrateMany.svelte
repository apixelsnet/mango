<script module lang="ts">
  // The move under way, if any. It is waited for when the screen is left and opened again
  // meanwhile, so that what it did is known before anything is offered.
  let going: Promise<void> = Promise.resolve();
</script>

<script lang="ts">
  // Many library titles moved to other sources at once. Each title is looked for in the
  // sources picked, in their order; the first that has it by the same name wins, else the
  // first that has anything. Nothing moves until the matches are confirmed.
  import { untrack } from 'svelte';
  import Switch from '../lib/Switch.svelte';
  import { get, message, send, type Card, type Library, type LibraryItem, type Listing, type Source } from '../lib/api';
  import Cover from '../lib/Cover.svelte';
  import Icon from '../lib/Icon.svelte';
  import { keep, recall } from '../lib/keep';
  import Notice from '../lib/Notice.svelte';
  import { browseLangs } from '../lib/prefs.svelte';
  import { langName } from '../lib/util';
  import { BY_HAND, MOVED } from '../lib/movingMany';

  type Choice = 'chapters' | 'categories' | 'tracks' | 'keep';
  type Row = { title: LibraryItem; state: 'waiting' | 'looking' | 'found' | 'none' | 'moving' | 'moved' | 'failed'; match: Card | null; from: Source | null; on: boolean; error: string; /** The match has the same name. */ exact: boolean; /** The sources that did not answer. */ silent: string[] };

  let { ids }: { ids: number[] } = $props();

  const PATIENCE_MS = 30_000;
  const AT_ONCE = 2;

  let rows = $state<Row[]>([]);
  let sources = $state<Source[]>([]);
  let picked = $state<string[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let phase = $state<'pick' | 'looking' | 'review' | 'moving' | 'done'>('pick');
  let options = $state<Record<Choice, boolean>>({ chapters: true, categories: true, tracks: true, keep: false });

  const chosen = $derived(picked.map((id) => sources.find((s) => s.id === id)).filter((s): s is Source => !!s));
  const ready = $derived(rows.filter((row) => row.on && row.match && row.state === 'found'));

  // The matches found are held while the page lives: "Pick by hand" leaves this screen, and
  // coming back shows them again, with the title moved by hand marked so.
  type Held = { rows: Row[]; picked: string[]; options: Record<Choice, boolean>; phase: 'review' | 'done' };
  const HELD = untrack(() => `migrate-many|${ids.join(',')}`);
  function hold() {
    // Left in the middle of moving, what is not moved yet is offered again.
    if (phase === 'review' || phase === 'moving' || phase === 'done') keep(HELD, $state.snapshot({ rows, picked, options, phase: phase === 'done' ? 'done' : 'review' }) as Held);
  }
  $effect(hold);

  function pickByHand(row: Row) {
    keep(BY_HAND, { from: row.title.id, back: `/migrate/many?ids=${ids.join(',')}` });
  }

  /** Letters and digits only, in lower case: how two sources' names for one title are compared. */
  const plain = (name: string) => name.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');

  async function load() {
    loading = true;
    error = null;
    try {
      await going;
      const held = recall<Held>(HELD);
      if (held) {
        sources = (await get<{ sources: Source[] }>('/sources')).sources.filter((s) => !s.hidden && s.id !== '0');
        const moved = recall<number[]>(MOVED) ?? [];
        keep(MOVED, []);
        rows = held.rows.map((row) => (moved.includes(row.title.id) ? { ...row, state: 'moved', on: false, match: null, from: null } : row));
        [picked, options, phase] = [held.picked, held.options, held.phase];
        loading = false;
        return;
      }
      const [library, found] = await Promise.all([get<Library>('/library'), get<{ sources: Source[] }>('/sources')]);
      rows = library.items.filter((item) => ids.includes(item.id)).map((title) => ({ title, state: 'waiting', match: null, from: null, on: true, error: '', exact: false, silent: [] }));
      sources = found.sources.filter((s) => !s.hidden && s.id !== '0');
      const langs = browseLangs(sources);
      const pinned = sources.filter((s) => s.pinned);
      picked = (pinned.length ? pinned : sources.filter((s) => langs.length === 0 || langs.includes(s.lang))).slice(0, 5).map((s) => s.id);
    } catch (e) {
      error = message(e);
    }
    loading = false;
  }
  load();

  function toggleSource(id: string) {
    picked = picked.includes(id) ? picked.filter((other) => other !== id) : [...picked, id];
  }

  function moveSource(at: number, by: number) {
    const next = [...picked];
    const [id] = next.splice(at, 1);
    next.splice(at + by, 0, id);
    picked = next;
  }

  // Searches still out. Leaving the screen stops them, as global search does, and starts no more.
  const out = new Set<AbortController>();
  let left = false;
  $effect(() => () => {
    left = true;
    for (const stop of out) stop.abort();
  });

  /** What a source has by this name. Null when it did not answer, which is not the same as having nothing. */
  async function search(source: Source, name: string): Promise<Card[] | null> {
    const stop = new AbortController();
    out.add(stop);
    const timer = setTimeout(() => stop.abort(), PATIENCE_MS);
    try {
      return (await get<Listing>(`/sources/${source.id}/search?q=${encodeURIComponent(name)}`, stop.signal)).items;
    } catch {
      return null;
    } finally {
      clearTimeout(timer);
      out.delete(stop);
    }
  }

  async function look(row: Row) {
    row.state = 'looking';
    [row.match, row.from, row.exact, row.silent] = [null, null, false, []];
    let fallback: [Card, Source] | null = null;
    for (const source of chosen) {
      if (left) return;
      const answer = await search(source, row.title.title);
      if (!answer) row.silent.push(source.name);
      const found = (answer ?? []).filter((card) => card.id !== row.title.id);
      const same = found.find((card) => plain(card.title) === plain(row.title.title));
      if (same) {
        [row.match, row.from, row.exact] = [same, source, true];
        break;
      }
      fallback ??= found.length ? [found[0], source] : null;
    }
    if (!row.match && fallback) [row.match, row.from] = fallback;
    row.state = row.match ? 'found' : 'none';
    // A title under another name may be another title: it is shown, but left until picked.
    row.on = row.exact;
  }

  async function findAll() {
    phase = 'looking';
    let next = 0;
    const worker = async () => {
      while (next < rows.length) await look(rows[next++]);
    };
    await Promise.all(Array.from({ length: Math.min(AT_ONCE, rows.length) }, worker));
    phase = 'review';
  }

  async function move(row: Row) {
    row.state = 'moving';
    try {
      await send('POST', `/manga/${row.title.id}/migrate/${row.match!.id}`, options);
      row.state = 'moved';
    } catch (e) {
      row.state = 'failed';
      row.error = message(e);
    }
    // Said here as well: nothing on a screen that was left runs by itself.
    hold();
  }

  /** One after another. Leaving the screen lets the one under way finish and starts no more. */
  async function moveAll() {
    phase = 'moving';
    for (const row of ready) {
      if (left) return;
      await (going = move(row));
    }
    phase = 'done';
    hold();
  }

  const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
</script>

{#snippet choice(key: Choice, label: string)}
  <li>
    <span class="main"><strong>{label}</strong></span>
    <Switch on={options[key]} {label} onflip={(on) => (options[key] = on)} />
  </li>
{/snippet}

<div class="page">
  <div class="page-head">
    <div class="titled">
      <a class="crumb" href="#/"><Icon name="back" size={16} stroke={3} />Library</a>
      <h1 class="display caps">Move {rows.length ? count(rows.length, 'title', 'titles') : 'titles'}</h1>
    </div>
  </div>

  <Notice {loading} {error} retry={load} />

  {#if !loading && !error}
    {#if phase === 'pick'}
      <section class="panel block">
        <h2 class="display caps">Where to look, in this order</h2>
        <p class="muted">Each title is looked for in these sources, one after another. The first that has it by the same name is taken.</p>
        <ul class="rows">
          {#each chosen as source, at (source.id)}
            <li>
              <span class="main"><strong>{at + 1}. {source.name}</strong><span>{langName(source.lang)}</span></span>
              <span class="tools">
                <button class="btn icon" aria-label="Move {source.name} up" disabled={at === 0} onclick={() => moveSource(at, -1)}><Icon name="up" /></button>
                <button class="btn icon" aria-label="Move {source.name} down" disabled={at === chosen.length - 1} onclick={() => moveSource(at, 1)}><Icon name="down" /></button>
                <button class="btn icon" aria-label="Leave {source.name} out" onclick={() => toggleSource(source.id)}><Icon name="close" /></button>
              </span>
            </li>
          {/each}
        </ul>
        <label class="field">
          <span class="sr">Add a source</span>
          <select onchange={(e) => (e.currentTarget.value && toggleSource(e.currentTarget.value), (e.currentTarget.value = ''))}>
            <option value="">Add a source…</option>
            {#each sources.filter((s) => !picked.includes(s.id)) as source (source.id)}
              <option value={source.id}>{source.name} · {langName(source.lang)}</option>
            {/each}
          </select>
        </label>
        <button class="btn big spot" disabled={!chosen.length || !rows.length} onclick={findAll}><Icon name="search" size={18} />Find {count(rows.length, 'title', 'titles')}</button>
      </section>
    {/if}

    {#if phase !== 'pick'}
      <ul class="rows">
        {#each rows as row (row.title.id)}
          <li class:off={!row.on}>
            <span class="thumb"><Cover src={row.title.cover} title={row.title.title} /></span>
            <span class="main">
              <strong>{row.title.title}</strong>
              <span>
                {#if row.state === 'looking' || row.state === 'waiting'}Looking…
                {:else if row.state === 'none'}{row.silent.length ? 'Not found in those that answered.' : 'Not found in the sources picked.'}
                {:else if row.match}{row.match.title} · {row.from?.name}{#if !row.exact}{' · '}<em>another name: check it is the same title</em>{/if}{/if}
                {#if row.state === 'moving'}{' · moving…'}{:else if row.state === 'moved'}{row.match ? ' · moved' : 'Moved by hand.'}{:else if row.state === 'failed'}{` · ${row.error}`}{/if}
              </span>
              {#if row.silent.length && (row.state === 'none' || row.state === 'found')}<span>No answer from {row.silent.join(', ')}.</span>{/if}
            </span>
            {#if row.match}<span class="thumb"><Cover src={row.match.cover} title={row.match.title} /></span>{/if}
            {#if phase === 'review'}
              {#if row.state !== 'moved'}
                <span class="tools">
                  {#if row.match}
                    <button class="btn" aria-pressed={row.on} aria-label="Move {row.title.title}" onclick={() => (row.on = !row.on)}>
                      {#if row.on}<Icon name="check" size={18} stroke={3} />{/if}{row.on ? 'Move' : 'Leave'}
                    </button>
                  {/if}
                  {#if row.silent.length && row.state !== 'looking'}
                    <button class="btn" aria-label="Look for {row.title.title} again" onclick={() => look(row)}><Icon name="refresh" size={18} />Look again</button>
                  {/if}
                  <a class="btn" href="#/search?q={encodeURIComponent(row.title.title)}&for={row.title.id}" onclick={() => pickByHand(row)}>Pick by hand</a>
                </span>
              {/if}
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

    {#if phase === 'review'}
      <section class="panel block">
        <h2 class="display caps">What goes along</h2>
        <ul class="rows">
          {@render choice('chapters', 'Reading progress')}
          {@render choice('categories', 'Categories')}
          {@render choice('tracks', 'Tracker links')}
          {@render choice('keep', 'Keep the old titles too')}
        </ul>
        <button class="btn big spot" disabled={!ready.length} onclick={moveAll}>Move {count(ready.length, 'title', 'titles')}</button>
      </section>
    {:else if phase === 'done'}
      <Notice>
        {count(rows.filter((r) => r.state === 'moved').length, 'title was', 'titles were')} moved.
        <a class="btn spot" href="#/">Back to the library</a>
      </Notice>
    {/if}
  {/if}
</div>

<style>
  .block {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 18px;
  }

  .block > .btn.big {
    align-self: flex-start;
  }

  .off {
    opacity: 0.55;
  }
</style>
