<!-- The menu in Obi: a row of panels cut on the slant, each with an edge in its own part's color;
     the open one is all of it. The screens under them share one paper. Along the top, or as tabs along the bottom, where the
     top keeps only what belongs in a corner: the screen's own name stands there instead of a bar. -->
<script lang="ts">
  import type { Area } from '../colors';
  import { display } from '../display.svelte';
  import Icon, { type IconName } from '../Icon.svelte';
  import Logo from '../Logo.svelte';
  import { back } from '../router.svelte';
  import { session } from '../session.svelte';

  let {
    part,
    items,
    current,
    deep = false,
    at = '',
    news = false,
    fresh,
    again,
  }: {
    part: 'top' | 'tabs';
    items: { to: string; label: string; icon: IconName }[];
    /** Where the open screen belongs in the menu, when it does. */
    current?: string;
    /** The screen is not one of the menu's own, and needs a way back. */
    deep?: boolean;
    /** The open screen's path, for the marks on account and settings. */
    at?: string;
    news?: boolean;
    fresh: number;
    /** A press on a tab, which may already be the open one. */
    again?: (event: MouseEvent, to: string) => void;
  } = $props();

  const areaOf = (label: string) => label.toLowerCase() as Area;
  const onAccount = $derived(!!session.account && at === '/settings/account');
</script>

