<!-- What the colors picked in Settings come to: the band, and the paper of every part with quiet
     words and a number on it. -->
<script lang="ts">
  import { contrast, print, quiet, type Area } from '../colors';
  import Cover from '../Cover.svelte';
  import { activeName, palette, theme } from '../theme.svelte';
  import Focus from './Focus.svelte';

  const PARTS: [Area, string][] = [
    ['library', 'Library'],
    ['updates', 'Updates'],
    ['browse', 'Browse'],
    ['downloads', 'Downloads'],
    ['history', 'History'],
  ];

  const t = $derived(theme.value);
  const colors = $derived(palette(t, activeName(t)));
  const made = $derived(print(colors.paper, colors.ink, t.spot, t.sections));
</script>

<div class="look" role="img" aria-label="A band and five papers in the colors picked. Text on the band has a contrast of {contrast(t.spot, made.onSpot).toFixed(1)} to 1.">
  <div class="band">
    <div class="paper"><Focus /></div>
    <div class="book"><Cover src={null} title="Mango" /></div>
    <div class="words on-band">
      <span class="display">What to read next</span>
      <strong>Ch. 51, page 12 of 34</strong>
      <span class="meter"><span style:transform="scaleX({12 / 34})"></span></span>
    </div>
  </div>
  <div class="papers">
    {#each PARTS as [area, name] (area)}
      <div style:background={made.papers[area]}><strong>{name}</strong><span style:color={quiet(made.papers[area], colors.ink, 0.68)}>Quiet text</span><span class="badge">12</span></div>
    {/each}
  </div>
</div>

<style>
  .look {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 20px;
    padding: 18px 0;
    border-bottom: var(--row);
  }

  .band {
    position: relative;
    display: flex;
    flex: 1 1 320px;
    align-items: center;
    gap: 18px;
    min-width: 0;
    padding: 0 16px;
  }

  .paper {
    position: absolute;
    inset: 16px 0;
    overflow: hidden;
    border: solid var(--edge);
    border-width: 2px 0;
    background: var(--spot);
  }

  .book {
    position: relative;
    flex: 0 0 104px;
    container-type: inline-size;
  }

  .words {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 9px;
    min-width: 0;
    font-size: 14px;
  }

  .words .display {
    font-size: 19px;
  }

  .papers {
    flex: 1 1 280px;
    min-width: 0;
  }

  .papers div {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 42px;
    padding: 0 14px;
    font-size: 14px;
  }

  .papers strong {
    flex: 1;
    font-weight: 900;
  }
</style>
