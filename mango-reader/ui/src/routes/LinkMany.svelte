<script lang="ts">
  // The library's titles looked for on a tracker, one after another, and linked together
  // once the matches are confirmed. Only a match by the same name is ticked beforehand.
  import { get, message, send, type Tracker, type TrackerMatch } from '../lib/api';
  import Cover from '../lib/Cover.svelte';
  import Icon from '../lib/Icon.svelte';
  import { keep, recall } from '../lib/keep';
  import Notice from '../lib/Notice.svelte';
  import { plain } from '../lib/similar';
  import { onDestroy } from 'svelte';

  let { tracker }: { tracker: number } = $props();

  type Wanted = { id: number; title: string; cover: string | null; author: string | null };
  type Row = { title: Wanted; state: 'waiting' | 'looking' | 'found' | 'none' | 'linking' | 'linked' | 'failed'; matches: TrackerMatch[]; pick: number; on: boolean; error: string };

  /** Trackers take a limited number of calls a minute: the pause between two titles, and after a refusal. */
  const PAUSE_MS = 2000;
  const REFUSED_MS = 30_000;

  const HELD = $derived(`link-many|${tracker}`);
  let site = $state<Tracker | null>(null);
  let rows = $state<Row[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let busy = $state<'' | 'looking' | 'linking'>('');
  let gone = false;
  let stopping = $state(false);

  const same = (row: Row, match: TrackerMatch | undefined) => !!match && [match.title, ...match.names].some((name) => plain(name) === plain(row.title.title));
  const ready = $derived(rows.filter((row) => row.on && row.state === 'found'));
  const waiting = $derived(rows.filter((row) => row.state === 'waiting').length);
  const count = (n: number) => `${n} title${n === 1 ? '' : 's'}`;
  const pause = (ms: number) => new Promise((done) => setTimeout(done, ms));

  async function load() {
    loading = true;
    error = null;
    try {
      const [all, wanted] = await Promise.all([get<{ trackers: Tracker[] }>('/trackers'), get<{ titles: Wanted[] }>(`/trackers/${tracker}/unlinked`)]);
      site = all.trackers.find((t) => t.id === tracker) ?? null;
      // What was found before is still good; what was linked since is out of the list.
      const held = new Map((recall<Row[]>(HELD) ?? []).map((row) => [row.title.id, row]));
      rows = wanted.titles.map((title) => {
        const was = held.get(title.id);
        if (was && (was.state === 'found' || was.state === 'none')) return was;
        return { title, state: 'waiting', matches: [], pick: 0, on: false, error: '' };
      });
    } catch (e) {
      error = message(e);
    }
    loading = false;
  }
  load();
  // Leaving the page ends the work; what was found stays for coming back.
  onDestroy(() => ((gone = true), keep(HELD, $state.snapshot(rows))));

  /** One search; a refusal is waited out once. */
  async function ask(name: string): Promise<TrackerMatch[]> {
    const search = () => get<{ results: TrackerMatch[] }>(`/trackers/${tracker}/search?q=${encodeURIComponent(name)}`);
    return (await search().catch(async () => (await pause(REFUSED_MS), search()))).results;
  }

  async function look() {
    busy = 'looking';
    stopping = false;
    error = null;
    let first = true;
    for (const row of rows) {
      if (row.state !== 'waiting') continue;
      if (!first) await pause(PAUSE_MS);
      first = false;
      if (gone || stopping) break;
      row.state = 'looking';
      try {
        let results = await ask(row.title.title);
        // A long name often finds nothing whole: what stands before the subtitle may.
        const short = row.title.title.split(/[:!?([]| - /)[0].trim();
        if (!results.length && short.length > 2 && short !== row.title.title) {
          await pause(PAUSE_MS);
          results = await ask(short);
        }
        row.matches = results.slice(0, 8);
        // A novel often goes by the very name of its comic.
        const named = row.matches.filter((match) => same(row, match) && !/novel/i.test(match.kind));
        const main = named.filter((match) => plain(match.title) === plain(row.title.title));
        row.pick = (main[0] ?? named[0] ?? row.matches[0])?.mediaId ?? 0;
        // A short name is another title's nickname too often to go by.
        row.on = main.length === 1 || (!main.length && named.length === 1 && plain(row.title.title).length >= 8);
        row.state = row.matches.length ? 'found' : 'none';
      } catch (e) {
        // Twice refused: the rest would be too.
        row.state = 'waiting';
        error = message(e);
        break;
      }
    }
    busy = '';
  }

  async function linkAll() {
    busy = 'linking';
    stopping = false;
    error = null;
    let first = true;
    for (const row of ready) {
      if (!first) await pause(PAUSE_MS);
      first = false;
      if (gone || stopping) break;
      const match = row.matches.find((one) => one.mediaId === row.pick);
      if (!match) continue;
      row.state = 'linking';
      try {
        await send('POST', `/manga/${row.title.id}/tracks/${tracker}`, match);
        row.state = 'linked';
      } catch (e) {
        row.state = 'found';
        row.error = message(e);
        row.on = false;
      }
    }
    busy = '';
  }

  const facts = (match: TrackerMatch) =>
    [match.title, match.kind, match.year, match.totalChapters ? `${match.totalChapters} ch.` : ''].filter(Boolean).join(' · ');
</script>

<div class="page">
  <div class="page-head">
    <h1 class="display caps">Link titles</h1>
    <a class="btn" href="#/settings/trackers"><Icon name="back" size={16} stroke={3} />Back to Settings</a>
  </div>

  <Notice {loading} {error} retry={site ? look : load} />

  {#if !loading && site}
    {#if !rows.length}
      <Notice>Every title in the library is linked to {site.name}.</Notice>
    {:else}
      <section class="panel block">
        <p>
          <strong>{count(rows.length)} without a link to {site.name}.</strong> Mango looks for each by its name, one every few seconds. Titles found by the same name are
          ticked; check the others. Linking adds a title to your list there, or brings the two in step when it is on it.
        </p>
        <div class="tools">
          {#if busy}
            <button class="btn" disabled={stopping} onclick={() => (stopping = true)}>Stop</button>
            <span role="status">{busy === 'looking' ? `Looking: ${waiting} to go…` : `Linking: ${count(ready.length)} to go…`}</span>
          {:else}
            {#if waiting}<button class="btn" class:spot={!ready.length} onclick={look}><Icon name="search" size={18} />{waiting === rows.length ? 'Find' : 'Find the other'} {count(waiting)}</button>{/if}
            {#if rows.some((row) => row.matches.length)}
              <button class="btn spot" disabled={!ready.length || !site.signedIn} onclick={linkAll}><Icon name="link" size={18} />Link {count(ready.length)}</button>
            {/if}
          {/if}
        </div>
        {#if !site.signedIn}<p>Sign in to {site.name} in <a class="link" href="#/settings/trackers">Settings</a> to link titles.</p>{/if}
      </section>

      <ul class="rows">
        {#each rows as row (row.title.id)}
          {@const match = row.matches.find((one) => one.mediaId === row.pick)}
          <li>
            <span class="art"><Cover src={row.title.cover} title={row.title.title} /></span>
            <span class="main">
              <a href="#/title/{row.title.id}"><strong>{row.title.title}</strong></a>
              {#if row.state === 'looking'}<span>Looking…</span>
              {:else if row.state === 'none'}<span>Nothing by that name.</span>
              {:else if row.state === 'linking'}<span>Linking…</span>
              {:else if row.state === 'linked'}<span>Linked to {match?.title}.</span>
              {:else if row.state === 'found'}
                <select class="btn" aria-label="{row.title.title} on {site.name}" bind:value={row.pick} disabled={!!busy} onchange={() => ((row.on = true), (row.error = ''))}>
                  {#each row.matches as one (one.mediaId)}<option value={one.mediaId}>{facts(one)}</option>{/each}
                </select>
                {#if row.error}<span class="late">{row.error}</span>{:else if !same(row, match)}<em>Another name: check that it is the same title.</em>{/if}
              {/if}
            </span>
            {#if row.state === 'found'}
              <span class="tools">
                {#if match && /^https:\/\//.test(match.url)}<a class="btn" href={match.url} target="_blank" rel="noreferrer noopener">Look</a>{/if}
                <button class="btn" aria-pressed={row.on} aria-label="Link {row.title.title}" disabled={!!busy} onclick={() => (row.on = !row.on)}>
                  {#if row.on}<Icon name="check" size={18} stroke={3} />{/if}{row.on ? 'Link' : 'Leave'}
                </button>
              </span>
            {/if}
          </li>
        {/each}
      </ul>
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

  .art {
    flex: 0 0 44px;
  }

  .rows li {
    flex-wrap: wrap;
  }

  .rows .main {
    flex-basis: 200px;
    align-items: flex-start;
    gap: 6px;
  }

  .rows em,
  .late {
    font-size: 12.5px;
  }

  .link {
    text-decoration: underline;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
</style>
