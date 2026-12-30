<!-- Which folder a source is in: the folders there are, one press moves it, and a field for a new one. -->
<script lang="ts">
  import type { Source } from './api';
  import FolderWindow from './FolderWindow.svelte';

  let {
    source,
    folders,
    onmove,
    onclose,
  }: {
    source: Source;
    folders: { name: string; count: number }[];
    /** Null takes it out of its folder. */
    onmove: (folder: string | null) => void;
    onclose: () => void;
  } = $props();

  let name = $state('');

  function move(folder: string | null) {
    if (folder !== (source.folder ?? null)) onmove(folder);
  }

  function create(event: SubmitEvent, close: () => void) {
    event.preventDefault();
    const wanted = name.trim();
    if (!wanted) return;
    // The same name in other letters is the folder there is.
    move(folders.find((f) => f.name.toLowerCase() === wanted.toLowerCase())?.name ?? wanted);
    close();
  }
</script>

<FolderWindow title="Move to folder" note={source.name} {folders} current={source.folder} onpick={move} {onclose}>
  {#snippet children(close)}
    {#if !folders.length}<p>Folders group sources under their own heading, and can be searched on their own.</p>{/if}
    <form onsubmit={(e) => create(e, close)}>
      <label for="new-folder">New folder</label>
      <div class="new">
        <span class="field"><input id="new-folder" bind:value={name} maxlength="60" placeholder="Folder name" autocomplete="off" enterkeyhint="done" /></span>
        <button class="btn ink" disabled={!name.trim()}>Create</button>
      </div>
    </form>
    {#if source.folder}
      <button class="btn out" type="button" onclick={() => (move(null), close())}>Remove from folder</button>
    {/if}
  {/snippet}
</FolderWindow>

<style>
  p {
    margin: 0;
    color: var(--muted);
    font-size: 14px;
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
</style>
