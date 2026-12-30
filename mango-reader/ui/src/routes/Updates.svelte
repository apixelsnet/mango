<script lang="ts">
  import { lacks } from '../lib/plan.svelte';
  import { session } from '../lib/session.svelte';
  import { get, message, send, type Problem, type Queued, type UpdateItem, type Updates } from '../lib/api';
  import Cover from '../lib/Cover.svelte';
  import { display } from '../lib/display.svelte';
  import DownloadTag from '../lib/DownloadTag.svelte';
  import Icon from '../lib/Icon.svelte';
  import { keep, recall } from '../lib/keep';
  import Notice from '../lib/Notice.svelte';
  import Checking from '../lib/obi/Checking.svelte';
  import Count from '../lib/obi/Count.svelte';
  import NewBand from '../lib/obi/NewBand.svelte';
  import Save from '../lib/obi/Save.svelte';
  import { dayOf, wrong } from '../lib/problems';
  import WayIn from '../lib/WayIn.svelte';
  import { left, moving, queueOf, waiting, WHY, type Waits } from '../lib/queue';
  import { banded } from '../lib/theme.svelte';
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

  // ---------- in Obi: a band over the days ----------

  const WEEK = 7 * 86_400;
  /** What the count beside Updates in the menu counts too: found in the last week and not read. */
  const fresh = $derived((data?.items ?? []).filter((item) => !item.read && item.fetchedAt > Date.now() / 1000 - WEEK));

  /** The day's name, and the date under it. */
  function dayParts(day: number): [string, string] {
    const date = new Date(day * 1000);
    const name = dayLabel(day);
    const near = name === 'Today' || name === 'Yesterday';
    const old = Date.now() / 1000 - day > 300 * 86_400;
    return [
      near ? name : date.toLocaleDateString(undefined, { weekday: 'long' }),
      date.toLocaleDateString(undefined, { weekday: near ? 'long' : undefined, month: near ? 'short' : 'long', day: 'numeric', year: old ? 'numeric' : undefined }),
    ];
  }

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

