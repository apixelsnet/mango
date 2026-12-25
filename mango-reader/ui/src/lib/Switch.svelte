<!-- On or off, the same everywhere: a setting, a choice, a source's own preference. -->
<script lang="ts">
  let { on, label, onflip, disabled = false }: { on: boolean; /** What it turns on. */ label: string; onflip: (on: boolean) => void; disabled?: boolean } = $props();
</script>

<button class="switch" type="button" role="switch" aria-checked={on} aria-label={label} {disabled} onclick={() => onflip(!on)}>
  <span class="track"><span class="knob"></span></span>
  <span class="state" aria-hidden="true">{on ? 'On' : 'Off'}</span>
</button>

<style>
  .switch {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    padding: 0;
    border: 0;
    background: none;
    font-size: 12px;
    font-weight: 900;
    letter-spacing: calc(0.08em * var(--loose));
    text-transform: var(--capitals);
  }

  .switch:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .track {
    position: relative;
    width: 52px;
    height: 28px;
    border: var(--frame-thin);
    background: var(--paper);
  }

  .knob {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 20px;
    height: 20px;
    background: var(--ink);
  }

  .switch[aria-checked='true'] .track {
    background: var(--spot);
  }

  .switch[aria-checked='true'] .knob {
    background: var(--on-spot);
    transform: translateX(24px);
  }

  .state {
    min-width: 2.4em;
    text-align: left;
  }

  /* Obi: full is on, hollow is off, so neither needs a color. */
  :global(:root[data-design='obi']) .switch {
    font-size: 14px;
    font-weight: 700;

    & .track {
      width: 60px;
      height: 30px;
      border-width: 2px;
      background: none;
    }

    & .knob {
      top: 4px;
      left: 4px;
      width: 18px;
      height: 18px;
      border: 2px solid var(--ink);
      background: none;
    }

    &[aria-checked='true'] .track {
      background: var(--ink);
    }

    &[aria-checked='true'] .knob {
      border-color: var(--paper);
      background: var(--paper);
      transform: translateX(30px);
    }
  }

  @media (prefers-reduced-motion: no-preference) {
    .knob {
      transition: transform 0.12s;
    }
  }
</style>
