// Calls to Mango's API, and the shapes it answers with.

export class ApiError extends Error {
  constructor(
    public status: number,
    public code: string,
    message: string,
    /** The source whose web view may help: its site checks who asks, or wants a sign-in. */
    public webView: string | null = null,
  ) {
    super(message);
  }
}

/** `file` goes up as it is, not as JSON. */
type Options = { method?: string; json?: unknown; file?: Blob; signal?: AbortSignal; /** The answer is wanted as it came, not read as JSON. */ raw?: boolean };

/**
 * Told when Mango answers that nobody is signed in, and when what stands in front of a hosted
 * Mango refuses a call because of the reader's plan (`storage_full`, `not_in_plan`). The session
 * and plan stores listen.
 */
export const gate = { lost: (_code: string) => {}, plan: (_code: string) => {} };

/** A change on its way (one held for Undo, lib/undoing.svelte.ts): reads wait for it, so they see it. */
export const pending = { change: Promise.resolve() as Promise<unknown> };

/**
 * How long a read may take before it is given up. Longer than Mango itself waits on a
 * source (30 s for the extension host to start, then 90 s for the call; config.rs), so the
 * server's own answer always comes first. Changes are not cut off: an upload may be slow and still fine.
 */
const READ_LIMIT_MS = 150_000;

export async function api<T>(path: string, options: Options = {}): Promise<T> {
  const reading = (options.method ?? 'GET') === 'GET';
  if (reading) await pending.change;
  // A server that hangs would otherwise leave a spinner for good. Browsers without these leave it as it was.
  const limit = reading && typeof AbortSignal.timeout === 'function' ? AbortSignal.timeout(READ_LIMIT_MS) : undefined;
  const signal = !limit ? options.signal : !options.signal ? limit : typeof AbortSignal.any === 'function' ? AbortSignal.any([options.signal, limit]) : options.signal;
  let response: Response;
  try {
    response = await fetch('api' + path, {
      method: options.method ?? 'GET',
      signal,
      headers: options.file ? { 'Content-Type': options.file.type || 'application/octet-stream' } : options.json === undefined ? undefined : { 'Content-Type': 'application/json' },
      body: options.file ?? (options.json === undefined ? undefined : JSON.stringify(options.json)),
      // A change sent while the page is going away, such as one held back for Undo, still arrives.
      // A file does not go this way: a browser takes 64 KB at most.
      keepalive: !reading && !options.file && document.visibilityState === 'hidden',
    });
  } catch {
    if (limit?.aborted && !options.signal?.aborted) throw new ApiError(0, 'timeout', 'Mango took too long to answer. Try again.');
    throw new ApiError(0, 'offline', 'Mango did not answer. Is it still running?');
  }
  if (options.raw && response.ok) return (await response.arrayBuffer()) as T;
  let data: any = null;
  try {
    data = await response.json();
  } catch {
    // An answer without JSON: only the status says anything.
  }
  if (!response.ok) {
    const code = data?.error?.code;
    if (response.status === 401 && (code === 'signed_out' || code === 'setup_required')) gate.lost(code);
    if (code === 'storage_full' || code === 'not_in_plan') gate.plan(code);
    throw new ApiError(response.status, data?.error?.code ?? 'error', data?.error?.message ?? `Mango answered ${response.status}`, data?.error?.webView ?? null);
  }
  return data as T;
}

export const get = <T>(path: string, signal?: AbortSignal) => api<T>(path, { signal });
export const send = <T = unknown>(method: string, path: string, json?: unknown) => api<T>(path, { method, json });

/** A sentence for the screen, whatever was thrown. */
export function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** In place of a source: its site asks for a check, and this Mango has no web view to pass it in. */
export const NO_VIEW = 'none';

/** The source whose web view may help with what was thrown, if any; or `NO_VIEW`. */
export function wayIn(error: unknown): string | null {
  return error instanceof ApiError ? (error.webView ?? (error.code === 'site_check' ? NO_VIEW : null)) : null;
}

export type Release = {
  version: string;
  name: string;
  notes: string;
  url: string;
  publishedAt: string | null;
  prerelease: boolean;
  /** The file for the platform Mango runs on, when the release has one. */
  download: { name: string; url: string; size: number } | null;
};

