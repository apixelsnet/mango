<!--
  A button for what cannot be brought back: the first press asks, in the button itself, and the
  second does it. A press anywhere else, Escape or moving on with the keyboard takes the question
  back; no clock does, since not everyone reads at the same speed.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  let {
    ask,
    onsure,
    label,
    icon = false,
    disabled = false,
    children,
  }: {
    /** What the button says once pressed: "Really remove?" */
    ask: string;
    onsure: () => void;
    /** Its name for a screen reader, when what it shows does not say which thing it is about. */
    label?: string;
    /** It shows a picture alone, until it asks. */
    icon?: boolean;
    disabled?: boolean;
    children: Snippet;
  } = $props();

  let asking = $state(false);
  let button = $state<HTMLButtonElement>();

  function press() {
    asking = !asking;
    if (!asking) onsure();
  }

  function key(event: KeyboardEvent) {
    if (!asking || event.key !== 'Escape') return;
    asking = false;
    event.stopPropagation();
  }
</script>

<svelte:window onpointerdown={(e) => asking && !button?.contains(e.target as Node) && (asking = false)} />

<button
  bind:this={button}
  class="btn"
  class:icon={icon && !asking}
  class:ink={asking}
  type="button"
  aria-label={label && asking ? `${ask} ${label}` : label}
  title={icon && !asking ? label : undefined}
  {disabled}
  onclick={press}
  onblur={() => (asking = false)}
  onkeydown={key}
>
  {#if asking}{ask}{:else}{@render children()}{/if}
</button>
