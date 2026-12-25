<!-- The paper of the part on screen. The new one slides in on the slant of the menu's tabs, from
     the side its tab is on, while the screen's own content is there at once. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { AREAS, type Area } from '../colors';
  import { setArea } from '../theme.svelte';
  import { moves } from './moving';

  let { area }: { area: Area } = $props();

  let sheet = $state<{ key: number; side: 'left' | 'right' } | null>(null);
  let last: Area = 'library';
  let count = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  $effect.pre(() => {
    const next = area;
    untrack(() => {
      const style = document.documentElement.style;
      const under = style.getPropertyValue('--paper');
      const side = AREAS.indexOf(next) > AREAS.indexOf(last) ? 'right' : 'left';
      last = next;
      if (!setArea(next) || !moves()) return;
      style.setProperty('--under', under);
      sheet = { key: ++count, side };
      clearTimeout(timer);
      timer = setTimeout(() => {
        style.removeProperty('--under');
        sheet = null;
      }, 400);
    });
  });
</script>

{#if sheet}
  {#key sheet.key}<div class="sheet" class:left={sheet.side === 'left'} aria-hidden="true"></div>{/key}
{/if}

<style>
  .sheet {
    position: fixed;
    top: 0;
    bottom: 0;
    left: -25%;
    z-index: -1;
    width: 150%;
    background: var(--paper);
    transform: skewX(var(--slant));
    animation: slide-in 0.36s var(--glide);
    --from: 100%;
  }

  .left {
    --from: -100%;
  }

  @keyframes slide-in {
    from {
      transform: translateX(var(--from)) skewX(var(--slant));
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .sheet {
      animation: none;
    }
  }
</style>
