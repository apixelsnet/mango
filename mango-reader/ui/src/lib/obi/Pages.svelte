<!-- A chapter as its pages side by side: ink up to the one being read, screentone for what is left.
     The ones around it stand up out of the shelf, and follow the slider that lies over them. -->
<script lang="ts">
  import { display } from '../display.svelte';

  let { count, at, rtl = false }: { count: number; /** The page being read, from 0. */ at: number; rtl?: boolean } = $props();

  // It looks like the edge of a book at any length: a long chapter has several pages to a slat, a short one several slats to a page.
  const least = $derived(display.narrow ? 20 : 44);
  const n = $derived(count >= least ? Math.min(count, 64) : count * Math.ceil(least / Math.max(1, count)));
  /** The slats of the page being read end here. */
  const read = $derived(((at + 1) / Math.max(1, count)) * n);
  const here = $derived(read - n / Math.max(1, count) / 2 - 0.5);
  const down = (i: number) => Math.min(58, Math.abs(i - here) * 9);
</script>

<span class="pages" class:rtl aria-hidden="true" style:gap="{display.narrow ? 1 : 2}px">
  {#each { length: n } as _, i (i)}
    <i class:read={i < Math.max(1, Math.round(read))} style:--i={i} style:transform="translateY({down(i)}%)"></i>
  {/each}
</span>

<style>
  .pages {
    display: flex;
    flex: 1;
    align-items: stretch;
    height: 38px;
    border-bottom: 3px solid var(--ink);
    overflow: clip;
    pointer-events: none;
  }

  .rtl {
    flex-direction: row-reverse;
  }

  i {
    flex: 1 1 0;
    min-width: 0;
    border: solid currentColor;
    border-width: 1px 0 0;
    background: var(--tone);
    forced-color-adjust: none;
  }

  .read {
    background: var(--ink);
  }

  @media (prefers-reduced-motion: no-preference) {
    i {
      transition: transform 0.28s var(--spring);
      animation: stand 0.34s var(--glide) calc(var(--i) * 3ms + 60ms) backwards;
    }
  }

  @keyframes stand {
    from {
      transform: translateY(110%);
    }
  }
</style>