{#snippet checked()}
  {#if data?.status.finishedAt}
    <strong>{data.status.stopped ? 'Stopped' : 'Checked'} {ago(data.status.finishedAt)}: {data.status.found} new{data.status.failed ? `, ${data.status.failed} failed` : ''}{data.status.waiting ? `, ${data.status.waiting} not due yet` : ''}</strong>
  {/if}
{/snippet}

{#snippet update()}
  <button class="btn" onclick={run}><Icon name="refresh" size={18} stroke={3} />Update now</button>
{/snippet}

{#snippet checking()}
  <Checking />
  <strong role="status">Checking {data?.status.done} / {data?.status.total}</strong>
  <button class="btn" disabled={data?.status.stopped} onclick={stop}>{data?.status.stopped ? 'Stopping…' : 'Stop'}</button>
{/snippet}

<div class="page" class:obi={banded()} class:narrow={display.narrow}>
  {#if banded()}
    <div class="page-head">
      <h1 class="display">Updates</h1>
      {#if display.narrow}
        <button class="btn icon now" aria-label="Update now" title="Update now" disabled={running} onclick={run}><Icon name="refresh" size={22} /></button>
      {:else}
        <div class="tools">
          {#if !running}{@render checked()}{@render update()}{:else}{@render checking()}{/if}
        </div>
      {/if}
    </div>
    {#if display.narrow}<div class="tools">{#if running}{@render checking()}{:else}{@render checked()}{/if}</div>{/if}
  {:else}
    <div class="page-head">
      <h1 class="display caps">Updates</h1>
      <div class="tools">
        {#if data?.status.finishedAt && !running}
          <strong>{data.status.stopped ? 'Stopped' : 'Checked'} {ago(data.status.finishedAt)}: {data.status.found} new{data.status.failed ? `, ${data.status.failed} failed` : ''}{data.status.waiting ? `, ${data.status.waiting} not due yet` : ''}</strong>
        {/if}
        <button class="btn spot" disabled={running} onclick={run}>
          <Icon name="refresh" size={18} stroke={3} />
          {running && data ? `Checking ${data.status.done} / ${data.status.total}` : 'Update now'}
        </button>
        {#if running}
          <button class="btn" disabled={data?.status.stopped} onclick={stop}>{data?.status.stopped ? 'Stopping…' : 'Stop'}</button>
        {/if}
      </div>
    </div>
  {/if}

  <Notice {loading} {error} retry={load} />
  {#if inQueue || note}
    <p role="status">
      <strong>{inQueue ? `${inQueue} ${inQueue === 1 ? 'chapter' : 'chapters'} from here in the download queue${WHY[waits]}.${short ? ` ${short}` : ''}` : note}</strong>
      <a class="link" href="#/downloads">See downloads</a>
    </p>
  {/if}

  {#if banded() && data && fresh.length}<NewBand items={fresh} count={Math.max(fresh.length, data.fresh)} />{/if}

  {#if data?.problems?.length}
    <section class="panel problems" aria-labelledby="problems">
      <h2 class="display caps" id="problems">Could not be checked</h2>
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
                {#if problem.kind === 'check' && (session.webView || lacks('webView'))}<WayIn source={problem.sourceId} where={null} />{/if}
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

  <!-- What one title got on a day: its cover leads to the title, its words to the oldest of them not read. -->
  {#snippet arrival(items: UpdateItem[])}
    {@const oldest = [...items].reverse()}
    {@const unread = oldest.filter((i) => !i.read)}
    {@const first = unread[0] ?? oldest[0]}
    {@const names = unread.length ? unread : oldest}
    {@const fetches = items.map((i) => queued[i.chapterId]).filter(Boolean)}
    {@const active = fetches.find((q) => q.state === 'downloading') ?? fetches.find((q) => q.state !== 'failed') ?? fetches[0]}
    {@const left = items.filter((i) => !i.downloaded)}
    {@const what = items.length === 1 ? `${first.chapterName} of ${first.title}` : `the new chapters of ${first.title}`}
    <li class="arrival" class:done={!unread.length}>
      <a class="book" href="#/title/{first.mangaId}" aria-label="{first.title}{unread.length ? `, ${unread.length} new` : ''}"><Cover src={first.cover} title={first.title} /><Count n={unread.length} /></a>
      <a class="words" href="#/read/{first.chapterId}">
        <strong>{first.title}</strong>
        {#each names.slice(0, 2) as item (item.chapterId)}<span>{item.chapterName}</span>{/each}
        {#if names.length > 2}<span class="muted">and {names.length - 2} more</span>{:else if !unread.length}<span class="muted">Read</span>{/if}
        {#if active}<span class="fetching"><DownloadTag entry={active} {waits} /></span>{/if}
      </a>
      <span class="save">
        {#if !left.length}
          <Save state="yes" label="Saved" />
        {:else if active?.state === 'failed'}
          <Save state="failed" label="Try downloading {what} again" title="Try again" onclick={() => items.filter((i) => queued[i.chapterId]?.state === 'failed').forEach(retryDownload)} />
        {:else if active}
          <Save state="wait" part={active.total ? Math.min(1, active.done / active.total) : 0} label="Cancel the download of {what}" title="Cancel the download" onclick={() => items.filter((i) => queued[i.chapterId]).forEach(cancelDownload)} />
        {:else}
          <Save state="no" label="Download {what}" title="Download" onclick={() => download(items)} />
        {/if}
      </span>
    </li>
  {/snippet}

  {#if banded() && days.length}
    <div class="days">
      {#each days as group (group.day)}
        {@const [name, date] = dayParts(group.day)}
        {@const count = group.titles.reduce((sum, title) => sum + title.items.length, 0)}
        <section class="day">
          <div class="when">
            <h2 class="display">{name}</h2>
            <strong>{date}</strong>
            <span>{count} new {count === 1 ? 'chapter' : 'chapters'}</span>
          </div>
          <ul class="arrivals">
            {#each group.titles as title (title.mangaId)}{@render arrival(title.items)}{/each}
          </ul>
        </section>
      {/each}
    </div>
  {:else}
    {#each days as group (group.day)}
      <section>
        <div class="section-head part"><h2 class="display">{dayLabel(group.day)}</h2></div>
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
  {/if}

  {#if data && data.items.length === 0 && !loading}
    <Notice>No new chapters yet. Titles in the library are checked on a schedule; “Update now” checks them right away.</Notice>
  {/if}
</div>

<style>
  .under {
    margin-left: 18px;
  }

  .problems {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    padding: 12px;
    box-shadow: var(--sh-4);
  }

  .problems .rows {
    align-self: stretch;
  }

  .done .main {
    color: var(--muted);
  }

  /* ---------- Obi ---------- */

  .obi .page-head .tools {
    gap: 10px 20px;
  }

  .obi.narrow .page-head {
    flex-wrap: nowrap;
    align-items: center;
    margin-right: -11px;
  }

  .obi.narrow .page-head h1 {
    margin: 0;
  }

  .obi.narrow > .tools {
    margin-top: -10px;
  }

  .obi .problems {
    gap: 4px;
    padding: 10px 18px;
  }

  .obi .problems h2 {
    font-size: 17px;
  }

  .obi .problems .rows > :last-child {
    border-bottom: 0;
  }

  .obi .tools > strong {
    font-size: 15px;
    font-weight: 500;
  }

  .days {
    margin: 0 calc(-1 * var(--gutter)) -72px;
  }

  .day {
    display: flex;
    gap: 24px 40px;
    padding: 36px var(--gutter) 40px;
  }

  .when {
    display: flex;
    flex: 0 0 172px;
    flex-direction: column;
    gap: 6px;
    font-size: 15px;
  }

  .when h2 {
    font-size: 27px;
    overflow-wrap: anywhere;
  }

  .when strong {
    font-weight: 700;
  }

  .arrivals {
    display: grid;
    flex: 1;
    grid-template-columns: repeat(auto-fill, minmax(min(290px, 100%), 1fr));
    gap: 32px 26px;
    min-width: 0;
  }

  .arrival {
    position: relative;
    display: flex;
    align-items: flex-end;
    gap: 18px;
    min-width: 0;
    border-bottom: 8px solid var(--ink);
  }

  .book {
    position: relative;
    flex: 0 0 112px;
    container-type: inline-size;
  }

  .words {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-self: stretch;
    gap: 5px;
    min-width: 0;
    padding: 4px 0 12px;
    font-size: 14px;
    line-height: 1.3;
  }

  .words strong {
    display: -webkit-box;
    padding-bottom: 0.12em;
    margin-bottom: -0.12em;
    overflow: hidden;
    font-size: 18px;
    font-weight: 900;
    line-height: 1.15;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  /* Clear of the button in the corner. */
  .words > span {
    margin-right: 34px;
  }

  .words > span:not(.fetching) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .done .words {
    color: var(--muted);
  }

  .done .words strong {
    font-weight: 700;
  }

  .save {
    position: absolute;
    right: -8px;
    bottom: 4px;
  }

  .fetching {
    margin-top: 2px;
  }

  @media (hover: hover) {
    .words:hover strong {
      text-decoration: underline;
      text-decoration-thickness: 2px;
      text-underline-offset: 3px;
    }
  }

  @media (max-width: 900px) {
    .day {
      flex-direction: column;
      gap: 16px;
      padding-top: 20px;
      padding-bottom: 26px;
    }

    .when {
      flex: none;
      flex-direction: row;
      align-items: baseline;
      gap: 14px;
    }

    .when h2 {
      font-size: 21px;
    }

    .when span {
      margin-left: auto;
      font-weight: 700;
    }
  }

  .narrow .days {
    margin-bottom: -48px;
  }

  .narrow .when strong {
    display: none;
  }

  .narrow .arrivals {
    gap: 18px;
  }

  .narrow .arrival {
    gap: 14px;
    border-bottom-width: 6px;
  }

  .narrow .book {
    flex-basis: 80px;
  }

  .narrow .words {
    justify-content: center;
    gap: 4px;
    padding: 0 0 6px;
  }

  .narrow .words strong {
    font-size: 16px;
  }

  .narrow .save {
    position: static;
    align-self: center;
    margin-right: -8px;
  }
</style>
