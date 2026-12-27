import { expect, test, type Locator, type Page } from '@playwright/test';

// The two designs, and what only Obi has: the band, the colors of the menu, the shelves.
// docs/features/07-themes.md says what each part is for.

const MOCK = 'http://127.0.0.1:8787';
const DAY = 86_400;

// The service worker would answer before what a test puts in the server's place.
test.use({ serviceWorkers: 'block' });

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

const design = (page: Page) => page.evaluate(() => document.documentElement.dataset.design);
const paper = (page: Page) => page.evaluate(() => document.documentElement.style.getPropertyValue('--paper'));
const wide = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

/** A library of `count` titles in twelve categories, with three titles in progress. */
async function library(page: Page, count = 12, first = 'Book 1') {
  const categories = Array.from({ length: 12 }, (_, k) => ({ id: k + 1, name: `Category number ${k + 1}`, parent: null }));
  const items = Array.from({ length: count }, (_, k) => ({
    id: k + 1, title: `Book ${k + 1}`, cover: null, sourceName: 'Mock', status: 1, addedAt: k, total: 20 + k, unread: k % 3, downloaded: 0, lastReadAt: 100 - k, latestAt: 0, categories: [(k % 12) + 1],
  }));
  const going = (id: number) => ({ mangaId: id, title: `Book ${id}`, cover: null, chapterId: id * 10, chapterName: `Chapter ${id}`, page: 4, pageCount: 20 });
  await page.route('**/api/library', (route) => route.fulfill({ json: { items, categories, resume: { ...going(1), title: first }, open: [going(2), going(3)] } }));
}

test('a very long title on the band is cut to two lines, clear of the books beside it', async ({ page }, info) => {
  test.skip(info.project.name === 'phone', 'The books stand beside the words on a wide screen only.');
  await library(page, 12, 'Paper gypsy pages of a long, long jumping quay story that goes on and on and on, beyond what any band holds');
  for (const width of [780, 1000, 1280]) {
    await page.setViewportSize({ width, height: 800 });
    await page.goto('/#/');
    const band = page.getByRole('region', { name: 'Continue reading' });
    // The books slide to their places when the window changes.
    await expect(async () => {
      const words = await band.getByRole('heading', { name: /^Paper gypsy/ }).boundingBox();
      const book = await band.getByRole('button', { name: /^Go on with/ }).first().boundingBox();
      const resume = await band.getByRole('link', { name: 'Resume' }).boundingBox();
      const under = await band.boundingBox();
      expect(words!.x + words!.width, `at ${width}`).toBeLessThan(book!.x);
      expect(resume!.y + resume!.height, `at ${width}`).toBeLessThan(under!.y + under!.height - 20);
    }).toPass({ timeout: 4000 });
  }
});

test('a title that is a whole sentence leaves room for its cover', async ({ page }) => {
  const name = 'The Strongest and Laziest Gardener at the Royal Academy: The Quiet Clerk Everyone Ignored Was the Hero of the Old Order';
  await page.route(/\/api\/manga\/2$/, async (route) => route.fulfill({ json: { ...(await (await route.fetch()).json()), title: name } }));
  await page.goto('/#/title/2');
  const heading = await page.getByRole('heading', { level: 1, name }).boundingBox();
  expect(heading!.height).toBeLessThan(210);
  expect(await wide(page)).toBeLessThanOrEqual(0);
});

