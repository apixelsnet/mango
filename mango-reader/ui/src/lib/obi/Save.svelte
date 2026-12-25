<!-- A chapter's place on the server, as one button: an arrow to fetch it, the line under it
     filling while it comes, and a check once it is there. -->
<script lang="ts">
  type State = 'no' | 'wait' | 'failed' | 'yes';

  let { state, part = 0, label, title = label, onclick }: { state: State; /** How much of it has come, from 0 to 1. */ part?: number; label: string; title?: string; /** Without it this only shows, and is no button. */ onclick?: () => void } = $props();
</script>

<svelte:element this={onclick ? 'button' : 'span'} class="btn icon save {state}" role={onclick ? undefined : 'img'} aria-label={label} {title} {onclick}>
  <svg width="22" height="22" viewBox="0 0 24 24" aria-hidden="true">
    <path class="arrow" d="M12 4v11M7 10l5 5 5-5" />
    <path class="again" d="M20 12a8 8 0 1 1-2.3-5.7M20 4v5h-5" />
    <path class="cross" d="M8 5l8 8M16 5l-8 8" />
    <path class="line" d="M5 20h14" />
    <path class="fill" d="M5 20h14" style:transform="scaleX({state === 'wait' ? part : 0})" />
    <path class="check" d="m5 12 5 5 9-10" />
  </svg>
</svelte:element>

<style>
  .btn {
    border-color: transparent;
    background: none;
  }

  svg {
    fill: none;
    stroke: currentColor;
    stroke-width: 2.5;
    overflow: hidden;
  }

  .line {
    opacity: 0;
  }

  .no .line {
    opacity: 1;
  }

  .wait .line {
    opacity: 0.35;
  }

  .fill {
    stroke-width: 4;
    transform-origin: 5px 20px;
    opacity: 0;
  }

  .wait .fill {
    opacity: 1;
  }

  .arrow,
  .again,
  .cross,
  .check {
    opacity: 0;
  }

  .no .arrow,
  .failed .again,
  .wait .cross {
    opacity: 1;
  }

  .wait .arrow,
  .yes .arrow {
    transform: translateY(24px);
  }

  .check {
    stroke-width: 3;
    transform: scale(0.3);
    transform-origin: 50% 50%;
  }

  .yes .check {
    opacity: 1;
    transform: none;
  }

  @media (prefers-reduced-motion: no-preference) {
    .arrow {
      transition:
        transform 0.2s var(--glide),
        opacity 0.2s linear;
    }

    .wait .cross {
      transition: opacity 0.16s linear 0.2s;
    }

    .fill {
      transition: transform 0.6s linear;
    }

    .check {
      transition:
        transform 0.26s var(--spring),
        opacity 0.1s linear;
    }
  }
</style>
