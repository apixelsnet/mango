<script lang="ts">
  import { get, message, send, type Queue, type Queued } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import Notice from '../lib/Notice.svelte';
  import { shortOf, toCome } from '../lib/queue';
  import Sure from '../lib/Sure.svelte';
  import { session } from '../lib/session.svelte';
  import { fail } from '../lib/undoing.svelte';
  import { every } from '../lib/util';

  let data = $state<Queue | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);

  const queue = $derived(data?.queue ?? []);
  // Only chapters still waiting can be moved; the one being fetched stays where it is.
  const movable = $derived(queue.filter((q) => q.state !== 'downloading').map((q) => q.chapterId));
  const places = $derived(new Map(movable.map((chapter, at) => [chapter, at])));

  async function load() {
    try {
      data = await get<Queue>('/downloads');
      error = null;
    } catch (e) {
      error = message(e);
    }
    loading = false;
  }
  load();

  const short = $derived(shortOf(toCome(queue), data?.fits));

  // The queue changes by itself while chapters in it can still move on: the screen looks
  // again every two seconds then, while it is open and in view. Empty, paused or out of room, it
  // asks nothing more, as the title page and Updates do, so an idle hosted Mango can sleep;
  // chapters an update adds show when the screen is opened again. A full disk is looked at again
  // by Mango itself every few minutes, so the screen looks seldom.
  const busy = $derived(!data?.paused && !data?.held && !data?.asks && queue.some((q) => q.state !== 'failed'));
  $effect(() => {
    if (busy) return every(data?.stopped ? 30_000 : 2000, load);
  });

  /** Asks something of the queue and shows it as it is then. `error` is about reading it, so a refusal is told apart. */
  async function act(method: string, path: string, body?: unknown) {
    try {
      await send(method, path, body);
    } catch (e) {
      fail(e);
    }
    await load();
  }

  function move(entry: Queued, by: number) {
    const ids = [...movable];
    const at = ids.indexOf(entry.chapterId);
    ids.splice(at, 1);
    ids.splice(at + by, 0, entry.chapterId);
    act('PUT', '/downloads/order', { ids });
  }

  function describe(entry: Queued): string {
    if (entry.state === 'downloading') return entry.total ? `Downloading, page ${entry.done} of ${entry.total}` : 'Downloading';
    if (entry.state === 'failed') return `Gave up after ${entry.attempts} tries: ${entry.error ?? 'unknown error'}`;
    const wait = entry.retryAt ? Math.max(0, Math.ceil((entry.retryAt - Date.now() / 1000) / 60)) : 0;
    if (entry.sourceDown) return `Waiting for its source, which is failing. Next try ${wait > 90 ? `in ${Math.round(wait / 60)} h` : wait > 0 ? `in ${wait} min` : 'soon'}`;
    if (data?.stopped && !data.paused) return 'Waiting, disk full';
    if (entry.error) {
      return `Try ${entry.attempts} failed: ${entry.error}. Next try ${wait > 0 ? `in ${wait} min` : 'soon'}`;
    }
    return data?.held ? 'Waiting, storage full' : data?.paused ? 'Waiting, queue paused' : data?.asks ? 'Waiting for you to go on' : 'Waiting';
  }
</script>

<div class="page">
  <div class="page-head">
    <div class="heading">
      <h1 class="display caps">Downloads</h1>
      <strong>{queue.length} in the queue{data?.paused ? ', paused' : data?.held || data?.asks || data?.stopped ? ', waiting' : ''}</strong>
    </div>
    {#if data}
      <div class="tools">
        {#if data.paused}
          <button class="btn big spot" onclick={() => act('POST', '/downloads/resume')}><Icon name="play" size={18} fill />Resume</button>
        {:else}
          <button class="btn big" onclick={() => act('POST', '/downloads/pause')}><Icon name="pause" size={18} stroke={3} />Pause</button>
        {/if}
        {#if queue.some((q) => q.state === 'failed')}
          <button class="btn" onclick={() => act('POST', '/downloads/retry')}><Icon name="refresh" size={18} />Retry all that failed</button>
        {:else if queue.some((q) => q.sourceDown)}
          <button class="btn" onclick={() => act('POST', '/downloads/retry')}><Icon name="refresh" size={18} />Try again now</button>
        {/if}
        {#if queue.length}
          <Sure ask="Really clear the queue?" onsure={() => act('DELETE', '/downloads')}><Icon name="trash" size={18} />Clear queue</Sure>
        {/if}
      </div>
    {/if}
  </div>

  <Notice {loading} {error} retry={load} />

  {#if data?.held}
    <Notice>
      <span class="says">On hold: your storage has no room for the next chapter. Delete some downloads{session.account ? ' or get more room' : ''}, and the queue asks you before it goes on.</span>
      <a class="btn" href="#/settings/downloads">Free up space</a>
      {#if session.account}<a class="btn" href={session.account}>Get more room</a>{/if}
    </Notice>
  {:else if data?.stopped && !data.paused}
    <Notice>
      <span class="says">On hold: the server’s disk is full. {data.stopped} The queue goes on by itself once there is room.</span>
      <a class="btn" href="#/settings/downloads">Free up space</a>
    </Notice>
  {:else if data?.asks && !data.paused}
    <Notice>
      <span class="says">There is room again. {toCome(queue) === 1 ? '1 chapter still waits' : `${toCome(queue).toLocaleString('en-US')} chapters still wait`} from before: go on with {toCome(queue) === 1 ? 'it' : 'them'}? {short}</span>
      <button class="btn spot" onclick={() => act('POST', '/downloads/resume')}><Icon name="play" size={18} fill />Go on</button>
    </Notice>
  {:else if short}
    <Notice><span class="says">{short}</span></Notice>
  {/if}

  {#if data}
    {#if queue.length === 0}
      <Notice>
        Nothing is waiting. Chapters are queued from a title's page, from Updates, or by themselves for titles set to download new chapters.
      </Notice>
    {:else}
      <ul class="rows">
        {#each queue as entry (entry.chapterId)}
          {@const at = places.get(entry.chapterId) ?? -1}
          <li>
            <a class="main" href="#/title/{entry.mangaId}">
              <strong>{entry.title}</strong>
              <span>{entry.chapterName} · {describe(entry)}</span>
              {#if entry.state === 'downloading' && entry.total}
                <span class="meter" aria-hidden="true"><span style:transform="scaleX({entry.done / entry.total})"></span></span>
              {/if}
            </a>
            <span class="tools">
              {#if entry.state === 'failed'}
                <button class="btn" onclick={() => act('POST', `/downloads/${entry.chapterId}/retry`)}><Icon name="refresh" size={18} />Try again</button>
              {/if}
              {#if at >= 0}
                <button class="btn icon" aria-label="Move {entry.chapterName} up" disabled={at === 0} onclick={() => move(entry, -1)}><Icon name="up" /></button>
                <button class="btn icon" aria-label="Move {entry.chapterName} down" disabled={at === movable.length - 1} onclick={() => move(entry, 1)}><Icon name="down" /></button>
              {/if}
              <button class="btn icon" aria-label="Cancel {entry.chapterName} of {entry.title}" onclick={() => act('DELETE', `/downloads/${entry.chapterId}`)}>
                <Icon name="close" />
              </button>
            </span>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</div>

<style>
  .says {
    flex: 1 1 280px;
  }

  .heading {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px 18px;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    flex-wrap: wrap;
  }

  .meter {
    width: min(320px, 100%);
    margin-top: 6px;
  }

  .meter span {
    background: var(--spot);
  }
</style>