test.describe('which design', () => {
  test('Mango opens in Obi, also with a theme saved before there were two', async ({ page }) => {
    await page.addInitScript(() => localStorage.getItem('mango.theme') ?? localStorage.setItem('mango.theme', JSON.stringify({ follow: 'light', light: 'Sepia', dark: 'Midnight', spot: '#FF8A1F', shadows: false })));
    await page.goto('/#/');
    await expect(page.getByRole('heading', { level: 1, name: 'Library' })).toBeVisible();
    expect(await design(page)).toBe('obi');
    // The rest of that theme still counts.
    expect((await paper(page)).toUpperCase()).toBe('#EDE1C9');
  });

  test('Classic is one press away, is kept, and Obi comes back the same way', async ({ page }) => {
    await page.goto('/#/settings/appearance');
    const choice = page.getByRole('group', { name: 'Design' });
    await expect(choice.getByRole('button', { name: 'Obi' })).toHaveAttribute('aria-pressed', 'true');
    await expect(page.getByRole('switch', { name: 'Section colors' })).toBeVisible();
    await expect(page.getByRole('switch', { name: 'Shadows' })).toHaveCount(0);

    await choice.getByRole('button', { name: 'Classic' }).click();
    await expect.poll(() => design(page)).toBe('classic');
    await expect(page.getByRole('switch', { name: 'Shadows' })).toBeVisible();
    await expect(page.getByRole('switch', { name: 'Section colors' })).toHaveCount(0);
    const sent = async () => ((await (await page.request.get(`${MOCK}/__writes`)).json()) as { path: string; body: { theme?: { design?: string } } }[]).filter((w) => w.path === '/api/settings').map((w) => w.body?.theme?.design);
    await expect.poll(sent).toContain('classic');

    await page.reload();
    await expect(page.getByRole('navigation', { name: 'Primary' })).toBeVisible();
    expect(await design(page)).toBe('classic');
    // Headings are typed in normal case and shown in capitals.
    await expect(page.getByRole('heading', { level: 1, name: 'Settings' })).toHaveCSS('text-transform', 'uppercase');
    // Nothing of Obi's is left over the old look.
    expect(await page.evaluate(() => document.documentElement.style.getPropertyValue('--rule'))).toBe('');

    await page.getByRole('group', { name: 'Design' }).getByRole('button', { name: 'Obi' }).click();
    await expect.poll(() => design(page)).toBe('obi');
  });

  test('every sign in the settings menu moves under the mouse, unless less motion is asked for', async ({ page, isMobile }) => {
    test.skip(isMobile, 'a finger does not hover');
    await page.goto('/#/settings/appearance');
    const entries = page.getByRole('navigation', { name: 'Settings groups' }).getByRole('link');
    await expect(entries).toHaveCount(8);
    const moved = (sign: Locator) => sign.evaluate((svg) => { const { translate, rotate, scale } = getComputedStyle(svg); return [translate, rotate, scale].some((value) => value !== 'none'); });
    for (const entry of await entries.all()) {
      const sign = entry.locator('svg');
      expect(await moved(sign)).toBe(false);
      await entry.hover();
      expect(await moved(sign), await entry.innerText()).toBe(true);
      await page.mouse.move(700, 5);
    }
    await page.evaluate(() => (document.documentElement.dataset.still = 'on'));
    await entries.first().hover();
    expect(await moved(entries.first().locator('svg'))).toBe(false);
  });

  test('all sections share one background, and each has its own color in the menu, until section colors are off', async ({ page }) => {
    const seen = async () => {
      const [grounds, tabs] = [new Set<string>(), new Set<string>()];
      for (const [path, name] of [['/', 'Library'], ['/updates', 'Updates'], ['/browse', 'Browse'], ['/downloads', 'Downloads'], ['/history', 'History']]) {
        await page.goto(`/#${path}`);
        await expect(page.getByRole('heading', { level: 1, name })).toBeVisible();
        const open = page.getByRole('navigation', { name: 'Primary' }).locator('[aria-current="page"]');
        await expect(open).toContainText(name);
        tabs.add(await open.evaluate((tab) => getComputedStyle(tab).backgroundColor));
        grounds.add(await page.evaluate(() => getComputedStyle(document.documentElement).backgroundColor + getComputedStyle(document.body).backgroundColor));
        // Nothing on the screen is laid over the whole width in another color, but for the band.
        if (name === 'Updates') for (const day of await page.locator('.day').all()) expect(await day.evaluate((node) => getComputedStyle(node).backgroundColor)).toBe('rgba(0, 0, 0, 0)');
      }
      return [grounds.size, tabs.size];
    };
    expect(await seen()).toEqual([1, 5]);
    await page.goto('/#/settings/appearance');
    await page.getByRole('switch', { name: 'Section colors' }).click();
    expect(await seen()).toEqual([1, 1]);
  });
});

