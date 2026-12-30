<script lang="ts">
  import { NO_VIEW } from './api';
  import Icon from './Icon.svelte';
  import Locked from './Locked.svelte';
  import { lacks } from './plan.svelte';
  import { session } from './session.svelte';

  // Beside a failure a source's web view may help with: the way there, and where it is found later.
  let { source, where = 'elsewhere' }: { source: string; /** Where this stands: on the source's own page its button is in sight. */ where?: 'elsewhere' | 'here' | null } = $props();
</script>

{#if lacks('webView')}
  <Locked />
  <small>The web view lets you complete this verification yourself.</small>
{:else if source === NO_VIEW}
  <!-- What failed says that there is none. -->
{:else if session.webView}
  <a class="btn spot" href="#/web-view/{source}"><Icon name="globe" size={18} />Open web view</a>
  {#if where}<small>{where === 'here' ? 'Also available from the globe button above.' : 'Also available from the globe button on the source’s page.'}</small>{/if}
{:else if !session.admin}
  <small>Ask an admin to open the web view.</small>
{/if}

<style>
  small {
    flex: 1 1 100%;
    color: var(--muted);
    font-size: 13px;
    font-weight: 500;
  }
</style>
