<!-- The band across a whole screen: what to read next, one to a screen. What stands on it is
     taller than it is, as a book is than its paper band. -->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Focus from './Focus.svelte';

  let { label, turn = '', inset = 0, done = false, children }: { label: string; /** A new value draws the lines in again. */ turn?: string | number; /** How far the band stops short of what stands on it, in pixels. */ inset?: number; /** Printed in ink, for what has been read: the accent is kept for what is still to read. */ done?: boolean; children: Snippet } = $props();
</script>

<section class="across" class:done aria-label={label} style:--inset="{inset}px">
  <div class="paper" aria-hidden="true">
    {#key turn}<div class="lines"><Focus /></div>{/key}
  </div>
  <div class="on-band">{@render children()}</div>
</section>

<style>
  /* Out to both edges of the screen, and no further: a book on its way widens nothing. */
  .across {
    position: relative;
    margin: 0 calc(-1 * var(--gutter));
    padding: 0 var(--gutter);
    overflow-x: clip;
  }

  .done {
    --spot: var(--ink);
    --on-spot: var(--paper);
    --off-spot: var(--ink);
    --rays: var(--paper);
    --edge: var(--ink);
  }

  .paper {
    position: absolute;
    top: var(--inset);
    right: 0;
    bottom: var(--inset);
    left: 0;
    overflow: hidden;
    border: solid var(--edge);
    border-width: 2px 0;
    background: var(--spot);
  }

  .lines {
    position: absolute;
    inset: 0;
  }

  .on-band {
    position: relative;
  }

  /* Drawn in four steps, as an animator would. */
  @media (prefers-reduced-motion: no-preference) {
    .lines {
      transform-origin: 14% 50%;
      animation: draw-in 0.3s steps(4);
    }
  }

  @keyframes draw-in {
    from {
      opacity: 0;
      transform: scale(1.3);
    }
  }
</style>
