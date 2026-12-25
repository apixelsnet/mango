import { expect, test, type Page } from '@playwright/test';

// A queue longer than the storage has room for: Mango says how much fits, waits when it is
// full, and asks before it goes on once there is room again.

const MOCK = 'http://127.0.0.1:8787';

const entry = (chapterId: number, state = 'queued') => ({
  chapterId, chapterName: `Chapter ${chapterId}`, mangaId: 1, title: 'Test title 1',
  state, done: 0, total: null, attempts: 0, retryAt: null, error: null, sourceDown: false,
});

type Answer = { held?: boolean; asks?: boolean; paused?: boolean; fits?: number | null; ids?: number[] };
/** Answers the queue with what `now` says, and counts how often it is asked. */
async function queue(page: Page, now: Answer) {
  const asked = { times: 0 };
  await page.route('**/api/downloads', (route) => {
    if (route.request().method() !== 'GET') return route.continue();
    asked.times += 1;
    return route.fulfill({ json: { paused: false, held: false, asks: false, fits: null, ...now, queue: (now.ids ?? [1, 2, 3, 5]).map((id) => entry(id)) } });
  });
  return asked;
}
const paths = async (page: Page) => (await (await page.request.get(`${MOCK}/__writes`)).json()).map((w: { method: string; path: string }) => `${w.method} ${w.path}`);

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

for (const width of [1280, 390]) {
  test.describe(`${width} px wide`, () => {
    test.use({ viewport: { width, height: 844 } });

    test('the queue says how much of it fits', async ({ page }) => {
      await queue(page, { fits: 2 });
      await page.goto('/#/downloads');
      await expect(page.getByText('Your storage has room for about 2 of the 4 chapters waiting. The rest wait until you make more.')).toBeVisible();
      await expect(page.getByRole('button', { name: 'Go on' })).toHaveCount(0);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    });

    test('out of room it waits, then asks, and goes on when told to', async ({ page }) => {
      const now: Answer = { held: true, fits: 0 };
      const asked = await queue(page, now);
      await page.goto('/#/downloads');
      await expect(page.getByText('your storage has no room for the next chapter')).toBeVisible();
      await expect(page.getByRole('link', { name: 'Free up space' })).toHaveAttribute('href', '#/settings/downloads');
      await expect(page.getByText('Waiting, storage full').first()).toBeVisible();
      const before = asked.times;
      await page.waitForTimeout(2600);
      expect(asked.times, 'a queue that waits is not asked about over and over').toBe(before);

      Object.assign(now, { held: false, asks: true, fits: 3 });
      await page.reload();
      await expect(page.getByText('There is room again. 4 chapters still wait from before: go on with them?')).toBeVisible();
      await expect(page.getByText('room for about 3 of the 4 chapters')).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      Object.assign(now, { asks: false });
      await page.getByRole('button', { name: 'Go on' }).click();
      await expect(page.getByText('There is room again')).toHaveCount(0);
      expect(await paths(page)).toContain('POST /api/downloads/resume');
    });
  });
}

test('a title says it where its chapters are queued', async ({ page }) => {
  const now: Answer = { ids: [1, 2, 3, 5], fits: 1 };
  await queue(page, now);
  await page.goto('/#/title/1');
  await expect(page.getByText('4 chapters in the download queue. Your storage has room for about 1 of the 4 chapters waiting.')).toBeVisible();
  Object.assign(now, { asks: true });
  await page.reload();
  await expect(page.getByText('4 chapters in the download queue, waiting for you to go on.')).toBeVisible();
  await expect(page.getByText('On hold').first()).toBeVisible();
});

test('queueing whole titles from the library says it too', async ({ page, isMobile }) => {
  await page.route('**/api/library/bulk', (route) => route.fulfill({ json: { ok: true, queued: 1221, waiting: 1221, fits: 128 } }));
  await page.goto('/#/');
  if (isMobile) await page.getByRole('button', { name: 'Filter and order' }).click();
  await page.getByRole('button', { name: 'Select', exact: true }).click();
  await page.getByRole('button', { name: 'All shown' }).click();
  await page.getByRole('button', { name: 'Download unread' }).click();
  await expect(page.getByText('Your storage has room for about 128 of the 1,221 chapters waiting.')).toBeVisible();
});

test('with room for all of it nothing is said', async ({ page }) => {
  await queue(page, {});
  await page.goto('/#/downloads');
  await expect(page.getByText('4 in the queue')).toBeVisible();
  await expect(page.getByText(/storage/i)).toHaveCount(0);
});
