<!-- Covers turning into spines, or back: each book on the screen flies from where it stood in one
     view to where it stands in the other, over the new view, which is already there beneath. -->
<script lang="ts" module>
  import type { LibraryItem } from '../api';

  /** A book as it is seen in one view, in the page's own pixels from the top left of the screen. */
  export type Seen = { x: number; y: number; w: number; h: number };
  export type Move = { item: LibraryItem; from: Seen; to: Seen };

  /** No more books than this at once: a slow phone has to draw each from both sides. */
  export const MOST = 40;
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import Book from './Book.svelte';
  import { GLIDE } from './moving';

  let { moves, faces, done }: { moves: Move[]; /** Whether they end as covers. */ faces: boolean; done: () => void } = $props();

  const spineOf = (move: Move) => (faces ? move.from : move.to);

  /** Puts a book of the spine's size so that the side it shows covers what was seen. */
  function place(move: Move, seen: Seen, face: boolean) {
    const { w, h } = spineOf(move);
    const size = seen.h / h;
    return `translate(${(face ? seen.x - w * size : seen.x).toFixed(1)}px, ${seen.y.toFixed(1)}px) scale(${size.toFixed(4)})`;
  }

  let sky: HTMLElement;
  onMount(() => {
    const runs = [...sky.children].flatMap((node, i) => {
      const move = moves[i];
      const how: KeyframeAnimationOptions = { duration: 420, delay: Math.min(i * 30, 360), easing: GLIDE, fill: 'both' };
      const turn = node.querySelector('[data-turn]');
      return [
        node.animate([{ transform: place(move, move.from, !faces) }, { transform: place(move, move.to, faces) }], how),
        ...(turn ? [turn.animate([{ transform: `rotateY(${faces ? 0 : -90}deg)` }, { transform: `rotateY(${faces ? -90 : 0}deg)` }], how)] : []),
      ];
    });
    Promise.allSettled(runs.map((run) => run.finished)).then(done);
    return () => runs.forEach((run) => run.cancel());
  });
</script>

<div class="sky" aria-hidden="true" bind:this={sky}>
  {#each moves as move (move.item.id)}
    {@const { w, h } = spineOf(move)}
    <span class="flies"><Book title={move.item.title} src={move.item.cover} wide={w} high={h} n={move.item.unread} turn={faces ? 0 : -90} /></span>
  {/each}
</div>

<style>
  .sky {
    position: fixed;
    inset: 0;
    z-index: 2;
    overflow: hidden;
    pointer-events: none;
  }

  .flies {
    position: absolute;
    top: 0;
    left: 0;
    display: block;
    transform-origin: 0 0;
  }
</style>
