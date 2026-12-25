<script lang="ts">
  import { printOf, readBack } from './obi/back.svelte';
  import { banded } from './theme.svelte';
  import { hash } from './util';

  // Behind every cover sits a printed stand-in: a color and the title's first
  // character. It shows while the image loads, and stays when there is none.
  const PRINTS = [
    ['#2F6FDE', '#FFFFFF'],
    ['#111111', '#FFC400'],
    ['#E8452C', '#111111'],
    ['#C9CCC6', '#111111'],
    ['#FFC400', '#111111'],
    ['#FFFFFF', '#E8452C'],
  ];

  // Grids and lists show the cover's small copy; `full` asks for the cover itself.
  let { src: given, title, tilt = false, full = false }: { src: string | null; title: string; tilt?: boolean; full?: boolean } = $props();

  const src = $derived(given && !full && /\/cover(\?|$)/.test(given) ? given + (given.includes('?') ? '&' : '?') + 'size=small' : given);
  let failedSrc = $state<string | null>(null);
  const print = $derived.by(() => {
    if (!banded()) return PRINTS[hash(title) % PRINTS.length];
    // The same as its spine, so that a book without a cover is one book from both sides.
    const { back, text } = printOf(title);
    return [back, text];
  });
  const glyph = $derived([...title.trim()][0]?.toUpperCase() ?? '?');

  /** Fades the picture in when it comes from the network; one the browser has is there at once. */
  function arrives(img: HTMLImageElement) {
    // Its color is the title's own in Obi: on its spine, its volumes, its category.
    const seen = () => banded() && given && img.naturalWidth && readBack(given, img);
    if (img.complete && img.naturalWidth) return void seen();
    const done = () => (img.classList.remove('waiting'), seen());
    img.classList.add('waiting');
    img.addEventListener('load', done, { once: true });
    img.addEventListener('error', done, { once: true });
  }
</script>

<span class="cover" class:tilt style:background-color={print[0]} style:color={print[1]}>
  <span class="glyph display" aria-hidden="true">{glyph}</span>
  {#if src && failedSrc !== src}
    <img use:arrives {src} alt="" loading="lazy" decoding="async" onerror={() => (failedSrc = src)} />
  {/if}
</span>
