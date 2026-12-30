<!-- Picks what a search asks, beside its field. With one choice there is nothing to pick. -->
<script lang="ts">
  import Icon from './Icon.svelte';
  import type { Scope } from './scope';

  let { choices, current, onpick }: { choices: Scope[]; current: string; onpick: (id: string) => void } = $props();
</script>

{#if choices.length > 1}
  <div class="tools" role="group" aria-label="Sources to search">
    {#each choices as choice (choice.id)}
      <button class="btn pill" type="button" aria-pressed={choice.id === current} title={choice.field} onclick={() => choice.id !== current && onpick(choice.id)}>
        <Icon name={choice.icon} size={16} /><span>{choice.label}</span>
      </button>
    {/each}
  </div>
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
</style>