export type VersionInfo = {
  current: string;
  commit: string;
  platform: string;
  docker: boolean;
  /** Whether this Mango knows where its releases are listed. */
  canCheck: boolean;
  checkHours: number;
  checkedAt: number | null;
  error: string | null;
  updateAvailable: boolean;
  latest: Release | null;
  releases: Release[];
};

export type Card = { id: number; sourceId: string; title: string; cover: string | null; inLibrary: boolean };
export type Listing = { items: Card[]; hasNextPage: boolean };

export type Chapter = {
  id: number;
  name: string;
  number: number;
  scanlator: string | null;
  dateUpload: number;
  fetchedAt: number;
  read: boolean;
  lastPageRead: number;
  pageCount: number | null;
  downloaded: boolean;
  bookmark: boolean;
  /** The title it belongs to: the one shown, or one merged into it. */
  mangaId: number;
  /** The volume its name gives, as "Vol.2 Ch. 10" gives 2. */
  volume: number | null;
  /** The title shows one upload per chapter, and prefers another upload of this one. */
  duplicate: boolean;
};

/** One of the titles a title is read from: itself, or one merged into it. */
export type Member = { id: number; title: string; sourceId: string; sourceName: string | null; sourceLang: string | null };

/** A page kept with a note. `page` counts from 0. */
export type PageMark = { chapterId: number; chapterName: string; page: number; note: string; createdAt: number };

/** A library title that goes by the same name as another. */
export type Namesake = { id: number; title: string; cover: string | null; sourceName: string | null };

/** Whole chapter numbers missing from a title; `hidden` when the reader said they are not missing. */
export type Gap = { from: number; to: number; hidden: boolean };

export type Title = {
  id: number;
  sourceId: string;
  sourceName: string | null;
  sourceLang: string | null;
  webUrl: string | null;
  title: string;
  artist: string | null;
  author: string | null;
  description: string | null;
  genres: string[];
  status: number;
  cover: string | null;
  inLibrary: boolean;
  addedAt: number | null;
  initialized: boolean;
  readerMode: string | null;
  readerFit: string | null;
  autoDownload: boolean;
  chaptersAt: number | null;
  /** How many days usually pass between two chapters, when the source's dates say. */
  releaseDays: number | null;
  categories: number[];
  /** The detail fields edited by hand, which a refresh leaves alone. */
  locked: string[];
  /** Scanlation groups in the order wanted; with `dedupe` only the preferred upload of a chapter shows. */
  scanlators: string[];
  dedupe: boolean;
  /** Reading stays with one group, passing over the chapters it has not uploaded. */
  groupOnly: boolean;
  /** The title this one was merged into, when it was. */
  mergedInto: number | null;
  /** This title and the titles merged into it, in their order. */
  members: Member[];
  /** Why the last library update could not check it, when it could not. */
  trouble: { kind: ProblemKind; error: string; since: number } | null;
  /** The reader's own note and rating, from 1 to 10. */
  note: string | null;
  rating: number | null;
  /** The chapter numbers its list passes over. */
  gaps: Gap[];
  /** The chapters its sources stopped listing lately, for a title in the library. */
  removed: { count: number; numbers: number[]; at: number } | null;
  /** How reading goes through it, which Resume goes by. A title kept from before Mango sent it has none. */
  reading?: Reading;
  chapters: Chapter[];
};

export type Reading = {
  /** The chapter last opened in the reader. */
  opened: number | null;
  /** The scanlation group followed, empty when its uploads name none; null when nothing was read yet. */
  group: string | null;
  /** The chapters, the oldest first, each with all its uploads: the one to read, then the others. */
  way: number[][];
};

/** One of the two titles of a migration. */
export type MigrateSide = {
  id: number;
  title: string;
  cover: string | null;
  sourceName: string | null;
  sourceLang: string | null;
  inLibrary: boolean;
  chapters: number;
  read: number;
  /** The highest chapter number it has, and the highest that is read. -1 when there is none. */
  latest: number;
  lastRead: number;
  downloaded: number;
};

/** What moving `from` onto `to` would carry over. */
export type Comparison = { from: MigrateSide; to: MigrateSide; read: number; categories: number; tracks: number };

