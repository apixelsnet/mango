<script lang="ts">
  import { tick } from 'svelte';
  import { session } from '../lib/session.svelte';
  import { get, message, send, type Installed, type Source } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { keep, recall } from '../lib/keep';
  import MoveToFolder from '../lib/MoveToFolder.svelte';
  import Notice from '../lib/Notice.svelte';
  import { browseLangs, setPref } from '../lib/prefs.svelte';
  import { go } from '../lib/router.svelte';
  import { chosen as chosenOf, scopes } from '../lib/scope';
  import SearchIn from '../lib/SearchIn.svelte';
  import { fail } from '../lib/undoing.svelte';
  import { langName } from '../lib/util';

  // What was here last time shows at once; the sources are then asked for again.
  let sources = $state<Source[]>(recall('sources') ?? []);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let showHidden = $state(false);
  let picking = $state(false);
  let words = $state('');
  // What the field searches, as picked last while Mango was open.
  let within = $state(recall<string>('searchIn') ?? null);

  const langs = $derived([...new Set(sources.filter((s) => s.id !== '0').map((s) => s.lang))].sort());
  const chosen = $derived(browseLangs(sources));
  // The local source has no language to pick, so the language choice never hides it.
  const shown = $derived(
    sources.filter((s) => (showHidden || !s.hidden) && (s.pinned || s.id === '0' || chosen.length === 0 || chosen.includes(s.lang))),
  );
  const pinned = $derived(shown.filter((s) => s.pinned));
  const others = $derived(shown.filter((s) => !s.pinned && !s.folder));
  // The owner's folders, each with the sources in it that are not pinned.
  const folders = $derived(
    [...new Set(sources.map((s) => s.folder).filter((f): f is string => !!f))]
      .sort((a, b) => a.localeCompare(b))
      .map((name) => ({ name, sources: shown.filter((s) => !s.pinned && s.folder === name) })),
  );
  // The source whose folder is being picked.
  let filing = $state<Source | null>(null);
  const choices = $derived(scopes(sources));
  const scope = $derived(chosenOf(choices, within));
  const hiddenCount = $derived(sources.filter((s) => s.hidden).length);

  async function load() {
    loading = sources.length === 0;
    error = null;
    try {
      const fresh = (await get<{ sources: Source[] }>('/sources')).sources;
      keep('sources', fresh);
      sources = fresh;
    } catch (e) {
      error = message(e);
    }
    loading = false;
  }

  // How many installed extensions have a newer version, for the badge on Extensions. Asked
  // after the sources and never in their way: without it the button is only plainer.
  let extensionUpdates = $state(0);
  async function countUpdates() {
    if (session.limited) return;
    try {
      extensionUpdates = (await get<{ extensions: Installed[] }>('/extensions')).extensions.filter((e) => e.updateAvailable).length;
    } catch {
      extensionUpdates = 0;
    }
  }
  load().then(countUpdates);

  /** The row may stand under another heading by now, with a button of its own: the focus goes along. */
  async function filed() {
    const id = filing?.id;
    filing = null;
    await tick();
    document.getElementById(`folder-of-${id}`)?.focus({ preventScroll: true });
  }

  /** Shows a source pinned, hidden or put away at once, and as it was again when Mango refuses. */
  async function change(source: Source, patch: Partial<Pick<Source, 'pinned' | 'hidden' | 'folder'>>) {
    const { pinned, hidden, folder } = source;
    Object.assign(source, patch);
    try {
      // No folder is sent as an empty name: left out or null would leave the one it has.
      await send('PUT', `/sources/${source.id}`, 'folder' in patch ? { folder: patch.folder ?? '' } : patch);
    } catch (e) {
      Object.assign(source, { pinned, hidden, folder });
      fail(e);
    }
  }

  /** Several sources at once: the pinned ones, those in a folder, or those in the languages picked here. */
  function search(event: SubmitEvent) {
    event.preventDefault();
    const text = words.trim();
    if (text) go(`/search?q=${encodeURIComponent(text)}&in=${encodeURIComponent(scope.id)}`);
  }

  const pickLangs = (langs: string[]) => setPref('browse.langs', langs).catch(fail);
  const toggleLang = (lang: string) => pickLangs(chosen.includes(lang) ? chosen.filter((l) => l !== lang) : [...chosen, lang]);
</script>

