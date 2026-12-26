<!-- A little shelf of books: the rest of the categories. The last book leans, and stands up while they are open. -->
<script lang="ts">
  let { open = false }: { open?: boolean } = $props();
</script>

<svg class:open aria-hidden="true" width="28" height="24" viewBox="0 0 28 24">
  <g>
    <rect x="1.7" y="2.7" width="6.2" height="18.6" fill="#1F8A7D" />
    <rect x="7.9" y="6.7" width="6.2" height="14.6" fill="#E4573D" />
    <path d="M7.9 10.4h6.2" />
    <rect class="last" x="18.9" y="4.3" width="5.8" height="17" fill="#4C78E0" />
  </g>
  <path class="board" d="M0 22.4h28" />
</svg>

<style>
  svg {
    flex: none;
    overflow: visible;
    stroke: currentColor;
  }

  g {
    stroke-linejoin: round;
    stroke-width: 1.4;
  }

  .board {
    stroke-width: 2.2;
  }

  .last {
    transform: rotate(-15deg);
    transform-origin: 18.9px 21.3px;
  }

  .open .last {
    transform: translateX(-4.4px);
  }

  @media (prefers-reduced-motion: no-preference) {
    .last {
      transition: transform 0.3s var(--spring);
    }
  }
</style>
