<script lang="ts">
  import { session } from '../lib/session.svelte';
  import { get, message, send, wayIn, type Card, type Listing, type Source, type Title } from '../lib/api';
  import { onDestroy } from 'svelte';
  import Icon from '../lib/Icon.svelte';
  import { keep, recall } from '../lib/keep';
  import { letIn } from '../lib/letIn';
  import Notice from '../lib/Notice.svelte';
  import { go, route } from '../lib/router.svelte';
  import { chosen, scopes, type Scope } from '../lib/scope';
  import SearchIn from '../lib/SearchIn.svelte';
  import TitleCard from '../lib/TitleCard.svelte';
  import { fail } from '../lib/undoing.svelte';
  import { langName } from '../lib/util';

  // Each source is asked on its own, a few at a time. One that is slow or broken
  // only holds up its own row.
  const AT_ONCE = 5;
  const PATIENCE_MS = 30_000;

  type Row = { source: Source; state: 'waiting' | 'searching' | 'done' | 'failed'; items: Card[]; error: string; webView?: string | null };

  // With `from`, the search picks the title that one moves to: a card leads to the
  // comparison of the two, and the title itself is left out of what is found.
  // With `merge`, it picks a title to read as another source of that one.
  // `within` is the set of sources to search: all, pinned or a folder (lib/scope.ts).
  let {
    q,
    from = null,
    merge = null,
    within = null,
  }: { q: string; from?: number | null; merge?: number | null; within?: string | null } = $props();
  const away = $derived(from ?? merge);
  const key = $derived(`${q}|${from}|${merge}|${within}`);

  type Kept = { key: string; rows: Row[]; scope: Scope | null; choices: Scope[] };

  /** Come back to, a search shows what it found, instead of asking every source again. */
  function before(): Kept | null {
    const was = route.returned ? recall<Kept>('search') : null;
    return was?.key === key ? was : null;
  }
  const kept = before();

  let rows = $state<Row[]>(kept?.rows ?? []);
  let scope = $state<Scope | null>(kept?.scope ?? null);
  let choices = $state<Scope[]>(kept?.choices ?? []);
  let error = $state<string | null>(null);

  /** The address of this search, for other words or another set of sources. */
  function link(text: string, within: string | null): string {
    return `/search?q=${encodeURIComponent(text)}${from ? `&for=${from}` : ''}${merge ? `&merge=${merge}` : ''}${within ? `&in=${encodeURIComponent(within)}` : ''}`;
  }

  // Left out of what is found: the title being moved or added to, and, when adding, what it is read from already.
  let members: Promise<number[]> | null = null;
  const readFrom = () => (members ??= merge ? get<Title>(`/manga/${merge}`).then((title) => title.members.map((member) => member.id), () => []) : Promise.resolve([]));

  // Leaving the page stops the searches still out: what they find would go nowhere,
  // and the sources not asked yet are asked on coming back.
  const leaving = new AbortController();

  async function ask(row: Row) {
    row.state = 'searching';
    const stop = new AbortController();
    const timer = setTimeout(() => stop.abort(), PATIENCE_MS);
    const left = () => stop.abort();
    leaving.signal.addEventListener('abort', left);
    try {
      const found = (await get<Listing>(`/sources/${row.source.id}/search?q=${encodeURIComponent(q)}`, stop.signal)).items;
      const skip = [away, ...(await readFrom())];
      row.items = found.filter((card) => !skip.includes(card.id));
      row.state = 'done';
    } catch (e) {
      if (leaving.signal.aborted) return;
      row.error = stop.signal.aborted ? 'No answer after 30 seconds.' : message(e);
      row.webView = wayIn(e);
      row.state = 'failed';
    } finally {
      clearTimeout(timer);
      leaving.signal.removeEventListener('abort', left);
    }
  }

  async function run() {
    if (!q) return;
    if (!kept) {
      try {
        const all = scopes((await get<{ sources: Source[] }>('/sources')).sources);
        const { sources, ...picked } = chosen(all, within);
        scope = picked;
        choices = all.map(({ sources: _, ...choice }) => choice);
        rows = sources.map((source) => ({ source, state: 'waiting', items: [], error: '' }));
      } catch (e) {
        error = message(e);
        return;
      }
    }
    for (const row of rows) if (row.state === 'failed' && letIn(row.source.id)) row.state = 'waiting';
    // A search left before every source had answered asks the rest now.
    const due = rows.filter((row) => row.state === 'waiting' || row.state === 'searching');
    let next = 0;
    const worker = async () => {
      while (next < due.length && !leaving.signal.aborted) await ask(due[next++]);
    };
    await Promise.all(Array.from({ length: Math.min(AT_ONCE, due.length) }, worker));
  }
  run();
  onDestroy(() => {
    keep('search', $state.snapshot({ key, rows, scope, choices }));
    leaving.abort();
  });

  let merging = $state(false);

  /** Reads the picked title as another source of `merge`. Its chapters are fetched first, which can take a while. */
  async function addSource(card: Card) {
    if (!merge || merging) return;
    merging = true;
    try {
      await send('POST', `/manga/${merge}/merge/${card.id}`);
      go(`/title/${merge}`, true);
    } catch (e) {
      fail(e);
    }
    merging = false;
  }

  async function toggle(card: Card) {
    card.inLibrary = !card.inLibrary;
    try {
      await send('PUT', `/manga/${card.id}/library`, { inLibrary: card.inLibrary });
    } catch (e) {
      card.inLibrary = !card.inLibrary;
      fail(e);
    }
  }

  /** Sources often know a title under another name. */
  let form = $state<HTMLFormElement>();
  const typed = () => String(form ? (new FormData(form).get('q') ?? '') : '').trim();
  function again(event: SubmitEvent) {
    event.preventDefault();
    if (typed()) go(link(typed(), within));
  }
