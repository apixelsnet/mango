<!-- The back of a book: its cover's color, a round picture cut from the cover, its name, and the
     band when something in it is unread. It fills what it is put in, which says how big it is. -->
<script lang="ts">
  import { backOf, readBack, type Back } from './back.svelte';

  let {
    title,
    src = null,
    label = title,
    back,
    volume = '',
    n = 0,
    read = false,
    picture = true,
  }: {
    title: string;
    src?: string | null;
    /** What stands on it, when not the title. */
    label?: string;
    /** Its color, when not its own cover's. */
    back?: Back;
    volume?: string;
    n?: number;
    /** Paler, as a book that is done with. */
    read?: boolean;
    picture?: boolean;
  } = $props();

  const small = $derived(src && /\/cover(\?|$)/.test(src) ? src + (src.includes('?') ? '&' : '?') + 'size=small' : src);
  // Latin letters lie on their side together, marks included; Japanese and its kin stand upright.
  const upright = $derived(/[\u3040-\u30ff\u3400-\u9fff\uac00-\ud7af]/.test(label));
  const colors = $derived(back ?? backOf(src, title));
  let failed = $state<string | null>(null);

  function seen(img: HTMLImageElement) {
    const read = () => src && readBack(src, img);
    if (img.complete) read();
    else img.addEventListener('load', read, { once: true });
  }
</script>

<span class="spine" class:read class:banded={n > 0} style:--back={colors.back} style:--text={colors.text} aria-hidden="true">
  {#if picture}
    <span class="picture">
      {#if small && failed !== small}{#key small}<img use:seen src={small} alt="" loading="lazy" decoding="async" onerror={() => (failed = small)} />{/key}{:else}<span class="display">{[...title.trim()][0]?.toUpperCase() ?? '?'}</span>{/if}
    </span>
  {/if}
  {#if volume}<span class="volume display">{volume}</span>{/if}
  <span class="label" class:upright><span>{label}</span></span>
  {#if n > 0}<span class="n">{n}</span>{/if}
</span>

<style>
  .spine {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 9px;
    box-sizing: border-box;
    width: 100%;
    height: 100%;
    /* `--sunk` is how much of its foot is out of sight, on a shelf whose books come up. */
    padding: 10px 0 calc(12px + var(--sunk, 0px));
    border: 1px solid var(--hair);
    background: var(--back);
    color: var(--text);
    container-type: inline-size;
  }

  .banded {
    padding-bottom: calc(58px + var(--sunk, 0px));
  }

  .read {
    background: color-mix(in srgb, var(--back) 16%, var(--paper));
    /* Quieter than ink, yet it must read over a tint of any cover's color. */
    color: color-mix(in srgb, var(--ink) 82%, var(--paper));
  }

  .picture {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: min(46px, calc(100cqw - 10px));
    aspect-ratio: 1;
    border: 2px solid var(--text);
    border-radius: 50%;
    overflow: hidden;
    font-size: 16px;
  }

  /* The upper middle of the cover, where a face mostly is. */
  .picture img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: 50% 24%;
    transform: scale(1.25);
  }

  .volume {
    flex: none;
    font-size: 19px;
  }

  /* Two lines at most. A longer name runs out at the foot. */
  .label {
    display: flex;
    flex: 1 1 0;
    justify-content: center;
    min-height: 0;
    font-size: var(--name, 15px);
    font-weight: 900;
    line-height: 1.12;
    mask-image: linear-gradient(to top, transparent, #000 16px);
  }

  .label span {
    height: 100%;
    max-width: 2.24em;
    overflow: hidden;
    overflow-wrap: anywhere;
    writing-mode: vertical-rl;
    text-orientation: sideways;
  }

  .upright span {
    text-orientation: mixed;
  }

  .n {
    position: absolute;
    right: -1px;
    bottom: calc(16px + var(--sunk, 0px));
    left: -1px;
    display: flex;
    align-items: center;
    justify-content: center;
    height: 34px;
    border: solid var(--edge);
    border-width: 2px 0;
    background: var(--spot);
    color: var(--on-spot);
    font: 400 15px/1 'Dela Gothic One', 'Arial Black', sans-serif;
  }

  @container (max-width: 40px) {
    .n {
      font-size: 13px;
    }
  }
</style>
