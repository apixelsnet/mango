<script lang="ts">
  // How much of a plan's storage the reader's files take, as a bar. Turns to stripes when
  // nearly full, so it reads without color.
  import type { Plan } from './plan.svelte';
  import { sized } from './util';

  let { storage, full = false }: { storage: NonNullable<Plan['storage']>; full?: boolean } = $props();

  const share = $derived(Math.min(1, storage.used / storage.of));
  const near = $derived(full || share >= 0.9);
</script>

<div class="storage">
  <div class="figures">
    <strong class="display">{sized(storage.used)}</strong>
    <span>of {sized(storage.of)}</span>
    <span class="share" class:near>{full ? 'Full' : `${Math.round(share * 100)}%`}</span>
  </div>
  <div class="meter" class:near role="meter" aria-label="Storage used" aria-valuemin={0} aria-valuemax={storage.of} aria-valuenow={Math.min(storage.used, storage.of)} aria-valuetext="{sized(storage.used)} of {sized(storage.of)}">
    <span style:transform="scaleX({share})"></span>
  </div>
</div>

<style>
  .storage {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: 100%;
  }

  .figures {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }

  .figures strong {
    font-size: 26px;
    line-height: 1;
  }

  .figures span {
    color: var(--muted);
    font-size: 13px;
    font-weight: 700;
  }

  .share {
    margin-left: auto;
    padding: 2px 8px;
    border: var(--frame-thin);
    color: var(--ink) !important;
    letter-spacing: calc(0.08em * var(--loose));
    text-transform: var(--capitals);
  }

  .share.near {
    background: var(--ink);
    color: var(--paper) !important;
  }

  .meter {
    height: 22px;
    border-width: 3px;
    box-shadow: var(--sh-4);
  }

  .meter.near span {
    background: repeating-linear-gradient(-45deg, var(--ink) 0 5px, var(--spot) 5px 11px);
  }
</style>
