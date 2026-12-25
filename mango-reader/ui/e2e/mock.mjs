// A stand-in for Mango's API, for the browser smoke test (smoke.spec.ts). It answers only
// what the screens under test ask, from made-up data, on the port `npm run dev` and
// `vite preview` send /api to (vite.config.ts).
//
// Pages of a chapter: page 3 (index 2) always fails with the source's message, page 7
// (index 6) fails twice and then loads, the rest are pictures drawn here.
// Every change the UI sends is kept: GET /__writes lists them, POST /__reset forgets them.
//
// Chapters 21 to 32 are a manhwa read one after another (continuous chapters): six pages each,
// but chapter 22 has five, so two pages side by side meet a chapter's end alone. Every page loads.
// POST /__down makes every read answer 502 until the next reset.
// POST /__fail with {chapter} makes that chapter's page count fail until the next reset.
//
// Three extensions are installed and two of them have a newer version. Installing takes a
// moment (EXT_DELAY ms) so the screen can be seen at work; the one named "broken" fails.

import http from 'node:http';

const PORT = 8787;
const PAGES = 10;
const inRun = (id) => id >= 21 && id <= 32;
const runPages = (id) => (id === 22 ? 5 : 6);
let failing = new Set();
let writes = [];
let hits = {};
// Where backups are copied, as the server keeps it: the secret is never sent back.
let remote = null;
// How long each page takes to come, in milliseconds, as through a slow link (POST /__slow).
let slow = 0;
// Whether every call of the API answers 502, as what stands in front of Mango does while it is down (POST /__down).
let down = false;

const EXT_DELAY = 1200;
const extension = (pkg, name, updateAvailable) => ({
  pkg,
  name,
  versionName: '1.4.1',
  lib: '1.4',
  contentWarning: 0,
  storeId: 1,
  updateAvailable,
  availableVersion: updateAvailable ? '1.4.2' : null,
  sources: [{ id: `${pkg}-1`, pkg, name, lang: 'en', baseUrl: null, supportsLatest: true, pinned: false, hidden: false, folder: null }],
});
const freshExtensions = () => [extension('alpha', 'Alpha Scans', true), extension('beta', 'Beta Comics', false), extension('broken', 'Broken Source', true)];
let extensions = freshExtensions();

const chapter = (id, n = id) => ({
  id,
  name: `Chapter ${n}`,
  number: n,
  scanlator: null,
  dateUpload: 0,
  fetchedAt: 0,
  read: false,
  lastPageRead: 0,
  pageCount: null,
  downloaded: false,
  bookmark: false,
  mangaId: 1,
  volume: null,
  duplicate: false,
});

const item = (id) => ({
  id,
  title: `Test title ${id}`,
  cover: null,
  sourceName: 'Mock',
  status: 1,
  addedAt: 0,
  total: 5,
  unread: 3,
  downloaded: 1,
  lastReadAt: 0,
  latestAt: 0,
  // Titles 2 and 3 sit in the one category.
  categories: id === 1 ? [] : [1],
});

const title = (id) => ({
  id,
  sourceId: '1',
  sourceName: 'Mock',
  sourceLang: 'en',
  webUrl: null,
  title: `Test title ${id}`,
  artist: null,
  author: 'Someone',
  description: 'A title made up for the test.',
  genres: [],
  status: 1,
  cover: null,
  inLibrary: true,
  addedAt: 0,
  initialized: true,
  readerMode: null,
  readerFit: null,
  autoDownload: false,
  chaptersAt: 0,
  releaseDays: null,
  categories: [],
  locked: [],
  scanlators: [],
  groupOnly: false,
  dedupe: false,
  mergedInto: null,
  trouble: null,
  note: null,
  rating: null,
  gaps: [],
  removed: null,
  members: [{ id, title: `Test title ${id}`, sourceId: '1', sourceName: 'Mock', sourceLang: 'en' }],
  // Newest first, as sources list them: chapters 1 and 2 are read, 3 is read to page 5.
  chapters: [5, 4, 3, 2, 1].map((n) => ({ ...chapter(n), mangaId: id, read: n < 3, lastPageRead: n === 3 ? 4 : 0, downloaded: n === 4 })),
});

