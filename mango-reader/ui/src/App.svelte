<script lang="ts">
  import Logo from './lib/Logo.svelte';
  import { tick } from 'svelte';
  import { get } from './lib/api';
  import { named } from './lib/named.svelte';
  import { display } from './lib/display.svelte';
  import Icon, { type IconName } from './lib/Icon.svelte';
  import Notice from './lib/Notice.svelte';
  import { carries } from './lib/obi/carry';
  import Menu from './lib/obi/Menu.svelte';
  import Tour from './lib/Tour.svelte';
  import { tour } from './lib/guide.svelte';
  import { ask, asksOn, loadPlan, plan } from './lib/plan.svelte';
  import { back, go, route } from './lib/router.svelte';
  import { loadSession, session } from './lib/session.svelte';
  import StorageFull from './lib/StorageFull.svelte';
  import { banded } from './lib/theme.svelte';
  import Undo from './lib/Undo.svelte';
  import { lazy } from './lib/lazy';
  import { loadVersion, version } from './lib/version.svelte';
  import SignIn from './routes/SignIn.svelte';
  import Downloads from './routes/Downloads.svelte';
  import UpdatesScreen from './routes/Updates.svelte';
  import Browse from './routes/Browse.svelte';
  import History from './routes/History.svelte';
  import Library from './routes/Library.svelte';
  import Search from './routes/Search.svelte';
  import Source from './routes/Source.svelte';
  import Title from './routes/Title.svelte';

  // Screens not every visit opens are fetched when first opened, so the first paint waits for less.
  // One that cannot be fetched reloads the page once, then says so (lib/lazy.ts).
  const later = {
    reader: lazy(() => import('./routes/Reader.svelte')),
    settings: lazy(() => import('./routes/Settings.svelte')),
    extensions: lazy(() => import('./routes/Extensions.svelte')),
    extension: lazy(() => import('./routes/Extension.svelte')),
    import: lazy(() => import('./routes/Import.svelte')),
    migrate: lazy(() => import('./routes/Migrate.svelte')),
    migrateMany: lazy(() => import('./routes/MigrateMany.svelte')),
    linkMany: lazy(() => import('./routes/LinkMany.svelte')),
    webView: lazy(() => import('./routes/WebView.svelte')),
    stats: lazy(() => import('./routes/Stats.svelte')),
    welcome: lazy(() => import('./routes/Welcome.svelte')),
  };

  $effect(carries);

  // `under` lists the first path segments that light the entry up.
  const NAV: { to: string; label: string; icon: IconName; under: string[] }[] = [
    { to: '/', label: 'Library', icon: 'book', under: ['', 'stats'] },
    { to: '/updates', label: 'Updates', icon: 'refresh', under: ['updates'] },
    { to: '/browse', label: 'Browse', icon: 'globe', under: ['browse', 'source', 'search', 'extensions', 'extension', 'web-view'] },
    { to: '/downloads', label: 'Downloads', icon: 'download', under: ['downloads'] },
    { to: '/history', label: 'History', icon: 'clock', under: ['history'] },
  ];

  const parts = $derived(route.path.split('/').filter(Boolean));
  const area = $derived(parts[0] ?? '');
  const menued = $derived(NAV.find((item) => item.under.includes(area)));
  // On a narrow screen the menu is a row of tabs along the bottom, under the thumb.
  const tabbed = $derived(display.tabs);
  // There a title is a screen of its own: it brings its own way back, and the menu makes room for its buttons.
  const pushed = $derived(tabbed && area === 'title');
  // Any other screen that is not one of the menu's gets a way back: an app on a phone's home screen has no other.
  const deep = $derived(tabbed && !NAV.some((item) => item.to === route.path));
  // How many buttons sit in the corner beside a screen's name, in Obi on a phone (lib/obi/Menu.svelte).
  const corner = $derived(1 + (session.account ? 1 : 0) + (display.value.incognito ? 1 : 0));
  // Unread chapters found lately, shown beside Updates. Looked up again on each change of screen.
  let fresh = $state(0);

  $effect(() => {
    void area;
    if (!session.signedIn) return;
    get<{ fresh: number }>('/updates/fresh')
      .then((updates) => (fresh = updates.fresh))
      .catch(() => {});
  });

  // Word of new chapters while Mango is open and in front: the service worker hands it here
  // instead of to the system (public/sw.js). It shows for a while, except over the reader;
  // the count beside Updates is asked again either way.
  let word = $state<{ title: string; body: string; url: string } | null>(null);
  let wordTimer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    if (!('serviceWorker' in navigator)) return;
    const hear = (event: MessageEvent) => {
      if (event.data?.type !== 'mango-push') return;
      get<{ fresh: number }>('/updates/fresh')
        .then((updates) => (fresh = updates.fresh))
        .catch(() => {});
      if (!event.data.shown) return;
      word = { title: event.data.note.title || 'Mango', body: event.data.note.body || '', url: event.data.note.url || '#/updates' };
      clearTimeout(wordTimer);
      wordTimer = setTimeout(() => (word = null), 12000);
    };
    navigator.serviceWorker.addEventListener('message', hear);
    return () => navigator.serviceWorker.removeEventListener('message', hear);
  });

  // A hosted reader's plan: wanted for its locks and the storage-full card, never waited for.
  // Asked again now and then as screens change, since the storage fills as downloads come in.
  $effect(() => {
    void area;
    if (session.signedIn && session.account) loadPlan();
  });

  // While the storage is full the card comes back on each screen, until room is made.
  $effect(() => {
    if (session.signedIn && asksOn(area)) ask();
  });

  // Whether a newer Mango is out: wanted for a mark on the settings button, never waited for.
  $effect(() => {
    if (session.signedIn) loadVersion().catch(() => {});
  });
  const news = $derived(version.info?.updateAvailable ?? false);

  // An invitation's link has done its work once its holder is in.
  $effect(() => {
    if (session.signedIn && area === 'join') go('/', true);
  });

  // What each screen is called where it has no name of its own (lib/named.svelte.ts).
  const AREAS: Record<string, string> = {
    '': 'Library',
    browse: 'Browse',
    updates: 'Updates',
    downloads: 'Downloads',
    history: 'History',
    settings: 'Settings',
    import: 'Import',
    stats: 'Stats',
    search: 'Search',
    migrate: 'Move',
    link: 'Link titles',
    source: 'Source',
    'web-view': 'Web view',
    extensions: 'Extensions',
    extension: 'Extension',
    title: 'Title',
    read: 'Reader',
  };
  const screenName = $derived(
    !session.signedIn
      ? session.signup
        ? 'Welcome'
        : 'Sign in'
      : named.path === route.path && named.text
        ? named.text
        : (AREAS[area] ?? 'Nothing here'),
  );

  $effect(() => {
    document.title = screenName === 'Library' ? 'Mango' : `${screenName} · Mango`;
  });

  // A new screen takes the focus to its heading, so a screen reader says where it now is and
  // the keyboard starts from the top, not from the link that was pressed. Moving within a
  // screen (Settings' sections, a search's words) does not count, nor does the first screen.
  const screen = $derived(area + (['title', 'source', 'extension', 'migrate', 'web-view'].includes(area) ? '/' + parts.slice(1).join('/') : ''));
  let mainEl = $state<HTMLElement>();
  let firstScreen = true;
  let looking = 0;

  /** Focuses the screen's heading once it is there, or the screen itself after a while without one. */
  function focusScreen() {
    const mine = ++looking;
    const until = performance.now() + 2000;
    const step = () => {
      if (mine !== looking || !mainEl) return;
      // The screen already put the focus somewhere of its own, such as a search field.
      if (mainEl.contains(document.activeElement) && document.activeElement !== mainEl) return;
      const heading = mainEl.querySelector<HTMLElement>('h1');
      if (heading) {
        heading.tabIndex = -1;
        heading.focus({ preventScroll: true });
      } else if (performance.now() > until) mainEl.focus({ preventScroll: true });
      else requestAnimationFrame(step);
    };
    tick().then(step);
  }

  $effect(() => {
    void screen;
    if (!session.signedIn || area === 'read') return;
    if (firstScreen) {
      firstScreen = false;
      return;
    }
    focusScreen();
  });

  /** A press on the tab already open goes back to its top, as in a phone's own apps. */
  function again(event: MouseEvent, to: string) {
    if (route.path !== to) return;
    event.preventDefault();
    scrollTo({ top: 0, behavior: 'smooth' });
  }
