<script lang="ts">
  import { session } from '../lib/session.svelte';
  import { get, message, send, type Problem, type Queued, type UpdateItem, type Updates } from '../lib/api';
  import DownloadTag from '../lib/DownloadTag.svelte';
  import Icon from '../lib/Icon.svelte';
  import { keep, recall } from '../lib/keep';
  import Notice from '../lib/Notice.svelte';
  import { dayOf, wrong } from '../lib/problems';
  import { left, moving, queueOf, waiting, WHY, type Waits } from '../lib/queue';
  import { fail } from '../lib/undoing.svelte';
  import { ago, dayKey, dayLabel, every } from '../lib/util';

  // What was here last time shows at once; the list is then asked for again.
  const kept = recall<Updates>('updates');
  let data = $state<Updates | null>(kept);
  let loading = $state(!kept);
  let error = $state<string | null>(null);
  let note = $state('');
  // The sources whose titles that could not be checked are listed, by id.
  let shown = $state<Record<string, boolean>>({});
  // The titles whose new chapters of a day are shown one by one, by `day:title`.
  let opened = $state<Record<string, boolean>>({});

  const running = $derived(data?.status.running ?? false);
  // By day, then by title within the day: a title that got five chapters is one row of five.
  const days = $derived.by(() => {
    const groups: { day: number; titles: { mangaId: number; items: UpdateItem[] }[] }[] = [];
    for (const item of data?.items ?? []) {
      const day = dayKey(item.fetchedAt);
      if (groups.at(-1)?.day !== day) groups.push({ day, titles: [] });
      const titles = groups.at(-1)!.titles;
      const same = titles.find((title) => title.mangaId === item.mangaId);
      if (same) same.items.push(item);
      else titles.push({ mangaId: item.mangaId, items: [item] });
    }
    return groups;
  });

  async function load() {
    try {
      const fresh = await get<Updates>('/updates');
      // A run that just ended may have queued chapters of titles set to download them.
      const ended = running && !fresh.status.running;
      keep('updates', fresh);
      data = fresh;
      error = null;
      if (ended) loadQueue();
    } catch (e) {
      error = message(e);
    }
    loading = false;
  }
  load().then(loadQueue);

  // While a run is going, the screen follows it, as long as it is in view.
  $effect(() => {
    if (!running) return;
    return every(2000, load);
  });

  // ---------- the download queue ----------

  // The chapters listed here that are in the download queue, by chapter, and why the queue waits, if it does.
  let queued = $state<Record<number, Queued>>({});
  let waits = $state<Waits>('');
  // Said when there is no room for every chapter waiting.
  let short = $state('');
  const inQueue = $derived(Object.keys(queued).length);
  $effect(() => {
    if (moving(queued)) return every(2000, loadQueue);
  });

  /** Reads which listed chapters are in the queue. One that has left it since was saved, so the list is read again. */
  async function loadQueue() {
    const found = await queueOf((data?.items ?? []).map((i) => i.chapterId));
    if (!found) return;
    const gone = left(queued, found.entries);
    queued = found.entries;
    waits = found.waits;
    short = found.short;
    if (gone.length) await load();
  }

  async function download(items: UpdateItem[]) {
    const list = items.filter((i) => !i.downloaded && !queued[i.chapterId]);
    // Shown as queued at once; the queue itself says what really happened.
    for (const item of list) queued[item.chapterId] = waiting(item.chapterId, item.chapterName, item.mangaId, item.title);
    try {
      const answer = await send<{ queued: number }>('POST', '/downloads', { chapters: list.map((i) => i.chapterId) });
      note = answer.queued ? '' : 'Already saved or queued.';
    } catch (e) {
      for (const item of list) delete queued[item.chapterId];
      fail(e);
    }
    await loadQueue();
  }

  async function cancelDownload(item: UpdateItem) {
    const was = queued[item.chapterId];
    delete queued[item.chapterId];
    await send('DELETE', `/downloads/${item.chapterId}`).catch((e) => {
      queued[item.chapterId] = was;
      fail(e);
    });
  }

  async function retryDownload(item: UpdateItem) {
    await send('POST', `/downloads/${item.chapterId}/retry`).catch(fail);
    await loadQueue();
  }

  async function stop() {
    try {
      const status = await send<Updates['status']>('DELETE', '/updates/run');
      if (data) data.status = status;
    } catch (e) {
      fail(e);
    }
  }

  /** Asks again about the titles that failed, of one source. */
  async function again(problem: Problem) {
    note = '';
    try {
      const status = await send<Updates['status']>('POST', `/updates/run?failed=${problem.sourceId}`);
      if (data) data.status = status;
    } catch (e) {
      fail(e);
    }
  }

  function when(problem: Problem): string {
    const since = problem.since === null ? '' : ` · since ${dayOf(problem.since)}`;
    const wait = problem.retryAt === null ? null : Math.max(1, Math.ceil((problem.retryAt - Date.now() / 1000) / 60));
    if (wait === null || running) return since;
    return `${since} · next try ${wait < 90 ? `in ${wait} min` : `in ${Math.round(wait / 60)} h`}`;
  }

  async function run() {
    note = '';
    try {
      const status = await send<Updates['status']>('POST', '/updates/run');
      if (data) data.status = status;
    } catch (e) {
      fail(e);
    }
  }
