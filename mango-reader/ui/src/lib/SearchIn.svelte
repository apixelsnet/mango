<!-- Picks what a search asks, beside its field: all sources, the pinned ones, or a folder out of
     a list. With one choice there is nothing to pick. -->
<script lang="ts">
  import FolderWindow from './FolderWindow.svelte';
  import Icon from './Icon.svelte';
  import type { Scope } from './scope';

  let { choices, current, onpick }: { choices: Scope[]; current: string; onpick: (id: string) => void } = $props();

  const folders = $derived(choices.filter((c) => c.icon === 'folder'));
  const picked = $derived(folders.find((c) => c.id === current));
  let picking = $state(false);

  const pick = (id: string) => id !== current && onpick(id);
</script>

{#if choices.length > 1}
  <div class="tools" role="group" aria-label="Sources to search">
    {#each choices.filter((c) => c.icon !== 'folder') as choice (choice.id)}
      <button class="btn pill" type="button" aria-pressed={choice.id === current} title={choice.field} onclick={() => pick(choice.id)}>
        <Icon name={choice.icon} size={16} />{choice.label}
      </button>
    {/each}
    {#if folders.length}
      <button
        class="btn pill"
        type="button"
        aria-pressed={!!picked}
        aria-haspopup="dialog"
        aria-label={picked ? `Folder: ${picked.label}` : 'Choose a folder'}
        title={picked ? picked.field : 'Choose a folder'}
        onclick={() => (picking = true)}
      >
        <Icon name="folder" size={16} /><span>{picked?.label ?? 'Folder'}</span><Icon name="down" size={14} />
      </button>
    {/if}
  </div>
{/if}

{#if picking}
  <FolderWindow
    title="Search in folder"
    folders={folders.map((c) => ({ name: c.label, count: c.count }))}
    current={picked?.label ?? null}
    onpick={(name) => pick(`folder:${name}`)}
    onclose={() => (picking = false)}
  />
{/if}

<style>
  /* A folder may have a long name. */
  span {
    max-width: 14em;
    padding-block: 2px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* All of it on one line of a phone; the search field has the name as well. */
  @media (max-width: 640px) {
    span {
      max-width: 8em;
    }

    /* The framed buttons of Classic are wider. */
    :global(:root:not([data-design='obi'])) .pill {
      padding-inline: 10px;
    }

    :global(:root:not([data-design='obi'])) span {
      max-width: 6.5em;
    }
  }
</style>
