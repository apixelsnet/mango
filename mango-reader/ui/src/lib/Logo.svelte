<!-- Mango's mark and name. In the one-line bar over the tabs of a phone it is smaller, and `alone` leaves the mark. -->
<script lang="ts">
  let { alone = false }: { alone?: boolean } = $props();
</script>

<span class="logo" class:alone>
  <span class="dot"></span>
  <span class="display caps word">Mango</span>
  <span class="kana" aria-hidden="true">マンゴー</span>
</span>

<style>
  .logo {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .dot {
    flex: none;
    width: 30px;
    height: 30px;
    border: var(--frame);
    border-radius: 50%;
    background: var(--spot);
  }

  .word {
    font-size: 28px;
    line-height: 1;
  }

  .kana {
    padding: 3px 6px;
    border: var(--frame-thin);
    font-size: 11px;
    font-weight: 900;
    letter-spacing: calc(0.18em * var(--loose));
  }

  @media (max-width: 640px) {
    .kana {
      display: none;
    }
  }

  :global(.tabbed) .logo {
    gap: 8px;
  }

  :global(.tabbed) .dot {
    width: 26px;
    height: 26px;
  }

  :global(.tabbed) .word {
    font-size: 20px;
  }

  :global(.tabbed) .kana,
  :global(.tabbed) .alone .word {
    display: none;
  }

  @media (max-width: 359px) {
    :global(.tabbed) .word {
      display: none;
    }
  }
</style>
