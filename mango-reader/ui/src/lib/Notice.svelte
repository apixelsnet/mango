<script lang="ts">
  import type { Snippet } from 'svelte';
  import WayIn from './WayIn.svelte';

  // One place for the three things a screen says instead of its content:
  // still loading, it failed, there is nothing here.
  let {
    loading = false,
    error = null,
    webView = null,
    where = 'elsewhere',
    retry,
    children,
  }: {
    loading?: boolean;
    error?: string | null;
    /** The source whose web view may help with the error. */
    webView?: string | null;
    /** Where this stands: on the source's own page the web view's button is in sight. */
    where?: 'elsewhere' | 'here';
    retry?: () => void;
    children?: Snippet;
  } = $props();
</script>

{#if error}
  <div class="notice problem rises" role="alert">
    <strong>That did not work.</strong>
    <span>{error}</span>
    {#if retry}<button class="btn" onclick={retry}>Try again</button>{/if}
    {#if webView}<WayIn source={webView} {where} />{/if}
  </div>
{:else if loading}
  <div class="notice" role="status"><span class="dots" aria-hidden="true"></span>Loading</div>
{:else if children}
  <div class="notice">{@render children()}</div>
{/if}

<style>
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 14px;
    padding: 18px 20px;
    border: var(--frame-thin);
    border-style: dashed;
    font-weight: 700;
  }

  .problem {
    border: var(--frame);
    background: var(--surface);
    box-shadow: var(--sh-4);
  }

  .problem span {
    flex: 1 1 240px;
    font-weight: 500;
    overflow-wrap: anywhere;
  }

  .dots {
    width: 36px;
    height: 18px;
    background-image: var(--dots);
    background-size: 9px 9px;
    animation: slide 0.8s steps(4) infinite;
  }

  @keyframes slide {
    to {
      background-position: 36px 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .dots {
      animation: none;
    }
  }
</style>
