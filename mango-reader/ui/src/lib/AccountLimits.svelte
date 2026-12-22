<script lang="ts">
  // What an admin keeps from an account: how far the content may go, and which sources.
  import { get, message, send } from './api';
  import Icon from './Icon.svelte';
  import Notice from './Notice.svelte';
  import { langName } from './util';

  type Content = 'everything' | 'mixed' | 'safe';
  type Offered = { id: string; name: string; lang: string; extension: string; contentWarning: number };

  let { id, name, close }: { id: number; name: string; close: () => void } = $props();

  let content = $state<Content>('everything');
  /** Null: any source. */
  let picked = $state<string[] | null>(null);
  let offered = $state<Offered[]>([]);
  let loading = $state(true);
  let known = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);

  const CONTENT: { value: Content; label: string }[] = [
    { value: 'everything', label: 'Everything' },
    { value: 'mixed', label: 'No 18+ extensions' },
    { value: 'safe', label: 'Only extensions with nothing 18+' },
  ];
  const highest = $derived({ everything: Infinity, mixed: 2, safe: 1 }[content]);
  const open = $derived(offered.filter((source) => source.contentWarning <= highest));
  const limited = $derived(content !== 'everything' || picked !== null);

  async function load() {
    loading = true;
    error = null;
    try {
      const answer = await get<{ content: Content; sources: string[] | null; offered: Offered[] }>(`/users/${id}/limits`);
      [content, picked] = [answer.content, answer.sources];
      // Those picked already come first: there can be dozens.
      const rank = (source: Offered) => (answer.sources?.includes(source.id) ? 0 : 1);
      offered = answer.offered.toSorted((a, b) => rank(a) - rank(b));
      known = true;
    } catch (e) {
      error = message(e);
    }
    loading = false;
  }
  load();

  function toggle(source: string) {
    if (picked) picked = picked.includes(source) ? picked.filter((other) => other !== source) : [...picked, source];
  }

  async function save() {
    busy = true;
    error = null;
    try {
      await send('PUT', `/users/${id}/limits`, { content, sources: picked });
      close();
    } catch (e) {
      error = message(e);
    }
    busy = false;
  }
</script>

<div class="stack" role="group" aria-label="Limits of {name}">
  <Notice {loading} {error} retry={known ? undefined : load} />
  {#if known}
    <label class="row">
      <strong>Content</strong>
      <select class="btn" bind:value={content}>
        {#each CONTENT as level (level.value)}<option value={level.value}>{level.label}</option>{/each}
      </select>
    </label>
    <div class="row">
      <strong>Sources</strong>
      <span class="tools">
        <button class="btn" aria-pressed={!picked} onclick={() => (picked = null)}>Any</button>
        <button class="btn" aria-pressed={!!picked} onclick={() => (picked ??= [])}>Only those picked</button>
      </span>
    </div>
    {#if picked}
      <div class="picks">
        {#each open as source (source.id)}
          <button class="btn" aria-pressed={picked.includes(source.id)} onclick={() => toggle(source.id)}>
            {#if picked.includes(source.id)}<Icon name="check" size={16} stroke={3} />{/if}{source.name}
            {#if source.id !== '0'}<small>{langName(source.lang)}</small>{/if}
          </button>
        {/each}
      </div>
    {/if}
    <p class="muted">
      {#if limited}
        {name} gets the extensions the admins have, within these limits, and cannot add repositories or extensions. Titles past the limits leave the library, and
        come back when the limits are lifted. The rating is the one each extension carries, not of each title.
      {:else}
        No limits: {name} looks after repositories and extensions like any reader.
      {/if}
    </p>
    <div class="tools">
      <button class="btn ink" disabled={busy} onclick={save}>Save limits</button>
      <button class="btn" onclick={close}>Cancel</button>
    </div>
  {/if}
</div>

<style>
  .stack {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 14px;
    padding: 16px;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .picks {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    max-height: 320px;
    overflow-y: auto;
  }

  small {
    font-weight: 500;
    opacity: 0.75;
  }
</style>
