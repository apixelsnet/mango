<!-- The band on a cover: how many chapters wait inside, as a number alone. Read them all, and it comes off. -->
<script lang="ts">
  import { slipOff } from './moving';

  let { n, word = '' }: { n: number; /** Said after the number, where there is room for it. */ word?: string } = $props();
</script>

{#if n > 0}
  <span class="count" class:worded={word} aria-hidden="true" out:slipOff>
    <span class="n">{n}</span>{#if word}<span class="word">{word}</span>{/if}
  </span>
{/if}

<style>
  .count {
    position: absolute;
    right: -2px;
    bottom: 7%;
    left: -2px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    height: 36px;
    border: solid var(--edge);
    border-width: 2px 0;
    background: var(--spot);
    color: var(--on-spot);
    pointer-events: none;
  }

  .worded {
    justify-content: flex-start;
    padding-left: 11px;
  }

  .n {
    font: 400 19px/1 'Dela Gothic One', 'Arial Black', sans-serif;
  }

  .word {
    font-size: 13px;
    font-weight: 900;
  }

  @container (max-width: 125px) {
    .count {
      height: 30px;
    }

    .n {
      font-size: 16px;
    }
  }

  @container (max-width: 85px) {
    .count {
      height: 26px;
    }

    .n {
      font-size: 14px;
    }
  }
</style>
