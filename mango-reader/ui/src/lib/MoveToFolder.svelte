<!-- Which folder a source is in: the folders there are, one press moves it, and a field for a new one. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import type { Source } from './api';
  import Icon from './Icon.svelte';

  let {
    source,
    folders,
    onmove,
    onclose,
  }: {
    source: Source;
    /** Every folder with how many sources are in it. */
    folders: { name: string; count: number }[];
    /** Null takes it out of its folder. */
    onmove: (folder: string | null) => void;
    onclose: () => void;
  } = $props();

  let dialog: HTMLDialogElement;
  let name = $state('');

  onMount(() => {
    dialog.showModal();
    // Where there are folders one of them is picked more often than named, and a field brings up a phone's keyboard.
    dialog.querySelector<HTMLElement>(folders.length ? '.folders [aria-pressed="true"], .folders button' : 'input')?.focus();
  });

  function move(folder: string | null) {
    if (folder !== (source.folder ?? null)) onmove(folder);
    dialog.close();
  }

  function create(event: SubmitEvent) {
    event.preventDefault();
    const wanted = name.trim();
    // The same name in other letters is the folder there is.
    if (wanted) move(folders.find((f) => f.name.toLowerCase() === wanted.toLowerCase())?.name ?? wanted);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog bind:this={dialog} {onclose} aria-labelledby="folder-title" onpointerdown={(e) => e.target === dialog && dialog.close()}>
  <div class="inside">
    <div class="head">
      <h2 id="folder-title" class="display">Move to folder</h2>
      <button class="btn icon" type="button" aria-label="Close" onclick={() => dialog.close()}><Icon name="close" /></button>
      <p>{source.name}</p>
    </div>

    {#if folders.length}
      <ul class="folders" aria-label="Folders">
        {#each folders as folder (folder.name)}
          {@const here = folder.name === source.folder}
          <li>
            <button type="button" aria-pressed={here} onclick={() => move(folder.name)}>
              <Icon name="folder" fill={here} />
              <span class="name">{folder.name}</span>
              <span class="count">{folder.count}<span class="sr">{folder.count === 1 ? ' source' : ' sources'}</span></span>
              <span class="on">{#if here}<Icon name="check" size={18} stroke={3} />{/if}</span>
            </button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="hint">Folders group sources under their own heading on this page.</p>
    {/if}

    <form onsubmit={create}>
      <label for="new-folder">New folder</label>
      <div class="new">
        <span class="field"><input id="new-folder" bind:value={name} maxlength="60" placeholder="Folder name" autocomplete="off" enterkeyhint="done" /></span>
        <button class="btn ink" disabled={!name.trim()}>Create</button>
      </div>
    </form>

    {#if source.folder}
      <button class="btn out" type="button" onclick={() => move(null)}>Remove from folder</button>
    {/if}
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

  /* A long list moves under the name above it and the field below. */
  .folders {
    flex: 0 1 auto;
    min-height: 52px;
    overflow-y: auto;
    overscroll-behavior: contain;
    border: var(--frame-thin);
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

  label {
    display: block;
    margin-bottom: 6px;
    font-size: 14px;
    font-weight: 700;
  }

  .new {
    display: flex;
    gap: 8px;
  }

  .field {
    flex: 1;
    box-shadow: none;
  }

  .new .btn,
  .out {
    flex: none;
    box-shadow: none;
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