export type LibraryItem = {
  id: number;
  title: string;
  cover: string | null;
  sourceName: string | null;
  author?: string;
  artist?: string;
  /** Comma-separated, as the source lists them. */
  genre?: string;
  status: number;
  addedAt: number;
  total: number;
  unread: number;
  downloaded: number;
  lastReadAt: number;
  latestAt: number;
  categories: number[];
  /** What keeps it from being checked for new chapters, when that lasts. */
  problem?: ProblemKind;
  /** The reader's own rating, from 1 to 10. */
  rating?: number;
};

/** `parent` is the category it sits inside. */
export type Category = { id: number; name: string; parent: number | null };

export type Resume = {
  mangaId: number;
  title: string;
  cover: string | null;
  chapterId: number;
  chapterName: string;
  /** The scanlation group reading follows, when this chapter is another one's, filling in for it. */
  group?: string;
  page: number;
  pageCount: number | null;
};

/** `open` is where the other titles in progress go on, the one read last first. A library kept from before Mango sent it has none. */
export type Library = { items: LibraryItem[]; categories: Category[]; resume: Resume | null; open?: Resume[] };

export type HistoryEntry = {
  chapterId: number;
  chapterName: string;
  readAt: number;
  page: number;
  pageCount: number | null;
  read: boolean;
  mangaId: number;
  title: string;
  cover: string | null;
};

/** What sort of failure it was: see problems.rs. */
export type ProblemKind = 'down' | 'check' | 'blocked' | 'busy' | 'slow' | 'gone' | 'empty' | 'extension' | 'unchecked' | 'disk' | 'error';

/** A source that keeps library titles from being checked. */
export type Problem = {
  sourceId: string;
  sourceName: string | null;
  /** The extension it comes from, installed or offered by a store. */
  pkg: string | null;
  kind: ProblemKind;
  error: string;
  /** Null for an extension that is not installed. */
  since: number | null;
  /** When it is asked again, if before the next run. */
  retryAt: number | null;
  updateAvailable: boolean;
  titles: { mangaId: number; title: string; kind: ProblemKind; error: string; at: number | null }[];
};

export type UpdateItem = {
  chapterId: number;
  chapterName: string;
  fetchedAt: number;
  read: boolean;
  downloaded: boolean;
  mangaId: number;
  title: string;
  cover: string | null;
  sourceName: string | null;
};

export type Updates = {
  items: UpdateItem[];
  errors: { mangaId: number; title: string; error: string; at: number }[];
  /** The same by source, with the titles whose extension is not installed. */
  problems: Problem[];
  /** Unread chapters found in the last week. */
  fresh: number;
  /** `waiting` counts the titles a run left out because no chapter is expected of them yet. */
  status: { running: boolean; stopped?: boolean; done: number; total: number; waiting: number; found: number; failed: number; startedAt: number | null; finishedAt: number | null };
};

export type Queued = {
  chapterId: number;
  chapterName: string;
  mangaId: number;
  title: string;
  state: 'queued' | 'downloading' | 'failed';
  done: number;
  total: number | null;
  attempts: number;
  retryAt: number | null;
  error: string | null;
  /** Its source is down: nothing of it is fetched before `retryAt`. */
  sourceDown?: boolean;
};

/**
 * `stopped`: why nothing is fetched while the server's disk is nearly full; it goes on by itself.
 * `held`: the queue waits for room, since the reader's storage is full or too full for the next
 * chapter. `asks`: there is room again, and it waits to be told to go on. `fits`: about how many
 * of the chapters waiting there is room for, when not for all of them.
 */
export type Queue = { paused: boolean; stopped?: string | null; held?: boolean; asks?: boolean; fits?: number | null; queue: Queued[] };

export type ReaderInfo = {
  chapter: Chapter;
  mangaId: number;
  title: string;
  /** What sort of series the tags and the source make it; see lib/reader.ts. */
  kind: 'manga' | 'manhwa' | 'manhua' | 'comic';
  readerMode: string | null;
  readerFit: string | null;
  readerPrefs: Record<string, unknown> | null;
  inLibrary: boolean;
  prev: number | null;
  next: number | null;
  /** The chapters missing between this one and the next. */
  skipped: Gap | null;
  /** The chapters read after this one, in turn, as the group being read is followed. */
  ahead: number[];
  /** The scanlation group reading follows, empty when uploads name none: handed on to the next chapter opened. */
  group: string;
  chapters: { id: number; name: string }[];
  /** The pages of this chapter kept with a note. */
  marks: PageMark[];
};