{#snippet row(source: Source)}
  <li>
    <a class="main" href="#/source/{source.id}">
      <strong>{source.name}</strong>
      <span>{source.id === '0' ? 'Files in your local folder' : langName(source.lang)}{source.hidden ? ' · hidden' : ''}{source.folder ? ` · in ${source.folder}` : ''}</span>
    </a>
    <span class="tools">
      <button
        class="btn icon"
        id="folder-of-{source.id}"
        aria-label="Move {source.name} to a folder"
        aria-haspopup="dialog"
        title={source.folder ? `Folder: ${source.folder}` : 'Move to folder'}
        onclick={() => (filing = source)}
      >
        <Icon name="folder" fill={!!source.folder} />
      </button>
      <button
        class="btn icon spot-on"
        aria-pressed={source.pinned}
        aria-label={source.pinned ? `Unpin ${source.name}` : `Pin ${source.name}`}
        title={source.pinned ? 'Unpin' : 'Pin to the top'}
        onclick={() => change(source, { pinned: !source.pinned })}
      >
        <Icon name="pin" fill={source.pinned} />
      </button>
      <button
        class="btn icon"
        aria-pressed={source.hidden}
        aria-label={source.hidden ? `Show ${source.name}` : `Hide ${source.name}`}
        title={source.hidden ? 'Show in this list' : 'Hide from this list'}
        onclick={() => change(source, { hidden: !source.hidden })}
      >
        <Icon name={source.hidden ? 'eyeoff' : 'eye'} />
      </button>
    </span>
  </li>
{/snippet}

<div class="page">
  <div class="page-head">
    <h1 class="display caps">Browse</h1>
    <div class="tools">
      {#if langs.length > 1}
        <button class="btn icon" aria-label="Languages" title="Languages" aria-expanded={picking} onclick={() => (picking = !picking)}>
          <Icon name="sliders" size={18} />
        </button>
      {/if}
      {#if !session.limited}<a class="btn extensions" href="#/extensions">
        <Icon name="puzzle" size={18} />Extensions
        {#if extensionUpdates > 0}
          <span class="badge"><span class="sr">, updates available: </span>{extensionUpdates > 99 ? '99+' : extensionUpdates}</span>
        {/if}
      </a>{/if}
    </div>
  </div>

  <div class="pick">
    <form class="field" role="search" onsubmit={search}>
      <Icon name="search" size={18} stroke={3} />
      <input type="search" bind:value={words} placeholder={scope.field} aria-label={scope.field} enterkeyhint="search" />
    </form>
    <SearchIn {choices} current={scope.id} onpick={(id) => ((within = id), keep('searchIn', id))} />
  </div>

  <Notice {loading} {error} retry={load} />

  {#if !loading && !error}
    {#if sources.every((s) => s.id === '0')}
      <Notice>
        {#if session.limited}
          No online sources yet. An admin of this Mango picks yours.
        {:else}
          No online sources yet. Add a repository and install an extension to get some.
          <a class="btn spot" href="#/extensions">Open extensions</a>
        {/if}
      </Notice>
    {/if}
    {#if sources.length}
      {#if picking && langs.length > 1}
        <div class="tools" role="group" aria-label="Languages">
          <button class="btn pill" aria-pressed={chosen.length === 0} onclick={() => pickLangs([])}>All</button>
          {#each langs as lang (lang)}
            <button class="btn pill" aria-pressed={chosen.includes(lang)} onclick={() => toggleLang(lang)}>{langName(lang)}</button>
          {/each}
        </div>
      {/if}

      {#if pinned.length}
        <section>
          <div class="section-head"><h2 class="display caps">Pinned</h2></div>
          <ul class="rows">
            {#each pinned as source (source.id)}{@render row(source)}{/each}
          </ul>
        </section>
      {/if}

      <section>
        <div class="section-head">
          <h2 class="display caps">Sources</h2>
          {#if hiddenCount}
            <button class="btn" aria-pressed={showHidden} onclick={() => (showHidden = !showHidden)}>
              <Icon name="eyeoff" size={18} />Hidden ({hiddenCount})
            </button>
          {/if}
        </div>
        <ul class="rows">
          {#each others as source (source.id)}{@render row(source)}{/each}
        </ul>
        {#if others.length === 0 && pinned.length === 0 && folders.every((f) => f.sources.length === 0)}
          <Notice>No source matches the languages picked.</Notice>
        {/if}
      </section>

      {#each folders as folder (folder.name)}
        {#if folder.sources.length}
          <section>
            <div class="section-head"><h2 class="display">{folder.name}</h2></div>
            <ul class="rows">
              {#each folder.sources as source (source.id)}{@render row(source)}{/each}
            </ul>
          </section>
        {/if}
      {/each}
    {/if}
  {/if}
</div>

{#if filing}
  {@const source = filing}
  <MoveToFolder
    {source}
    folders={folders.map(({ name }) => ({ name, count: sources.filter((s) => s.folder === name).length }))}
    onmove={(folder) => change(source, { folder })}
    onclose={filed}
  />
{/if}

<style>
  .pick {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 20px;
  }

  form {
    flex: 1 1 260px;
    max-width: 560px;
  }

  /* The count of updates sits on the button's corner, as on a phone's app icon. */
  .extensions {
    position: relative;
  }

  .extensions .badge {
    position: absolute;
    top: -10px;
    right: -10px;
  }
</style>
