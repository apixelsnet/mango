<!-- What the colors picked in Settings come to: the band, the menu with every part in its color,
     and words, quiet words and a number on the paper. -->
<script lang="ts">
  import { contrast, print, quiet, type Area } from '../colors';
  import Cover from '../Cover.svelte';
  import { activeName, palette, theme } from '../theme.svelte';
  import Icon, { type IconName } from '../Icon.svelte';
  import Focus from './Focus.svelte';

  const PARTS: [Area, string, IconName][] = [
    ['library', 'Library', 'book'],
    ['updates', 'Updates', 'refresh'],
    ['browse', 'Browse', 'globe'],
    ['downloads', 'Downloads', 'download'],
    ['history', 'History', 'clock'],
  ];

  const t = $derived(theme.value);
  const colors = $derived(palette(t, activeName(t)));
  const made = $derived(print(colors.paper, colors.ink, t.spot, t.sections));
</script>

<div class="look" role="img" aria-label="A band, the menu and text in the colors picked. Text on the band has a contrast of {contrast(t.spot, made.onSpot).toFixed(1)} to 1.">
  <div class="band">
    <div class="paper"><Focus /></div>
    <div class="book"><Cover src={null} title="Mango" /></div>
    <div class="words on-band">
      <span class="display">What to read next</span>
      <strong>Ch. 51, page 12 of 34</strong>
      <span class="meter"><span style:transform="scaleX({12 / 34})"></span></span>
    </div>
  </div>
  <div class="page-of">
    <div class="menu" style:background={made.bar} style:color={made.bar}>
      {#each PARTS as [area, name, icon] (area)}<span style:background={made.tabs[area]}><Icon name={icon} size={18} />{name}</span>{/each}
    </div>
    <div class="line"><strong>Text</strong><span style:color={quiet(colors.paper, colors.ink, 0.68)}>Quiet text</span><span class="badge">12</span></div>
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

  .page-of {
    flex: 1 1 300px;
    min-width: 0;
  }

  .menu {
    display: flex;
  }

  /* Cut as the menu's own tabs are. */
  .menu span {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    min-width: 0;
    height: 58px;
    margin-left: -7px;
    clip-path: polygon(10px 0, 100% 0, calc(100% - 10px) 100%, 0 100%);
    font-size: 11px;
    font-weight: 900;
  }

  .menu span:first-child {
    margin-left: 0;
    clip-path: polygon(0 0, 100% 0, calc(100% - 10px) 100%, 0 100%);
  }

  .menu span:last-child {
    clip-path: polygon(10px 0, 100% 0, 100% 100%, 0 100%);
  }

  .line {
    display: flex;
    align-items: center;
    gap: 16px;
    min-height: 46px;
    padding: 0 14px;
    font-size: 14px;
  }

  .line strong {
    font-weight: 900;
  }

  .line .badge {
    margin-left: auto;
  }
</style>