/** A title outside the library that still has chapters saved. */
export type Orphan = { mangaId: number; title: string; sourceName: string | null; chapters: number; bytes: number };

/** The saved chapters already read, and what their files take. */
export type ReadFiles = { chapters: number; bytes: number };

/** A backup Mango made by itself. */
export type Backup = { name: string; bytes: number; madeAt: number };

export type Count = { name: string; count: number };

export type Stats = {
  titles: number;
  started: number;
  finished: number;
  chapters: number;
  read: number;
  downloaded: number;
  bookmarks: number;
  pageMarks: number;
  days: number;
  streak: number;
  /** Chapters read in each of the last twelve months, the oldest first. */
  months: Count[];
  sources: Count[];
  genres: Count[];
  statuses: Count[];
};

export type Tracker = {
  id: number;
  name: string;
  /** How one signs in: a token pasted in, a trip to the site and back, or a name and password. */
  login: 'token' | 'oauth' | 'password';
  signedIn: boolean;
  userName: string | null;
  statuses: { value: number; label: string }[];
  /** Scores show out of ten: what a link stores is the shown score times this. */
  scoreScale: number;
  scoreStep: number;
};

/** A title's link to a tracker. */
export type Track = {
  tracker: number;
  libraryId: number;
  mediaId: number;
  url: string;
  title: string;
  lastChapterRead: number;
  /** 0 when the tracker does not know. */
  totalChapters: number;
  score: number;
  status: number;
  /** Set while the last change has not reached the tracker. */
  error: string | null;
};

export type TrackingView = { trackers: Tracker[]; tracks: Track[] };

/** A title as a tracker's search lists it. */
export type TrackerMatch = { mediaId: number; title: string; /** What else the tracker calls it. */ names: string[]; summary: string; kind: string; year: number | null; totalChapters: number; url: string };

export type Source = {
  id: string;
  pkg: string;
  name: string;
  lang: string;
  baseUrl: string | null;
  supportsLatest: boolean;
  pinned: boolean;
  hidden: boolean;
  /** The folder it is in on Browse. */
  folder: string | null;
};

/** One thing a source lets its user set. `value` is a boolean for a switch, text for a list or a text, a list of texts for a multi. */
export type SourcePref = {
  position: number;
  type: 'switch' | 'list' | 'multi' | 'text' | 'info';
  key: string | null;
  title: string | null;
  summary: string | null;
  enabled: boolean;
  visible: boolean;
  value?: boolean | string | string[] | null;
  /** What a list or a multi offers: the words shown, and the values kept, in the same order. */
  entries?: string[];
  entryValues?: string[];
  dialogMessage?: string | null;
};

/** One thing a source's search can be narrowed by. Its place in the list names it. */
export type SourceFilter =
  | { type: 'header' | 'separator'; name: string }
  | { type: 'select'; name: string; state: number; values: string[] }
  | { type: 'text'; name: string; state: string }
  | { type: 'checkbox'; name: string; state: boolean }
  /** 0 either way, 1 with it, 2 without it. */
  | { type: 'tristate'; name: string; state: number }
  | { type: 'sort'; name: string; state: { index: number; ascending: boolean } | null; values: string[] }
  | { type: 'group'; name: string; filters: SourceFilter[] };

/** A filter set to something else than the source starts it at. A group's state is the changes inside it. */
export type FilterChange = { position: number; state: unknown };

export type Store = {
  id: number;
  url: string;
  indexUrl: string;
  name: string;
  website: string | null;
  signingKey: string;
  keyChanged: boolean;
  offeredKey: string | null;
  extensions: number;
  checkedAt: number | null;
  error: string | null;
};

export type CatalogItem = {
  storeId: number;
  pkg: string;
  name: string;
  versionName: string;
  lib: string;
  contentWarning: number;
  languages: string[];
  sourceCount: number;
  installable: boolean;
  installed: boolean;
  installedVersion: string | null;
  updateAvailable: boolean;
};

export type Installed = {
  pkg: string;
  name: string;
  versionName: string;
  lib: string;
  contentWarning: number;
  storeId: number | null;
  updateAvailable: boolean;
  availableVersion: string | null;
  sources: Source[];
};