{#snippet links(size: number)}
  {#each items as item (item.to)}
    <a href="#{item.to}" style:--own="var(--tab-{areaOf(item.label)})" aria-current={item.to === current ? 'page' : undefined} onclick={(e) => again?.(e, item.to)}>
      <span class="icon"><Icon name={item.icon} {size} /></span>
      <span class="label">{item.label}</span>
      {#if item.to === '/updates' && fresh > 0}<span class="count"><span class="sr">New chapters: </span>{fresh > 99 ? '99+' : fresh}</span>{/if}
    </a>
  {/each}
{/snippet}

{#snippet corner()}
  {#if display.value.incognito}
    <a class="btn icon" href="#/settings/appearance" aria-label="Incognito" title="Reading here leaves no trace. Turn it off in Settings."><Icon name="eyeoff" size={22} /></a>
  {/if}
  <!-- Only where whoever runs this Mango keeps accounts: the account tab of Settings, which leads to their page. -->
  {#if session.account}
    <a class="btn icon" href="#/settings/account" aria-label="Your account" title="Your account" aria-current={onAccount ? 'page' : undefined}><Icon name="user" size={22} /></a>
  {/if}
  <a class="btn icon" href="#/settings" aria-label={news ? 'Settings: a newer Mango is out' : 'Settings'} aria-current={at.startsWith('/settings') && !onAccount ? 'page' : undefined}>
    <Icon name="sliders" size={22} />
    {#if news}<span class="news" aria-hidden="true"></span>{/if}
  </a>
{/snippet}

{#if part === 'tabs'}
  <nav class="tabs" aria-label="Primary">{@render links(23)}</nav>
{:else if display.tabs}
  <header class="small" class:deep>
    {#if deep}
      <button class="btn icon" aria-label="Back" onclick={() => back()}><Icon name="back" size={24} stroke={3} /></button>
    {/if}
    <span class="corner">{@render corner()}</span>
  </header>
{:else}
  <header class="top">
    <a class="home" href="#/" aria-label="Mango home"><Logo /></a>
    <nav class="row" aria-label="Primary">{@render links(19)}</nav>
    <span class="corner">{@render corner()}</span>
  </header>
{/if}

<style>
  .top {
    display: flex;
    align-items: stretch;
    gap: 0 18px;
    padding: 0 var(--gutter);
    background: var(--bar);
    color: var(--on-bar);
  }

  .home {
    display: flex;
    flex: none;
    align-items: center;
    min-height: 64px;
  }

  /* The mark and the name alone, on the menu's own ground. */
  .home :global(.kana) {
    display: none;
  }

  .home :global(.dot) {
    width: 26px;
    height: 26px;
    border: 3px solid var(--on-bar);
  }

  .home :global(.word) {
    font-size: 23px;
  }

  .corner {
    display: flex;
    flex: none;
    align-items: center;
    margin: 0 -11px 0 auto;
  }

  .corner .btn {
    position: relative;
  }

  .news {
    position: absolute;
    top: 7px;
    right: 7px;
    width: 10px;
    height: 10px;
    background: var(--spot);
    box-shadow: 0 0 0 2px var(--bar);
  }

  .top :focus-visible,
  .tabs :focus-visible {
    outline-color: var(--on-bar);
    outline-offset: -5px;
  }

  .top .corner .btn[aria-current='page'] {
    border-color: transparent;
    background: var(--tab-library);
    color: var(--bar);
  }

  /* ---------- the panels ---------- */

  /* One line, which scrolls sideways if it must. */
  .row {
    display: flex;
    min-width: 0;
    padding-left: 12px;
    overflow: auto hidden;
    scrollbar-width: none;
  }

  nav a {
    position: relative;
    display: flex;
    flex: none;
    align-items: center;
    gap: 9px;
    height: 64px;
    margin-left: -12px;
    padding: 0 29px 0 30px;
    /* Cut, so its focus ring is drawn inside. */
    clip-path: polygon(16px 0, 100% 0, calc(100% - 16px) 100%, 0 100%);
    background: var(--fill);
    color: var(--on-bar);
    font-size: 15px;
    font-weight: 900;
    white-space: nowrap;
  }

  .icon {
    display: flex;
    color: var(--own);
  }

  nav a::after {
    content: '';
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    height: 5px;
    background: var(--own);
  }

  nav a[aria-current='page'] {
    background: var(--own);
    color: var(--bar);
  }

  nav a[aria-current='page'] .icon {
    color: inherit;
  }

  nav a[aria-current='page']:focus-visible {
    outline-color: var(--bar);
  }

  nav a[aria-current='page']::after {
    display: none;
  }

  /* A tab that is opened comes up like one between the pages of a book. */
  @media (prefers-reduced-motion: no-preference) {
    nav a[aria-current='page'] {
      animation: opened 0.3s var(--spring);
    }
  }

  @keyframes opened {
    from {
      transform: translateY(14px);
    }
  }

  .count {
    padding: 3px 6px 4px;
    background: var(--spot);
    color: var(--on-spot);
    font: 400 12px/1 'Dela Gothic One', 'Arial Black', sans-serif;
  }

  /* Between a phone's width and room for it all, the names stand closer. */
  @media (max-width: 1080px) {
    nav a {
      gap: 7px;
      padding: 0 22px 0 24px;
      font-size: 14px;
    }
  }

  @media (max-width: 900px) {
    .row .icon {
      display: none;
    }
  }

  @media (hover: hover) {
    nav a:not([aria-current='page']):hover {
      background: color-mix(in srgb, var(--fill) 84%, var(--on-bar));
    }
  }

  /* ---------- a phone ---------- */

  /* No bar over a screen of the menu's own: it starts with its name, and the corner sits beside that. */
  .small {
    position: absolute;
    top: 10px;
    right: calc(var(--gutter) + var(--safe-right));
    z-index: 4;
    display: flex;
  }

  .small.deep {
    position: relative;
    top: 0;
    right: 0;
    align-items: center;
    padding: 6px var(--gutter) 0 calc(var(--gutter) - 11px);
  }

  .tabs {
    position: fixed;
    right: 0;
    bottom: 0;
    left: 0;
    z-index: 6;
    display: flex;
    padding: 0 var(--safe-right) var(--safe-bottom) var(--safe-left);
    background: var(--bar);
    user-select: none;
    -webkit-touch-callout: none;
  }

  .tabs a {
    flex: 1 1 0;
    flex-direction: column;
    justify-content: center;
    gap: 4px;
    min-width: 0;
    margin-left: -7px;
    padding: 4px 6px 0;
    clip-path: polygon(10px 0, 100% 0, calc(100% - 10px) 100%, 0 100%);
    /* The names keep to their tabs: on a small screen at a large size they stop growing. */
    font-size: min(11px, calc(2.75vw / var(--zoom)));
  }

  .tabs a:first-child {
    margin-left: 0;
    clip-path: polygon(0 0, 100% 0, calc(100% - 10px) 100%, 0 100%);
  }

  .tabs a:last-child {
    clip-path: polygon(10px 0, 100% 0, 100% 100%, 0 100%);
  }

  .tabs a::after {
    top: 0;
    bottom: auto;
    height: 4px;
  }

  .tabs .count {
    position: absolute;
    top: 8px;
    left: calc(50% + 8px);
    padding: 2px 4px 3px;
    font-size: 10px;
  }

  @media (forced-colors: active) {
    nav a {
      clip-path: none;
    }
  }
</style>