const svg = (i) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="800" height="1200"><rect width="800" height="1200" fill="#fafafa"/>` +
  `<rect x="20" y="20" width="760" height="1160" fill="none" stroke="#111" stroke-width="8"/>` +
  `<text x="400" y="640" font-size="160" text-anchor="middle" font-family="sans-serif">${i + 1}</text></svg>`;

/** A chapter of the manhwa run, as the reader is told of it. */
const runInfo = (id) => ({
  chapter: { ...chapter(id, id - 20), mangaId: 9 },
  mangaId: 9,
  title: 'Test manhwa',
  kind: 'manhwa',
  readerMode: null,
  readerFit: null,
  readerPrefs: null,
  inLibrary: true,
  prev: id > 21 ? id - 1 : null,
  next: id < 32 ? id + 1 : null,
  skipped: null,
  ahead: Array.from({ length: Math.max(0, 32 - id) }, (_, k) => id + 1 + k).slice(0, 10),
  group: '',
  chapters: Array.from({ length: 12 }, (_, k) => 32 - k).map((n) => ({ id: n, name: `Chapter ${n - 20}` })),
  marks: [],
});

const json = (res, status, body) => {
  res.writeHead(status, { 'Content-Type': 'application/json' });
  res.end(JSON.stringify(body));
};

const CATEGORIES = [{ id: 1, name: 'Started', parent: null }];

/** What the repository offers, in three languages between them. */
const CATALOG = [
  ['Alpha Scans', ['en', 'es']],
  ['Beta Comics', ['en']],
  ['Gamma Manga', ['ja']],
].map(([name, languages], i) => ({
  storeId: 1, pkg: `example.${i}`, name, versionName: '1.4.2', lib: '1.6', contentWarning: 1, languages, sourceCount: languages.length,
  installable: true, installed: false, installedVersion: null, updateAvailable: false,
}));

const GETS = [
  [/^\/api\/auth$/, () => ({ login: true, setup: false, setupCode: false, signup: false, signedIn: true, named: false, name: 'me', admin: true })],
  // The tour and the tap zones' first showing are taken as seen.
  [/^\/api\/settings$/, () => ({ 'tour.zones': true, 'tour.done': true })],
  [/^\/api\/library$/, () => ({ items: [item(1), item(2), item(3)], categories: CATEGORIES, resume: null, open: [] })],
  [/^\/api\/categories$/, () => ({ categories: CATEGORIES })],
  [/^\/api\/backups$/, () => ({ backups: [] })],
  [/^\/api\/backups\/remote$/, () => remote ?? { place: null, last: null }],
  [/^\/api\/updates$/, () => ({ items: [], next: null, errors: [], problems: [], fresh: 0, status: { running: false, stopped: false, done: 0, total: 0, waiting: 0, found: 0, failed: 0, startedAt: null, finishedAt: null } })],
  [/^\/api\/updates\/fresh$/, () => ({ fresh: 0 })],
  [/^\/api\/downloads$/, () => ({ queue: [], paused: false, held: false })],
  [
    /^\/api\/history$/,
    () => ({
      entries: [1, 2, 3].map((n) => ({ chapterId: n, chapterName: `Chapter ${n}`, readAt: 1794300000 - n * 100, page: 2, pageCount: PAGES, read: false, mangaId: 1, title: 'Test title 1', cover: null })),
    }),
  ],
  [/^\/api\/manga\/(\d+)$/, (m) => title(Number(m[1]))],
  [/^\/api\/sources$/, () => ({ sources: extensions.flatMap((e) => e.sources) })],
  [/^\/api\/extensions$/, () => ({ extensions })],
  [
    /^\/api\/stores$/,
    () => ({
      stores: [{ id: 1, url: 'https://example.org/index.min.json', indexUrl: 'https://example.org/index.pb', name: 'Example', website: null, signingKey: 'aa', keyChanged: false, offeredKey: null, extensions: 3, checkedAt: 1794300000, error: null }],
    }),
  ],
  [
    /^\/api\/catalog$/,
    (_, query) => {
      const items = CATALOG.filter((one) => !query.get('lang') || one.languages.includes(query.get('lang')));
      return { items, total: items.length, languages: ['en', 'es', 'ja'] };
    },
  ],
  [/^\/api\/manga\/\d+\/tracks$/, () => ({ trackers: [], tracks: [] })],
  [/^\/api\/manga\/\d+\/(marks|namesakes)$/, () => []],
  [
    /^\/api\/chapters\/(\d+)$/,
    (m) => (inRun(Number(m[1])) ? runInfo(Number(m[1])) : {
      chapter: chapter(Number(m[1])),
      mangaId: 1,
      title: 'Test title 1',
      kind: 'manga',
      readerMode: null,
      readerFit: null,
      readerPrefs: null,
      inLibrary: true,
      prev: null,
      next: null,
      skipped: null,
      ahead: [],
      group: '',
      chapters: [{ id: Number(m[1]), name: `Chapter ${m[1]}` }],
      marks: [],
    }),
  ],
  // Chapter 40 has a single page.
  [/^\/api\/chapters\/(\d+)\/pages$/, (m) => ({ count: Number(m[1]) === 40 ? 1 : inRun(Number(m[1])) ? runPages(Number(m[1])) : PAGES })],
];

http
  .createServer((req, res) => {
    const url = new URL(req.url ?? '/', 'http://mock');
    const path = url.pathname;

    if (path === '/__writes') return json(res, 200, writes);
    if (path === '/__reset') {
      writes = [];
      hits = {};
      failing = new Set();
      remote = null;
      slow = 0;
      down = false;
      extensions = freshExtensions();
      return json(res, 200, { ok: true });
    }

    if (req.method !== 'GET') {
      let body = '';
      req.on('data', (part) => (body += part));
      req.on('end', () => {
        if (path === '/__slow') {
          slow = JSON.parse(body).ms;
          return json(res, 200, { ok: true });
        }
        if (path === '/__down') {
          down = true;
          return json(res, 200, { ok: true });
        }
        if (path === '/__fail') {
          failing.add(JSON.parse(body).chapter);
          return json(res, 200, { ok: true });
        }
        writes.push({ method: req.method, path, body: body ? JSON.parse(body) : null });
        const installing = path.match(/^\/api\/extensions\/([^/]+)\/install$/);
        if (installing) {
          return void setTimeout(() => {
            const pkg = installing[1];
            if (pkg === 'broken') return json(res, 502, { error: { code: 'host', message: 'The download of the extension failed.' } });
            extensions = extensions.map((e) => (e.pkg === pkg ? { ...e, versionName: '1.4.2', updateAvailable: false, availableVersion: null } : e));
            json(res, 200, extensions.find((e) => e.pkg === pkg));
          }, EXT_DELAY);
        }
        if (path === '/api/backups/remote') {
          if (req.method === 'DELETE') remote = null;
          else {
            const place = JSON.parse(body);
            // An address with 'refused' in it stands for a place that turns the test file away.
            if (place.url.includes('refused')) return json(res, 502, { error: { code: 'offsite_error', message: 'The place for backups answered 401: it did not take the user name and password, or the keys' } });
            const { secret, ...shown } = place;
            remote = { place: { ...shown, secretSet: Boolean(secret) || Boolean(remote?.place.secretSet) }, last: { at: 1794300000, ok: true, name: 'mango-20261108-000000.tachibk' } };
          }
          return json(res, 200, remote ?? { ok: true });
        }
        json(res, 200, { ok: true });
      });
      return;
    }

    if (down) {
      res.writeHead(502, { 'Content-Type': 'text/html' });
      return res.end('Bad gateway');
    }

    const page = path.match(/^\/api\/chapters\/(\d+)\/pages\/(\d+)$/);
    const answerPage = () => {
      const i = Number(page[2]);
      const key = `${page[1]}:${i}`;
      hits[key] = (hits[key] ?? 0) + 1;
      if (inRun(Number(page[1]))) {
        res.writeHead(200, { 'Content-Type': 'image/svg+xml', 'Cache-Control': 'no-store' });
        return res.end(svg(i));
      }
      if (i === 2) return json(res, 502, { error: { code: 'source', message: 'The source answered 503 Service Unavailable.' } });
      if (i === 6 && hits[key] <= 2) return json(res, 500, { error: { code: 'source', message: 'Flaky.' } });
      res.writeHead(200, { 'Content-Type': 'image/svg+xml', 'Cache-Control': 'no-store' });
      return res.end(svg(i));
    };
    // Answered later, as through a slow link; the rest of the stand-in keeps answering at once.
    if (page && slow) return void setTimeout(answerPage, slow);
    if (page) return answerPage();

    const counting = path.match(/^\/api\/chapters\/(\d+)\/pages$/);
    if (counting && failing.has(Number(counting[1]))) return json(res, 502, { error: { code: 'source', message: 'The source answered 503 Service Unavailable.' } });

    for (const [pattern, answer] of GETS) {
      const m = path.match(pattern);
      if (m) return json(res, 200, answer(m, url.searchParams));
    }
    json(res, 404, { error: { code: 'not_found', message: `The mock has no ${path}` } });
  })
  .listen(PORT, '127.0.0.1', () => console.log(`mock API on ${PORT}`));
