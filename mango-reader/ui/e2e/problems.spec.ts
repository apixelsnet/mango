import { expect, test } from '@playwright/test';

// Sources that keep titles from being checked: the panel on Updates, the sign and the filter
// in the library, the word on a title's page, a download waiting for its source, and a
// backup that could not be made.

// The service worker's own requests would pass by the answers made up here.
test.use({ serviceWorkers: 'block' });

const MOCK = 'http://127.0.0.1:8787';
const now = () => Math.floor(Date.now() / 1000);

const idle = { running: false, stopped: false, done: 0, total: 0, waiting: 0, found: 0, failed: 0, startedAt: null, finishedAt: null };

const problems = () => [
  {
    sourceId: '9007199254740993',
    sourceName: 'Alpha Scans',
    pkg: 'alpha',
    kind: 'down',
    error: 'The site answered HTTP 503',
    since: now() - 5 * 86_400,
    retryAt: now() + 25 * 60,
    updateAvailable: true,
    titles: [
      { mangaId: 1, title: 'Test title 1', kind: 'down', error: 'The site answered HTTP 503', at: now() - 60 },
      { mangaId: 2, title: 'Test title 2', kind: 'unchecked', error: 'Not checked: the source failed for 3 titles in a row in this update', at: now() - 60 },
    ],
  },
  {
    sourceId: '77',
    sourceName: 'Lost Source',
    pkg: 'lost',
    kind: 'extension',
    error: 'Its extension is not installed',
    since: null,
    retryAt: null,
    updateAvailable: false,
    titles: [{ mangaId: 3, title: 'Test title 3', kind: 'extension', error: 'Its extension is not installed', at: null }],
  },
];

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

test('Updates says what is wrong with each source and what can be done', async ({ page }) => {
  await page.route('**/api/updates', (route) => route.fulfill({ json: { items: [], errors: [], problems: problems(), fresh: 0, status: idle } }));
  await page.goto('/#/updates');
  const panel = page.getByRole('region', { name: 'Could not be checked' });
  await expect(panel.getByText('Alpha Scans: 2 titles')).toBeVisible();
  await expect(panel.getByText(/The site cannot be reached.*since .*next try in 2[45] min/)).toBeVisible();
  await expect(panel.getByRole('link', { name: 'Update the extension' })).toBeVisible();
  await expect(panel.getByRole('link', { name: 'Move 2 titles' })).toHaveAttribute('href', '#/migrate/many?ids=1,2');

  await expect(panel.getByText('Test title 2')).toHaveCount(0);
  await panel.getByRole('button', { name: 'Show the titles of Alpha Scans' }).click();
  await expect(panel.getByRole('link', { name: /Test title 2/ })).toHaveAttribute('href', '#/title/2');

  // The id goes as text: as a number it would lose its last digit.
  const asked = page.waitForRequest((request) => request.method() === 'POST' && request.url().includes('/updates/run'));
  await panel.getByRole('button', { name: 'Try Alpha Scans again' }).click();
  expect(new URL((await asked).url()).search).toBe('?failed=9007199254740993');

  await panel.getByRole('link', { name: 'Find the extension' }).click();
  await expect(page).toHaveURL(/#\/extensions\?q=Lost%20Source$/);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});

test('Without problems, Updates shows no panel', async ({ page }) => {
  await page.goto('/#/updates');
  await expect(page.getByText('No new chapters yet.')).toBeVisible();
  await expect(page.getByText('Could not be checked')).toHaveCount(0);
});

test('The library marks titles with a problem and can show only them', async ({ page }) => {
  await page.route('**/api/library', async (route) => {
    const library = await (await route.fetch()).json();
    library.items[1].problem = 'empty';
    await route.fulfill({ json: library });
  });
  await page.goto('/#/');
  await expect(page.getByTitle('The source lists no chapters any more')).toHaveCount(1);
  await page.getByRole('button', { name: /^Filter/ }).click();
  await page.getByRole('button', { name: 'Has problems' }).click();
  await expect(page.getByRole('link', { name: /Test title 2/ })).toBeVisible();
  await expect(page.getByRole('link', { name: /Test title 1/ })).toHaveCount(0);
});

test('A title says since when it could not be checked', async ({ page }) => {
  await page.route('**/api/manga/1', async (route) => {
    const title = await (await route.fetch()).json();
    await route.fulfill({ json: { ...title, trouble: { kind: 'down', error: 'The site answered HTTP 503', since: now() - 4 * 86_400 } } });
  });
  await page.goto('/#/title/1');
  const word = page.getByRole('status').filter({ hasText: 'Not checked for new chapters since' });
  await expect(word).toContainText('HTTP 503');
  await expect(word.getByRole('button', { name: 'Try again' })).toBeVisible();
});

test('A download whose source is down says it waits for it', async ({ page }) => {
  const entry = { chapterId: 5, chapterName: 'Chapter 5', mangaId: 1, title: 'Test title 1', state: 'queued', done: 0, total: null, attempts: 0, retryAt: now() + 29 * 60, error: null, sourceDown: true };
  await page.route('**/api/downloads', (route) => route.fulfill({ json: { queue: [entry], paused: false, held: false } }));
  await page.goto('/#/downloads');
  await expect(page.getByText(/Waiting for its source, which is failing. Next try in (29|30) min/)).toBeVisible();
  await page.getByRole('button', { name: 'Try again now' }).click();
  const writes = await (await page.request.get(`${MOCK}/__writes`)).json();
  expect(writes.at(-1).path).toBe('/api/downloads/retry');
});

test('Settings says why the last backup could not be made, and turns word of problems on', async ({ page }) => {
  await page.route('**/api/backups', (route) => route.fulfill({ json: { backups: [], failed: { at: now() - 120, error: 'No space left on device' } } }));
  await page.goto('/#/settings/sources');
  await expect(page.getByText(/The last backup could not be made, 2 min ago: No space left on device/)).toBeVisible();
  await page.goto('/#/settings/library');
  await page.getByRole('switch', { name: 'Tell me of problems too' }).click();
  const writes = await (await page.request.get(`${MOCK}/__writes`)).json();
  expect(writes.at(-1).body).toEqual({ 'notify.problems': true });
});