test.describe('the library', () => {
  test('the band goes on with the title read last, and another book can take its place', async ({ page, isMobile }) => {
    await library(page);
    await page.goto('/#/');
    const band = page.getByRole('region', { name: 'Continue reading' });
    await expect(band.getByRole('link', { name: /Resume/ }).first()).toHaveAttribute('href', '#/read/10');
    if (!isMobile) {
      await band.getByRole('button', { name: 'Go on with Book 2' }).click();
      await expect(band.getByRole('heading', { name: 'Book 2' })).toBeVisible();
      await expect(band.getByRole('link', { name: /Resume/ })).toHaveAttribute('href', '#/read/20');
    }
    expect(await wide(page)).toBeLessThanOrEqual(0);
  });

  test('a library kept from before the other titles were sent still opens', async ({ page }) => {
    await library(page);
    await page.route('**/api/library', async (route) => route.fulfill({ json: { items: [], categories: [], resume: { mangaId: 1, title: 'Book 1', cover: null, chapterId: 10, chapterName: 'Chapter 1', page: 4, pageCount: 20 } } }));
    await page.goto('/#/');
    await expect(page.getByRole('region', { name: 'Continue reading' }).getByRole('link', { name: /Resume/ }).first()).toBeVisible();
  });

  test('categories that do not fit the line are behind the little shelf', async ({ page }) => {
    await library(page);
    await page.goto('/#/');
    const line = page.getByRole('group', { name: 'Category', exact: true });
    await expect(line.getByRole('button', { name: /^All/ })).toHaveAttribute('aria-pressed', 'true');
    await page.getByRole('button', { name: /more categories/ }).click();
    const all = page.getByRole('dialog', { name: 'Categories' });
    await all.getByRole('button', { name: /Category number 12/ }).click();
    await expect(all).toBeHidden();
    await expect(page.locator('.shelf a[href="#/title/12"]').first()).toBeVisible();
    await expect(page.locator('.shelf a[href="#/title/1"]')).toHaveCount(0);
    // The one picked is on the line now.
    await expect(line.getByRole('button', { name: /Category number 12/ })).toHaveAttribute('aria-pressed', 'true');
    // Escape closes the shelf, and the button that opened it has the focus again.
    const opener = page.getByRole('button', { name: /more categories/ });
    await opener.click();
    await page.keyboard.press('Escape');
    await expect(all).toBeHidden();
    await expect(opener).toBeFocused();
  });

  for (const tall of [false, true]) {
    test(`on a shelf all books are of one size${tall ? ', or taller the longer the series where that is switched on' : ''}`, async ({ page }) => {
      const long = [3, 24, 25, 60, 120, 250, 900, 340, 26, 112];
      await page.route('**/api/settings', (route) => route.fulfill({ json: { 'tour.done': true, 'tour.zones': true, 'library.view': { layout: 'spines' }, 'library.tall': tall } }));
      await page.route('**/api/library', async (route) => {
        const items = long.map((total, k) => ({ id: k + 1, title: `Book ${k + 1}`, cover: null, sourceName: 'Mock', status: 1, addedAt: -k, total, unread: k % 2, downloaded: 0, lastReadAt: 100 - k, latestAt: 0, categories: [(k % 2) + 1] }));
        await route.fulfill({ json: { items, categories: [{ id: 1, name: 'Weekly', parent: null }, { id: 2, name: 'Daily', parent: null }], resume: null, open: [] } });
      });
      await page.goto('/#/');
      const books = page.locator('.board [data-book]');
      const sizes = async () => new Map(await books.evaluateAll((all) => all.map((book) => [Number((book as HTMLElement).dataset.book), [(book as HTMLElement).offsetWidth, (book as HTMLElement).offsetHeight]] as const)));
      await expect(books).toHaveCount(long.length);
      const all = await sizes();
      const high = (id: number) => all.get(id)![1];
      expect(new Set([...all.values()].map(([wide]) => wide)).size).toBe(1);
      if (tall) {
        expect(high(2)).toBe(high(1));
        for (const [less, more] of [[2, 3], [3, 4], [4, 5], [5, 6]]) expect(high(more)).toBeGreaterThan(high(less));
        expect(high(7)).toBe(high(6));
      } else expect(new Set([...all.values()].map(([, tall]) => tall)).size).toBe(1);
      // In a category a book is as big as it is in the whole library.
      await page.getByRole('group', { name: 'Category' }).getByRole('button', { name: /^Weekly/ }).click();
      await expect(books).toHaveCount(5);
      for (const [id, size] of await sizes()) expect(size).toEqual(all.get(id));
    });
  }

  test('a category shows the books in it: the color of each cover, and how long each is', async ({ page }) => {
    const colors = ['#1f7a4d', '#b3261e', '#2447a8', '#6a2c91'];
    const long = [10, 60, 120, 400];
    let covers = 0;
    await page.route('**/api/manga/*/cover**', async (route) => {
      covers++;
      const id = Number(route.request().url().match(/manga\/(\d+)/)![1]);
      await route.fulfill({ contentType: 'image/svg+xml', body: `<svg xmlns="http://www.w3.org/2000/svg" width="40" height="60"><rect width="40" height="60" fill="${colors[id - 1]}"/></svg>` });
    });
    await page.route('**/api/library', async (route) => {
      const categories = Array.from({ length: 14 }, (_, k) => ({ id: k + 1, name: `Category number ${k + 1}`, parent: null }));
      const items = long.map((total, k) => ({ id: k + 1, title: `Book ${k + 1}`, cover: `/api/manga/${k + 1}/cover?v=1`, sourceName: 'Mock', status: 1, addedAt: k, total, unread: 0, downloaded: 0, lastReadAt: 100 - k, latestAt: 0, categories: [13] }));
      await route.fulfill({ json: { items, categories, resume: null, open: [] } });
    });
    // Searched for something else, so that none of the covers is on the screen.
    await page.goto('/#/?q=nothing-like-it');
    const more = page.getByRole('button', { name: /more categories$/ });
    await expect(more).toBeVisible();
    expect(covers).toBe(0);
    await more.click();
    const books = page.getByRole('dialog', { name: 'Categories' }).getByRole('button', { name: /^Category number 13/ }).locator('.few i');
    const count = await books.count();
    expect(count).toBeGreaterThanOrEqual(3);
    const rgb = (hex: string) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
    await expect(async () => {
      const drawn = await books.evaluateAll((all) => all.map((book) => getComputedStyle(book).backgroundColor.match(/\d+/g)!.map(Number)));
      drawn.forEach((color, k) => rgb(colors[k]).forEach((part, at) => expect(Math.abs(part - color[at])).toBeLessThan(12)));
    }).toPass({ timeout: 8000 });
    const high = await books.evaluateAll((all) => all.map((book) => (book as HTMLElement).offsetHeight));
    for (let k = 1; k < count; k++) expect(high[k]).toBeGreaterThan(high[k - 1]);
    // Each cover once, however many categories it is in.
    expect(covers).toBeLessThanOrEqual(long.length);
  });

  test('the books turn to show their spines, and back', async ({ page }) => {
    await library(page);
    await page.goto('/#/');
    await page.getByRole('button', { name: 'Spine view' }).click();
    const spine = page.getByRole('link', { name: /Book 5/ }).first();
    await expect(spine).toBeVisible();
    await expect.poll(async () => { const box = await spine.boundingBox(); return box ? box.height / box.width : 0; }).toBeGreaterThan(2);
    expect(await wide(page)).toBeLessThanOrEqual(0);
    await page.getByRole('button', { name: 'Grid view' }).click();
    await expect.poll(async () => { const box = await page.locator('.shelf a[href="#/title/5"] .cover').first().boundingBox(); return box ? box.height / box.width : 0; }).toBeLessThan(1.7);
  });

  test.describe('many titles with long names', () => {
    const NAMES = [
      'Gypsy',
      'The Strongest and Laziest Gardener at the Royal Academy: The Quiet Clerk Everyone Ignored Was the Hero of the Old Order',
      'Paper pages of a jumping quay',
      '追放された王宮の庭師は辺境で静かに暮らしたいのに、なぜか伝説の竜と元勇者たちが毎日お茶を飲みにやってくる件について',
      'Donaudampfschifffahrtselektrizitätenhauptbetriebswerkbauunterbeamtengesellschaft',
      'The Beginning After The End',
      'I Was Reborn as the Third Daughter of a Ruined Duke, so I Opened a Bakery (Official Colored Edition)',
    ];

    async function crowd(page: Page, count = 210) {
      const items = Array.from({ length: count }, (_, k) => ({
        id: k + 1, title: NAMES[k % NAMES.length], cover: null, sourceName: k % 5 ? 'A source with quite a long name' : '', status: 1, addedAt: k, total: 20 + k, unread: k % 3 ? 0 : k, downloaded: 0, lastReadAt: count - k, latestAt: 0, categories: [],
      }));
      await page.route('**/api/library', (route) => route.fulfill({ json: { items, categories: [], resume: null, open: [] } }));
      await page.goto('/#/');
      await expect(page.locator('.slot').first()).toBeVisible();
    }

    /** How far apart what stands under the names is, in the row where it is worst; and how many rows were looked at. */
    const slant = (page: Page) =>
      page.evaluate(() => {
        const rows = new Map<number, number[][]>();
        for (const slot of document.querySelectorAll('.slot')) {
          const box = slot.getBoundingClientRect();
          if (box.bottom < 0 || box.top > innerHeight) continue;
          const at = Math.round(box.top);
          rows.set(at, [...(rows.get(at) ?? []), ['.meter', '.meta'].map((part) => slot.querySelector(part)!.getBoundingClientRect().top)]);
        }
        const apart = (tops: number[]) => Math.max(...tops) - Math.min(...tops);
        return { rows: rows.size, worst: Math.max(...[...rows.values()].flatMap((row) => [apart(row.map((one) => one[0])), apart(row.map((one) => one[1]))])) };
      });

    /** Level at the top, in the middle and at the end of the library. */
    async function level(page: Page, at: string) {
      for (const part of [0, 0.5, 1]) {
        await page.evaluate((part) => scrollTo(0, document.documentElement.scrollHeight * part), part);
        await expect(async () => {
          const { rows, worst } = await slant(page);
          expect(rows, at).toBeGreaterThan(0);
          expect(worst, at).toBeLessThan(1);
        }).toPass({ timeout: 4000 });
      }
      expect(await wide(page), at).toBeLessThanOrEqual(0);
    }

    test('every row is level, at every width, size and with less motion', async ({ page, isMobile }) => {
      test.setTimeout(90_000);
      for (const shown of [{}, { covers: 'small' }, { covers: 'large', size: 1.25 }, { still: true }]) {
        await page.addInitScript((shown) => localStorage.setItem('mango.display', JSON.stringify(shown)), shown);
        await crowd(page);
        await page.reload();
        for (const width of isMobile ? [360, 412] : [390, 700, 900, 1440, 2400]) {
          await page.setViewportSize({ width, height: 900 });
          await level(page, `${JSON.stringify(shown)} at ${width}`);
        }
      }
    });

    test('a long name slides to its end under the mouse and back, a short one stays', async ({ page, isMobile }) => {
      test.skip(isMobile, 'a finger does not hover');
      await crowd(page);
      const name = (k: number) => page.locator('.slot').nth(k).locator('.under');
      /** How far the words are moved, and how much of them is still cut off at the right. */
      const seen = (k: number) =>
        name(k).evaluate((box) => {
          const words = box.firstElementChild!.getBoundingClientRect();
          return { by: box.getBoundingClientRect().left - words.left, hidden: words.right - box.getBoundingClientRect().right };
        });
      const running = (k: number) => name(k).evaluate((box) => box.getAnimations({ subtree: true }).length);
      /** Goes straight to where the slide rests at the end, rather than wait for it. */
      const toEnd = (k: number) => name(k).evaluate((box) => box.getAnimations({ subtree: true }).forEach((run) => ((run.currentTime = (run.effect!.getTiming().duration as number) - 1), run.pause())));

      for (const k of [1, 3, 4, 6]) {
        await page.locator('.slot').nth(k).locator('.face').hover();
        await expect.poll(async () => (await seen(k)).by, NAMES[k]).toBeGreaterThan(1);
        await toEnd(k);
        expect(Math.abs((await seen(k)).hidden), NAMES[k]).toBeLessThan(1.5);
        expect((await slant(page)).worst).toBeLessThan(1);
      }
      // The mouse has gone on: the name before lies as it did.
      await expect.poll(() => running(4)).toBe(0);
      expect(await name(4).locator('span').evaluate((words) => getComputedStyle(words).display)).toBe('inline');
      expect(Math.abs((await seen(4)).by)).toBeLessThan(1);

      await page.locator('.slot').nth(0).locator('.face').hover();
      expect(await running(0)).toBe(0);
    });

    test('the keyboard brings out a long name too, and less motion leaves it', async ({ page, isMobile }) => {
      test.skip(isMobile, 'a phone has no Tab key');
      await crowd(page);
      const face = (k: number) => page.locator('.slot').nth(k).locator('.face');
      const running = () => page.evaluate(() => [...document.querySelectorAll('.under')].flatMap((box) => box.getAnimations({ subtree: true })).length);
      await face(0).focus();
      await page.keyboard.press('Tab');
      await expect(face(1)).toBeFocused();
      expect(await running()).toBe(1);
      await page.evaluate(() => (document.activeElement as HTMLElement).blur());
      await expect.poll(running).toBe(0);

      await page.emulateMedia({ reducedMotion: 'reduce' });
      await face(1).hover();
      expect(await running()).toBe(0);
      await level(page, 'less motion');
    });
  });

  test('scrolled away from the band, its button follows on a phone', async ({ page, isMobile }) => {
    test.skip(!isMobile, 'a wide window keeps no strip');
    await library(page, 60);
    await page.goto('/#/');
    await expect(page.locator('.shelf a[href="#/title/1"]').first()).toBeVisible();
    const low = page.locator('.low-band');
    await expect(low).not.toHaveClass(/(^| )on( |$)/);
    await page.evaluate(() => scrollTo(0, 1200));
    await expect(low).toHaveClass(/(^| )on( |$)/);
    const tabs = await page.getByRole('navigation', { name: 'Primary' }).evaluate((e) => Math.round(e.getBoundingClientRect().top));
    await expect.poll(() => low.evaluate((e) => Math.round(e.getBoundingClientRect().bottom))).toBeLessThanOrEqual(tabs + 1);
  });
});

