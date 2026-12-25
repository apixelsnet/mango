import { expect, test, type Page } from '@playwright/test';

// What the screens do when Mango says no, breaks off, or does not answer: the reason is told where
// it is seen, what was shown ahead goes back, and nothing is lost over it. Against the stand-in in mock.mjs.

const MOCK = 'http://127.0.0.1:8787';

type Write = { method: string; path: string; body: unknown };
const writes = async (page: Page): Promise<Write[]> => (await page.request.get(`${MOCK}/__writes`)).json();
/** The word at the foot of the screen. */
const word = (page: Page) => page.locator('div.word');
const NO = { status: 500, json: { error: { code: 'internal', message: 'The disk said no.' } } };

/** Refuses the changes sent to these addresses; reads go on as before. */
const refuse = (page: Page, address: string) => page.route(address, (route) => (route.request().method() === 'GET' ? route.fallback() : route.fulfill(NO)));
/** The stand-in's title 1, changed. */
const titled = (page: Page, change: (title: any) => object) =>
  page.route('**/api/manga/1', async (route) => {
    const title = await (await route.fetch()).json();
    await route.fulfill({ json: { ...title, ...change(title) } });
  });
const queued = (chapterId: number, more = {}) => ({ chapterId, chapterName: `Chapter ${chapterId}`, mangaId: 1, title: 'Test title 1', state: 'queued', done: 0, total: null, attempts: 0, retryAt: null, error: null, ...more });

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

