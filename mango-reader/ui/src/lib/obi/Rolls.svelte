<!-- A number that turns over as a counter does: each figure that changes comes up from below.
     The figures are drawn only: what is read out, found and copied is the number in one piece. -->
<script lang="ts">
  let { value }: { value: string } = $props();
</script>

<span class="sr">{value}</span><span class="rolls" aria-hidden="true">{#each [...value] as figure, i (`${i}:${figure}`)}<span class="slot"><span class="figure" data-figure={figure} style:--i={i}></span></span>{/each}</span>

<style>
  .rolls {
    display: inline-flex;
    white-space: pre;
  }

  /* A little taller than its line, for a comma's tail. */
  .slot {
    margin-block: -0.12em;
    padding-block: 0.12em;
    overflow: clip;
  }

  .figure {
    display: block;
  }

  .figure::before {
    content: attr(data-figure);
  }

  @media (prefers-reduced-motion: no-preference) {
    .figure {
      animation: roll 0.26s var(--spring) calc(var(--i) * 16ms) backwards;
    }
  }

  @keyframes roll {
    from {
      transform: translateY(115%);
    }
  }
</style>
