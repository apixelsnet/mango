<script lang="ts">
  import Icon from '../lib/Icon.svelte';
  import { get, message, type Count, type Stats } from '../lib/api';
  import Notice from '../lib/Notice.svelte';

  let data = $state<Stats | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);

  async function load() {
    error = null;
    try {
      // Days and months as this device’s clock has them, not UTC's.
      data = await get<Stats>(`/stats?tz=${-new Date().getTimezoneOffset()}`);
    } catch (e) {
      error = message(e);
    }
    loading = false;
  }
  load();

  const most = (list: Count[]) => Math.max(1, ...list.map((entry) => entry.count));
  const monthName = (key: string) => {
    const [year, month] = key.split('-').map(Number);
    return new Date(year, month - 1, 1).toLocaleDateString(undefined, { month: 'short' });
  };
</script>

{#snippet bars(title: string, list: Count[])}
  <section class="panel block">
    <h2 class="display caps">{title}</h2>
    {#if list.length === 0}
      <p class="muted">Nothing yet.</p>
    {:else}
      <ul>
        {#each list as entry (entry.name)}
          <li>
            <span class="name">{entry.name}</span>
            <span class="bar" aria-hidden="true"><span style:width="{(entry.count / most(list)) * 100}%"></span></span>
            <strong>{entry.count}</strong>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/snippet}

<div class="page">
  <div class="page-head">
    <div class="titled">
      <a class="crumb" href="#/"><Icon name="back" size={16} stroke={3} />Library</a>
      <h1 class="display caps">Stats</h1>
    </div>
    <span class="muted">What your reading adds up to. Days follow this device’s clock.</span>
  </div>

  <Notice {loading} {error} retry={load} />

  {#if data}
    <div class="tiles">
      {#each [['Titles', data.titles], ['Begun', data.started], ['Read to the end', data.finished], ['Chapters read', data.read], ['Days with reading', data.days], ['Days in a row', data.streak], ['Chapters saved', data.downloaded], ['Bookmarks', data.bookmarks], ['Saved pages', data.pageMarks]] as [label, value] (label)}
        <div class="panel tile"><span class="display">{value.toLocaleString()}</span><span>{label}</span></div>
      {/each}
    </div>

    <section class="panel block">
      <h2 class="display caps">Chapters read, month by month</h2>
      <div class="months">
        {#each data.months as month (month.name)}
          <div class="month" title="{month.count} in {month.name}">
            <strong>{month.count || ''}</strong>
            <span class="column" style:height="{(month.count / most(data.months)) * 100}%"></span>
            <span class="label">{monthName(month.name)}</span>
          </div>
        {/each}
      </div>
    </section>

    <div class="split">
      {@render bars('Sources', data.sources)}
      {@render bars('Genres', data.genres)}
      {@render bars('Status', data.statuses)}
    </div>
  {/if}
</div>

<style>
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 14px;
  }

  .tile {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 14px;
  }

  .tile .display {
    font-size: 30px;
    line-height: 1.1;
  }

  .tile span:last-child {
    font-size: 11px;
    font-weight: 900;
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }

  .block {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 18px;
  }

  .months {
    display: grid;
    grid-template-columns: repeat(12, minmax(0, 1fr));
    gap: 6px;
    height: 200px;
  }

  .month {
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .month strong {
    font-size: 11px;
  }

  .column {
    width: 100%;
    min-height: 2px;
    border: 2px solid var(--ink);
    background: var(--spot);
  }

  .label {
    font-size: 11px;
    font-weight: 700;
  }

  .split {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
    gap: 18px;
    align-items: start;
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  li {
    display: grid;
    grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr) auto;
    align-items: center;
    gap: 10px;
    font-size: 13px;
  }

  .name {
    overflow: hidden;
    font-weight: 700;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bar {
    display: flex;
    height: 12px;
    border: 2px solid var(--ink);
  }

  .bar span {
    background: var(--ink);
  }
</style>
