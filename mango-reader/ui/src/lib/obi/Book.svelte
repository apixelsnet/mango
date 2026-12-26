<!-- A book as a solid thing: its spine is one side, its cover the next, and a quarter turn shows
     one or the other. `turn` is that turn, in degrees: 0 for the spine, -90 for the cover, which
     then stands to the right of where the spine was. -->
<script lang="ts">
  import Cover from '../Cover.svelte';
  import Count from './Count.svelte';
  import Spine from './Spine.svelte';

  let { title, src, wide, high, n = 0, turn = 0, glide = '' }: { title: string; src: string | null; wide: number; high: number; n?: number; turn?: number; glide?: string } = $props();
</script>

<span class="book" style:width="{wide}px" style:height="{high}px" aria-hidden="true">
  <span class="turn" data-turn style:transform="rotateY({turn}deg)" style:transition={glide || null}>
    <span class="side"><Spine {title} {src} {n} /></span>
    <span class="face" style:width="{(high * 2) / 3}px"><Cover {src} {title} /><Count {n} /></span>
  </span>
</span>

<style>
  .book {
    position: relative;
    display: block;
    perspective: 1500px;
    perspective-origin: 100% 50%;
  }

  .turn,
  .side,
  .face {
    position: absolute;
    top: 0;
    left: 0;
    display: block;
    height: 100%;
  }

  .turn {
    width: 100%;
    transform-origin: 100% 50%;
    transform-style: preserve-3d;
  }

  .side,
  .face {
    backface-visibility: hidden;
  }

  .side {
    width: 100%;
  }

  .face {
    left: 100%;
    transform: rotateY(90deg);
    transform-origin: 0 50%;
    container-type: inline-size;
  }

  .face :global(.cover) {
    height: 100%;
  }
</style>