test.describe('updates', () => {
  test.beforeEach(async ({ page }) => {
    const now = Math.floor(Date.now() / 1000);
    const one = (chapterId: number, mangaId: number, ago: number, more = {}) => ({ chapterId, chapterName: `Chapter ${chapterId}`, fetchedAt: now - ago, read: false, downloaded: false, mangaId, title: `Book ${mangaId}`, cover: null, sourceName: 'Mock', ...more });
    const items = [one(13, 1, 60), one(12, 1, 61), one(11, 1, 62), one(21, 2, 2 * DAY, { downloaded: true }), one(31, 3, 3 * DAY, { read: true })];
    await page.route('**/api/updates', (route) => route.fulfill({ json: { items, next: null, errors: [], problems: [], fresh: 4, status: { running: false, stopped: false, done: 0, total: 0, waiting: 0, found: 4, failed: 0, startedAt: null, finishedAt: now - 60 } } }));
    await page.goto('/#/updates');
  });

  test('the band starts with the one waiting longest', async ({ page }) => {
    const band = page.getByRole('region', { name: 'Where to start' });
    await expect(band).toContainText('4');
    await expect(band).toContainText('in 2 titles');
    await expect(band.getByRole('link', { name: 'Start reading' })).toHaveAttribute('href', '#/read/21');
  });

  test('a title’s words open its oldest new chapter, its cover the title', async ({ page }) => {
    const row = page.locator('.arrival').first();
    await expect(row).toContainText('Chapter 11');
    await expect(row).toContainText('and 1 more');
    await expect(row.locator('a.words')).toHaveAttribute('href', '#/read/11');
    await expect(row.locator('a.book')).toHaveAttribute('href', '#/title/1');
    // A chapter that is saved shows a check and nothing to press.
    await expect(page.locator('.arrival').nth(1).getByRole('img', { name: 'Saved' })).toBeVisible();
    await expect(page.locator('.arrival').nth(1).getByRole('button')).toHaveCount(0);
    expect(await wide(page)).toBeLessThanOrEqual(0);
  });

  test('the arrow asks for every new chapter of the title', async ({ page }) => {
    await page.getByRole('button', { name: 'Download the new chapters of Book 1' }).click();
    const sent = async () => ((await (await page.request.get(`${MOCK}/__writes`)).json()) as { path: string; body: { chapters?: number[] } }[]).find((w) => w.path === '/api/downloads')?.body.chapters;
    await expect.poll(sent).toEqual([13, 12, 11]);
  });
});

