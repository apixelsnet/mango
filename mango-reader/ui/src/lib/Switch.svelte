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
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .switch:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .track {
    position: relative;
    width: 52px;
    height: 28px;
    border: 2px solid var(--ink);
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

  @media (prefers-reduced-motion: no-preference) {
    .knob {
      transition: transform 0.12s;
    }
  }
</style>
