<!-- A window with the folders of sources: one press picks one. Many of them have a field to find one by its name. -->
<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import { display } from './display.svelte';
  import Icon from './Icon.svelte';

  let {
    title,
    note,
    folders,
    current,
    onpick,
    onclose,
    children,
  }: {
    title: string;
    /** What the title is about, under it. */
    note?: string;
    /** Every folder with how many sources are in it. */
    folders: { name: string; count: number }[];
    current: string | null;
    onpick: (folder: string) => void;
    onclose?: () => void;
    /** What stands under the list. It is given what closes the window. */
    children?: Snippet<[() => void]>;
  } = $props();

  /** More than this many are not taken in at a glance. */
  const MANY = 8;

  let dialog: HTMLDialogElement;
  let sought = $state('');
  const many = $derived(folders.length > MANY);
  const found = $derived(folders.filter((f) => f.name.toLowerCase().includes(sought.trim().toLowerCase())));
  const close = () => dialog.close();

  onMount(() => {
    dialog.showModal();
    // A field brings up a phone's keyboard over the list, so there the list has the focus first.
    const first = '.folders [aria-pressed="true"], .folders button';
    dialog.querySelector<HTMLElement>(!folders.length || (many && !display.narrow) ? 'input' : first)?.focus();
    dialog.querySelector('.folders [aria-pressed="true"]')?.scrollIntoView({ block: 'nearest' });
  });

  function pick(folder: string) {
    onpick(folder);
    close();
  }

  /** Enter takes the only one left. */
  function key(event: KeyboardEvent) {
    if (event.key !== 'Enter' || found.length !== 1) return;
    event.preventDefault();
    pick(found[0].name);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog bind:this={dialog} {onclose} aria-labelledby="folder-title" onpointerdown={(e) => e.target === dialog && close()}>
  <div class="inside">
    <div class="head">
      <h2 id="folder-title" class="display">{title}</h2>
      <button class="btn icon" type="button" aria-label="Close" onclick={close}><Icon name="close" /></button>
      {#if note}<p>{note}</p>{/if}
    </div>

    {#if folders.length}
      {#if many}
        <label class="field find">
          <Icon name="search" size={18} stroke={3} />
          <input type="search" bind:value={sought} placeholder="Find a folder" aria-label="Find a folder" autocomplete="off" onkeydown={key} />
        </label>
      {/if}
      <ul class="folders" class:many aria-label="Folders">
        {#each found as folder (folder.name)}
          {@const here = folder.name === current}
          <li>
            <button type="button" aria-pressed={here} onclick={() => pick(folder.name)}>
              <Icon name="folder" fill={here} />
              <span class="name">{folder.name}</span>
              <span class="count">{folder.count}<span class="sr">{folder.count === 1 ? ' source' : ' sources'}</span></span>
              <span class="on">{#if here}<Icon name="check" size={18} stroke={3} />{/if}</span>
            </button>
          </li>
        {:else}
          <li class="none">No folder with that name.</li>
        {/each}
      </ul>
    {/if}
    {@render children?.(close)}
  </div>
</dialog>

<style>
  dialog {
    width: min(420px, calc(100vw / var(--zoom) - 32px));
    max-width: none;
    max-height: calc(100dvh / var(--zoom) - 40px);
    padding: 0;
    overflow: hidden;
    border: var(--frame);
    background: var(--surface);
    color: var(--ink);
    box-shadow: var(--sh-8);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.62);
  }

  .inside {
    display: flex;
    flex-direction: column;
    gap: 16px;
    max-height: inherit;
    padding: 18px;
  }

  .head {
    display: grid;
    grid-template-columns: 1fr auto;
    align-items: center;
    column-gap: 12px;
  }

  h2 {
    font-size: 24px;
    line-height: 1.1;
  }

  p {
    margin: 0;
    color: var(--muted);
    font-size: 14px;
    overflow-wrap: anywhere;
  }

  .head p {
    grid-column: 1 / -1;
  }

  .find {
    flex: none;
    box-shadow: none;
  }

  /* A long list moves under the name above it and what stands below. */
  .folders {
    flex: 0 1 auto;
    min-height: 52px;
    overflow-y: auto;
    overscroll-behavior: contain;
    border: var(--frame-thin);
  }

  /* As tall as it is with all of them, so that the window does not jump while a name is typed. */
  .folders.many {
    flex-basis: 340px;
  }

  .none {
    padding: 14px 12px;
    color: var(--muted);
    font-size: 14px;
  }

  .folders li + li {
    border-top: var(--row);
  }

  .folders button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 48px;
    padding: 6px 12px;
    border: 0;
    background: none;
    color: inherit;
    font-size: 15px;
    text-align: left;
  }

  .folders button:focus-visible {
    outline-offset: -4px;
  }

  .name {
    flex: 1;
    min-width: 0;
    font-weight: 700;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }

  .count {
    color: var(--muted);
    font-size: 14px;
  }

  .on {
    display: grid;
    width: 18px;
  }

  [aria-pressed='true'] .name {
    font-weight: 900;
  }

  @media (hover: hover) {
    .folders button:hover {
      background: color-mix(in srgb, var(--ink) 8%, transparent);
    }
  }

  @media (prefers-reduced-motion: no-preference) {
    dialog[open] {
      animation: comes 0.18s ease-out;
    }
  }

  @keyframes comes {
    from {
      transform: translateY(12px);
      opacity: 0;
    }
  }

  /* From the bottom, where the thumb is. */
  @media (max-width: 640px) {
    dialog {
      inset: auto 0 0;
      width: 100%;
      margin: 0;
      border-width: 2px 0 0;
      box-shadow: none;
    }

    .inside {
      padding: 16px var(--gutter) calc(16px + var(--safe-bottom));
    }
  }
</style>
