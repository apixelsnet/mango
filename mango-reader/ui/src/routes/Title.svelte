<script lang="ts">
  import { fail, offer, settle, tell } from '../lib/undoing.svelte';
  import { name } from '../lib/named.svelte';
  import { api, get, message, pending, send, wayIn, type Category, type Chapter, type Gap, type Namesake, type PageMark, type Queued, type Title } from '../lib/api';
  import Arrange from '../lib/Arrange.svelte';
  import Cover from '../lib/Cover.svelte';
  import { display } from '../lib/display.svelte';
  import DownloadTag from '../lib/DownloadTag.svelte';
  import Icon from '../lib/Icon.svelte';
  import { keep, recall } from '../lib/keep';
  import { letIn } from '../lib/letIn';
  import Notice from '../lib/Notice.svelte';
  import Count from '../lib/obi/Count.svelte';
  import Focus from '../lib/obi/Focus.svelte';
  import { slipOff } from '../lib/obi/moving';
  import Save from '../lib/obi/Save.svelte';
  import Volumes from '../lib/obi/Volumes.svelte';
  import { banded } from '../lib/theme.svelte';
  import { dayOf } from '../lib/problems';
  import { canKeep, forget as forgetHere, keep as keepHere, keptChapters, roomTaken } from '../lib/offline';
  import { lacks } from '../lib/plan.svelte';
  import { savingData } from '../lib/saver';
  import { session } from '../lib/session.svelte';
  import { pref, setPref } from '../lib/prefs.svelte';
  import { left, moving, queueOf, waiting, WHY, type Waits } from '../lib/queue';
  import { back, go } from '../lib/router.svelte';
  import { lands } from '../lib/obi/carry';
  import Similar from '../lib/Similar.svelte';
  import Sure from '../lib/Sure.svelte';
  import Switch from '../lib/Switch.svelte';
  import Tracking from '../lib/Tracking.svelte';
  import WayIn from '../lib/WayIn.svelte';
  import What from '../lib/What.svelte';
  import { ago, chapterRange, chapterShort, copyText, runs, every, langName, readAt, sized, STATUS } from '../lib/util';
  import { markdown } from '../lib/markdown';

  const WEEK = 7 * 86400;

  type Sort = 'source' | 'number' | 'date';
  /** `volumes` puts a heading over each volume's chapters. */
  type View = { sort: Sort; down: boolean; volumes: boolean };

  const SORTS: [Sort, string][] = [
    ['source', 'Source order'],
    ['number', 'Number'],
    ['date', 'Date'],
  ];
  const DEFAULT: View = { sort: 'source', down: true, volumes: false };

  type Show = 'all' | 'unread' | 'downloaded' | 'bookmarked';

  const SHOWS: [Show, string][] = [
    ['all', 'All chapters'],
    ['unread', 'Unread'],
    ['downloaded', 'Downloaded'],
    ['bookmarked', 'Bookmarked'],
  ];

  let { id }: { id: number } = $props();

  /** The title last open, if it is this one: come back to from the reader, it shows at once. */
  function before(): Title | null {
    const was = recall<Title>('title');
    return was?.id === id ? was : null;
  }

  let title = $state<Title | null>(before());
  $effect(() => name(title?.title));
  let loading = $state(true);
  let error = $state<string | null>(null);
  // A failed refresh keeps what is on screen and says so, instead of replacing it.
  let refreshing = $state(false);
  let refreshError = $state<string | null>(null);
  let webView = $state<string | null>(null);
  let menu = $state(false);
  // Null until More or Less is pressed: the summary then starts as Settings say, folded by default.
  let wholeText = $state<boolean | null>(null);
  const summaryOpen = $derived(wholeText ?? pref('title.wholeSummary', false));
  let filters = $state(false);
  // The chapter whose own menu is open.
  let opened = $state<number | null>(null);
  // Picking chapters to act on several at once.
  let picking = $state(false);
  let picked = $state<Record<number, boolean>>({});
  // The chapter picked last: a long press or a shift-click on another takes in every chapter between.
  let anchor = $state<number | null>(null);
  // What the list is narrowed to lasts as long as the page: the next title opened shows whole.
  let show = $state<Show>('all');
  let group = $state('');
  // The volume taken off the shelf, in Obi: null is what is in none, undefined every one of them.
  let volume = $state<number | null | undefined>(undefined);
  // The uploads a title that shows one per chapter does not prefer, shown anyway.
  let others = $state(false);
  // Library titles of the same name, found when this one was about to be added.
  let namesakes = $state<Namesake[] | null>(null);
  // The panels that open over the about column.
  let panel = $state<'edit' | 'groups' | null>(null);
  let marks = $state<PageMark[]>([]);
  // Chapters kept on this device, and how keeping more is going.
  let here = $state<Set<number>>(new Set());
  let keeping = $state('');
  // How tall the bar along the bottom is: picking wraps its actions onto more lines on a phone, and the list must still scroll clear of them.
  let dock = $state(0);

  // A title that shows one upload per chapter counts chapters, not uploads.
  const chapters = $derived((title?.chapters ?? []).filter((c) => others || !c.duplicate));
  const unread = $derived(chapters.filter((c) => !c.read).length);
  const saved = $derived(chapters.filter((c) => c.downloaded).length);
  const duplicates = $derived((title?.chapters ?? []).filter((c) => c.duplicate).length);
  const merged = $derived((title?.members.length ?? 0) > 1);
  /** Who wrote and drew it, each once: a source can list several, with commas between. */
  const makers = $derived([
    ...new Set(
      [title?.author, title?.artist]
        .flatMap((names) => (names ?? '').split(','))
        .map((name) => name.trim())
        .filter(Boolean),
    ),
  ]);

  async function copyTitle() {
    if (title) tell((await copyText(title.title)) ? 'Title copied.' : 'Could not copy the title.');
  }
  // The order is kept for every title, on the server like the library's.
  const view = $derived<View>({ ...DEFAULT, ...pref<Partial<View>>('title.view', {}) });
  // Also of the uploads the list leaves out: it can be narrowed to them, and they can be put first.
  const groups = $derived([...new Set((title?.chapters ?? []).map((c) => c.scanlator ?? '').filter(Boolean))].sort((a, b) => a.localeCompare(b)));
  // A group a refresh took away narrows nothing.
  const from = $derived(groups.includes(group) ? group : '');
  const filtering = $derived(show !== 'all' || from !== '');
  // One volume makes no shelf, and many sources name none.
  const shelved = $derived(banded() && new Set(chapters.map((c) => c.volume).filter((v) => v !== null)).size > 1);
  const only = $derived(shelved && chapters.some((c) => c.volume === volume) ? volume : undefined);
  const listed = $derived.by(() => {
    const shown: Record<Show, (c: Chapter) => boolean> = { all: () => true, unread: (c) => !c.read, downloaded: (c) => c.downloaded, bookmarked: (c) => c.bookmark };
    // A group picked shows all of its uploads, whichever ones the title prefers.
    const list = (from ? (title?.chapters ?? []) : chapters).filter((c) => shown[show](c) && (!from || c.scanlator === from) && (only === undefined || c.volume === only));
    // Sources list the newest first, and so does every order here until it is turned round.
    if (view.sort !== 'source') {
      const key = view.sort === 'number' ? (c: Chapter) => c.number : (c: Chapter) => c.dateUpload || c.fetchedAt * 1000;
      list.sort((a, b) => key(b) - key(a));
    }
    return view.down ? list : list.reverse();
  });
  // Where each gap in the numbers shows: over the chapter it stands before in the list, or at its
  // end. One with no such place, in an order that is not by number, shows over the list.
  const gaps = $derived.by(() => {
    const open = (title?.gaps ?? []).filter((gap) => !gap.hidden);
    const over: Record<number, Gap[]> = {};
    const end: Gap[] = [];
    if (filtering || only !== undefined || view.sort === 'date') return { over, end, loose: open };
    const left = new Set(open);
    const take = (low: number, high: number) => {
      const found = [...left].filter((gap) => gap.from > low && gap.to < high);
      for (const gap of found) left.delete(gap);
      return view.down ? found.reverse() : found;
    };
    const numbered = listed.filter((c) => c.number >= 0);
    numbered.forEach((c, k) => {
      if (!k) return;
      const near = [Math.floor(numbered[k - 1].number), Math.floor(c.number)];
      const found = take(Math.min(...near), Math.max(...near));
      if (found.length) over[c.id] = found;
    });
    // Those under the lowest number go beyond the oldest chapter.
    const oldest = view.down ? numbered[numbered.length - 1] : numbered[0];
    if (oldest) {
      const found = take(-1, Math.floor(oldest.number));
      if (view.down) end.push(...found);
      else if (found.length) over[oldest.id] = found;
    }
    return { over, end, loose: [...left] };
  });
  const putAway = $derived((title?.gaps ?? []).filter((gap) => gap.hidden));
  /** The same title on other sources, picked to be read along with this one. */
  const elsewhere = $derived(`#/search?q=${encodeURIComponent(title?.title ?? '')}&merge=${id}`);

  function notMissing(gap: Gap) {
    const mark = (hidden: boolean) => {
      if (title) title.gaps = title.gaps.map((one) => (one.from === gap.from && one.to === gap.to ? { ...one, hidden } : one));
    };
    mark(true);
    offer(`${chapterRange(gap)} not counted as missing.`, {
      undo: () => mark(false),
      commit: () => send('PUT', `/manga/${id}/gaps`, { from: gap.from, to: gap.to, hidden: true }),
      failed: () => mark(false),
    });
  }

  async function missingAgain() {
    try {
      for (const { from, to } of putAway) await send('PUT', `/manga/${id}/gaps`, { from, to, hidden: false });
      if (title) title.gaps = title.gaps.map((gap) => ({ ...gap, hidden: false }));
    } catch (e) {
      fail(e);
    }
  }

  function seenRemoved() {
    const was = title?.removed ?? null;
    if (title) title.removed = null;
    send('DELETE', `/manga/${id}/removed`).catch((e) => {
      if (title) title.removed = was;
      fail(e);
    });
  }
  // Only what is shown is acted on: a chapter the filter hides drops out.
  const chosen = $derived(listed.filter((c) => picked[c.id]));
  const allKept = $derived(chosen.length > 0 && chosen.every((c) => c.bookmark));
  const nothing = $derived(
    !chapters.length ? 'No chapters yet.' : show === 'unread' && !from ? 'Every chapter is read.' : 'No chapter fits the filter.',
  );
  // Also by an upload the title does not show.
  const started = $derived((title?.chapters ?? []).some((c) => c.read || c.lastPageRead > 0));
  // Where reading goes on, as the library works it out too (Reading::next in titles.rs): the chapter
  // last opened while it is unfinished, else the next one of which no upload is read. Worked out here
  // so that it moves on with what is marked before that is sent. With everything marked unread it
  // starts over, whatever was opened last.
  const resume = $derived.by(() => {
    const reading = title?.reading;
    if (!reading) return chapters.findLast((c) => !c.read) ?? null;
    const byId = new Map(title?.chapters.map((c) => [c.id, c]));
    const opened = started ? byId.get(reading.opened ?? 0) : undefined;
    if (opened && !opened.read) return opened;
    const unread = (uploads: number[]) => !uploads.some((id) => byId.get(id)?.read);
    const at = opened ? reading.way.findIndex((uploads) => uploads.includes(opened.id)) : -1;
    const next = reading.way.slice(at + 1).find(unread) ?? reading.way.find(unread);
    return byId.get(next?.[0] ?? 0) ?? null;
  });
  const resumeAt = $derived.by(() => {
    if (!resume) return '';
    const group = title?.reading?.group ?? undefined;
    return readAt(resume.id, group === (resume.scanlator ?? '').trim() ? undefined : group);
  });

  async function load() {
    loading = !title;
    error = null;
    try {
      const fresh = await get<Title>(`/manga/${id}`);
      // A title merged into another is read there.
      if (fresh.mergedInto) return go(`/title/${fresh.mergedInto}`, true);
      keep('title', fresh);
      title = fresh;
      // A title only seen in a list has no details or chapters yet.
      const stale = letIn(title.sourceId, ...title.members.map((member) => member.sourceId));
      if (stale || !title.initialized || title.chapters.length === 0) refresh();
      loadQueue();
    } catch (e) {
      error = message(e);
    }
    loading = false;
  }
  load();

  // Wanted, not needed: kept pages and what is on this device show once they are known.
  function extras() {
    get<PageMark[]>(`/manga/${id}/marks`)
      .then((found) => (marks = found))
      .catch(() => {});
    keptChapters()
      .then((found) => (here = found))
      .catch(() => {});
  }
  extras();

  async function refresh() {
    menu = false;
    refreshing = true;
    refreshError = null;
    try {
      await settled();
      title = await send<Title>('POST', `/manga/${id}/refresh`);
    } catch (e) {
      refreshError = message(e);
      webView = wayIn(e);
    }
    refreshing = false;
  }

  let allCategories = $state<Category[]>([]);
  get<{ categories: Category[] }>('/categories')
    .then((answer) => (allCategories = answer.categories))
    .catch(() => {});

  function toggleCategory(category: number) {
    if (!title) return;
    const t = title;
    const before = t.categories;
    t.categories = before.includes(category) ? before.filter((c) => c !== category) : [...before, category];
    change(() => send('PUT', `/manga/${id}/categories`, { ids: t.categories }), () => (t.categories = before), true);
  }

  let note = $state('');

  // ---------- the download queue ----------

  // This title's chapters in the download queue, by chapter, and why the queue waits, if it does.
  let queued = $state<Record<number, Queued>>({});
  let waits = $state<Waits>('');
  // Said when there is no room for every chapter waiting.
  let short = $state('');
  const inQueue = $derived(Object.values(queued));
  // The queue is looked at again only while one of them can still change by itself.
  $effect(() => {
    if (moving(queued)) return every(2000, loadQueue);
  });

  const queueLine = $derived.by(() => {
    const failed = inQueue.filter((q) => q.state === 'failed').length;
    return `${inQueue.length} ${inQueue.length === 1 ? 'chapter' : 'chapters'} in the download queue${WHY[waits]}${failed ? `, ${failed} failed` : ''}.${short ? ` ${short}` : ''}`;
  });

  /**
   * Reads which of this title's chapters are in the queue. Those that have left it since were
   * saved, or taken out elsewhere, so the title is read again and tells of them. Only of them:
   * the rest of the screen may show a change that waits for Undo, which Mango has not heard of.
   */
  async function loadQueue() {
    if (!title) return;
    const found = await queueOf(title.chapters.map((c) => c.id));
    if (!found) return;
    const gone = left(queued, found.entries);
    queued = found.entries;
    waits = found.waits;
    short = found.short;
    if (!gone.length) return;
    const now = new Map((await get<Title>(`/manga/${id}`).catch(() => null))?.chapters.map((c) => [c.id, c]));
    for (const chapter of title?.chapters ?? []) {
      const fresh = gone.includes(chapter.id) && now.get(chapter.id);
      if (fresh) [chapter.downloaded, chapter.pageCount] = [fresh.downloaded, fresh.pageCount];
    }
  }

  /** A chapter of the local folder is a file here already: there is nothing to download. */
  const isLocal = (chapter: Chapter) => (title?.members.find((m) => m.id === chapter.mangaId)?.sourceId ?? title?.sourceId) === '0';
  const canDownload = (chapter: Chapter) => !chapter.downloaded && !queued[chapter.id] && !isLocal(chapter);

  function download(list: Chapter[]) {
    // Shown as queued at once; the queue itself says what really happened.
    const added = list.filter((chapter) => !queued[chapter.id]);
    for (const chapter of added) queued[chapter.id] = waiting(chapter.id, chapter.name, chapter.mangaId, title?.title ?? '');
    change(
      async () => {
        const answer = await send<{ queued: number }>('POST', '/downloads', { chapters: list.map((c) => c.id) });
        note = answer.queued ? '' : 'Already saved or queued.';
        await loadQueue();
      },
      () => added.forEach((chapter) => delete queued[chapter.id]),
    );
  }

  function cancelDownload(chapter: Chapter) {
    const was = queued[chapter.id];
    delete queued[chapter.id];
    change(() => send('DELETE', `/downloads/${chapter.id}`), () => (queued[chapter.id] = was));
  }

  function retryDownload(chapter: Chapter) {
    change(async () => {
      await send('POST', `/downloads/${chapter.id}/retry`);
      await loadQueue();
    });
  }

  // Held back for Undo (lib/undoing.svelte.ts): shown as done at once, sent a few seconds later.
  function deleteFiles(list: Chapter[]) {
    if (!list.length) return;
    closeMenus();
    for (const chapter of list) chapter.downloaded = false;
    offer(list.length === 1 ? `Saved file of ${list[0].name} deleted.` : `Saved files of ${list.length} chapters deleted.`, {
      undo: () => list.forEach((chapter) => (chapter.downloaded = true)),
      commit: () => send('PUT', `/manga/${id}/chapters`, { ids: list.map((c) => c.id), downloaded: false }),
      failed: reload,
    });
  }

  function closeMenus() {
    menu = false;
    opened = null;
    refreshError = null;
  }

  /** A held change that failed puts the title back as Mango has it; the bar says why. */
  async function reload() {
    title = await get<Title>(`/manga/${id}`).catch(() => title);
  }

  function toggleAuto() {
    if (!title) return;
    const t = title;
    t.autoDownload = !t.autoDownload;
    change(() => send('PUT', `/manga/${id}/auto-download`, { on: t.autoDownload }), () => (t.autoDownload = !t.autoDownload), true);
  }

  /** Runs a change. When Mango refuses it, says why and `putBack` undoes what the screen showed ahead. Answers whether it worked. */
  async function change(work: () => Promise<unknown>, putBack?: () => void, keepMenu = false): Promise<boolean> {
    menu = keepMenu && menu;
    opened = null;
    refreshError = null;
    try {
      await work();
      return true;
    } catch (e) {
      putBack?.();
      fail(e);
      return false;
    }
  }

  /** A change held for Undo goes first, before the title is replaced by what Mango answers: or the screen would lose it. */
  function settled() {
    settle();
    return pending.change;
  }

  /** Runs a change Mango answers with the whole title. */
  const replace = (work: () => Promise<Title>) =>
    change(async () => {
      await settled();
      title = await work();
    });

  /** Adds the title to the library or takes it out. Before adding, a title of the same name already there is pointed out. */
  async function toggleLibrary(anyway = false) {
    if (!title) return;
    const t = title;
    if (!t.inLibrary && !anyway) {
      const found = await get<Namesake[]>(`/manga/${id}/namesakes`).catch(() => []);
      if (found.length) {
        namesakes = found;
        return;
      }
    }
    namesakes = null;
    if (t.inLibrary) {
      closeMenus();
      t.inLibrary = false;
      offer('Taken out of the library.', {
        undo: () => (t.inLibrary = true),
        commit: () => send('PUT', `/manga/${id}/library`, { inLibrary: false }),
        failed: reload,
      });
      return;
    }
    t.inLibrary = true;
    if (await change(() => send('PUT', `/manga/${id}/library`, { inLibrary: true }), () => (t.inLibrary = false))) tell('Added to the library.');
  }

  /** Reads this title from under another, as one of its sources. */
  async function mergeInto(head: number) {
    try {
      await send('POST', `/manga/${head}/merge/${id}`);
      go(`/title/${head}`, true);
    } catch (e) {
      fail(e);
    }
  }

  function unmerge(member: number) {
    replace(() => send<Title>('DELETE', `/manga/${id}/merge/${member}`));
  }

  // ---------- details edited by hand ----------

  let form = $state({ title: '', author: '', artist: '', description: '', genres: '', status: 0 });

  function startEdit() {
    if (!title) return;
    menu = false;
    form = {
      title: title.title,
      author: title.author ?? '',
      artist: title.artist ?? '',
      description: title.description ?? '',
      genres: title.genres.join(', '),
      status: title.status,
    };
    panel = 'edit';
  }

  /** Sends only what was changed: each field sent is locked against the source. */
  function saveEdit(event: SubmitEvent) {
    event.preventDefault();
    if (!title) return;
    const t = title;
    const genres = form.genres.split(',').map((g) => g.trim()).filter(Boolean);
    const body: Record<string, unknown> = {};
    if (form.title.trim() !== t.title) body.title = form.title;
    if (form.author.trim() !== (t.author ?? '')) body.author = form.author;
    if (form.artist.trim() !== (t.artist ?? '')) body.artist = form.artist;
    if (form.description.trim() !== (t.description ?? '').trim()) body.description = form.description;
    if (genres.join(',') !== t.genres.join(',')) body.genres = genres;
    if (form.status !== t.status) body.status = form.status;
    panel = null;
    if (Object.keys(body).length) replace(() => send<Title>('PUT', `/manga/${id}/details`, body));
  }

  function unlock() {
    panel = null;
    refreshing = true;
    replace(() => send<Title>('DELETE', `/manga/${id}/details`)).finally(() => (refreshing = false));
  }

  function setCover(file: File | undefined) {
    if (file) replace(() => api<Title>(`/manga/${id}/cover`, { method: 'PUT', file }));
  }

  // ---------- the reader's own note and rating ----------

  let noting = $state(false);
  let noteText = $state('');

  /** Shows the note and rating as they are to be, and sends both. A failure puts back what was. */
  function keepNote(note: string, rating: number | null) {
    if (!title) return;
    const was = { note: title.note, rating: title.rating };
    Object.assign(title, { note: note.trim() || null, rating });
    noting = false;
    change(() => send('PUT', `/manga/${id}/note`, { note, rating }), () => title && Object.assign(title, was));
  }

  // ---------- scanlation groups ----------

  let order = $state<string[]>([]);
  let dedupe = $state(false);
  let groupOnly = $state(false);

  function startGroups() {
    if (!title) return;
    menu = false;
    // Those never put in order stand as Mango takes them by itself: the group being read, then the ones with the most uploads.
    const { chapters, reading } = title;
    const share = (group: string) => (group === reading?.group ? Infinity : chapters.filter((c) => c.scanlator === group).length);
    const named = title.scanlators.filter((g) => groups.includes(g));
    order = [...named, ...groups.filter((g) => !named.includes(g)).sort((a, b) => (share(a) === share(b) ? 0 : share(b) - share(a)))];
    dedupe = title.dedupe;
    groupOnly = title.groupOnly;
    panel = 'groups';
  }

  function saveGroups() {
    panel = null;
    replace(() => send<Title>('PUT', `/manga/${id}/scanlators`, { order, dedupe, groupOnly }));
  }

  // ---------- kept pages and this device ----------

  // Held back for Undo: the reader's own note goes with the page.
  function unmarkPage(mark: PageMark) {
    const before = marks;
    marks = marks.filter((m) => m !== mark);
    const back = () => (marks = before);
    offer(`Saved page ${mark.page + 1} of ${mark.chapterName} removed.`, {
      undo: back,
      commit: () => send('DELETE', `/chapters/${mark.chapterId}/marks/${mark.page}`),
      failed: back,
    });
  }

  async function keepOnDevice(list: Chapter[]) {
    keeping = 'Keeping…';
    try {
      const done = await keepHere(id, list.map((c) => c.id), (pages) => (keeping = `Keeping… ${pages} pages so far`));
      keeping = `${done} ${done === 1 ? 'chapter is' : 'chapters are'} on this device, to read with no connection.`;
      if (done < list.length) keeping += ` ${list.length - done} could not be kept.`;
      // How much room that takes, and whether the browser may clear it when short of room.
      const room = await roomTaken().catch(() => null);
      if (room) keeping += ` Mango takes ${sized(room.bytes)} here${room.lasting ? '.' : '; the browser may clear it when the device runs short of room.'}`;
    } catch (e) {
      keeping = `Not all of it was kept: ${message(e)}`;
    }
    // Also when it broke off: the chapters before that one are here.
    here = await keptChapters().catch(() => here);
  }

  /**
   * Has Mango fetch a chapter's pages from the source again, for a source that fixed one,
   * then asks for each page past what this browser keeps, so the next reading shows the new ones.
   */
  async function fetchAgain(chapter: Chapter) {
    keeping = `Fetching the pages of ${chapter.name} again…`;
    const again = async (path: string) => (await fetch(path, { cache: 'reload' })).ok;
    try {
      const { count } = await send<{ count: number }>('POST', `/chapters/${chapter.id}/pages/reload`);
      let failed = 0;
      for (let page = 0; page < count; page++) {
        const path = `api/chapters/${chapter.id}/pages/${page}?a=${session.id ?? 0}`;
        // The smaller copy this device reads with data saver on is a page of its own to the browser.
        if (!(await again(path)) || (savingData() && !(await again(`${path}&light=1`)))) failed++;
        keeping = `Fetching the pages of ${chapter.name} again… ${page + 1} of ${count}`;
      }
      keeping = failed
        ? `${failed} of the ${count} pages of ${chapter.name} could not be fetched again. The source may be failing: try later.`
        : `The pages of ${chapter.name} were fetched again.`;
    } catch (e) {
      keeping = `The pages were not fetched again: ${message(e)}`;
    }
  }

  async function forgetOnDevice(list: Chapter[]) {
    await forgetHere(list.map((c) => c.id)).catch(() => {});
    here = await keptChapters().catch(() => here);
  }

  function mark(list: Chapter[], read: boolean) {
    if (!list.length) return;
    closeMenus();
    // Read in an upload the list leaves out, a chapter would still be read: it is marked unread there too.
    const all = read || others ? list : [...new Set([...list, ...list.flatMap(hiddenWith)])];
    const before = all.map((chapter) => ({ chapter, read: chapter.read, page: chapter.lastPageRead }));
    const changed = list.filter((c) => c.read !== read || c.lastPageRead > 0);
    for (const chapter of all) {
      chapter.read = read;
      chapter.lastPageRead = 0;
    }
    const what = changed.length === 1 ? changed[0].name : `${changed.length || list.length} chapters`;
    offer(`${what} marked ${read ? 'read' : 'unread'}.`, {
      undo: () => before.forEach((b) => ((b.chapter.read = b.read), (b.chapter.lastPageRead = b.page))),
      commit: () => send('PUT', `/manga/${id}/chapters`, { ids: all.map((c) => c.id), read }),
      failed: reload,
    });
  }

  /** The other uploads of a chapter that the list leaves out. */
  function hiddenWith(chapter: Chapter): Chapter[] {
    const uploads = title?.reading?.way.find((ids) => ids.includes(chapter.id)) ?? [];
    return (title?.chapters ?? []).filter((c) => c.duplicate && uploads.includes(c.id));
  }

  /** The chapters older than this one, in the source's order, that are still unread. */
  function unreadBefore(chapter: Chapter): Chapter[] {
    const all = title?.chapters ?? [];
    return all.slice(all.indexOf(chapter) + 1).filter((c) => !c.read && (others || !c.duplicate));
  }

  function markUpTo(chapter: Chapter) {
    mark([...(chapter.read ? [] : [chapter]), ...unreadBefore(chapter)], true);
  }

  function setBookmark(list: Chapter[], on: boolean) {
    const others = list.filter((chapter) => chapter.bookmark !== on);
    for (const chapter of others) chapter.bookmark = on;
    change(() => send('PUT', `/manga/${id}/chapters`, { ids: list.map((c) => c.id), bookmark: on }), () => others.forEach((chapter) => (chapter.bookmark = !on)));
  }

  function startPicking(chapter?: Chapter) {
    opened = null;
    picking = true;
    picked = chapter ? { [chapter.id]: true } : {};
    anchor = chapter?.id ?? null;
  }

  function stopPicking() {
    picking = false;
    picked = {};
    anchor = null;
  }

  /** Picks every chapter shown from the one picked last to this one. */
  function pickTo(chapter: Chapter) {
    const ids = listed.map((c) => c.id);
    const end = ids.indexOf(chapter.id);
    const start = anchor === null || !ids.includes(anchor) ? end : ids.indexOf(anchor);
    for (const id of ids.slice(Math.min(start, end), Math.max(start, end) + 1)) picked[id] = true;
    anchor = chapter.id;
  }

  /** While picking, a click on a row picks it instead of opening it. A shift-click on a chapter picks a run, and starts picking. */
  function pick(event: MouseEvent, chapter: Chapter) {
    if (held) {
      held = false;
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (!picking && !(event.shiftKey && (event.target as Element).closest?.('.main'))) return;
    event.preventDefault();
    event.stopPropagation();
    if (!picking) startPicking(chapter);
    else if (event.shiftKey) pickTo(chapter);
    else {
      picked[chapter.id] = !picked[chapter.id];
      anchor = chapter.id;
    }
  }

  // A long press picks, as in other readers: the first starts picking, the next takes in the run up to it.
  let press: ReturnType<typeof setTimeout> | undefined;
  let pressAt = { x: 0, y: 0 };
  // A long press just ended: the click that follows it is not a pick.
  let held = false;

  function pressStart(event: PointerEvent, chapter: Chapter) {
    held = false;
    if (event.button !== 0) return;
    pressAt = { x: event.clientX, y: event.clientY };
    clearTimeout(press);
    press = setTimeout(() => {
      press = undefined;
      held = true;
      navigator.vibrate?.(15);
      if (picking) pickTo(chapter);
      else startPicking(chapter);
    }, 450);
  }

  function pressMove(event: PointerEvent) {
    if (press && Math.hypot(event.clientX - pressAt.x, event.clientY - pressAt.y) > 10) pressEnd();
  }

  function pressEnd() {
    clearTimeout(press);
    press = undefined;
  }

  /** Runs an action on the picked chapters, then stops picking. */
  function onPicked(action: (list: Chapter[]) => void) {
    action(chosen);
    stopPicking();
  }

  function setView(patch: Partial<View>) {
    setPref('title.view', { ...view, ...patch }).catch(fail);
  }

  /** "Weekly", from the days a title usually leaves between two chapters. */
  function pace(days: number): string {
    return days === 1 ? 'Daily' : days === 7 ? 'Weekly' : days >= 28 ? 'Monthly or slower' : `Every ${days} days`;
  }

  function about(chapter: Chapter): string {
    const when = chapter.dateUpload > 0 ? ago(chapter.dateUpload / 1000) : chapter.fetchedAt > 0 ? `found ${ago(chapter.fetchedAt)}` : '';
    const where = chapter.read
      ? 'read'
      : chapter.lastPageRead > 0
        ? `page ${chapter.lastPageRead + 1}${chapter.pageCount ? ` of ${chapter.pageCount}` : ''}`
        : chapter.pageCount
          ? `${chapter.pageCount} pages`
          : '';
    const from = merged ? title?.members.find((m) => m.id === chapter.mangaId)?.sourceName : null;
    return [when, from, chapter.scanlator, where, here.has(chapter.id) ? 'on this device' : '', chapter.duplicate ? 'other upload' : '']
      .filter(Boolean)
      .join(' · ');
  }

  /** What sort of title it is, in one line. */
  const told = $derived(
    !title
      ? ''
      : [STATUS[title.status] ?? 'Unknown', title.sourceLang && langName(title.sourceLang), title.releaseDays && title.status !== 2 && title.status !== 4 && pace(title.releaseDays).toLowerCase()].filter(Boolean).join(' · '),
  );

  const volumeName = (volume: number | null) => (volume === null ? 'No volume' : `Volume ${+volume.toFixed(2)}`);

  function isNew(chapter: Chapter): boolean {
    return !chapter.read && chapter.lastPageRead === 0 && !!title?.addedAt && chapter.fetchedAt > title.addedAt && Date.now() / 1000 - chapter.fetchedAt < WEEK;
  }
</script>

<!-- The chapter to go on with, on the band. -->
{#snippet nextUp(chapter: Chapter)}
  {@const read = chapter.lastPageRead > 0 && chapter.pageCount ? chapter.lastPageRead + 1 : 0}
  <strong>{chapter.name}</strong>
  {#if read}
    <div class="way">
      <span class="meter"><span style:transform="scaleX({read / (chapter.pageCount ?? read)})"></span></span>
      <span>page {read} of {chapter.pageCount}</span>
    </div>
  {/if}
{/snippet}

{#snippet missing(gap: Gap)}
  <li class="gap">
    <span class="main"><strong>{chapterRange(gap)} missing</strong><span>The source does not list {gap.from === gap.to ? 'it' : 'them'}</span></span>
    <a class="btn" href={elsewhere}><Icon name="search" size={18} />Find elsewhere</a>
    <button class="btn" aria-label="{chapterRange(gap)}: not missing" onclick={() => notMissing(gap)}>Not missing</button>
  </li>
{/snippet}

{#snippet myWord(title: Title)}
  <div class="own-word">
    <label>
      <span>My rating</span>
      <select class="btn" value={title.rating ?? 0} onchange={(e) => keepNote(title?.note ?? '', Number(e.currentTarget.value) || null)}>
        <option value={0}>None</option>
        {#each [10, 9, 8, 7, 6, 5, 4, 3, 2, 1] as n (n)}<option value={n}>{n} / 10</option>{/each}
      </select>
    </label>
    {#if !noting}
      <button class="btn" onclick={() => ((noteText = title?.note ?? ''), (noting = true))}>{title.note ? 'Edit my note' : 'Write a note'}</button>
    {/if}
  </div>
  {#if noting}
    <form class="panel editor" onsubmit={(e) => (e.preventDefault(), keepNote(noteText, title?.rating ?? null))}>
      <label class="field">
        <span>My note, seen only in this account</span>
        <!-- svelte-ignore a11y_autofocus -->
        <textarea rows="5" bind:value={noteText} maxlength="10000" autofocus></textarea>
      </label>
      <div class="tools">
        <button class="btn ink">Save</button>
        <button class="btn" type="button" onclick={() => (noting = false)}>Cancel</button>
      </div>
    </form>
  {:else if title.note}
    <p class="my-note">{title.note}</p>
  {/if}
{/snippet}

{#snippet panels(title: Title)}
  {#if panel === 'edit'}
    <form class="panel editor" onsubmit={saveEdit}>
      <h2 class="display caps">Edit details</h2>
      <p class="muted">What you change stays as you wrote it; refreshing from the source leaves it alone.</p>
      <label class="field"><span>Name</span><input bind:value={form.title} required maxlength="300" /></label>
      <label class="field"><span>Author</span><input bind:value={form.author} maxlength="300" /></label>
      <label class="field"><span>Artist</span><input bind:value={form.artist} maxlength="300" /></label>
      <label class="field"><span>Genres, with commas between</span><input bind:value={form.genres} /></label>
      <label class="field">
        <span>Status</span>
        <select bind:value={form.status}>
          {#each STATUS as label, value (value)}<option {value}>{label}</option>{/each}
        </select>
      </label>
      <label class="field"><span>Description</span><textarea rows="6" bind:value={form.description} maxlength="20000"></textarea></label>
      <label class="btn picker">
        <Icon name="upload" size={18} />A cover of your own
        <input type="file" accept="image/*" onchange={(e) => setCover(e.currentTarget.files?.[0])} />
      </label>
      <div class="tools">
        <button class="btn ink">Save</button>
        <button class="btn" type="button" onclick={() => (panel = null)}>Cancel</button>
        {#if title.locked.length}
          <button class="btn" type="button" onclick={unlock} title="Edited: {title.locked.join(', ')}">Follow the source again</button>
        {/if}
      </div>
    </form>
  {:else if panel === 'groups'}
    <div class="panel editor">
      <h2 class="display caps">Scanlation groups</h2>
      <p class="muted">Drag the groups you like best to the top. Reading goes on with the group you started with, and this order decides the rest.</p>
      {#if merged}
        <p class="muted">Sources come before groups: {title.members.map((m) => m.sourceName ?? m.title).join(', ')}.</p>
      {/if}
      <Arrange bind:items={order} label="Scanlation groups, in order" />
      <div class="choices">
        <div class="set" data-tips>
          <What
            label="One upload per chapter"
            tip="What the chapter list shows when several groups uploaded the same chapter. Off: every group’s upload. On: only one, from the group you read or the highest one here."
          />
          <Switch on={dedupe} label="One upload per chapter" onflip={(on) => (dedupe = on)} />
        </div>
        <div class="set" data-tips>
          <What
            label="Stay with one group"
            tip="What comes next when the group you are reading has not uploaded a chapter. Off: another group fills in, then reading returns to yours. On: that chapter is skipped."
          />
          <Switch on={groupOnly} label="Stay with one group" onflip={(on) => (groupOnly = on)} />
        </div>
      </div>
      <div class="tools">
        <button class="btn ink" onclick={saveGroups}>Save</button>
        <button class="btn" onclick={() => (panel = null)}>Cancel</button>
      </div>
    </div>
  {/if}
{/snippet}

{#snippet sources(title: Title)}
  {#if merged}
    <section class="panel editor" aria-label="Sources">
      <strong>Read from {title.members.length} sources</strong>
      <ul class="rows">
        {#each title.members as member, at (member.id)}
          <li>
            <span class="main">
              <strong>{member.sourceName ?? 'Its extension is not installed'}</strong>
              <span>{member.title}{member.sourceLang ? ` · ${langName(member.sourceLang)}` : ''}{at === 0 ? ' · this title' : ''}</span>
            </span>
            {#if at > 0}<button class="btn" onclick={() => unmerge(member.id)}>Take out</button>{/if}
          </li>
        {/each}
      </ul>
    </section>
  {/if}
{/snippet}

{#snippet summary(title: Title)}
  {#if title.description}
    {@const long = title.description.length > 280}
    <!-- The description is escaped before it is read as Markdown: only the tags markdown() makes get here. -->
    <div class="text" class:clamp={long && !summaryOpen}>{@html markdown(title.description)}</div>
    {#if long}
      <button class="btn more" aria-expanded={summaryOpen} onclick={() => (wholeText = !summaryOpen)}>{summaryOpen ? 'Less' : 'More'}</button>
    {/if}
  {/if}
{/snippet}

{#snippet genres(title: Title)}
  {#if title.genres.length}
    <div class="tools genres">
      {#each title.genres as genre (genre)}<a class="tag" href="#/?q={encodeURIComponent(genre)}" title="Find {genre} in your library">{genre}</a>{/each}
    </div>
  {/if}
{/snippet}

{#snippet keptPages()}
  {#if marks.length}
    <section class="panel editor" aria-label="Saved pages">
      <strong>Saved pages</strong>
      <ul class="rows">
        {#each marks as kept (`${kept.chapterId}:${kept.page}`)}
          <li>
            <a class="main" href="#/read/{kept.chapterId}?page={kept.page}">
              <strong>{kept.chapterName}, page {kept.page + 1}</strong>
              {#if kept.note}<span>{kept.note}</span>{/if}
            </a>
            <button class="btn icon" aria-label="Remove saved page {kept.page + 1} of {kept.chapterName}" onclick={() => unmarkPage(kept)}><Icon name="trash" /></button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
{/snippet}

{#snippet sorting()}
  {#if filters}
    <div class="tools" role="group" aria-label="Sort and filter">
      <label class="sorter">
        <span class="sr">Sort by</span>
        <select class="btn" value={view.sort} onchange={(e) => setView({ sort: e.currentTarget.value as Sort })}>
          {#each SORTS as [value, label] (value)}<option {value}>{label}</option>{/each}
        </select>
      </label>
      <button class="btn icon" aria-label={view.down ? 'Sorted downwards. Sort upwards' : 'Sorted upwards. Sort downwards'} title={view.down ? 'Sort upwards' : 'Sort downwards'} onclick={() => setView({ down: !view.down })}>
        <Icon name={view.down ? 'down' : 'up'} />
      </button>
      <label class="sorter">
        <span class="sr">Show</span>
        <select class="btn" bind:value={show}>
          {#each SHOWS as [value, label] (value)}<option {value}>{label}</option>{/each}
        </select>
      </label>
      {#if groups.length > 1}
        <label class="sorter">
          <span class="sr">Translated by</span>
          <select class="btn" value={from} onchange={(e) => (group = e.currentTarget.value)}>
            <option value="">Every group</option>
            {#each groups as name (name)}<option value={name}>{name}</option>{/each}
          </select>
        </label>
      {/if}
      <button class="btn" aria-pressed={view.volumes} onclick={() => setView({ volumes: !view.volumes })}>
        {#if view.volumes}<Icon name="check" size={18} stroke={3} />{/if}By volume
      </button>
      {#if duplicates}
        <button class="btn" aria-pressed={others} onclick={() => (others = !others)}>
          {#if others}<Icon name="check" size={18} stroke={3} />{/if}Other uploads ({duplicates})
        </button>
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet list()}
  <Notice loading={refreshing} error={refreshError} {webView} retry={refresh} />
  {#if inQueue.length || note}<p role="status"><strong>{inQueue.length ? queueLine : note}</strong> <a class="link" href="#/downloads">See downloads</a></p>{/if}
  {#if keeping}<p role="status"><strong>{keeping}</strong></p>{/if}
  {#if gaps.loose.length && !picking}
    <ul class="rows">
      {#each gaps.loose as gap (gap.from)}{@render missing(gap)}{/each}
    </ul>
  {/if}
  <ul class="rows">
    {#each listed as chapter, at (chapter.id)}
      {@const fetch = queued[chapter.id]}
      {#if !picking}
        {#each gaps.over[chapter.id] ?? [] as gap (gap.from)}{@render missing(gap)}{/each}
      {/if}
      {#if view.volumes && (at === 0 || listed[at - 1].volume !== chapter.volume)}
        <li class="volume" aria-hidden="true"><strong>{volumeName(chapter.volume)}</strong></li>
      {/if}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <li
        class:done={chapter.read}
        onclickcapture={(e) => pick(e, chapter)}
        onpointerdown={(e) => pressStart(e, chapter)}
        onpointermove={pressMove}
        onpointerup={pressEnd}
        onpointercancel={pressEnd}
        onpointerleave={pressEnd}
        oncontextmenu={(e) => (held || press) && e.preventDefault()}
      >
        <a class="main" href="#/read/{chapter.id}">
          <strong>
            {#if chapter.bookmark}<span class="kept"><Icon name="bookmark" size={14} fill /><span class="sr">Bookmarked.</span></span>{/if}
            {chapter.name}
          </strong>
          <span>{about(chapter)}</span>
        </a>
        {#if isNew(chapter)}
          <span class="tag spot">New</span>
        {:else if !chapter.read && chapter.lastPageRead > 0 && chapter.pageCount}
          <span class="meter" aria-hidden="true"><span style:transform="scaleX({(chapter.lastPageRead + 1) / chapter.pageCount})"></span></span>
        {/if}
        <!-- In Obi the button itself says that a chapter is saved, by its check. -->
        {#if !banded() || !chapter.downloaded || picking}<DownloadTag saved={chapter.downloaded} entry={fetch} {waits} />{/if}
        {#if picking}
          {#if picked[chapter.id]}<span class="tag ink">Selected</span>{/if}
        {:else}
          {#if banded()}
            {#if chapter.downloaded || !isLocal(chapter)}
              <Save
                state={chapter.downloaded ? 'yes' : fetch?.state === 'failed' ? 'failed' : fetch ? 'wait' : 'no'}
                part={fetch?.total ? Math.min(1, fetch.done / fetch.total) : 0}
                label={chapter.downloaded
                  ? `Delete the saved file of ${chapter.name}`
                  : fetch?.state === 'failed'
                    ? `Try downloading ${chapter.name} again`
                    : fetch
                      ? `Cancel the download of ${chapter.name}`
                      : `Download ${chapter.name}`}
                title={chapter.downloaded ? 'Saved. Press to delete the file' : fetch?.state === 'failed' ? 'Try again' : fetch ? 'Cancel the download' : 'Download'}
                onclick={() => (chapter.downloaded ? deleteFiles([chapter]) : fetch?.state === 'failed' ? retryDownload(chapter) : fetch ? cancelDownload(chapter) : download([chapter]))}
              />
            {/if}
          {:else if chapter.downloaded}
            <button class="btn icon" aria-label="Delete the saved file of {chapter.name}" title="Delete the saved file" onclick={() => deleteFiles([chapter])}><Icon name="trash" /></button>
          {:else if fetch?.state === 'failed'}
            <button class="btn icon" aria-label="Try downloading {chapter.name} again" title="Try again" onclick={() => retryDownload(chapter)}><Icon name="refresh" /></button>
          {:else if fetch}
            <button class="btn icon" aria-label="Cancel the download of {chapter.name}" title="Cancel the download" onclick={() => cancelDownload(chapter)}><Icon name="close" /></button>
          {:else if !isLocal(chapter)}
            <button class="btn icon" aria-label="Download {chapter.name}" title="Download" onclick={() => download([chapter])}><Icon name="download" /></button>
          {/if}
          <!-- What is seldom wanted waits behind one button, so a row keeps to two. -->
          <div class="menu own">
            <button class="btn icon" aria-label="More for {chapter.name}" title="More" aria-expanded={opened === chapter.id} onclick={() => (opened = opened === chapter.id ? null : chapter.id)}>
              <Icon name="more" fill />
            </button>
            {#if opened === chapter.id}
              <div class="panel sheet">
                <button class="btn" onclick={() => mark([chapter], !chapter.read)}>
                  <Icon name="check" size={18} stroke={3} />{chapter.read ? 'Mark unread' : 'Mark read'}
                </button>
                <!-- Only what is unread is sent: marking a chapter again would move its read date. -->
                {#if unreadBefore(chapter).length}
                  <button class="btn" onclick={() => markUpTo(chapter)}>
                    <Icon name="check" size={18} stroke={3} />Mark read up to here
                  </button>
                {/if}
                <button class="btn" onclick={() => setBookmark([chapter], !chapter.bookmark)}>
                  <Icon name="bookmark" size={18} fill={chapter.bookmark} />{chapter.bookmark ? 'Take the bookmark off' : 'Bookmark'}
                </button>
                {#if canKeep}
                  {#if here.has(chapter.id)}
                    <button class="btn" onclick={() => ((opened = null), forgetOnDevice([chapter]))}>Off this device</button>
                  {:else}
                    <button class="btn" onclick={() => ((opened = null), keepOnDevice([chapter]))}>Keep on this device</button>
                  {/if}
                {/if}
                <a class="btn" href="api/chapters/{chapter.id}/file" download onclick={() => (opened = null)}><Icon name="download" size={18} />Save as a CBZ file</a>
                {#if !chapter.downloaded && !isLocal(chapter)}
                  <button class="btn" onclick={() => ((opened = null), fetchAgain(chapter))}><Icon name="refresh" size={18} />Fetch pages again</button>
                {/if}
                <button class="btn" onclick={() => startPicking(chapter)}>Select</button>
              </div>
            {/if}
          </div>
        {/if}
      </li>
    {/each}
    {#if !picking}
      {#each gaps.end as gap (gap.from)}{@render missing(gap)}{/each}
    {/if}
  </ul>
  {#if putAway.length}
    <p class="quiet">Not counted as missing: {runs(putAway.flatMap(({ from, to }) => Array.from({ length: to - from + 1 }, (_, k) => from + k)))}. <button class="link" onclick={missingAgain}>Count again</button></p>
  {/if}
  {#if !refreshing && listed.length === 0}
    <Notice>{nothing}</Notice>
  {/if}
{/snippet}

<!-- A chapter's menu closes when anything else is pressed. -->
<svelte:window
  onclick={(e) => opened !== null && !(e.target as Element).closest?.('.own') && (opened = null)}
  onkeydown={(e) => e.key === 'Escape' && picking && stopPicking()}
/>

<div class="page" class:obi={banded()} class:narrow={display.narrow} style:--dock={dock ? `${dock}px` : null}>
  <Notice {loading} {error} retry={load} />

  {#if title}
    <div class="bar">
      <a class="btn icon lift" href="#/" aria-label="Back" title="Back" onclick={(e) => (e.preventDefault(), back())}>
        <Icon name="back" stroke={3} />
      </a>
      <div class="tools">
        {#if banded() && title.webUrl}
          <a class="btn icon lift" href={title.webUrl} target="_blank" rel="noreferrer noopener" aria-label="Open on the source’s site" title="Open on the source’s site"><Icon name="globe" /></a>
        {/if}
        <button
          class="btn lift spot-on"
          aria-pressed={title.inLibrary}
          onclick={() => toggleLibrary()}
        >
          <Icon name="bookmark" fill={title.inLibrary} />{title.inLibrary ? 'In library' : 'Add to library'}
        </button>
        <div class="menu">
          <button class="btn icon lift" aria-label="More actions" title="More actions" aria-expanded={menu} onclick={() => (menu = !menu)}><Icon name="more" fill /></button>
          {#if menu}
            <div class="panel sheet">
              <button class="btn" onclick={refresh}><Icon name="refresh" size={18} />Refresh from the source</button>
              <button class="btn" onclick={() => mark(title?.chapters ?? [], true)}><Icon name="check" size={18} />Mark all read</button>
              <button class="btn" onclick={() => mark(title?.chapters ?? [], false)}>Mark all unread</button>
              <button class="btn" onclick={startEdit}><Icon name="sliders" size={18} />Edit details</button>
              {#if groups.length > 1 || merged}
                <button class="btn" onclick={startGroups}>Scanlation groups</button>
              {/if}
              <a class="btn" href="#/search?q={encodeURIComponent(title.title)}&for={id}"><Icon name="arrow" size={18} />Move to another source</a>
              <a class="btn" href="#/search?q={encodeURIComponent(title.title)}&merge={id}"><Icon name="plus" size={18} />Add another source</a>
              {#if title.inLibrary && lacks('autoDownload') && !title.autoDownload}
                <button class="btn" disabled title="Not part of your plan"><Icon name="lock" size={18} stroke={3} />Download new chapters</button>
              {:else if title.inLibrary}
                <button class="btn" aria-pressed={title.autoDownload} onclick={toggleAuto}>
                  {#if title.autoDownload}<Icon name="check" size={18} stroke={3} />{/if}Download new chapters
                </button>
              {/if}
              {#if title.inLibrary && allCategories.length}
                <div class="cats" role="group" aria-label="Categories">
                  <span>Categories</span>
                  {#each allCategories as category (category.id)}
                    {@const inIt = title.categories.includes(category.id)}
                    <button class="btn" aria-pressed={inIt} onclick={() => toggleCategory(category.id)}>
                      {#if inIt}<Icon name="check" size={18} stroke={3} />{/if}{category.name}
                    </button>
                  {/each}
                </div>
              {/if}
            </div>
          {/if}
        </div>
      </div>
    </div>

    {#if title.inLibrary && title.trouble && title.sourceName && !refreshing}
      <div class="panel warn" role="status">
        <strong>Not checked for new chapters since {dayOf(title.trouble.since)}</strong>
        <span>{title.trouble.error}</span>
        <span class="tools">
          <button class="btn" onclick={refresh}><Icon name="refresh" size={18} />Try again</button>
          {#if title.trouble.kind === 'check'}<WayIn source={title.sourceId} where={null} />{/if}
          <a class="btn" href="#/search?q={encodeURIComponent(title.title)}&for={id}"><Icon name="arrow" size={18} />Move to another source</a>
        </span>
      </div>
    {/if}

    {#if title.removed && !refreshing}
      <div class="panel warn" role="status">
        <strong>The source removed {title.removed.count === 1 ? 'a chapter' : `${title.removed.count} chapters`}{title.removed.count === 1 ? '' : ', the last'} on {dayOf(title.removed.at)}</strong>
        {#if title.removed.numbers.length}<span>Chapter{title.removed.numbers.length === 1 ? '' : 's'} {runs(title.removed.numbers)}. What you read of {title.removed.count === 1 ? 'it' : 'them'} is remembered for 90 days.</span>{/if}
        <span class="tools">
          <a class="btn" href={elsewhere}><Icon name="search" size={18} />Find elsewhere</a>
          <button class="btn" onclick={seenRemoved}>OK</button>
        </span>
      </div>
    {/if}

    {#if namesakes?.length}
      <div class="panel warn" role="alert">
        <strong>Already in your library, from another source:</strong>
        <ul class="rows">
          {#each namesakes as twin (twin.id)}
            <li>
              <a class="main" href="#/title/{twin.id}"><strong>{twin.title}</strong><span>{twin.sourceName ?? 'Its extension is not installed'}</span></a>
              <button class="btn" onclick={() => mergeInto(twin.id)}>Read this as one of its sources</button>
            </li>
          {/each}
        </ul>
        <div class="tools">
          <button class="btn ink" onclick={() => toggleLibrary(true)}>Add anyway</button>
          <button class="btn" onclick={() => (namesakes = null)}>Cancel</button>
        </div>
      </div>
    {/if}

    {#if banded()}
      <div class="opening" class:belted={resume && !display.narrow} class:long={summaryOpen}>
        <div class="art" use:lands={id}>
          <Cover src={title.cover} title={title.title} full />
          {#if display.narrow}<Count n={unread} word="unread" />{/if}
        </div>
        <div class="facts">
          <div class="named">
            <h1 class="display" class:lengthy={title.title.length > 36} class:endless={title.title.length > 72}>
              <a href="#/search?q={encodeURIComponent(title.title)}" title="Search all sources for this title">{title.title}</a>
            </h1>
            <button class="btn icon" aria-label="Copy the title" title="Copy the title" onclick={copyTitle}><Icon name="copy" size={16} /></button>
          </div>
          <p class="line-of">
            {#if makers.length}
              <span class="makers">{#each makers as maker, at (maker)}{#if at > 0}{', '}{/if}<a href="#/?q={encodeURIComponent(maker)}" title="Find {maker} in your library">{maker}</a>{/each}</span>
            {/if}
            <span class="muted">{told}</span>
          </p>
          {#if display.narrow}
            <p class="muted">{chapters.length} {chapters.length === 1 ? 'chapter' : 'chapters'}{saved ? `, ${saved === chapters.length ? 'all' : saved} saved` : ''}</p>
          {:else}
            {@render summary(title)}
            {@render genres(title)}
            {#if !resume && chapters.length}
              <a class="btn big again" href="#/read/{chapters[chapters.length - 1].id}">Read again<Icon name="arrow" size={18} stroke={3} /></a>
            {/if}
          {/if}
        </div>
        {#if resume && !display.narrow}
          <!-- The cover's band, unrolled across the page. -->
          <div class="belt on-band" out:slipOff>
            <div class="roll" aria-hidden="true"><Focus /></div>
            <div class="count"><strong class="display">{unread}</strong> unread</div>
            <div class="next">{@render nextUp(resume)}</div>
            <a class="btn big" href={resumeAt}>{started ? 'Resume' : 'Start'} {chapterShort(resume)}<Icon name="arrow" size={18} stroke={3} /></a>
          </div>
        {/if}
      </div>

      {#if display.narrow}
        {@render summary(title)}
        {@render genres(title)}
      {/if}

      <div class="below">
        <div class="aside">
          {#if !display.narrow}
            <div class="figures">
              <div><span class="display">{chapters.length}</span>{chapters.length === 1 ? 'chapter' : 'chapters'}</div>
              <div><span class="display">{chapters.length - unread}</span>read</div>
              <div><span class="display">{saved}</span>saved</div>
            </div>
          {/if}
          <div class="pairs">
            {@render myWord(title)}
            <p class="pair"><span>Source</span><strong>{title.sourceName ?? 'Its extension is not installed'}</strong></p>
          </div>
          {@render sources(title)}
          <Tracking {id} title={title.title} />
          <Similar {title} />
          {@render keptPages()}
        </div>

        <div class="chapters">
          {@render panels(title)}
          {#if shelved}
            <section class="shelf">
              <div class="heads"><h2 class="display">Volumes</h2>{#if !display.narrow}<span class="muted">Pale: read. Banded: unread chapters inside.</span>{/if}</div>
              <Volumes title={title.title} cover={title.cover} {chapters} now={resume?.volume} picked={only} onpick={(one) => (volume = one)} />
            </section>
          {/if}
          <div class="heads">
            <h2 class="display">{only === undefined ? 'Chapters' : volumeName(only)}</h2>
            <div class:cut={!display.narrow} class:icons={display.narrow}>
              {#if only !== undefined}<button class="btn" onclick={() => (volume = undefined)}>All</button>{/if}
              {#if display.narrow}
                <button class="btn icon" aria-label="Sort &amp; filter{filtering ? ' on' : ''}" aria-expanded={filters} onclick={() => (filters = !filters)}><Icon name="filter" size={22} /></button>
                <button class="btn icon" aria-label="Select" title="Select" aria-pressed={picking} onclick={() => (picking ? stopPicking() : startPicking())}><Icon name="check" size={22} /></button>
              {:else}
                <button class="btn" aria-expanded={filters} onclick={() => (filters = !filters)}><Icon name="filter" size={18} />Sort &amp; filter{filtering ? ' on' : ''}</button>
                <button class="btn" aria-pressed={picking} onclick={() => (picking ? stopPicking() : startPicking())}>Select</button>
              {/if}
              <button
                class="btn icon"
                aria-label="Download the unread chapters"
                title="Download the unread chapters"
                disabled={!chapters.some((c) => !c.read && canDownload(c))}
                onclick={() => download(chapters.filter((c) => !c.read && canDownload(c)))}
              >
                <Icon name="download" />
              </button>
              <button class="btn icon" aria-label="Refresh from the source" title="Refresh the chapter list from the source" disabled={refreshing} onclick={refresh}><Icon name="refresh" /></button>
            </div>
          </div>
          {@render sorting()}
          {@render list()}
        </div>
      </div>
    {:else}
      <div class="columns">
        <div class="about">
          <div class="hero">
            <div class="art"><Cover src={title.cover} title={title.title} tilt full /></div>
            <div class="facts">
              <div class="tools">
                <span class="tag ink">{STATUS[title.status] ?? 'Unknown'}</span>
                {#if title.sourceLang}<span class="tag">{langName(title.sourceLang)}</span>{/if}
                {#if title.releaseDays && title.status !== 2 && title.status !== 4}
                  <span class="tag" title="How often it gets a chapter, going by the source’s dates">{pace(title.releaseDays)}</span>
                {/if}
              </div>
              <div class="named">
                <h1 class="display">
                  <a href="#/search?q={encodeURIComponent(title.title)}" title="Search all sources for this title">{title.title}</a>
                </h1>
                <button class="btn icon" aria-label="Copy the title" title="Copy the title" onclick={copyTitle}><Icon name="copy" size={16} /></button>
              </div>
              <strong>{title.sourceName ?? 'Its extension is not installed'}</strong>
              {#if makers.length}
                <span class="makers">
                  {#each makers as maker, at (maker)}{#if at > 0}{' · '}{/if}<a href="#/?q={encodeURIComponent(maker)}" title="Find {maker} in your library"
                      >{maker}</a
                    >{/each}
                </span>
              {/if}
            </div>
          </div>

          <div class="stats">
            <div><span class="display">{chapters.length}</span><span>Chapters</span></div>
            <div class:hot={unread > 0}><span class="display">{unread}</span><span>Unread</span></div>
            <div><span class="display">{saved}</span><span>Saved</span></div>
          </div>

          {@render myWord(title)}
          {@render panels(title)}
          {@render sources(title)}
          {@render summary(title)}
          {@render genres(title)}
          <Tracking {id} title={title.title} />
          <Similar {title} />

          {@render keptPages()}
        </div>

        <div class="chapters">
          <div class="section-head part">
            <h2 class="display caps">Chapters</h2>
            <div class="tools">
              <button class="btn" aria-expanded={filters} onclick={() => (filters = !filters)}>
                <Icon name="filter" size={18} />Sort &amp; filter{filtering ? ' on' : ''}
              </button>
              <button class="btn" aria-pressed={picking} onclick={() => (picking ? stopPicking() : startPicking())}>Select</button>
              <button
                class="btn icon"
                aria-label="Download the unread chapters"
                title="Download the unread chapters"
                disabled={!chapters.some((c) => !c.read && canDownload(c))}
                onclick={() => download(chapters.filter((c) => !c.read && canDownload(c)))}
              >
                <Icon name="download" />
              </button>
              <button class="btn icon" aria-label="Refresh from the source" title="Refresh the chapter list from the source" disabled={refreshing} onclick={refresh}><Icon name="refresh" /></button>
            </div>
          </div>

          {@render sorting()}
          {@render list()}
        </div>
      </div>
    {/if}

    {#if banded() && !picking && resume && display.narrow}
      <!-- The band again, under the thumb. -->
      <div class="dock belted on-band" bind:offsetHeight={dock}>
        <div class="next">{@render nextUp(resume)}</div>
        <a class="btn big" href={resumeAt}>{started ? 'Resume' : 'Start'} {chapterShort(resume)}<Icon name="arrow" size={18} stroke={3} /></a>
      </div>
    {:else if !banded() || picking || (display.narrow && chapters.length)}
    <div class="dock" class:picking bind:offsetHeight={dock}>
      {#if picking}
        <div class="line">
          <strong>{chosen.length} selected</strong>
          <button class="btn" onclick={() => (picked = Object.fromEntries(listed.map((c) => [c.id, true])))}>All shown</button>
          <button class="btn" onclick={() => (picked = Object.fromEntries(listed.map((c) => [c.id, !picked[c.id]])))}>Invert</button>
          <button class="btn icon" aria-label="Stop selecting" title="Stop selecting" onclick={stopPicking}><Icon name="close" /></button>
        </div>
        <!-- Each action sends only the chapters it changes: marking a read chapter again would move its read date. -->
        <div class="line" role="group" aria-label="Selected chapters">
          <button class="btn" disabled={!chosen.some((c) => !c.read)} onclick={() => onPicked((list) => mark(list.filter((c) => !c.read), true))}>
            <Icon name="check" size={18} stroke={3} />Mark read
          </button>
          <button class="btn" disabled={!chosen.some((c) => c.read || c.lastPageRead > 0)} onclick={() => onPicked((list) => mark(list, false))}>Mark unread</button>
          {#if chosen.length === 1 && unreadBefore(chosen[0]).length}
            <button class="btn" onclick={() => onPicked((list) => markUpTo(list[0]))}>Mark read up to here</button>
          {/if}
          <button class="btn" disabled={!chosen.length} onclick={() => onPicked((list) => setBookmark(list, !allKept))}>
            <Icon name="bookmark" size={18} fill={allKept} />{allKept ? 'Take bookmarks off' : 'Bookmark'}
          </button>
          <button class="btn" disabled={!chosen.some(canDownload)} onclick={() => onPicked((list) => download(list.filter(canDownload)))}>
            <Icon name="download" size={18} />Download
          </button>
          <Sure ask="Really delete?" disabled={!chosen.some((c) => c.downloaded)} onsure={() => onPicked((list) => deleteFiles(list.filter((c) => c.downloaded)))}>
            <Icon name="trash" size={18} />Delete saved
          </Sure>
          {#if canKeep}
            <button class="btn" disabled={!chosen.length} onclick={() => onPicked((list) => keepOnDevice([...list].reverse()))}>Keep on this device</button>
          {/if}
        </div>
      {:else if resume}
        <a class="btn big spot" href={resumeAt}>
          {started ? 'Resume' : 'Start'} {chapterShort(resume)}<Icon name="arrow" size={18} stroke={3} />
        </a>
      {:else if chapters.length}
        <a class="btn big" href="#/read/{chapters[chapters.length - 1].id}">Read again<Icon name="arrow" size={18} stroke={3} /></a>
      {/if}
      {#if title.webUrl && !banded()}
        <a class="btn big icon" href={title.webUrl} target="_blank" rel="noreferrer noopener" aria-label="Open on the source’s site" title="Open on the source’s site">
          <Icon name="globe" />
        </a>
      {/if}
    </div>
    {/if}
  {/if}
</div>

<style>
  .page {
    gap: 20px;
    /* The dock covers the bottom: the last chapter scrolls clear of it, however many lines its actions take. */
    padding-bottom: calc(var(--dock, calc(96px + var(--safe-bottom))) + 24px);
  }

  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  /* With the menu along the bottom this screen stands alone, and its bar is the top of it: always there, for the way back. */
  :global(:root[data-nav='tabs']) .page {
    padding-top: 0;
  }

  :global(:root[data-nav='tabs']) .bar {
    position: sticky;
    top: var(--safe-top);
    z-index: 5;
    margin: 0 calc(-1 * var(--gutter));
    padding: 10px var(--gutter);
    border-bottom: var(--part);
    background: var(--paper);
  }

  .menu {
    position: relative;
  }

  .sheet {
    position: absolute;
    top: 52px;
    right: 0;
    z-index: 5;
    display: flex;
    flex-direction: column;
    min-width: 240px;
    max-height: 70vh;
    overflow-y: auto;
  }

  .sheet .btn {
    justify-content: flex-start;
    border-width: 0 0 2px;
  }

  .sheet .btn:last-child {
    border-bottom: 0;
  }

  .own-word {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }

  .own-word label {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    font-weight: 700;
  }

  .my-note {
    padding-left: 12px;
    border-left: var(--part);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .cats {
    display: flex;
    flex-direction: column;
  }

  .cats span {
    padding: 10px 14px 6px;
    font-size: 11px;
    font-weight: 900;
    letter-spacing: calc(0.12em * var(--loose));
    text-transform: var(--capitals);
  }

  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 28px 48px;
  }

  @media (min-width: 960px) {
    .columns {
      grid-template-columns: minmax(0, 5fr) minmax(0, 7fr);
      align-items: start;
    }
  }

  .about {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .hero {
    display: flex;
    gap: 22px;
    padding: 6px 4px 0;
  }

  .art {
    flex: 0 0 clamp(110px, 30%, 170px);
  }

  .facts {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }

  .facts h1 {
    font-size: clamp(24px, 4.4vw, 40px);
    overflow-wrap: anywhere;
  }

  .named {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }

  .named h1 {
    flex: 1;
    min-width: 0;
  }

  /* The title, the makers and the genres are links that look like what they were. */
  .named h1 a,
  .makers a,
  .genres a {
    color: inherit;
    text-decoration: none;
  }

  .named h1 a:hover,
  .makers a:hover {
    text-decoration: underline;
    text-decoration-thickness: 3px;
  }

  .genres a:hover {
    background: var(--ink);
    color: var(--paper);
  }

  .facts strong,
  .facts > span {
    font-size: 13px;
    font-weight: 700;
  }

  .stats {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    border: var(--frame);
    background: var(--surface);
  }

  .stats div {
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 10px 4px;
    border-right: var(--part);
  }

  .stats div:last-child {
    border-right: 0;
  }

  .stats .hot {
    background: var(--spot);
    color: var(--on-spot);
  }

  .stats .display {
    font-size: 22px;
    line-height: 1.15;
  }

  .stats span:last-child {
    font-size: 11px;
    font-weight: 900;
    letter-spacing: calc(0.1em * var(--loose));
    text-transform: var(--capitals);
  }

  .text {
    font-size: 14px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }

  /* Five lines; the description is blocks now, which a line clamp does not count through. */
  .clamp {
    max-height: 7.5em;
    overflow: hidden;
    mask-image: linear-gradient(to bottom, #000 60%, transparent);
  }

  /* What markdown() makes: kept to the size of the text around it. */
  .text :global(:is(p, ul, ol, blockquote, pre, h3, h4, h5, h6)) {
    margin: 0 0 0.6em;
  }

  .text :global(:is(h3, h4, h5, h6)) {
    font-size: 15px;
    font-weight: 900;
  }

  .text :global(:is(ul, ol)) {
    padding-left: 1.4em;
  }

  .text :global(blockquote) {
    padding-left: 10px;
    border-left: var(--part);
  }

  .text :global(pre) {
    white-space: pre-wrap;
  }

  .text :global(code) {
    font-family: ui-monospace, monospace;
    font-size: 0.95em;
  }

  .text :global(a) {
    color: inherit;
    text-decoration: underline;
    text-decoration-thickness: 2px;
  }

  .text :global(hr) {
    border: 0;
    border-top: var(--row);
  }

  .more {
    align-self: flex-start;
  }

  .genres .tag {
    letter-spacing: calc(0.06em * var(--loose));
  }

  .chapters {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }

  .done .main {
    color: var(--muted);
  }

  .done .main strong {
    font-weight: 700;
  }

  .meter {
    flex: 0 0 56px;
  }

  /* A long press picks a chapter: the phone's own menu for the link and its text selection stay out of the way. */
  @media (pointer: coarse) {
    .rows li {
      -webkit-touch-callout: none;
      user-select: none;
    }
  }

  .dock.picking {
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }

  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }

  .sorter select {
    max-width: 220px;
  }

  .own .sheet {
    min-width: 200px;
  }

  .kept {
    display: inline-flex;
    margin-right: 4px;
    vertical-align: -1px;
  }

  .warn {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px;
  }

  .editor {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px;
  }

  .editor .field {
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
  }

  .editor .field span {
    font-size: 12px;
    font-weight: 900;
  }

  .editor textarea,
  .editor select {
    font: inherit;
  }

  /* The frame around it shows the focus, and is the border too. */
  .editor .field textarea {
    padding: 4px 0 10px;
    border: 0;
    outline: 0;
    background: transparent;
    color: inherit;
    resize: vertical;
  }

  .editor .field > span {
    padding-top: 8px;
  }

  .editor .field > :is(input, select) {
    padding-bottom: 10px;
  }

  /* A list whose order counts stops short of the edge, and what goes with it stops there too. */
  .choices {
    max-width: 1100px;
  }

  .choices .set {
    padding-right: 0;
    padding-left: 0;
  }

  .picker {
    position: relative;
    align-self: flex-start;
  }

  .picker input {
    position: absolute;
    inset: 0;
    opacity: 0;
    cursor: pointer;
  }

  .rows .gap {
    flex-wrap: wrap;
    border-bottom-style: dashed;
  }

  /* On a phone the buttons go under the words. */
  .rows .gap .main {
    flex-basis: 190px;
  }

  .quiet {
    font-size: 0.85rem;
  }

  .rows .volume {
    padding: 14px 4px 6px;
    border: 0;
    background: none;
    box-shadow: none;
    font-size: 12px;
    letter-spacing: calc(0.1em * var(--loose));
    text-transform: var(--capitals);
  }

  .dock {
    position: fixed;
    right: 0;
    bottom: var(--tabs);
    left: 0;
    z-index: 4;
    display: flex;
    justify-content: center;
    gap: 14px;
    padding: 14px max(var(--gutter), var(--safe-right)) calc(14px + var(--safe-bottom)) max(var(--gutter), var(--safe-left));
    border-top: var(--part);
    background: var(--paper);
  }

  /* The way into the chapters takes the room; the site's button beside it, or alone, keeps its size. */
  .dock > .btn:not(.icon) {
    flex: 0 1 420px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* ---------- Obi ---------- */

  .obi {
    padding-top: 18px;
    padding-bottom: calc(var(--dock, 32px) + 24px);
  }

  .obi .bar {
    margin: 0 -12px;
  }

  .obi .sheet .btn {
    border-width: 0 0 1px;
    border-color: var(--rule);
  }

  .opening {
    position: relative;
    display: flex;
    align-items: flex-end;
    gap: 24px 44px;
    padding-bottom: 26px;
  }

  /* The whole summary pushes the band down; the cover stays where it was. */
  .opening.long {
    align-items: flex-start;
  }

  .opening .art {
    position: relative;
    flex: 0 0 262px;
    container-type: inline-size;
  }

  .opening .facts {
    flex: 1;
    align-self: flex-start;
    gap: 14px;
    padding-top: 4px;
  }

  .belted .facts {
    padding-bottom: 126px;
  }

  .opening h1 {
    font-size: clamp(32px, 4.6vw, 58px);
    line-height: 1.02;
  }

  .opening .named h1 {
    flex: 0 1 auto;
  }

  /* A title that is a whole sentence is set smaller, so that it leaves the first screen to the rest. */
  .opening h1.lengthy {
    font-size: clamp(26px, 3.4vw, 42px);
    line-height: 1.08;
  }

  .opening h1.endless {
    font-size: clamp(20px, 2.4vw, 30px);
    line-height: 1.14;
  }

  .line-of {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 8px;
    font-size: 16px;
  }

  .line-of .makers {
    font-weight: 700;
  }

  .obi .text {
    max-width: 66ch;
    font-size: 16px;
    line-height: 1.6;
  }

  .obi .clamp {
    max-height: 6.4em;
  }

  .obi .more {
    min-height: 44px;
    margin-top: -14px;
    padding: 0;
    border: 0;
    background: none;
    text-decoration: underline;
    text-underline-offset: 4px;
  }

  .obi .genres {
    gap: 0 18px;
  }

  .obi .genres .tag {
    display: inline-flex;
    align-items: center;
    min-height: 44px;
    margin: -8px 0;
    padding: 0;
    border: 0;
    font-size: 14px;
    text-decoration: underline;
    text-decoration-thickness: 1px;
    text-underline-offset: 4px;
  }

  .obi .genres a:hover {
    background: none;
    color: inherit;
    text-decoration-thickness: 3px;
  }

  .again {
    align-self: flex-start;
  }

  .belt {
    position: absolute;
    right: calc(-1 * var(--gutter));
    bottom: 52px;
    left: calc(-1 * var(--gutter));
    display: flex;
    align-items: center;
    gap: 44px;
    min-height: 96px;
    padding: 0 var(--gutter);
  }

  .roll {
    position: absolute;
    inset: 0;
    overflow: hidden;
    border: solid var(--edge);
    border-width: 2px 0;
    background: var(--spot);
    transform-origin: 0 50%;
  }

  /* Where the band folds over the edges of the book. */
  .roll::after {
    content: '';
    position: absolute;
    top: 0;
    bottom: 0;
    left: var(--gutter);
    width: 262px;
    box-shadow:
      inset 7px 0 0 color-mix(in srgb, var(--on-spot) 12%, transparent),
      inset -7px 0 0 color-mix(in srgb, var(--on-spot) 12%, transparent);
  }

  .belt > :not(.roll) {
    position: relative;
  }

  .belt .count {
    display: flex;
    flex: 0 0 262px;
    align-items: baseline;
    justify-content: center;
    gap: 9px;
    font-size: 18px;
    font-weight: 900;
  }

  .belt .count .display {
    font-size: 44px;
    line-height: 1;
  }

  .next {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }

  .next strong {
    display: -webkit-box;
    overflow: hidden;
    font-size: 18px;
    font-weight: 900;
    line-height: 1.2;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .way {
    display: flex;
    align-items: center;
    gap: 12px;
    max-width: 440px;
    font-size: 14px;
    font-weight: 700;
    white-space: nowrap;
  }

  .way .meter {
    flex: 1;
    height: 9px;
  }

  .belt .btn {
    min-width: 190px;
    min-height: 54px;
  }

  .below {
    display: flex;
    align-items: flex-start;
    gap: 36px 44px;
  }

  .aside {
    display: flex;
    flex: 0 0 262px;
    flex-direction: column;
    gap: 24px;
    min-width: 0;
  }

  .aside :global(.similar .grid) {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .below .chapters {
    flex: 1;
  }

  .figures {
    display: flex;
    justify-content: space-between;
    gap: 16px;
  }

  .figures div {
    display: flex;
    flex-direction: column;
    gap: 3px;
    color: var(--muted);
    font-size: 14px;
  }

  .figures .display {
    color: var(--ink);
    font-size: 30px;
    line-height: 1;
  }

  .pairs {
    display: flex;
    flex-direction: column;
    border-top: var(--row);
  }

  .pair {
    display: flex;
    order: -1;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 52px;
    border-bottom: var(--row);
    font-size: 15px;
  }

  .pair strong {
    font-weight: 900;
    text-align: right;
  }

  .obi .own-word {
    justify-content: space-between;
    min-height: 52px;
    padding: 4px 0;
  }

  .obi .own-word label {
    flex: 1 0 170px;
    white-space: nowrap;
    justify-content: space-between;
    font-size: 15px;
    font-weight: 500;
  }

  .obi .my-note {
    padding: 0 0 8px;
    border: 0;
    font-size: 15px;
    line-height: 1.55;
  }

  .shelf {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 18px;
  }

  .heads {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 16px;
  }

  .heads h2 {
    font-size: 24px;
  }

  .heads .muted {
    font-size: 14px;
  }

  .icons {
    display: flex;
    margin-right: -11px;
  }

  .obi .rows .main strong {
    font-weight: 700;
  }

  .obi .rows .main span:not(.kept, .sr) {
    font-size: 13px;
    color: var(--muted);
  }

  .obi .rows .done .main strong {
    font-weight: 500;
  }

  .obi .rows .meter {
    flex-basis: 90px;
  }

  .obi .rows .volume {
    font-size: 14px;
  }

  /* On one line where there is room for it: the chapter, then what there is to say of it. */
  @media (min-width: 1100px) {
    .obi .chapters .rows li:not(.gap) .main {
      flex-direction: row;
      align-items: baseline;
      gap: 16px;
      padding: 10px 0;
    }

    .obi .chapters .rows li:not(.gap) .main strong {
      flex: 1;
    }
  }

  /* Between a phone and a desk there is no room for a side column. */
  @media (max-width: 860px) {
    .below {
      flex-direction: column;
      align-items: stretch;
    }

    .aside {
      flex: none;
    }

    .aside :global(.similar .grid) {
      grid-template-columns: repeat(auto-fill, minmax(100px, 1fr));
    }

    .opening .art,
    .belt .count {
      flex-basis: 200px;
    }

    .roll::after {
      width: 200px;
    }

    .belt,
    .opening {
      gap: 28px;
    }
  }

  /* ---------- Obi on a phone ---------- */

  :global(:root[data-nav='tabs']) .obi {
    padding-top: 0;
  }

  :global(:root[data-nav='tabs']) .obi .bar {
    margin: 0 calc(-1 * var(--gutter)) -8px;
    padding: 6px calc(var(--gutter) - 11px) 4px;
    border-bottom: 0;
  }

  .obi.narrow {
    gap: 16px;
  }

  .narrow .opening {
    align-items: flex-start;
    gap: 16px;
    padding: 0;
  }

  .narrow .opening .art {
    flex-basis: 138px;
  }

  .narrow .opening .facts {
    gap: 9px;
    font-size: 14px;
  }

  .narrow .opening h1 {
    font-size: 25px;
    line-height: 1.06;
  }

  .narrow .opening h1.lengthy {
    font-size: 20px;
    line-height: 1.12;
  }

  .narrow .opening h1.endless {
    font-size: 16px;
    line-height: 1.2;
  }

  .narrow .line-of {
    flex-direction: column;
    font-size: 15px;
  }

  .narrow .line-of .muted {
    font-size: 14px;
  }

  .narrow .text {
    font-size: 15px;
    line-height: 1.55;
  }

  .narrow .below {
    gap: 22px;
  }

  .narrow .aside {
    gap: 14px;
  }

  .narrow .heads h2 {
    font-size: 20px;
  }

  .dock.belted {
    align-items: center;
    justify-content: space-between;
    min-height: 88px;
    padding-top: 10px;
    padding-bottom: calc(10px + var(--safe-bottom));
    border-top: 2px solid var(--edge);
    background: var(--spot);
  }

  .dock.belted .btn {
    flex: none;
    max-width: 62%;
    min-height: 52px;
  }

  .dock .next {
    gap: 6px;
  }

  .dock .next strong {
    font-size: 15px;
  }

  .dock .way {
    flex-direction: column;
    align-items: stretch;
    gap: 5px;
    font-size: 13px;
  }

  .dock .way .meter {
    flex: none;
    height: 7px;
  }

  @media (prefers-reduced-motion: no-preference) {
    .roll {
      animation: unroll 0.4s var(--glide);
    }

    .belt > :not(.roll) {
      animation: appear 0.18s linear 0.2s backwards;
    }
  }

  /* From the cover it was wound round. */
  @keyframes unroll {
    from {
      transform: scaleX(0.25);
    }
  }
</style>
