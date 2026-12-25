<!-- What a setting is called. What it does is a tip; what must be seen, such as a state or a failure, stands under the name. -->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Tip from './Tip.svelte';

  let { label, tip = '', tag = '', children }: { label: string; tip?: string; tag?: string; children?: Snippet } = $props();
</script>

<div class="what">
  <div class="name"><strong>{#if tip}<Tip {label} text={tip} />{:else}{label}{/if}</strong>{#if tag}<em class="tag">{tag}</em>{/if}</div>
  {@render children?.()}
</div>

<style>
  .what {
    display: flex;
    flex: 1 1 140px;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  :global(.stack) > .what {
    flex: none;
    max-width: 100%;
  }

  .name {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 9px;
  }

  strong {
    min-width: 0;
    font-weight: 900;
    overflow-wrap: anywhere;
  }

  .tag {
    flex: none;
    padding: 1px 6px;
    font-size: 10px;
    font-style: normal;
    letter-spacing: calc(0.12em * var(--loose));
  }

  .what > :global(span) {
    color: var(--muted);
    font-size: 13px;
  }

  /* Something that went wrong reads in full ink, not faded. */
  .what > :global(span.bad) {
    color: var(--ink);
    font-weight: 800;
  }
</style>
