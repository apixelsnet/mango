<script lang="ts">
  import type { Snippet } from 'svelte';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import Count from './obi/Count.svelte';
  import { slides } from './obi/moving';
  import { banded } from './theme.svelte';

  let {
    id,
    title,
    cover,
    inLibrary = false,
    unread = 0,
    part,
    problem,
    onLibrary,
    href,
    pick,
    meta,
  }: {
    id: number;
    title: string;
    cover: string | null;
    inLibrary?: boolean;
    unread?: number;
    /** How much of it is read, from 0 to 1. Obi draws that under the name. */
    part?: number;
    /** What keeps the title from being checked for new chapters; the card then carries a sign. */
    problem?: string;
    /** Given, the card gets a button that adds the title to the library or takes it out. */
    onLibrary?: () => void;
    /** Where the card leads, when not to the title's own page. */
    href?: string;
    /** Given, a press on the card does this instead of leading anywhere. */
    pick?: () => void;
    meta?: Snippet;
  } = $props();
</script>

<div class="title-card" class:obi={banded()}>
  <div class="art">
    <a class="face" href={href ?? `#/title/${id}`} aria-label={banded() ? `${title}${unread > 0 ? `, unread chapters: ${unread}` : ''}` : undefined} onclick={(e) => pick && (e.preventDefault(), pick())}>
      <Cover src={cover} {title} />
      {#if banded()}
        <!-- Its name stands under it, and leads there too. -->
        <Count n={unread} />
      {:else}
        <span class="name"><span>{title}</span></span>
      {/if}
    </a>
    {#if unread > 0 && !banded()}
      <span class="unread"><span class="sr">Unread chapters: </span>{unread}</span>
    {/if}
    {#if problem}
      <span class="problem" title={problem}><span aria-hidden="true">!</span><span class="sr">{problem}</span></span>
    {/if}
    {#if onLibrary}
      <button
        class="mark"
        class:on={inLibrary}
        aria-pressed={inLibrary}
        aria-label={inLibrary ? `Remove ${title} from the library` : `Add ${title} to the library`}
        onclick={onLibrary}
      >
        <Icon name="bookmark" size={18} fill={inLibrary} />
      </button>
    {/if}
  </div>
  {#if banded()}
    <a class="under" class:level={part !== undefined} use:slides href={href ?? `#/title/${id}`} tabindex="-1" aria-hidden="true" onclick={(e) => pick && (e.preventDefault(), pick())}><span>{title}</span></a>
    {#if part !== undefined}<span class="meter" aria-hidden="true"><span style:transform="scaleX({part})"></span></span>{/if}
  {/if}
  {#if meta}
    <span class="meta">{@render meta()}</span>
  {/if}
</div>

<style>
  .title-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
    /* Off-screen cards are not laid out or painted, which keeps long grids quick.
       That also clips a card to its own box, so the box is grown by the room the
       shadow and the badge need, and pulled back by the same margins. */
    content-visibility: auto;
    contain-intrinsic-size: auto 300px;
    margin: -14px -12px -8px 0;
    padding: 14px 12px 8px 0;
  }

  /* In a row that scrolls sideways a card out of sight would claim the 300px for the whole row. */
  :global(.strip) > .title-card {
    content-visibility: visible;
  }

  .art {
    position: relative;
    container-type: inline-size;
  }

  .face {
    display: block;
  }

  .name {
    position: absolute;
    right: 8px;
    bottom: 8px;
    left: 8px;
    padding: 6px 8px;
    border: var(--frame-thin);
    background: var(--surface);
    font-size: 13px;
    font-weight: 900;
    line-height: 1.2;
  }

  /* The clamp sits inside the padding; on the padded box itself a cut-off line would show. */
  .name span {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .unread {
    position: absolute;
    top: -12px;
    right: -10px;
    display: flex;
    align-items: center;
    justify-content: center;
    min-width: 38px;
    height: 38px;
    padding: 0 8px;
    border: var(--frame);
    border-radius: 19px;
    background: var(--spot);
    color: var(--on-spot);
    font-size: 14px;
    font-weight: 900;
  }

  .problem {
    position: absolute;
    top: 6px;
    left: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border: var(--frame-thin);
    background: var(--surface);
    font-size: 17px;
    font-weight: 900;
  }

  .mark {
    position: absolute;
    top: 6px;
    left: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 44px;
    height: 44px;
    border: var(--frame-thin);
    background: var(--surface);
  }

  .mark.on {
    background: var(--spot);
    color: var(--on-spot);
  }

  .meta {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 0 8px;
    font-size: 12.5px;
    font-weight: 700;
  }

  /* ---------- Obi ---------- */

  /* Nothing hangs over the cover but the ends of its band, and it rises a little under the mouse. */
  .obi {
    gap: 9px;
    margin: -8px -4px;
    padding: 8px 4px;
  }

  .under {
    display: -webkit-box;
    overflow: hidden;
    font-size: 14.5px;
    font-weight: 900;
    line-height: 1.2;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  /* With a meter under it, a name takes the same room on every card, so that a row stays level: two lines, full or not. */
  .level {
    height: 2.4em;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  /* One line where the mouse can bring out the rest: a longer name slides (`slides` in obi/moving.ts). */
  @media (hover: hover) and (prefers-reduced-motion: no-preference) {
    :global(:root:not([data-still='on'])) .level {
      display: block;
      height: auto;
      line-height: 1.4;
      text-overflow: ellipsis;
      white-space: nowrap;
      -webkit-line-clamp: none;
      line-clamp: none;
    }
  }

  .obi .meter {
    height: 6px;
  }

  .obi .meta {
    flex-wrap: nowrap;
    color: var(--muted);
    font-size: 13px;
    font-weight: 500;
  }

  .obi .meta :global(span:first-child) {
    flex: none;
  }

  .obi .meta :global(span:not(:first-child)) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .obi .mark {
    right: 0;
    left: auto;
    top: 0;
    border: 0;
    background: var(--surface);
  }

  .obi .mark.on {
    background: var(--ink);
    color: var(--paper);
  }

  @media (max-width: 640px) {
    .obi {
      gap: 7px;
    }

    .under {
      font-size: 13px;
    }

    .obi .meter {
      height: 5px;
    }
  }

  /* A small cover, three across a phone: the name and the count take less of it. */
  @container (max-width: 125px) {
    .name {
      right: 4px;
      bottom: 4px;
      left: 4px;
      padding: 4px 5px;
      font-size: 11px;
    }

    .unread {
      top: -10px;
      right: -8px;
      min-width: 30px;
      height: 30px;
      padding: 0 6px;
      font-size: 12px;
    }

    .mark {
      top: 0;
      left: 0;
    }
  }
</style>
