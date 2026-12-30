<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { api, ApiError, get, message, pending, send, type Source } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { leftWebView } from '../lib/letIn';
  import { name } from '../lib/named.svelte';
  import Notice from '../lib/Notice.svelte';
  import { back, up } from '../lib/router.svelte';
  import { session } from '../lib/session.svelte';
  import { banded } from '../lib/theme.svelte';

  // A source's site, shown by a browser on Mango's server: pictures of the page come here, and
  // what is pressed and typed goes back. See docs/features/16-web-view.md.

  let { id }: { id: string } = $props();

  /** What Mango says of the page beside its picture. */
  type Head = {
    at: number;
    seen: number;
    stage: 'starting' | 'open' | 'failed';
    downloaded?: number;
    url: string;
    title: string;
    loading: boolean;
    back: boolean;
    check: boolean;
    banned: boolean;
    passed: boolean;
    trouble: string | null;
    width: number;
    height: number;
    x?: number;
    y?: number;
  };
  type Deed = { type: string; x?: number; y?: number; dx?: number; dy?: number; text?: string; key?: string; width?: number; height?: number; scale?: number };

  /** As large as a page is drawn, and how many points a picture has at most: more is slower than it is sharp. */
  const LARGEST = 1600;
  const POINTS = 1_600_000;
  /** Moves of the pointer are sent together, this often. */
  const MOVES_MS = 50;
  /** A finger held still this long takes hold of what is under it, instead of scrolling. */
  const HOLD_MS = 350;
  const SLOP = 8;
  const KEYS = ['Enter', 'Backspace', 'Tab', 'Delete', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown'];
  /** Always in the field, so that a phone's keyboard has something to delete. */
  const FILLER = '\u200b';

  let source = $state<Source | null>(null);
  $effect(() => name(source ? `Web view: ${source.name}` : null));
  let view: string | null = null;
  let head = $state<Head | null>(null);
  let error = $state<string | null>(null);
  let closed = $state(false);
  let drawn = $state(false);
  let typing = $state(false);

  let box = $state<HTMLElement>();
  let canvas = $state<HTMLCanvasElement>();
  let field = $state<HTMLInputElement>();
  let size = { width: 1000, height: 700, scale: 1 };

  const leaving = new AbortController();

  function measure() {
    const within = (n: number) => Math.round(Math.min(LARGEST, Math.max(280, n)));
    const [width, height] = [within(box?.clientWidth ?? 1000), within(box?.clientHeight ?? 700)];
    const sharp = Math.min(devicePixelRatio || 1, 2, Math.sqrt(POINTS / (width * height)));
    return { width, height, scale: Math.max(1, Math.floor(sharp * 4) / 4) };
  }

  async function open() {
    view = null;
    head = null;
    error = null;
    closed = false;
    drawn = false;
    size = measure();
    try {
      const made = await send<{ id: string }>('POST', `/sources/${id}/web-view`, size);
      view = made.id;
      if (leaving.signal.aborted) return leave();
      watch(made.id);
    } catch (e) {
      error = message(e);
    }
  }

  /** Until the page is in front again. */
  const shown = () =>
    new Promise<void>((done) => {
      if (!document.hidden) return done();
      document.addEventListener('visibilitychange', () => done(), { once: true, signal: leaving.signal });
    });

  /** Asks for what is new, one question after another. The answer waits until there is something. */
  async function watch(mine: string) {
    let missed = 0;
    while (view === mine) {
      await shown();
      if (view !== mine) return;
      try {
        const news = await api<ArrayBuffer>(`/web-views/${mine}?after=${head?.at ?? 0}&seen=${head?.seen ?? 0}`, { raw: true, signal: leaving.signal });
        const length = new DataView(news).getUint32(0);
        const next: Head = JSON.parse(new TextDecoder().decode(new Uint8Array(news, 4, length)));
        if (news.byteLength > 4 + length) await paint(next, new Blob([new Uint8Array(news, 4 + length)], { type: 'image/jpeg' }));
        if (view !== mine) return;
        head = next;
        missed = 0;
      } catch (e) {
        if (leaving.signal.aborted || view !== mine) return;
        if (e instanceof ApiError && e.code === 'web_view_closed') {
          view = null;
          closed = true;
          return;
        }
        // A connection that dropped comes back; one that stays away is said.
        if (++missed > 3) {
          error = message(e);
          leave();
          return;
        }
        await new Promise((next) => setTimeout(next, 500 * 2 ** missed));
      }
    }
  }

  async function paint(to: Head, picture: Blob) {
    const part = await createImageBitmap(picture);
    if (canvas) {
      if (canvas.width !== to.width || canvas.height !== to.height) {
        canvas.width = to.width;
        canvas.height = to.height;
      }
      canvas.getContext('2d', { alpha: false })?.drawImage(part, to.x ?? 0, to.y ?? 0);
      drawn = true;
    }
    part.close();
  }

  // ---------- what the reader does ----------

  let deeds: Deed[] = [];
  let sending = false;
  let soon: ReturnType<typeof setTimeout> | undefined;

  function does(deed: Deed) {
    if (!view) return;
    const last = deeds.at(-1);
    if (deed.type === 'move' && last?.type === 'move') deeds[deeds.length - 1] = deed;
    else if (deed.type === 'wheel' && last?.type === 'wheel') {
      last.dx! += deed.dx!;
      last.dy! += deed.dy!;
    } else deeds.push(deed);
    if (deed.type === 'move' || deed.type === 'drag') soon ??= setTimeout(flush, MOVES_MS);
    else flush();
  }

  /** One request at a time: what happens meanwhile goes with the next. */
  async function flush() {
    clearTimeout(soon);
    soon = undefined;
    if (sending) return;
    sending = true;
    while (deeds.length && view) {
      const events = deeds;
      deeds = [];
      // One that is lost is seen on the page, and done again; whether the page is gone is told by the picture's own request.
      await send('POST', `/web-views/${view}`, { events }).catch(() => {});
    }
    sending = false;
  }

  function at(event: PointerEvent | WheelEvent) {
    const area = canvas!.getBoundingClientRect();
    return { x: Math.round(((event.clientX - area.left) / area.width) * size.width), y: Math.round(((event.clientY - area.top) / area.height) * size.height) };
  }

  /** What a finger or a held button is doing. */
  type Press = { by: number; x: number; y: number; how: 'maybe' | 'scroll' | 'hold' };
  let press: Press | null = null;
  let hold: ReturnType<typeof setTimeout> | undefined;

  function down(event: PointerEvent) {
    if (press || event.button !== 0) return;
    canvas!.setPointerCapture(event.pointerId);
    const where = at(event);
    if (event.pointerType !== 'touch') {
      field?.focus({ preventScroll: true });
      press = { by: event.pointerId, ...where, how: 'hold' };
      does({ type: 'move', ...where });
      return does({ type: 'down', ...where });
    }
    const mine: Press = { by: event.pointerId, ...where, how: 'maybe' };
    press = mine;
    hold = setTimeout(() => {
      if (press !== mine || mine.how !== 'maybe') return;
      mine.how = 'hold';
      does({ type: 'move', ...where });
      does({ type: 'down', ...where });
    }, HOLD_MS);
  }

  function move(event: PointerEvent) {
    const where = at(event);
    if (!press) {
      if (event.pointerType !== 'touch') does({ type: 'move', ...where });
      return;
    }
    if (press.by !== event.pointerId) return;
    if (press.how === 'hold') return does({ type: 'drag', ...where });
    if (press.how === 'maybe' && Math.hypot(where.x - press.x, where.y - press.y) < SLOP) return;
    press.how = 'scroll';
    does({ type: 'wheel', ...where, dx: press.x - where.x, dy: press.y - where.y });
    press.x = where.x;
    press.y = where.y;
  }

  function release(event: PointerEvent) {
    if (press?.by !== event.pointerId) return;
    clearTimeout(hold);
    const where = at(event);
    if (press.how === 'maybe' && event.type === 'pointerup') {
      does({ type: 'move', ...where });
      does({ type: 'down', ...where });
      does({ type: 'up', ...where });
    } else if (press.how === 'hold') does({ type: 'up', ...where });
    press = null;
  }

  function wheel(event: WheelEvent) {
    event.preventDefault();
    const by = event.deltaMode === 0 ? 1 : event.deltaMode === 1 ? 40 : size.height;
    does({ type: 'wheel', ...at(event), dx: Math.round(event.deltaX * by), dy: Math.round(event.deltaY * by) });
  }

  function key(event: KeyboardEvent) {
    // The way out for a keyboard: Tab goes to the page.
    if (event.key === 'Escape') {
      event.preventDefault();
      return outside?.focus();
    }
    if (event.isComposing || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey || !KEYS.includes(event.key)) return;
    event.preventDefault();
    does({ type: 'key', key: event.key });
  }
  /** Never switched off, so it can always take the focus. */
  let outside = $state<HTMLButtonElement>();

  // What stands in the field: a keyboard that corrects itself changes what it wrote before.
  let written = FILLER;

  /** Sends on how the field differs from what was sent. */
  function take() {
    const now = field!.value;
    let same = 0;
    while (same < now.length && same < written.length && now[same] === written[same]) same++;
    for (let i = same; i < written.length; i++) does({ type: 'key', key: 'Backspace' });
    if (now.length > same) does({ type: 'text', text: now.slice(same) });
    written = now;
  }

  function typed(event: Event) {
    take();
    if (!(event as InputEvent).isComposing) afresh();
  }

  /** A character put together from several keys is done. Some browsers say so before they say it was written. */
  function composed() {
    take();
    afresh();
  }

  function afresh() {
    if (!field) return;
    field.value = written = FILLER;
  }

  // ---------- coming and going ----------

  /** Closes the page. The source gets its cookies then, so what is read next waits for that. */
  function leave() {
    const mine = view;
    view = null;
    if (!mine) return;
    leftWebView(id);
    pending.change = Promise.all([pending.change, send('DELETE', `/web-views/${mine}`).catch(() => {})]);
  }

  onMount(() => {
    get<{ sources: Source[] }>('/sources')
      .then((all) => (source = all.sources.find((s) => s.id === id) ?? null))
      .catch(() => {});
    afresh();
    canvas!.addEventListener('wheel', wheel, { passive: false });
    let settled: ReturnType<typeof setTimeout> | undefined;
    const watcher = new ResizeObserver(() => {
      clearTimeout(settled);
      settled = setTimeout(() => {
        const now = measure();
        if (now.width === size.width && now.height === size.height && now.scale === size.scale) return;
        size = now;
        does({ type: 'size', ...now });
      }, 200);
    });
    watcher.observe(box!);
    const gone = () => view && fetch(`api/web-views/${view}`, { method: 'DELETE', keepalive: true }).catch(() => {});
    addEventListener('pagehide', gone);
    open();
    return () => {
      clearTimeout(settled);
      watcher.disconnect();
      removeEventListener('pagehide', gone);
    };
  });
  onDestroy(() => {
    leaving.abort();
    leave();
  });

  const site = $derived.by(() => {
    try {
      return head ? new URL(head.url).host : '';
    } catch {
      return '';
    }
  });
  const starting = $derived(!error && !closed && (!head || head.stage === 'starting' || (!drawn && head.stage === 'open' && !head.trouble)));
  const megabytes = $derived(head?.downloaded === undefined ? null : Math.round(head.downloaded / 1e6));
</script>

<div class="page whole">
  <div class="page-head">
    <div class="titled named">
      <a class="crumb" href="#/source/{id}" onclick={(e) => (e.preventDefault(), up(`/source/${id}`))}><Icon name="back" size={16} stroke={3} />The source</a>
      <h1 class="display">{source?.name ?? 'Web view'}</h1>
      {#if source}<span class="tag">Web view</span>{/if}
    </div>
  </div>

  <div class="says" role="status">
    {#if head?.passed}
      <div class="panel word rises">
        <strong>Verification complete</strong>
        <span>This source can now access the site. If an account is required, sign in before you leave.</span>
        <button class="btn spot" onclick={() => back(`/source/${id}`)}><Icon name="check" size={18} stroke={3} />Go back</button>
      </div>
    {:else if head?.banned}
      <div class="panel word">
        <strong>Access blocked by the site</strong>
        <span>The site has blocked this server’s address, and verification is not offered. {session.admin ? 'Using a proxy may restore access.' : 'An admin may restore access by setting up a proxy.'}</span>
        {#if session.admin}<a class="btn" href="#/settings/sources">Open settings</a>{/if}
      </div>
    {:else if head?.check}
      <div class="panel word">
        <strong>Verification required</strong>
        <span>This site uses Cloudflare to verify visitors. Complete the check below to continue.</span>
      </div>
    {:else}
      <p class="muted">Complete a verification or sign in to the site. This source will use the resulting session.</p>
    {/if}
  </div>

  {#if error || head?.stage === 'failed'}
    <Notice error={error ?? head?.trouble ?? 'The browser did not start.'} retry={open} />
  {:else if closed}
    <Notice>
      The web view closed due to inactivity.
      <button class="btn spot" onclick={open}>Reopen</button>
    </Notice>
  {:else if head?.trouble}
    <Notice error={head.trouble} retry={() => does({ type: 'reload' })} />
  {/if}

  <div class="window" hidden={!!error || closed || head?.stage === 'failed'}>
    <div class="bar">
      <div class="tools" class:cut={banded()}>
        <button class="btn icon" aria-label="Back in the page" title="Back in the page" disabled={!head?.back} onclick={() => does({ type: 'back' })}><Icon name="back" stroke={3} /></button>
        <button class="btn icon" bind:this={outside} aria-label="Load the page again" title="Load the page again" onclick={() => does({ type: 'reload' })}><Icon name="refresh" /></button>
        <button class="btn icon keys" aria-label="Keyboard" title="Keyboard" aria-pressed={typing} onmousedown={(e) => e.preventDefault()} onclick={() => (typing ? field?.blur() : field?.focus({ preventScroll: true }))}><Icon name="keyboard" /></button>
      </div>
      <span class="site" title={head?.url}>
        {#if head?.loading}<span class="spinner" aria-hidden="true"></span>{:else if head?.url.startsWith('https:')}<Icon name="lock" size={14} />{/if}
        <span>{site}</span>
      </span>
    </div>
    <div class="screen" bind:this={box}>
      <!-- The page itself is a picture: what can be done by keyboard goes through the field over it. -->
      <canvas
        bind:this={canvas}
        aria-hidden="true"
        onmousedown={(e) => e.preventDefault()}
        onpointerdown={down}
        onpointermove={move}
        onpointerup={release}
        onpointercancel={release}
        oncontextmenu={(e) => e.preventDefault()}
      ></canvas>
      <input
        bind:this={field}
        type="text"
        aria-label="{head?.title || 'The page'}: type here, Escape leaves the page"
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        onfocus={() => (typing = true)}
        onblur={() => ((typing = false), afresh())}
        onkeydown={key}
        oninput={typed}
        oncompositionend={composed}
      />
      {#if starting}
        <div class="wait">
          <span class="spinner" aria-hidden="true"></span>
          {#if megabytes !== null}
            <strong>Downloading the browser: {megabytes} MB</strong>
            <span>Required once. This may take a few minutes.</span>
          {:else}
            <strong>Loading the page</strong>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  /* All of it fits the screen, the page inside it as large as is left: a page that scrolls in
     one that scrolls is hard to hold. What is said above has its room kept, so that the page
     does not move under a finger when it changes. */
  .whole {
    --rest: 416px;
    gap: 16px;
    padding-bottom: 20px;
  }

  .says {
    display: flex;
    flex-direction: column;
    justify-content: center;
    min-height: 74px;
  }

  .says > p {
    margin: 0;
  }

  .word {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 16px;
    padding: 12px 18px;
  }

  .word span {
    flex: 1 1 280px;
  }

  .window {
    display: flex;
    flex-direction: column;
    max-width: 1600px;
    border: var(--frame);
    background: var(--surface);
  }

  .window[hidden] {
    display: none;
  }

  .bar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px;
    border-bottom: var(--frame-thin);
  }

  .site {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font-size: 14px;
    font-weight: 700;
  }

  .site > span:last-child {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .screen {
    position: relative;
    height: clamp(320px, calc(100dvh / var(--zoom) - var(--rest)), 1400px);
    overflow: hidden;
  }

  .screen:has(input:focus) {
    outline: 3px solid var(--spot);
    outline-offset: 0;
  }

  canvas {
    display: block;
    width: 100%;
    height: 100%;
    touch-action: none;
    -webkit-user-select: none;
    user-select: none;
  }

  /* Over the page, unseen: it takes what is typed, and presses go past it. */
  .screen input {
    position: absolute;
    top: 0;
    left: 0;
    width: 1px;
    height: 24px;
    padding: 0;
    border: 0;
    opacity: 0;
    font-size: 16px;
    pointer-events: none;
  }

  .wait {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 20px;
    background: var(--surface);
    text-align: center;
  }

  .wait .spinner {
    font-size: 28px;
  }

  /* With a mouse a press in the page is enough to type there. */
  @media (hover: hover) and (pointer: fine) {
    .keys {
      display: none;
    }
  }

  :global(:root[data-nav='tabs']) .whole {
    --rest: 440px;
  }

  @media (max-width: 640px) {
    :global(:root[data-nav]) .whole {
      --rest: 362px;
      gap: 10px;
      padding-bottom: 0;
    }

    .whole .tag {
      display: none;
    }

    .says {
      min-height: 92px;
      font-size: 14px;
    }

    .word {
      gap: 2px 12px;
      padding: 8px 14px;
    }

    .window {
      margin: 0 calc(-1 * var(--gutter));
      border-right: 0;
      border-left: 0;
    }
  }
</style>
