<script lang="ts">
  import { get, message, send, type CatalogItem, type Installed, type Store } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import Notice from '../lib/Notice.svelte';
  import { route } from '../lib/router.svelte';
  import { ago, langName, whenVisible } from '../lib/util';

  const PAGE = 60;

  let stores = $state<Store[]>([]);
  let installed = $state<Installed[]>([]);
  let items = $state<CatalogItem[]>([]);
  let total = $state(0);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let url = $state('');
  // Updates leads here with the name of a source whose extension is missing.
  let text = $state(route.query.get('q') ?? '');
  let lang = $state('');
  let nsfw = $state(false);
  // What is being worked on, by a key such as "install:pkg", so its button can say so.
  let busy = $state<Record<string, boolean>>({});
  // A destructive button asks once more before it acts.
  let sure = $state('');
  let asked = 0;

  const updates = $derived(installed.filter((e) => e.updateAvailable).length);

  async function attempt(key: string, work: () => Promise<unknown>) {
    busy[key] = true;
    error = null;
    try {
      await work();
    } catch (e) {
      error = message(e);
    }
    busy[key] = false;
  }

  function confirmed(key: string): boolean {
    if (sure === key) {
      sure = '';
      return true;
    }
    sure = key;
    const mine = ++asked;
    setTimeout(() => mine === asked && (sure = ''), 4000);
    return false;
  }

  // The search the list shows, and a count of searches started. An answer to an older search,
  // slower than a newer one, is dropped; "load more" asks for more of the search shown, never
  // of a filter typed since.
  let shownQuery = '';
  let searches = 0;

  async function loadCatalog(fresh: boolean) {
    const offset = fresh ? 0 : items.length;
    const content = nsfw ? '&content=safe,mixed,nsfw' : '';
    const query = fresh ? `q=${encodeURIComponent(text)}&lang=${encodeURIComponent(lang.trim())}${content}` : shownQuery;
    const mine = fresh ? ++searches : searches;
    const page = await get<{ items: CatalogItem[]; total: number }>(`/catalog?state=available&limit=${PAGE}&offset=${offset}&${query}`);
    if (mine !== searches) return;
    shownQuery = query;
    items = fresh ? page.items : [...items, ...page.items];
    total = page.total;
  }

  async function loadAll() {
    const [s, e] = await Promise.all([get<{ stores: Store[] }>('/stores'), get<{ extensions: Installed[] }>('/extensions')]);
    stores = s.stores;
    installed = e.extensions;
    await loadCatalog(true);
  }

  attempt('load', loadAll).then(() => (loading = false));

  let typing: ReturnType<typeof setTimeout>;
  function filter() {
    clearTimeout(typing);
    typing = setTimeout(() => attempt('catalog', () => loadCatalog(true)), 250);
  }

  function addStore(event: SubmitEvent) {
    event.preventDefault();
    attempt('add', async () => {
      await send('POST', '/stores', { url: url.trim() });
      url = '';
      await loadAll();
    });
  }

  const refreshStore = (store: Store) => attempt(`refresh:${store.id}`, async () => { await send('POST', `/stores/${store.id}/refresh`); await loadAll(); });
  const acceptKey = (store: Store) => confirmed(`key:${store.id}`) && attempt(`key:${store.id}`, async () => { await send('POST', `/stores/${store.id}/accept-key`); await loadAll(); });
  const removeStore = (store: Store) => confirmed(`store:${store.id}`) && attempt(`store:${store.id}`, async () => { await send('DELETE', `/stores/${store.id}`); await loadAll(); });
  const install = (pkg: string, store?: number | null) => attempt(`install:${pkg}`, async () => { await send('POST', `/extensions/${pkg}/install${store ? `?store=${store}` : ''}`); await loadAll(); });
  const remove = (pkg: string) => confirmed(`remove:${pkg}`) && attempt(`remove:${pkg}`, async () => { await send('DELETE', `/extensions/${pkg}`); await loadAll(); });

  // Updating: the extensions still waiting their turn in "Update all", how far it got, the
  // version each one updated to, and why one could not be updated.
  let queued = $state<string[]>([]);
  let progress = $state<{ done: number; total: number; name: string } | null>(null);
  let updated = $state<Record<string, string>>({});
  let failed = $state<Record<string, string>>({});

  /** Updates one extension and puts what it is now in its row. Answers whether it worked. */
  async function updateOne(ext: Installed): Promise<boolean> {
    const key = `install:${ext.pkg}`;
    busy[key] = true;
    delete failed[ext.pkg];
    try {
      const now = await send<Installed>('POST', `/extensions/${ext.pkg}/install${ext.storeId ? `?store=${ext.storeId}` : ''}`);
      updated[ext.pkg] = now.versionName;
      installed = installed.map((e) => (e.pkg === now.pkg ? now : e));
      return true;
    } catch (e) {
      failed[ext.pkg] = message(e);
      return false;
    } finally {
      busy[key] = false;
    }
  }

  async function update(ext: Installed) {
    if (await updateOne(ext)) await attempt('reload', loadAll);
  }

  // One extension after another, as the server would, so that each row can say where it is.
  async function updateAll() {
    const due = installed.filter((e) => e.updateAvailable);
    if (!due.length || progress) return;
    error = null;
    failed = {};
    queued = due.map((e) => e.pkg);
    let done = 0;
    for (const ext of due) {
      progress = { done, total: due.length, name: ext.name };
      queued = queued.filter((pkg) => pkg !== ext.pkg);
      await updateOne(ext);
      done += 1;
    }
    progress = null;
    await attempt('reload', loadAll);
    const failures = due.filter((e) => failed[e.pkg]).length;
    if (failures) error = `${failures} of ${due.length} ${due.length === 1 ? 'extension' : 'extensions'} could not be updated. The reason is beside each one.`;
  }

  function langs(list: string[]): string {
    const shown = list.slice(0, 3).map(langName).join(', ');
    return list.length > 3 ? `${shown} +${list.length - 3}` : shown;
  }
