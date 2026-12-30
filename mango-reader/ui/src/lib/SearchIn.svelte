<!-- Picks what a search asks, beside its field. With one choice there is nothing to pick. A few
     folders are buttons of their own; more than that are one button, which opens a list of them. -->
<script lang="ts">
  import { display } from './display.svelte';
  import FolderWindow from './FolderWindow.svelte';
  import Icon, { type IconName } from './Icon.svelte';
  import type { Scope } from './scope';

  let { choices, current, onpick }: { choices: Scope[]; current: string; onpick: (id: string) => void } = $props();

  const folders = $derived(choices.filter((c) => c.icon === 'folder'));
  const gathered = $derived(folders.length > (display.narrow ? 2 : 4));
  const picked = $derived(folders.find((c) => c.id === current));
  let picking = $state(false);

  const pick = (id: string) => id !== current && onpick(id);
</script>

{#snippet pill(id: string, label: string, icon: IconName, title: string)}
  <button class="btn pill" type="button" aria-pressed={id === current} {title} onclick={() => pick(id)}>
    <Icon name={icon} size={16} /><span>{label}</span>
  </button>
{/snippet}

{#if choices.length > 1}
  <div class="tools" class:gathered role="group" aria-label="Sources to search">
    {#each choices.filter((c) => !gathered || c.icon !== 'folder') as choice (choice.id)}
      {#if gathered && choice.id === 'all'}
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
      {@render pill(choice.id, choice.label, choice.icon, choice.field)}
    {/each}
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
    .gathered span {
      max-width: 8em;
    }
  }
</style>
