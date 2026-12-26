<!-- The ribbon of a saved page, hanging from the top of the reader. It is drawn over pages of any
     color, so it has an edge of its own. -->
<script lang="ts">
  import { away } from './moving';
</script>

<span class="ribbon" aria-hidden="true" out:away={{ y: -110 }}></span>

<style>
  .ribbon {
    position: absolute;
    top: 0;
    right: 22px;
    z-index: 1;
    width: 26px;
    height: 62px;
    background: #ffffff;
    clip-path: polygon(0 0, 100% 0, 100% 100%, 50% 78%, 0 100%);
    pointer-events: none;
  }

  .ribbon::after {
    content: '';
    position: absolute;
    inset: 0 2px 4px;
    background: #c93d55;
    clip-path: polygon(0 0, 100% 0, 100% 100%, 50% 77%, 0 100%);
  }

  @media (prefers-reduced-motion: no-preference) {
    .ribbon {
      animation: drop 0.42s var(--spring);
    }
  }

  @keyframes drop {
    from {
      transform: translateY(-110%);
    }
  }
</style>