test.describe('without the service worker', () => {
  // The stand-in's answers are changed on the way, which a service worker would take past `page.route`.
  test.use({ serviceWorkers: 'block' });

  test('a refused change to the download queue says why, and the list stays', async ({ page }) => {
    await page.route('**/api/downloads', (route) => route.fulfill({ json: { paused: true, held: false, queue: [queued(1), queued(2)] } }));
    await refuse(page, '**/api/downloads/**');
    await page.goto('/#/downloads');
    await page.getByRole('button', { name: 'Resume' }).click();
    await expect(word(page)).toContainText('That did not work: The disk said no.');
    await expect(page.getByText('Chapter 2 · Waiting, queue paused')).toBeVisible();
  });

  test('a full disk is said once, and counts as no try', async ({ page }) => {
    const stopped = 'Less than 500 MB is free on the disk. Delete some downloads to make room.';
    await page.route('**/api/downloads', (route) => route.fulfill({ json: { paused: false, stopped, held: false, queue: [queued(1, { error: stopped, retryAt: 1 }), queued(2)] } }));
    await page.goto('/#/downloads');
    await expect(page.getByText('On hold: the server’s disk is full.')).toBeVisible();
    await expect(page.getByText('Chapter 1 · Waiting, disk full')).toBeVisible();
    await expect(page.getByText('Chapter 2 · Waiting, disk full')).toBeVisible();
    await expect(page.getByText('failed')).toHaveCount(0);
  });

  test('a source that could not be pinned, hidden or put away is shown as it was, among the others', async ({ page }) => {
    await refuse(page, '**/api/sources/*');
    await page.goto('/#/browse');
    const pin = page.getByRole('button', { name: 'Pin Alpha Scans' });
    await pin.click();
    await expect(word(page)).toContainText('The disk said no.');
    await expect(pin).toHaveAttribute('aria-pressed', 'false');
    await page.getByRole('button', { name: 'Put Beta Comics in a folder' }).click();
    await page.getByPlaceholder('Folder, or empty for none').fill('Weekend');
    await page.getByRole('button', { name: 'Put', exact: true }).click();
    await expect(page.getByText('in Weekend')).toHaveCount(0);
    await expect(page.getByRole('link', { name: 'Alpha Scans' })).toBeVisible();
    await expect(page.getByRole('link', { name: 'Beta Comics' })).toBeVisible();
  });

  test('a setting that was not saved goes back to what it was', async ({ page }) => {
    await refuse(page, '**/api/settings');
    await page.goto('/#/settings/library');
    const often = page.getByRole('combobox', { name: 'Update frequency' });
    await expect(often).toHaveValue('12');
    await often.selectOption('24');
    await expect(word(page)).toContainText('The disk said no.');
    await expect(often).toHaveValue('12');
    await page.goto('/#/settings/appearance');
    await page.getByRole('switch', { name: 'Halftone pattern' }).click();
    await expect(word(page)).toContainText('The disk said no.');
    await expect(page.getByRole('switch', { name: 'Halftone pattern' })).toHaveAttribute('aria-checked', 'true');
  });

  test('settings that could not be read are never saved over', async ({ page }) => {
    await page.route('**/api/settings', (route) => (route.request().method() === 'GET' ? route.fulfill(NO) : route.fallback()));
    await page.goto('/#/title/1');
    await page.getByRole('button', { name: /^Sort & filter/ }).click();
    await page.getByRole('button', { name: 'Sort upwards', exact: false }).click();
    await expect(word(page)).toContainText('Your settings could not be read yet');
    expect((await writes(page)).filter((w) => w.path === '/api/settings')).toEqual([]);

    // Once they can be read, the change goes through.
    await page.unroute('**/api/settings');
    const read = page.waitForResponse('**/api/settings');
    await page.evaluate(() => dispatchEvent(new Event('online')));
    await read;
    await page.getByRole('button', { name: 'Sort upwards', exact: false }).click();
    await expect.poll(async () => (await writes(page)).filter((w) => w.path === '/api/settings')).toHaveLength(1);
  });

  test('a title that could not be added is not said to be in the library', async ({ page }) => {
    await titled(page, () => ({ inLibrary: false }));
    await refuse(page, '**/api/manga/1/library');
    await page.goto('/#/title/1');
    await page.getByRole('button', { name: 'Add to library' }).click();
    await expect(word(page)).toContainText('That did not work: The disk said no.');
    await expect(page.getByRole('button', { name: 'Add to library' })).toBeVisible();
    await expect(page.getByText('Added to the library.')).toHaveCount(0);
  });

  test('a chapter saved meanwhile does not undo what still waits for Undo', async ({ page }) => {
    let saved = false;
    await titled(page, (title) => ({ chapters: title.chapters.map((c: { id: number }) => (c.id === 5 ? { ...c, downloaded: saved } : c)) }));
    await page.route('**/api/downloads', (route) => route.fulfill({ json: { paused: false, held: false, queue: saved ? [] : [queued(5, { state: 'downloading', done: 1, total: 4 })] } }));
    await page.goto('/#/title/1');
    await expect(page.getByText('25%')).toBeVisible();
    await page.getByRole('button', { name: 'More for Chapter 3' }).click();
    await page.getByRole('button', { name: 'Mark read', exact: true }).click();
    await expect(word(page)).toContainText('Chapter 3 marked read.');
    saved = true;
    await expect(page.getByRole('button', { name: 'Delete the saved file of Chapter 5' })).toBeVisible();
    await expect(page.locator('li.done').filter({ hasText: 'Chapter 3' })).toBeVisible();
    await word(page).getByRole('button', { name: 'Undo' }).click();
    await expect(page.locator('li.done').filter({ hasText: 'Chapter 3' })).toHaveCount(0);
  });

  test('saved files are deleted in one call, and a page kept with a note can be brought back', async ({ page }) => {
    await page.route('**/api/manga/1/marks', (route) => route.fulfill({ json: [{ chapterId: 2, chapterName: 'Chapter 2', page: 4, note: 'The map', createdAt: 1797900000 }] }));
    await page.goto('/#/title/1');
    await page.getByRole('button', { name: 'Remove saved page 5 of Chapter 2' }).click();
    await expect(page.getByText('The map')).toHaveCount(0);
    await word(page).getByRole('button', { name: 'Undo' }).click();
    await expect(page.getByText('The map')).toBeVisible();
    expect(await writes(page)).toEqual([]);

    await page.getByRole('button', { name: 'Delete the saved file of Chapter 4' }).click();
    await page.evaluate(() => (location.hash = '#/history'));
    await expect.poll(() => writes(page)).toEqual([{ method: 'PUT', path: '/api/manga/1/chapters', body: { ids: [4], downloaded: false } }]);
  });

  test('fetching pages again says how many did not come', async ({ page }) => {
    await page.route('**/api/chapters/5/pages/reload', (route) => route.fulfill({ json: { count: 4 } }));
    await page.goto('/#/title/1');
    await page.getByRole('button', { name: 'More for Chapter 5' }).click();
    await page.getByRole('button', { name: 'Fetch pages again' }).click();
    // The stand-in's third page never loads.
    await expect(page.getByText('1 of the 4 pages of Chapter 5 could not be fetched again.')).toBeVisible();
  });

  test('a chapter that broke off on its way to this device does not count as kept', async ({ page }) => {
    await page.goto('/#/title/1');
    await page.getByRole('button', { name: 'More for Chapter 5' }).click();
    await page.getByRole('button', { name: 'Keep on this device' }).click();
    await expect(page.getByText('Not all of it was kept')).toBeVisible();
    await page.reload();
    await expect(page.getByRole('button', { name: 'More for Chapter 5' })).toBeVisible();
    await expect(page.getByText('on this device')).toHaveCount(0);
    const left = await page.evaluate(async () => (await (await caches.open('mango-offline-me')).keys()).map((r) => new URL(r.url).pathname).filter((path) => path.includes('/chapters/')));
    expect(left).toEqual([]);
  });

  test('a chapter in the local folder is not offered for download, and a title with no chapters keeps its buttons in size', async ({ page }) => {
    await titled(page, (title) => ({ sourceId: '0', members: [{ ...title.members[0], sourceId: '0' }], webUrl: 'https://example.org/', chapters: title.chapters }));
    await page.goto('/#/title/1');
    await expect(page.getByRole('button', { name: 'More for Chapter 5' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Download Chapter 5' })).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'Download the unread chapters' })).toBeDisabled();

    await page.unroute('**/api/manga/1');
    await titled(page, () => ({ webUrl: 'https://example.org/', chapters: [] }));
    // A title with no chapters asks its source for them at once; here that takes its time.
    await page.route('**/api/manga/1/refresh', () => {});
    await page.reload();
    const site = page.getByRole('link', { name: 'Open on the source' });
    await expect(site).toBeVisible();
    expect((await site.boundingBox())!.width).toBeLessThan(80);
  });

  test('a place refused for one title does not hold back the others', async ({ page }) => {
    await page.route('**/api/chapters/40', (route) => route.fulfill({ status: 403, json: { error: { code: 'limited', message: 'Not for this account.' } } }));
    await page.goto('/#/history');
    await page.evaluate(() => localStorage.setItem('mango-unsent-me', JSON.stringify({ 40: { page: 0, read: true }, 41: { page: 3, read: false } })));
    await page.evaluate(() => dispatchEvent(new Event('online')));
    await expect.poll(async () => (await writes(page)).map((w) => w.path)).toEqual(['/api/chapters/41/progress']);
    await expect.poll(() => page.evaluate(() => localStorage.getItem('mango-unsent-me'))).toBe(JSON.stringify({ 40: { page: 0, read: true } }));
  });

  test('a place read after the session ended is kept for later', async ({ page }) => {
    await page.route('**/api/chapters/40/progress', (route) => route.fulfill({ status: 401, json: { error: { code: 'signed_out', message: 'Sign in first.' } } }));
    await page.goto('/#/read/40');
    await expect.poll(() => page.evaluate(() => localStorage.getItem('mango-unsent-me'))).toBe(JSON.stringify({ 40: { page: 0, read: true } }));
  });

  test('an emptied chapter count is not sent to the tracker as chapter 0', async ({ page }) => {
    const link = { tracker: 2, title: 'Test title 1', url: 'https://example.org/1', status: 1, lastChapterRead: 12, totalChapters: 40, score: 0, error: null };
    const tracker = { id: 2, name: 'AniList', login: 'token', signedIn: true, userName: 'reader', statuses: [{ value: 1, label: 'Reading' }], scoreScale: 10, scoreStep: 1 };
    await page.route('**/api/manga/1/tracks', (route) => route.fulfill({ json: { trackers: [tracker], tracks: [link] } }));
    await page.goto('/#/title/1');
    const read = page.getByRole('spinbutton', { name: 'Chapters read, on AniList' });
    await read.fill('');
    await read.blur();
    await expect(read).toHaveValue('12');
    expect(await writes(page)).toEqual([]);
    await read.fill('13');
    await read.blur();
    await expect.poll(async () => (await writes(page)).map((w) => w.body)).toEqual([{ lastChapterRead: 13 }]);
  });

  test('a backup is deleted at the second press, and a press elsewhere takes the question back', async ({ page }) => {
    await page.route('**/api/backups', (route) => route.fulfill({ json: { backups: [{ name: 'mango-20261220-000000.tachibk', bytes: 900000, madeAt: 1797900000 }] } }));
    await page.goto('/#/settings/sources');
    const remove = page.getByRole('button', { name: /Delete the backup of/ });
    await remove.click();
    await expect(remove).toHaveText('Really delete?');
    await page.getByRole('heading', { name: 'Backups', exact: true }).click();
    await expect(remove).not.toHaveText('Really delete?');
    await remove.click();
    await page.keyboard.press('Escape');
    await expect(remove).not.toHaveText('Really delete?');
    expect(await writes(page)).toEqual([]);
    await remove.click();
    await remove.click();
    await expect.poll(async () => (await writes(page)).map((w) => `${w.method} ${w.path}`)).toEqual(['DELETE /api/backups/mango-20261220-000000.tachibk']);
  });

  test('Extensions that did not load can be asked for again', async ({ page }) => {
    await page.route('**/api/stores', (route) => route.fulfill(NO));
    await page.goto('/#/extensions');
    await expect(page.getByText('The disk said no.')).toBeVisible();
    await expect(page.getByText('Add a repository above')).toHaveCount(0);
    await page.unroute('**/api/stores');
    await page.getByRole('button', { name: 'Try again' }).click();
    await expect(page.getByRole('heading', { name: 'Installed' })).toBeVisible();
  });

  test('an import under way is followed after a reload', async ({ page }) => {
    await page.route('**/api/import', (route) => route.fulfill({ json: { running: true, done: 3, total: 9, report: null, error: null } }));
    await page.goto('/#/import');
    await expect(page.getByText('3 of 9 titles')).toBeVisible();
    await expect(page.locator('input[type=file]')).toBeDisabled();
  });

  test('titles read from already are not offered as another source', async ({ page }) => {
    await titled(page, (title) => ({ members: [...title.members, { id: 7, title: 'Same thing', sourceId: '2', sourceName: 'Beta Comics', sourceLang: 'en' }] }));
    await page.route('**/api/sources/*/search?*', (route) => route.fulfill({ json: { items: [1, 7, 8].map((id) => ({ id, sourceId: '1', title: `Found ${id}`, cover: null, inLibrary: false })), hasNextPage: false } }));
    await page.goto('/#/search?q=thing&merge=1');
    await expect(page.getByRole('link', { name: 'Found 8' }).first()).toBeVisible();
    await expect(page.getByRole('link', { name: 'Found 7' })).toHaveCount(0);
    await expect(page.getByRole('link', { name: 'Found 1' })).toHaveCount(0);
  });

  test('a row of search results is as tall as its covers', async ({ page }) => {
    await page.route('**/api/sources/*/search?*', (route) => route.fulfill({ json: { items: Array.from({ length: 30 }, (_, i) => ({ id: i + 1, sourceId: '1', title: `Found ${i + 1}`, cover: null, inLibrary: false })), hasNextPage: false } }));
    await page.goto('/#/search?q=thing');
    const strip = page.locator('.strip').first();
    await expect(strip).toBeVisible();
    const [row, card] = await strip.evaluate((box) => [box.clientHeight, box.querySelector('.face')!.getBoundingClientRect().height]);
    expect(row - card).toBeLessThan(60);
  });

  test.describe('moving many titles', () => {
    const found = (id: number, title: string) => ({ items: [{ id, sourceId: 'x', title, cover: null, inLibrary: false }], hasNextPage: false });

    test('a source that does not answer is not one that has nothing', async ({ page }) => {
      let answers = false;
      await page.route('**/api/sources/*/search?*', (route) => (answers ? route.fulfill({ json: found(50, 'Test title 1') }) : route.fulfill(NO)));
      await page.goto('/#/migrate/many?ids=1');
      await expect(page.getByRole('heading', { level: 1 })).toHaveText('Move 1 title');
      await page.getByRole('button', { name: 'Find 1 title' }).click();
      await expect(page.getByText('Not found in those that answered.')).toBeVisible();
      await expect(page.getByText(/^No answer from Alpha Scans/)).toBeVisible();
      answers = true;
      await page.getByRole('button', { name: 'Look for Test title 1 again' }).click();
      await expect(page.getByRole('button', { name: 'Move 1 title' })).toBeEnabled();
    });

    test('left half way, it does not offer to move the moved ones again', async ({ page }) => {
      await page.route('**/api/sources/*/search?*', (route) => {
        const name = new URL(route.request().url()).searchParams.get('q')!;
        return route.fulfill({ json: found(50 + Number(name.at(-1)), name) });
      });
      let letGo = () => {};
      const first = new Promise<void>((done) => (letGo = done));
      await page.route('**/api/manga/*/migrate/*', async (route) => {
        await first;
        await route.fallback();
      });
      await page.goto('/#/migrate/many?ids=1,2,3');
      await page.getByRole('button', { name: 'Find 3 titles' }).click();
      await page.getByRole('button', { name: 'Move 3 titles' }).click();
      await expect(page.getByText('moving…')).toBeVisible();
      await page.evaluate(() => (location.hash = '#/history'));
      await expect(page.getByRole('heading', { level: 1, name: 'History' })).toBeVisible();
      letGo();
      await page.evaluate(() => (location.hash = '#/migrate/many?ids=1,2,3'));
      await expect(page.getByText('moved', { exact: false }).first()).toBeVisible();
      await expect(page.getByRole('button', { name: 'Move 2 titles' })).toBeEnabled();
      expect((await writes(page)).filter((w) => w.path.includes('/migrate/')).map((w) => w.path)).toEqual(['/api/manga/1/migrate/51']);
    });
  });

  test.describe('in the reader', () => {
    test.beforeEach(({ isMobile }) => test.skip(isMobile, 'keys'));

    /** Shows the page number, which is off unless asked for. */
    const numbered = (page: Page) =>
      page.route('**/api/settings', async (route) => {
        if (route.request().method() !== 'GET') return route.fallback();
        const settings = await (await route.fetch()).json();
        await route.fulfill({ json: { ...settings, 'reader.profiles': { manga: { number: true } } } });
      });

    test('turning back from the first page of the first chapter says so', async ({ page }) => {
      await page.goto('/#/read/5');
      await expect(page.locator('.reader img').first()).toBeVisible();
      // A manga reads from right to left.
      await page.keyboard.press('ArrowRight');
      await expect(page.getByText('This is the first chapter.')).toBeVisible();
    });

    test('the key for two pages names what is now on screen', async ({ page }) => {
      await page.goto('/#/read/5');
      await expect(page.locator('.reader img').first()).toBeVisible();
      const flash = page.locator('.flash');
      const two = async () => (await page.locator('.reader .stage img').count()) > 1;
      const before = await two();
      await page.keyboard.press('d');
      await expect(flash).toHaveText(before ? 'One page' : 'Two pages');
      await page.keyboard.press('d');
      await expect(flash).toHaveText(before ? 'Two pages' : 'One page');
    });

    test('with the settings open, keys leave the pages behind them alone', async ({ page }) => {
      await numbered(page);
      await page.goto('/#/read/5');
      await expect(page.locator('.reader img').first()).toBeVisible();
      await page.keyboard.press('s');
      const sheet = page.getByRole('dialog', { name: 'Reader settings' });
      await expect(sheet).toBeVisible();
      await page.keyboard.press('ArrowLeft');
      await page.keyboard.press('End');
      await page.keyboard.press('s');
      await expect(sheet).toHaveCount(0);
      await expect(page.locator('.hud')).toHaveText(/^1(–2)? \/ 10/);
    });

    test('one key does not let go of a page that has a note', async ({ page }) => {
      await numbered(page);
      await page.route('**/api/chapters/5', async (route) => {
        const info = await (await route.fetch()).json();
        await route.fulfill({ json: { ...info, marks: [{ chapterId: 5, chapterName: 'Chapter 5', page: 0, note: 'The map', createdAt: 1 }] } });
      });
      await page.goto('/#/read/5');
      await expect(page.locator('.hud')).toContainText('saved');
      await page.keyboard.press('b');
      await expect(page.getByPlaceholder('What is on this page')).toHaveValue('The map');
      expect((await writes(page)).filter((w) => w.path.includes('/marks/'))).toEqual([]);
    });
  });
});

// The other files' tests find the stand-in answering again.
test.afterEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

test('a kept chapter opens while what stands in front of Mango says it is down', async ({ page }) => {
  await page.goto('/#/history');
  await page.evaluate(async () => {
    await navigator.serviceWorker.ready;
    const cache = await caches.open('mango-offline-me');
    for (const path of ['auth', 'settings', 'manga/9', 'chapters/21', 'chapters/21/pages', ...[0, 1, 2, 3, 4, 5].map((n) => `chapters/21/pages/${n}?a=0`)]) await cache.add(`api/${path}`);
  });
  await page.request.post(`${MOCK}/__down`);
  await page.goto('/#/read/21');
  await expect(page.locator('.reader img').first()).toBeVisible();
  await page.reload();
  await expect(page.locator('.reader img').first()).toBeVisible();
});
