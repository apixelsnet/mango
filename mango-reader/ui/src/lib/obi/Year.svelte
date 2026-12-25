<!-- The last twelve months as the volumes of one series on a shelf, each as tall as the chapters
     read in it. All in one color: it is one series. -->
<script lang="ts">
  import type { Count } from '../api';
  import { display } from '../display.svelte';

  let { months }: { /** As "2026-10", the oldest first. */ months: Count[] } = $props();

  const most = $derived(Math.max(1, ...months.map((month) => month.count)));
  /** "1.4K" on a phone: a book there is narrower than "1,412". */
  const short = $derived(new Intl.NumberFormat(undefined, display.narrow ? { notation: 'compact', maximumFractionDigits: 1 } : {}));
  const named = (key: string, how: Intl.DateTimeFormatOptions) => {
    const [year, month] = key.split('-').map(Number);
    return new Date(year, month - 1, 1).toLocaleDateString(undefined, how);
  };
</script>

<ol>
  {#each months as month, i (month.name)}
    <li title="{named(month.name, { month: 'long', year: 'numeric' })}: {month.count.toLocaleString()}">
      <span class="stand">
        <span class="book" style:height="{(month.count / most) * 100}%" style:--i={i}>
          <span class="count">{month.count ? short.format(month.count) : ''}</span>
          {#if month.count}<span class="back"></span>{/if}
        </span>
      </span>
      <span class="name">{named(month.name, { month: 'short' })}</span>
    </li>
  {/each}
</ol>

<style>
  ol {
    display: grid;
    grid-template-columns: repeat(12, minmax(0, 1fr));
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  /* The shelf hides the foot of a book on its way up. Room at the top for its number, and to come out a little. */
  .stand {
    display: flex;
    align-items: flex-end;
    justify-content: center;
    height: 268px;
    padding: 40px 2px 0;
    border-bottom: 8px solid var(--ink);
    overflow-y: clip;
  }

  .book {
    position: relative;
    display: flex;
    width: 100%;
    max-width: 92px;
  }

  .count {
    position: absolute;
    right: 0;
    bottom: 100%;
    left: 0;
    padding-bottom: 5px;
    font-size: 14px;
    font-weight: 700;
    text-align: center;
  }

  /* It reaches under the shelf's edge, so that a book pulled out leaves no gap. */
  .back {
    position: absolute;
    inset: 0 0 -12px;
    background:
      linear-gradient(rgb(255 255 255 / 0.55) 0 0) 0 12px / 100% 2px no-repeat,
      linear-gradient(rgb(255 255 255 / 0.55) 0 0) 0 18px / 100% 2px no-repeat,
      var(--cloth-history);
  }

  .name {
    padding-top: 7px;
    font-size: 14px;
    font-weight: 700;
    text-align: center;
  }

  @media (prefers-reduced-motion: no-preference) {
    .book {
      animation: stand-up 0.5s var(--glide) calc(var(--i) * 28ms) backwards;
    }
  }

  @media (hover: hover) and (prefers-reduced-motion: no-preference) {
    .book {
      transition: translate 0.26s var(--spring);
    }

    :global(:root:not([data-still='on'])) li:hover .book {
      translate: 0 -10px;
    }
  }

  @keyframes stand-up {
    from {
      transform: translateY(calc(100% + 40px));
    }
  }

  @media (max-width: 640px) {
    .stand {
      height: 196px;
      padding: 32px 1px 0;
      border-bottom-width: 7px;
    }

    .count {
      font-size: 11px;
    }

    .name {
      font-size: 11px;
    }
  }
</style>
