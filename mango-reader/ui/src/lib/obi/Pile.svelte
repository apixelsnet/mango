<!-- A ranking as books lying on a shelf, the longest on top: each as long as its number says. -->
<script lang="ts">
  import type { Count } from '../api';

  let { title, list, cloth }: { title: string; list: Count[]; /** What they are bound in. One pile, one color. */ cloth: string } = $props();

  const most = $derived(Math.max(1, ...list.map((entry) => entry.count)));
</script>

<section>
  <h2 class="display">{title}</h2>
  {#if list.length === 0}
    <p class="muted">Nothing yet.</p>
  {:else}
    <ul style:--cloth={cloth}>
      {#each list as entry, i (entry.name)}
        <li>
          <span class="name" title={entry.name}>{entry.name}</span>
          <span class="lies">
            <span class="book" aria-hidden="true" style:width="calc((100% - 44px) * {entry.count / most})" style:--i={i}></span>
            <strong>{entry.count.toLocaleString()}</strong>
          </span>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-width: 0;
  }

  h2 {
    font-size: 21px;
  }

  ul {
    margin: 0;
    padding: 0 0 3px;
    border-bottom: 8px solid var(--ink);
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: minmax(84px, 34%) minmax(0, 1fr);
    align-items: center;
    gap: 14px;
    min-height: 31px;
    font-size: 15px;
  }

  .name {
    overflow: hidden;
    line-height: 1.4;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .lies {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    overflow-x: clip;
  }

  .book {
    flex: none;
    min-width: 4px;
    height: 27px;
    background:
      linear-gradient(rgb(255 255 255 / 0.55) 0 0) 10px 0 / 2px 100% no-repeat,
      linear-gradient(rgb(255 255 255 / 0.55) 0 0) 16px 0 / 2px 100% no-repeat,
      var(--cloth);
  }

  strong {
    font-weight: 700;
  }

  @media (prefers-reduced-motion: no-preference) {
    .book {
      animation: slide-in 0.45s var(--glide) calc(var(--i) * 30ms) backwards;
    }
  }

  @media (hover: hover) and (prefers-reduced-motion: no-preference) {
    .book,
    strong {
      transition: translate 0.26s var(--spring);
    }

    :global(:root:not([data-still='on'])) li:hover :is(.book, strong) {
      translate: 8px 0;
    }
  }

  @keyframes slide-in {
    from {
      transform: translateX(-102%);
    }
  }
</style>
