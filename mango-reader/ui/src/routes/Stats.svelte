<script lang="ts">
  import Icon from '../lib/Icon.svelte';
  import { get, message, type Count, type Stats } from '../lib/api';
  import Notice from '../lib/Notice.svelte';
  import Year from '../lib/obi/Year.svelte';
  import Pile from '../lib/obi/Pile.svelte';
  import Rolls from '../lib/obi/Rolls.svelte';
  import Band from '../lib/obi/Band.svelte';
  import { banded } from '../lib/theme.svelte';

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

  const many = (n: number, one: string, more: string) => `${n.toLocaleString()} ${n === 1 ? one : more}`;
  /** The library in three parts that add up to it. */
  const parts = $derived(
    data
      ? [
          { name: 'Read to the end', count: data.finished, look: 'full' },
          { name: 'In progress', count: data.started - data.finished, look: 'half' },
          { name: 'Not begun', count: data.titles - data.started, look: 'none' },
        ]
      : [],
  );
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

  {#if data && banded()}
    <Band label="What you have read" done>
      <div class="sum">
        <p><span class="display huge"><Rolls value={data.read.toLocaleString()} /></span><span class="display">{data.read === 1 ? 'chapter' : 'chapters'} read<br />on {many(data.days, 'day', 'days')}</span></p>
        <p><span class="display huge"><Rolls value={data.streak.toLocaleString()} /></span><span class="display">{data.streak === 1 ? 'day' : 'days'}<br />in a row</span></p>
      </div>
    </Band>

    <section class="part">
      <div class="section-head"><h2 class="display">{many(data.titles, 'title', 'titles')} in your library</h2></div>
      {#if data.titles}
        <div class="whole" aria-hidden="true">
          {#each parts.filter((part) => part.count > 0) as part (part.name)}<span class={part.look} style:flex-grow={part.count}></span>{/each}
        </div>
      {/if}
      <ul class="figures">
        {#each parts as part (part.name)}
          <li><span class="display">{part.count.toLocaleString()}</span><span class="what"><span class="swatch {part.look}" aria-hidden="true"></span>{part.name}</span></li>
        {/each}
        {#each [['Chapters saved', data.downloaded], ['Bookmarks', data.bookmarks], ['Saved pages', data.pageMarks]] as [label, value] (label)}
          <li><span class="display">{value.toLocaleString()}</span><span class="what">{label}</span></li>
        {/each}
      </ul>
    </section>

    <section class="part">
      <div class="section-head"><h2 class="display">Chapters read, month by month</h2></div>
      <Year months={data.months} />
    </section>

    <div class="piles">
      <Pile title="Sources" list={data.sources} cloth="var(--cloth-browse)" />
      <Pile title="Genres" list={data.genres} cloth="var(--cloth-updates)" />
      <Pile title="Status" list={data.statuses} cloth="var(--cloth-downloads)" />
    </div>
  {:else if data}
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
    letter-spacing: calc(0.1em * var(--loose));
    text-transform: var(--capitals);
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
    border: var(--frame-thin);
    background: var(--mark);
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
    border: var(--frame-thin);
  }

  .bar span {
    background: var(--ink);
  }

  /* ---------- Obi ---------- */

  .sum {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 22px clamp(36px, 9vw, 150px);
    padding: 40px 0;

    /* A number too long for its line has its words under it. */
    & p {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 8px 18px;
      font-size: clamp(16px, 2.3vw, 29px);
      line-height: 1.2;
    }

    & .huge {
      font-size: clamp(50px, 8vw, 104px);
      line-height: 0.86;
    }
  }

  .part {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  /* Ink for what is read, screentone for what is left, as in every bar. */
  .whole {
    display: flex;
    gap: 3px;
    height: 34px;
  }

  .whole span {
    flex: 0 1 0;
    min-width: 3px;
  }

  .full {
    background: var(--ink);
  }

  .half {
    background: var(--tone);
  }

  .none {
    box-shadow: inset 0 0 0 1.5px var(--ink);
  }

  .figures {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 20px;
  }

  .figures li {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
  }

  .figures .display {
    font-size: 32px;
    line-height: 1.1;
  }

  .what {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 15px;
  }

  .swatch {
    flex: none;
    width: 14px;
    height: 14px;
  }

  .piles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 1fr));
    align-items: start;
    gap: 34px 48px;
  }

  @media (max-width: 640px) {
    .sum {
      padding: 24px 0;
    }

    .whole {
      height: 26px;
    }

    .figures {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: 16px;
    }

    .figures .display {
      font-size: 26px;
    }
  }
</style>