</script>

<div class="page">
  <div class="page-head">
    <div class="titled">
      <a class="crumb" href={away ? `#/title/${away}` : '#/browse'}><Icon name="back" size={16} stroke={3} />{away ? 'The title' : 'Browse'}</a>
      <h1 class="display caps">{from ? 'Move' : merge ? 'Add a source' : 'Search'}</h1>
    </div>
    <strong>“{q}” in {scope?.named ?? '…'}</strong>
  </div>

  <div class="pick">
    {#if from}<strong>Pick the title to move to. Nothing changes until you confirm.</strong>{/if}
    {#if merge}<strong>{merging ? 'Adding it…' : 'Pick the same title on another source. Its chapters then show with this one’s.'}</strong>{/if}
    <form class="field" role="search" bind:this={form} onsubmit={again}>
      <Icon name="search" size={18} stroke={3} />
      <input
        type="search"
        name="q"
        value={q}
        placeholder={away ? 'Try another name' : (scope?.field ?? 'Search')}
        aria-label={away ? 'Search for another name' : (scope?.field ?? 'Search')}
        enterkeyhint="search"
      />
    </form>
    <SearchIn {choices} current={scope?.id ?? ''} onpick={(id) => go(link(typed() || q, id), true)} />
  </div>

  <Notice {error} />
  {#if !error && rows.length === 0 && scope}
    <Notice>
      There is no source to search yet.
      {#if !session.limited}<a class="btn spot" href="#/extensions">Open extensions</a>{/if}
    </Notice>
  {/if}

  {#each rows as row (row.source.id)}
    <section>
      <div class="section-head part">
        <h2 class="display"><a href="#/source/{row.source.id}">{row.source.name}</a></h2>
        <span class="tag">{langName(row.source.lang)}</span>
      </div>
      {#if row.state === 'failed'}
        <Notice error={row.error} webView={row.webView} retry={() => ask(row)} />
      {:else if row.state === 'done' && row.items.length === 0}
        <p class="muted quiet">Nothing found.</p>
      {:else if row.state === 'done'}
        <div class="strip">
          {#each row.items as card (card.id)}
            <TitleCard
              {...card}
              href={from ? `#/migrate/${from}/${card.id}` : undefined}
              pick={merge ? () => addSource(card) : undefined}
              onLibrary={away ? undefined : () => toggle(card)}
            />
          {/each}
        </div>
      {:else}
        <Notice loading />
      {/if}
    </section>
  {/each}
</div>

<style>
  .pick {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 20px;
  }

  .pick form {
    flex: 1 1 220px;
    max-width: 420px;
  }

  section {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .quiet {
    font-weight: 700;
  }

  /* One row per source, scrolled sideways. */
  .strip {
    display: grid;
    grid-auto-columns: minmax(min(130px, var(--cover)), min(150px, var(--cover)));
    grid-auto-flow: column;
    gap: 24px;
    overflow-x: auto;
    padding: 14px 12px 14px 2px;
  }

  /* On a phone the row runs out to the screen's edges, with the next cover showing that there is more. */
  @media (max-width: 640px) {
    .strip {
      gap: 16px;
      margin: 0 calc(-1 * var(--gutter));
      padding: 14px var(--gutter);
    }
  }
</style>