test.describe('a title', () => {
  const volumes = async (page: Page, of: (n: number) => number | null) => {
    const got = await (await page.request.get(`${MOCK}/api/manga/1`)).json();
    const chapters = got.chapters.map((c: { number: number }) => ({ ...c, volume: of(c.number) }));
    await page.route('**/api/manga/1', (route) => route.fulfill({ json: { ...got, chapters } }));
    await page.goto('/#/title/1');
    await expect(page.getByRole('heading', { level: 1, name: 'Test title 1' })).toBeVisible();
  };

  test('a volume taken off the shelf shows its chapters alone', async ({ page }) => {
    await volumes(page, (n) => (n < 3 ? 1 : 2));
    const shelf = page.getByRole('group', { name: 'Volumes' });
    await expect(shelf.getByRole('button')).toHaveCount(2);
    await expect(shelf.getByRole('button', { name: /^Volume 1, .*read$/ })).toBeVisible();
    await expect(shelf.getByRole('button', { name: /^Volume 2, .*3 unread$/ })).toBeVisible();
    const rows = page.locator('.chapters .rows li .main');
    await expect(rows).toHaveCount(5);
    await shelf.getByRole('button', { name: /^Volume 1/ }).click();
    await expect(page.getByRole('heading', { name: 'Volume 1' })).toBeVisible();
    await expect(rows).toHaveCount(2);
    await page.getByRole('button', { name: 'All', exact: true }).click();
    await expect(rows).toHaveCount(5);
  });

  test('the volume under the mouse comes up, and the ones beside it make room', async ({ page, isMobile }) => {
    test.skip(isMobile, 'There is no mouse.');
    await volumes(page, (n) => n);
    const shelf = page.getByRole('group', { name: 'Volumes' });
    const book = (n: number) => shelf.getByRole('button', { name: new RegExp(`^Volume ${n}, `) });
    const drawn = (n: number) => book(n).evaluate((one) => [getComputedStyle(one).translate, getComputedStyle(one).rotate]);
    await book(3).hover();
    await expect.poll(() => drawn(3)).toEqual(['0px -10px', 'none']);
    await expect.poll(() => drawn(2)).toEqual(['none', '-1.6deg']);
    await expect.poll(() => drawn(4)).toEqual(['none', '1.6deg']);
    // Picked, it stays up, and the shelf has not scrolled to its foot.
    await book(3).click();
    await page.mouse.move(0, 0);
    await expect.poll(() => drawn(3)).toEqual(['0px -16px', 'none']);
    expect(await shelf.evaluate((one) => [one, ...one.querySelectorAll('*')].every((part) => part.scrollTop === 0))).toBe(true);
  });

  test('one volume, or none, makes no shelf', async ({ page }) => {
    await volumes(page, () => 1);
    await expect(page.getByRole('group', { name: 'Volumes' })).toHaveCount(0);
  });
});