</script>

{#snippet badge()}
  {#if fresh > 0}<span class="badge"><span class="sr">New chapters: </span>{fresh > 99 ? '99+' : fresh}</span>{/if}
{/snippet}

{#if !session.known}
  {#if session.error}
    <div class="page"><Notice error={session.error} retry={loadSession} /></div>
  {/if}
{:else if !session.signedIn}
  {#if session.signup}
    {#await later.welcome() then { default: Welcome }}<Welcome />{/await}
  {:else}
    <SignIn />
  {/if}
{:else if area === 'read' && parts[1]}
  {#await later.reader() then { default: Reader }}
    {#key parts[1]}
      <Reader id={Number(parts[1])} />
    {/key}
  {/await}
{:else}
  <div class="shell" class:tabbed={tabbed && !pushed} class:obi={banded()} style:--corner={tabbed && !deep ? `${corner * 44}px` : null}>
    <button class="btn skip" onclick={() => focusScreen()}>Skip to content</button>
    {#if banded()}
      {#if !pushed}<Menu part="top" items={NAV} current={menued?.to} {deep} at={route.path} {news} {fresh} />{/if}
    {:else if !pushed}
      <header class="top">
        {#if deep}
          <button class="btn icon" aria-label="Back" onclick={() => back()}><Icon name="back" stroke={3} /></button>
        {/if}
        <a class="home" href="#/" aria-label="Mango home"><Logo alone={deep} /></a>
        {#if display.value.incognito}
          <a class="tag ink incognito" href="#/settings/appearance" title="Reading here leaves no trace. Turn it off in Settings.">Incognito</a>
        {/if}
        {#if !tabbed}
          <nav aria-label="Primary">
            {#each NAV as item (item.to)}
              <a href="#{item.to}" aria-current={item === menued ? 'page' : undefined}>
                {item.label}
                {#if item.to === '/updates'}{@render badge()}{/if}
              </a>
            {/each}
          </nav>
        {/if}
        <!-- Only where whoever runs this Mango keeps accounts: the account tab of Settings, which leads to their page. -->
        {#if session.account}
          <a class="btn icon account" href="#/settings/account" aria-label="Your account" title="Your account" aria-current={area === 'settings' && parts[1] === 'account' ? 'page' : undefined}><Icon name="user" /></a>
        {/if}
        <a class="btn icon settings" href="#/settings" aria-label={news ? 'Settings: a newer Mango is out' : 'Settings'} aria-current={area === 'settings' && !(session.account && parts[1] === 'account') ? 'page' : undefined}>
          <Icon name="sliders" />
          {#if news}<span class="news" aria-hidden="true"></span>{/if}
        </a>
      </header>
    {/if}

    <main bind:this={mainEl} tabindex="-1">
      {#if area === ''}
        <Library />
      {:else if area === 'browse'}
        <Browse />
      {:else if area === 'updates'}
        <UpdatesScreen />
      {:else if area === 'downloads'}
        <Downloads />
      {:else if area === 'history'}
        <History />
      {:else if area === 'settings'}
        {#await later.settings() then { default: Settings }}<Settings />{/await}
      {:else if area === 'import'}
        {#await later.import() then { default: Import }}<Import />{/await}
      {:else if area === 'stats'}
        {#await later.stats() then { default: Stats }}<Stats />{/await}
      {:else if area === 'search'}
        {#key route.query.toString()}
          <Search
            q={route.query.get('q') ?? ''}
            from={Number(route.query.get('for')) || null}
            merge={Number(route.query.get('merge')) || null}
            everywhere={route.query.get('in') === 'all'}
          />
        {/key}
      {:else if area === 'migrate' && parts[1] === 'many'}
        {#await later.migrateMany() then { default: MigrateMany }}
          {#key route.query.toString()}
            <MigrateMany ids={(route.query.get('ids') ?? '').split(',').map(Number).filter(Boolean)} />
          {/key}
        {/await}
      {:else if area === 'migrate' && parts[1] && parts[2]}
        {#await later.migrate() then { default: Migrate }}
          {#key route.path}
            <Migrate from={Number(parts[1])} to={Number(parts[2])} />
          {/key}
        {/await}
      {:else if area === 'link' && parts[1]}
        {#await later.linkMany() then { default: LinkMany }}
          {#key parts[1]}
            <LinkMany tracker={Number(parts[1])} />
          {/key}
        {/await}
      {:else if area === 'source' && parts[1]}
        {#key parts[1]}
          <Source id={parts[1]} />
        {/key}
      {:else if area === 'web-view' && parts[1]}
        {#await later.webView() then { default: WebView }}
          {#key parts[1]}
            <WebView id={parts[1]} />
          {/key}
        {/await}
      {:else if area === 'extensions'}
        {#await later.extensions() then { default: Extensions }}<Extensions />{/await}
      {:else if area === 'extension' && parts[1]}
        {#await later.extension() then { default: Extension }}
          {#key parts[1]}
            <Extension pkg={parts[1]} />
          {/key}
        {/await}
      {:else if area === 'title' && parts[1]}
        {#key parts[1]}
          <Title id={Number(parts[1])} />
        {/key}
      {:else}
        <div class="page">
          <h1 class="display">Nothing here</h1>
          <p><a class="btn" href="#/">Back to the start</a></p>
        </div>
      {/if}
    </main>

    {#if banded()}
      {#if tabbed && !pushed}<Menu part="tabs" items={NAV} current={menued?.to} {fresh} {again} />{/if}
    {:else if tabbed && !pushed}
      <nav class="tabs" aria-label="Primary">
        {#each NAV as item (item.to)}
          <a href="#{item.to}" aria-current={item === menued ? 'page' : undefined} onclick={(e) => again(e, item.to)}>
            <Icon name={item.icon} size={22} />
            <span class="label">{item.label}</span>
            {#if item.to === '/updates'}{@render badge()}{/if}
          </a>
        {/each}
      </nav>
    {/if}
  </div>
  <Undo />
{/if}

{#if word && session.signedIn && area !== 'read'}
  <div class="heard afloat rises" role="status">
    <strong class="display">{word.title}</strong>
    <span>{word.body}</span>
    <div class="acts">
      <a class="btn ink" href={word.url} onclick={() => (word = null)}>Open</a>
      <button class="btn" onclick={() => (word = null)}>Dismiss</button>
    </div>
  </div>
{/if}

{#if plan.asking && session.signedIn && area !== 'read'}
  <StorageFull />
{/if}

{#if tour.open && session.signedIn && area !== 'read'}
  <Tour />
{/if}

<style>
  .home {
    display: flex;
    align-items: center;
    min-height: 44px;
    color: inherit;
    text-decoration: none;
  }

  /* Word of new chapters while Mango is in front, in place of the system's notification. */
  .heard {
    right: calc(16px + env(safe-area-inset-right, 0px));
    z-index: 40;
    display: grid;
    gap: 8px;
    width: min(360px, calc(100vw - 32px));
    padding: 14px 16px;
  }

  .heard span {
    white-space: pre-line;
    max-height: 7.5em;
    overflow: hidden;
  }

  .heard .acts {
    display: flex;
    gap: 8px;
  }

  /* Everything but the reader. The size picked for this device scales it whole. */
  .shell {
    zoom: var(--zoom);
    padding: 0 var(--safe-right) 0 var(--safe-left);
  }

  .shell.tabbed {
    --tabs: calc(59px + var(--safe-bottom));
  }

  .shell.obi {
    position: relative;
  }

  .shell.obi.tabbed {
    --tabs: calc(64px + var(--safe-bottom));
  }

  main {
    padding-bottom: var(--tabs);
  }

  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 28px;
    padding: 14px var(--gutter);
    border-bottom: var(--part);
  }

  .incognito {
    flex: none;
  }

  /* The menu stays on one line and scrolls sideways if it must. */
  nav {
    display: flex;
    flex: 1 1 auto;
    gap: 4px;
    min-width: 0;
    overflow-x: auto;
  }

  nav a {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    min-height: 44px;
    padding: 0 14px;
    font-size: 13px;
    font-weight: 900;
    letter-spacing: calc(0.08em * var(--loose));
    text-transform: var(--capitals);
  }

  nav a[aria-current='page'] {
    background: var(--ink);
    color: var(--paper);
  }

  /* Against the far edge, whatever stands before it. */
  .settings {
    position: relative;
    margin-left: auto;
  }

  /* With the account's button there, it takes the push to the right, and settings sits beside it. */
  .account {
    margin-left: auto;
  }

  .account + .settings {
    margin-left: 0;
  }

  .news {
    position: absolute;
    top: -6px;
    right: -6px;
    width: 14px;
    height: 14px;
    border: var(--frame-thin);
    border-radius: 50%;
    background: var(--spot);
  }

  @media (max-width: 640px) {

    nav {
      order: 3;
      flex-basis: 100%;
      flex-wrap: nowrap;
      overflow-x: auto;
    }
  }

  /* ---------- the menu along the bottom ---------- */

  /* With it there, the top is one line: the way back or the name, and the settings. */
  .tabbed .top {
    flex-wrap: nowrap;
    gap: 10px;
    padding: 10px var(--gutter);
  }

  .tabs {
    position: fixed;
    right: 0;
    bottom: 0;
    left: 0;
    z-index: 6;
    display: grid;
    grid-auto-columns: minmax(0, 1fr);
    grid-auto-flow: column;
    gap: 0;
    padding: 0 var(--safe-right) var(--safe-bottom) var(--safe-left);
    overflow: visible;
    border-top: var(--part);
    background: var(--paper);
    user-select: none;
    -webkit-touch-callout: none;
  }

  .tabs a {
    position: relative;
    flex-direction: column;
    justify-content: center;
    gap: 3px;
    min-height: 56px;
    padding: 0 2px;
    /* The names keep to their tabs: on a small screen at a large size they stop growing. */
    font-size: min(10px, calc(2.6vw / var(--zoom)));
    letter-spacing: calc(0.04em * var(--loose));
  }

  .tabs a:focus-visible {
    outline-offset: -5px;
  }

  .label {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tabs .badge {
    position: absolute;
    top: 3px;
    left: calc(50% + 4px);
    min-width: 20px;
    height: 20px;
    padding: 0 5px;
    font-size: 11px;
  }
</style>