</script>

<div class="page">
  <div class="page-head">
    <h1 class="display caps">Updates</h1>
    <div class="tools">
      {#if data?.status.finishedAt && !running}
        <strong>{data.status.stopped ? 'Stopped' : 'Checked'} {ago(data.status.finishedAt)}: {data.status.found} new{data.status.failed ? `, ${data.status.failed} failed` : ''}{data.status.waiting ? `, ${data.status.waiting} not due yet` : ''}</strong>
      {/if}
      <button class="btn big spot" disabled={running} onclick={run}>
        <Icon name="refresh" size={18} stroke={3} />
        {running && data ? `Checking ${data.status.done} / ${data.status.total}` : 'Update now'}
      </button>
      {#if running}
        <button class="btn big" disabled={data?.status.stopped} onclick={stop}>{data?.status.stopped ? 'Stopping…' : 'Stop'}</button>
      {/if}
    </div>
  </div>

  <Notice {loading} {error} retry={load} />
  {#if inQueue || note}
    <p role="status">
      <strong>{inQueue ? `${inQueue} ${inQueue === 1 ? 'chapter' : 'chapters'} from here in the download queue${WHY[waits]}.${short ? ` ${short}` : ''}` : note}</strong>
      <a class="link" href="#/downloads">See downloads</a>
    </p>
  {/if}

  {#if data?.problems?.length}
    <section class="panel problems" aria-labelledby="problems">
      <h2 class="display" id="problems">Could not be checked</h2>
      <ul class="rows">
        {#each data.problems as problem (problem.sourceId)}
          {@const name = problem.sourceName ?? 'A source that is not installed'}
          {@const many = problem.titles.length}
          <li>
            <span class="main">
              <strong>{name}: {many} {many === 1 ? 'title' : 'titles'}</strong>
              <span>{wrong(problem)}{when(problem)}</span>
            </span>
            <span class="tools">
              {#if problem.since === null && session.limited}
                <!-- Nothing to do here: an admin looks after this account's extensions. -->
              {:else if problem.since === null}
                <a class="btn" href="#/extensions{problem.sourceName ? `?q=${encodeURIComponent(problem.sourceName)}` : ''}"><Icon name="puzzle" size={18} />Find the extension</a>
              {:else}
                <button class="btn" disabled={running} aria-label="Try {name} again" onclick={() => again(problem)}><Icon name="refresh" size={18} />Try again</button>
                {#if problem.updateAvailable && !session.limited}
                  <a class="btn" href="#/extensions"><Icon name="puzzle" size={18} />Update the extension</a>
                {/if}
              {/if}
              <a class="btn" href="#/migrate/many?ids={problem.titles.map((title) => title.mangaId).join(',')}"><Icon name="arrow" size={18} />Move {many === 1 ? 'it' : `${many} titles`}</a>
              <button class="btn icon" aria-label={shown[problem.sourceId] ? `Hide the titles of ${name}` : `Show the titles of ${name}`} aria-expanded={!!shown[problem.sourceId]} onclick={() => (shown[problem.sourceId] = !shown[problem.sourceId])}>
                <Icon name={shown[problem.sourceId] ? 'up' : 'down'} />
              </button>
            </span>
          </li>
          {#if shown[problem.sourceId]}
            {#each problem.titles as failure (failure.mangaId)}
              <li class="under">
                <a class="main" href="#/title/{failure.mangaId}"><strong>{failure.title}</strong><span>{failure.error}{failure.at ? ` · ${ago(failure.at)}` : ''}</span></a>
              </li>
            {/each}
          {/if}
        {/each}
      </ul>
    </section>
  {/if}

  {#snippet row(item: UpdateItem)}
    {@const fetch = queued[item.chapterId]}
    <li class:done={item.read}>
      <a class="main" href="#/title/{item.mangaId}">
        <strong>{item.title}</strong>
        <span>{item.chapterName}{item.sourceName ? ` · ${item.sourceName}` : ''}{item.read ? ' · read' : ''}</span>
      </a>
      <span class="tools">
        <DownloadTag saved={item.downloaded} entry={fetch} {waits} />
        {#if item.downloaded}
          <!-- Saved: deleting the file is done from the title's page. -->
        {:else if fetch?.state === 'failed'}
          <button class="btn icon" aria-label="Try downloading {item.chapterName} of {item.title} again" title="Try again" onclick={() => retryDownload(item)}><Icon name="refresh" /></button>
        {:else if fetch}
          <button class="btn icon" aria-label="Cancel the download of {item.chapterName} of {item.title}" title="Cancel the download" onclick={() => cancelDownload(item)}><Icon name="close" /></button>
        {:else}
          <button class="btn icon" aria-label="Download {item.chapterName} of {item.title}" title="Download" onclick={() => download([item])}><Icon name="download" /></button>
        {/if}
        <a class="btn" href="#/read/{item.chapterId}">Read<Icon name="arrow" size={18} stroke={3} /></a>
      </span>
    </li>
  {/snippet}

  {#each days as group (group.day)}
    <section>
      <div class="section-head"><h2 class="display">{dayLabel(group.day)}</h2></div>
      <ul class="rows">
        {#each group.titles as title (title.mangaId)}
          {@const key = `${group.day}:${title.mangaId}`}
          {#if title.items.length === 1}
            {@render row(title.items[0])}
          {:else}
            {@const first = title.items[title.items.length - 1]}
            {@const unread = title.items.filter((i) => !i.read)}
            {@const fetches = title.items.map((i) => queued[i.chapterId]).filter(Boolean)}
            <!-- The one being fetched says most; otherwise the first still waiting. -->
            {@const active = fetches.find((q) => q.state === 'downloading') ?? fetches.find((q) => q.state !== 'failed') ?? fetches[0]}
            <li class:done={unread.length === 0}>
              <a class="main" href="#/title/{title.mangaId}">
                <strong>{first.title}</strong>
                <span>{title.items.length} new chapters{unread.length && unread.length < title.items.length ? `, ${unread.length} unread` : ''}{first.sourceName ? ` · ${first.sourceName}` : ''}</span>
              </a>
              <span class="tools">
                <DownloadTag saved={title.items.every((i) => i.downloaded)} entry={active} {waits} />
                {#if title.items.some((i) => !i.downloaded && !queued[i.chapterId])}
                  <button class="btn icon" aria-label="Download the new chapters of {first.title}" title="Download the new chapters" onclick={() => download(title.items)}><Icon name="download" /></button>
                {/if}
                <button class="btn icon" aria-label={opened[key] ? 'Hide the chapters' : 'Show the chapters'} aria-expanded={!!opened[key]} onclick={() => (opened[key] = !opened[key])}>
                  <Icon name={opened[key] ? 'up' : 'down'} />
                </button>
                <a class="btn" href="#/read/{(unread.at(-1) ?? first).chapterId}">Read<Icon name="arrow" size={18} stroke={3} /></a>
              </span>
            </li>
            {#if opened[key]}
              {#each title.items as item (item.chapterId)}{@render row(item)}{/each}
            {/if}
          {/if}
        {/each}
      </ul>
    </section>
  {/each}

  {#if data && data.items.length === 0 && !loading}
    <Notice>No new chapters yet. Titles in the library are checked on a schedule; “Update now” checks them right away.</Notice>
  {/if}
</div>

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .section-head h2 {
    font-size: 20px;
  }

  .problems h2 {
    font-size: 18px;
  }

  .under {
    margin-left: 18px;
  }

  .problems {
    align-items: flex-start;
    gap: 10px;
    padding: 12px;
    box-shadow: var(--sh-4);
  }

  .problems .rows {
    align-self: stretch;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    flex-wrap: wrap;
  }

  .done .main {
    color: var(--muted);
  }

  .link {
    text-decoration: underline;
  }
</style>