test('the tools of the library fill whole lines at every width, also while the window is resized', async ({ page, isMobile }) => {
  test.skip(isMobile, 'A phone has them another way.');
  await library(page);
  await page.goto('/#/');
  const strip = page.locator('.strip');
  await expect(strip).toBeVisible();
  for (const width of [2465, 1440, 1100, 1000, 900, 820, 761, 700, 660]) {
    await page.setViewportSize({ width, height: 800 });
    await expect(async () => {
      const { ends, right } = await strip.evaluate((one) => {
        const lines = new Map<number, number>();
        for (const cell of one.children) {
          const { top, right } = cell.getBoundingClientRect();
          lines.set(Math.round(top), Math.max(lines.get(Math.round(top)) ?? 0, right));
        }
        return { ends: [...lines.values()], right: one.getBoundingClientRect().right };
      });
      expect(ends.length, `lines at ${width}`).toBeLessThanOrEqual(2);
      for (const end of ends) expect(Math.abs(right - end), `the end of a line at ${width}`).toBeLessThan(3);
      expect(await wide(page), `at ${width}`).toBeLessThanOrEqual(0);
    }).toPass({ timeout: 3000 });
  }
});

test.describe('stats', () => {
  const months = (count: (n: number) => number) => Array.from({ length: 12 }, (_, k) => ({ name: `2026-${String(k + 1).padStart(2, '0')}`, count: count(k) }));
  const some = { titles: 10, started: 7, finished: 3, chapters: 900, read: 1234, downloaded: 20, bookmarks: 2, pageMarks: 1, days: 88, streak: 1, months: months((k) => k * 120), sources: [{ name: 'Mock', count: 8 }], genres: [], statuses: [{ name: 'Ongoing', count: 10 }] };
  const stats = (page: Page, json: object) => page.route(/\/api\/stats/, (route) => route.fulfill({ json }));

  test('what has been read is on the band, and the library is in three parts', async ({ page }) => {
    await stats(page, some);
    await page.goto('/#/stats');
    const band = page.getByRole('region', { name: 'What you have read' });
    await expect(band).toContainText('1,234');
    await expect(band).toContainText('on 88 days');
    await expect(band).toContainText(/1\s*day\s*in a row/);
    for (const [part, count] of [['Read to the end', 3], ['In progress', 4], ['Not begun', 3]]) await expect(page.getByRole('listitem').filter({ hasText: String(part) })).toContainText(String(count));
    await expect(page.getByRole('navigation', { name: 'Primary' }).getByRole('link', { name: 'Library' })).toHaveAttribute('aria-current', 'page');
    expect(await wide(page)).toBeLessThanOrEqual(0);
  });

  test('a library with nothing in it has stats too', async ({ page }) => {
    await stats(page, { ...some, titles: 0, started: 0, finished: 0, read: 0, days: 0, streak: 0, months: months(() => 0), sources: [], statuses: [] });
    await page.goto('/#/stats');
    await expect(page.getByRole('region', { name: 'What you have read' })).toContainText(/0\s*chapters read/);
    await expect(page.getByText('Nothing yet.')).toHaveCount(3);
  });

  test('Classic keeps its tiles', async ({ page }) => {
    await page.addInitScript(() => localStorage.setItem('mango.theme', JSON.stringify({ design: 'classic' })));
    await stats(page, some);
    await page.goto('/#/stats');
    await expect(page.locator('.tiles')).toBeVisible();
    await expect(page.getByRole('region', { name: 'What you have read' })).toHaveCount(0);
  });
});