</script>

<div class="page">
  <div class="page-head">
    <h1 class="display caps">Extensions</h1>
    <strong>{installed.length} installed · {stores.length} {stores.length === 1 ? 'repository' : 'repositories'}</strong>
  </div>

  <Notice {loading} {error} />

  {#if !loading}
    <section>
      <div class="section-head"><h2 class="display caps">Repositories</h2></div>
      <ul class="rows">
        {#each stores as store (store.id)}
          <li class="store">
            <span class="main">
              <strong>{store.name}</strong>
              <span>{store.extensions} extensions{store.checkedAt ? ` · checked ${ago(store.checkedAt)}` : ''}</span>
              {#if store.error && !store.keyChanged}<span>Last check failed: {store.error}</span>{/if}
            </span>
            <span class="tools">
              <button
                class="btn icon"
                aria-label="Check {store.name} for new versions"
                disabled={busy[`refresh:${store.id}`]}
                aria-busy={busy[`refresh:${store.id}`]}
                onclick={() => refreshStore(store)}
              >
                {#if busy[`refresh:${store.id}`]}<span class="spinner" aria-hidden="true"></span>{:else}<Icon name="refresh" />{/if}
              </button>
              <button class="btn" disabled={busy[`store:${store.id}`]} onclick={() => removeStore(store)}>
                <Icon name="trash" size={18} />{sure === `store:${store.id}` ? 'Really remove?' : 'Remove'}
              </button>
            </span>
            {#if store.keyChanged}
              <div class="panel warning" role="alert">
                <strong>This repository now signs with a different key.</strong>
                <span>
                  Nothing is installed or updated from it until you decide. Accept the new key only if the repository announced the change; otherwise
                  someone may be passing off their own extensions as the repository's.
                </span>
                <code>pinned {store.signingKey}</code>
                <code>offered {store.offeredKey}</code>
                <button class="btn" disabled={busy[`key:${store.id}`]} onclick={() => acceptKey(store)}>
                  {sure === `key:${store.id}` ? 'Really trust the new key?' : 'Accept the new key'}
                </button>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
      <form class="add" onsubmit={addStore}>
        <label class="field">
          <span class="sr">Address of a repository's repo.json or index.pb</span>
          <Icon name="plus" size={18} stroke={3} />
          <input type="url" bind:value={url} placeholder="https://…/index.pb" required />
        </label>
        <button class="btn ink" disabled={busy.add}>{busy.add ? 'Adding…' : 'Add repository'}</button>
      </form>
    </section>

    {#if installed.length}
      <section>
        <div class="section-head">
          <h2 class="display caps">Installed</h2>
          {#if updates || progress}
            <button class="btn spot" disabled={!!progress} aria-busy={!!progress} onclick={updateAll}>
              {#if progress}
                <span class="spinner" aria-hidden="true"></span>Updating {progress.done + 1} of {progress.total}…
              {:else}
                Update all ({updates})
              {/if}
            </button>
          {/if}
        </div>
        {#if progress}
          <div class="working" role="status">
            <span class="bar" style:transform="scaleX({progress.done / progress.total})"></span>
            <span class="what">Updating {progress.name}. Keep this tab open until the rest are done.</span>
          </div>
        {/if}
        <ul class="rows">
          {#each installed as ext (ext.pkg)}
            <li class="installed">
              <a class="main" href="#/extension/{ext.pkg}">
                <strong>{ext.name}{#if updated[ext.pkg] && !ext.updateAvailable}<span class="tag spot updated">Updated</span>{/if}</strong>
                <span>
                  {ext.versionName} · {ext.sources.length} {ext.sources.length === 1 ? 'source' : 'sources'}{ext.storeId === null ? ' · its repository was removed' : ''}
                </span>
              </a>
              <span class="tools">
                {#if ext.contentWarning >= 3}<span class="tag">18+</span>{/if}
                <a class="btn icon" href="#/extension/{ext.pkg}" aria-label="Settings for {ext.name}" title="Settings"><Icon name="sliders" size={18} /></a>
                {#if busy[`install:${ext.pkg}`]}
                  <button class="btn spot" disabled aria-busy="true"><span class="spinner" aria-hidden="true"></span>Updating…</button>
                {:else if queued.includes(ext.pkg)}
                  <button class="btn" disabled>Waiting…</button>
                {:else if ext.updateAvailable}
                  <button class="btn spot" disabled={!!progress} onclick={() => update(ext)}>Update to {ext.availableVersion}</button>
                {/if}
                <button class="btn" disabled={busy[`remove:${ext.pkg}`]} onclick={() => remove(ext.pkg)}>
                  {sure === `remove:${ext.pkg}` ? 'Really remove?' : 'Remove'}
                </button>
              </span>
              {#if failed[ext.pkg]}<p class="failed">Could not update: {failed[ext.pkg]}</p>{/if}
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    {#if stores.length}
      <section>
        <div class="section-head">
          <h2 class="display caps">Available</h2>
          <div class="tools">
            <label class="field find">
              <span class="sr">Find an extension</span>
              <Icon name="search" size={18} stroke={3} />
              <input type="search" bind:value={text} oninput={filter} placeholder="Find an extension" />
            </label>
            <label class="field code">
              <span class="sr">Language codes, comma separated</span>
              <input bind:value={lang} oninput={filter} placeholder="en, ja" />
            </label>
            <button class="btn" aria-pressed={nsfw} onclick={() => ((nsfw = !nsfw), filter())}>Show 18+</button>
          </div>
        </div>
        <p class="muted count">{total} {total === 1 ? 'extension' : 'extensions'}{nsfw ? '' : ', 18+ hidden'}</p>
        <ul class="rows cells">
          {#each items as item (`${item.storeId}:${item.pkg}`)}
            <li>
              <span class="main">
                <strong>{item.name}</strong>
                <span>{item.versionName} · {langs(item.languages)} · {item.sourceCount} {item.sourceCount === 1 ? 'source' : 'sources'}</span>
              </span>
              <span class="tools">
                {#if item.contentWarning >= 3}<span class="tag">18+</span>{/if}
                <button class="btn go" disabled={!item.installable || busy[`install:${item.pkg}`]} aria-busy={busy[`install:${item.pkg}`]} onclick={() => install(item.pkg, item.storeId)}>
                  {#if !item.installable}
                    APK only
                  {:else if busy[`install:${item.pkg}`]}
                    <span class="spinner" aria-hidden="true"></span>Installing…
                  {:else}
                    Install
                  {/if}
                </button>
              </span>
            </li>
          {/each}
        </ul>
        {#if items.length < total}
          <!-- Made anew after each load: in columns a load may not push it out of sight, and it is only asked once per sighting. -->
          {#key items.length}
            <div class="more" use:whenVisible={() => !busy.catalog && attempt('catalog', () => loadCatalog(false))}>
              <button class="btn" disabled={busy.catalog} onclick={() => attempt('catalog', () => loadCatalog(false))}>Load more</button>
            </div>
          {/key}
        {/if}
      </section>
    {:else}
      <Notice>Add a repository above to see the extensions it offers.</Notice>
    {/if}
  {/if}
</div>

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* A wide window puts a name far from its button. Every other row is shaded, so the eye can
     follow one across, and the row under the pointer is lit together with its button. */
  .rows > li {
    padding-inline: 10px;
  }

  .rows:not(.cells) > li:nth-child(even) {
    background: color-mix(in srgb, var(--ink) 12%, transparent);
  }

  /* The long list takes as many columns as fit, so that a button is never far from its name:
     each pair is boxed together instead. */
  .cells {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(340px, 100%), 1fr));
    gap: 10px;
  }

  .cells > li {
    border: 2px solid var(--ink);
  }

  .cells .tools {
    flex: none;
    flex-wrap: nowrap;
  }

  .rows > li:focus-within {
    background: color-mix(in srgb, var(--spot) 30%, var(--surface));
  }

  .rows > li:focus-within .go:not(:disabled) {
    background: var(--spot);
    color: var(--on-spot);
  }

  @media (hover: hover) {
    .rows > li:hover {
      background: color-mix(in srgb, var(--spot) 30%, var(--surface));
    }

    .rows > li:hover .go:not(:disabled) {
      background: var(--spot);
      color: var(--on-spot);
    }
  }

  .store {
    flex-wrap: wrap;
  }

  .warning {
    display: flex;
    flex: 1 1 100%;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    margin: 8px 8px 12px 0;
    padding: 16px;
  }

  code {
    font-size: 12px;
    overflow-wrap: anywhere;
  }

  .add {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    padding-top: 8px;
  }

  .add .field {
    flex: 1 1 280px;
  }

  .find {
    flex: 1 1 220px;
  }

  .code {
    flex: 0 1 110px;
  }

  .count {
    font-size: 13px;
    font-weight: 700;
  }

  .more {
    display: flex;
    justify-content: center;
    padding-top: 12px;
  }

  /* How far "Update all" got: a bar that fills as each extension is done, and what is being
     updated now. */
  .working {
    position: relative;
    overflow: hidden;
    padding: 10px 12px;
    border: 2px solid var(--ink);
    background: var(--surface);
  }

  .working .bar {
    position: absolute;
    inset: 0 auto 0 0;
    background: color-mix(in srgb, var(--spot) 45%, transparent);
    transform-origin: left;
    transition: transform 0.3s ease-out;
  }

  .working .what {
    position: relative;
    font-size: 13px;
    font-weight: 700;
  }

  /* Why an update failed takes a line of its own under the row, as wide as the row. */
  .installed {
    flex-wrap: wrap;
  }

  .failed {
    flex: 1 1 100%;
    padding-bottom: 10px;
    font-size: 13px;
    font-weight: 700;
  }

  /* "Updated" sits after the name, out of the way of the buttons. */
  .updated {
    margin-left: 8px;
    padding: 0 6px;
    font-size: 10px;
    vertical-align: 2px;
  }

  @media (prefers-reduced-motion: reduce) {
    .working .bar {
      transition: none;
    }
  }
</style>
