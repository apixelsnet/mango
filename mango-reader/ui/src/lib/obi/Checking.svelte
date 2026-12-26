<!-- Books tipping forward one after another, as someone looks along a shelf: titles being checked. -->
<script lang="ts">
  import { printOf } from './back.svelte';

  const BOOKS = [30, 24, 34, 27, 32, 22, 29, 35].map((high, i) => ({ high, color: printOf(String.fromCharCode(97 + i)).back }));
</script>

<span class="shelf" aria-hidden="true">
  {#each BOOKS as { high, color }, i (i)}<i style:height="{high}px" style:background={color} style:animation-delay="{i * 0.1}s"></i>{/each}
</span>

<style>
  .shelf {
    display: inline-flex;
    flex: none;
    align-items: flex-end;
    gap: 2px;
    height: 40px;
    padding: 0 3px;
    border-bottom: 4px solid var(--ink);
  }

  i {
    width: 10px;
    border: 1px solid var(--hair);
    transform-origin: 100% 100%;
  }

  @media (prefers-reduced-motion: no-preference) {
    i {
      animation: tip 1.5s ease-in-out infinite;
    }
  }

  @keyframes tip {
    0%,
    34%,
    100% {
      transform: none;
    }

    12% {
      transform: rotate(13deg);
    }
  }
</style>
