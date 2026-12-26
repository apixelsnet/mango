<!-- The dark bar over a card of settings, in Obi a heading on a line: its name, what it is for as a tip, and a button if it has one. -->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Tip from './Tip.svelte';

  let { title, tip = '', children }: { title: string; tip?: string; children?: Snippet } = $props();
</script>

<div class="head" data-tips>
  <h3>{#if tip}<Tip label={title} text={tip} />{:else}{title}{/if}</h3>
  {@render children?.()}
</div>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 36px;
    padding: 0 16px;
    background: var(--ink);
    color: var(--paper);
  }

  h3 {
    padding: 9px 0;
    font-size: 12px;
    font-weight: 900;
    letter-spacing: calc(0.14em * var(--loose));
    text-transform: var(--capitals);
  }

  :global(:root[data-design='obi']) .head {
    min-height: 44px;
    padding: 0;
    border-bottom: var(--part);
    background: none;
    color: inherit;

    & h3 {
      padding: 6px 0;
      font-size: 18px;
    }
  }
</style>