for (const look of ['obi', 'classic']) {
  test(`continue reading can be taken off the library, and put back (${look})`, async ({ page }) => {
    // The stand-in API forgets a setting; this one keeps it, as Mango does.
    let kept: Record<string, unknown> = { 'tour.done': true, 'tour.zones': true, theme: { design: look } };
    await page.route('**/api/settings', async (route) => {
      if (route.request().method() === 'PUT') kept = { ...kept, ...route.request().postDataJSON() };
      await route.fulfill({ json: kept });
    });
    await library(page);
    await page.goto('/#/');
    const band = page.getByRole('region', { name: 'Continue reading' });
    await expect(band).toBeVisible();
    await page.goto('/#/settings/library');
    const on = page.getByRole('switch', { name: 'Continue reading' });
    await expect(on).toHaveAttribute('aria-checked', 'true');
    await on.click();
    await expect(on).toHaveAttribute('aria-checked', 'false');
    await page.goto('/#/');
    await expect(page.locator('.shelf a[href="#/title/1"]').first()).toBeVisible();
    await expect(band).toHaveCount(0);
    await expect(page.getByRole('link', { name: /^Resume/ })).toHaveCount(0);
    await page.reload();
    await expect(page.locator('.shelf a[href="#/title/1"]').first()).toBeVisible();
    await expect(band).toHaveCount(0);
    await page.goto('/#/settings/library');
    await on.click();
    await page.goto('/#/');
    await expect(band).toBeVisible();
  });
}

test('asked for less motion, nothing in Mango moves', async ({ page }) => {
  await library(page);
  await page.addInitScript(() => localStorage.setItem('mango.display', JSON.stringify({ still: true })));
  const moving = () => page.evaluate(() => document.getAnimations().length);
  await page.goto('/#/');
  await expect(page.locator('.shelf a[href="#/title/1"]').first()).toBeVisible();
  expect(await moving()).toBe(0);
  await page.getByRole('button', { name: 'Spine view' }).click();
  expect(await moving()).toBe(0);
  await page.getByRole('navigation', { name: 'Primary' }).getByRole('link', { name: 'History' }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'History' })).toBeVisible();
  expect(await moving()).toBe(0);
});
