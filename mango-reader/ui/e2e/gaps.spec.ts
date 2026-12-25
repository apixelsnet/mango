import { expect, test, type Page } from '@playwright/test';

// The stand-in's answers are changed on the way, which a service worker would take past `page.route`.
test.use({ serviceWorkers: 'block' });

const MOCK = 'http://127.0.0.1:8787';

/** Title 1 without chapters 3 and 4, which its source took down. */
async function lacking(page: Page, more: Record<string, unknown> = {}) {
  await page.route('**/api/manga/1', async (route) => {
    const title = await (await route.fetch()).json();
    title.chapters = title.chapters.filter((c: { number: number }) => c.number < 3 || c.number > 4);
    title.gaps = [{ from: 3, to: 4, hidden: false }];
    await route.fulfill({ json: { ...title, ...more } });
  });
}

const writes = async (page: Page) => (await (await page.request.get(`${MOCK}/__writes`)).json()) as { method: string; path: string; body: unknown }[];

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

test('missing chapters show between the chapters around them', async ({ page }) => {
  await lacking(page);
  await page.goto('/#/title/1');
  const rows = page.locator('ul.rows > li').filter({ hasText: 'Chapter' });
  await expect(rows).toHaveCount(4);
  await expect(rows.nth(0)).toContainText('Chapter 5');
  await expect(rows.nth(1)).toContainText('Chapters 3–4 missing');
  await expect(rows.nth(2)).toContainText('Chapter 2');
  await expect(rows.nth(1).getByRole('link', { name: 'Find elsewhere' })).toHaveAttribute('href', '#/search?q=Test%20title%201&merge=1');
});

test('chapters said not to be missing are put away, with Undo, and can be counted again', async ({ page }) => {
  await lacking(page);
  await page.goto('/#/title/1');
  const row = page.getByText('Chapters 3–4 missing');
  await page.getByRole('button', { name: 'Chapters 3–4: not missing' }).click();
  await expect(row).toBeHidden();
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(row).toBeVisible();
  expect((await writes(page)).filter((w) => w.path.endsWith('/gaps'))).toHaveLength(0);

  await page.getByRole('button', { name: 'Chapters 3–4: not missing' }).click();
  await page.getByRole('button', { name: 'Count again' }).click();
  await expect(row).toBeVisible();
});

test('a note says what the source removed, until it is put away', async ({ page }) => {
  await lacking(page, { removed: { count: 2, numbers: [3, 4], at: 1797900000 } });
  await page.goto('/#/title/1');
  const note = page.getByRole('status').filter({ hasText: 'The source removed 2 chapters' });
  await expect(note).toContainText('Chapters 3–4');
  await note.getByRole('button', { name: 'OK' }).click();
  await expect(note).toBeHidden();
  await expect.poll(async () => (await writes(page)).some((w) => w.method === 'DELETE' && w.path === '/api/manga/1/removed')).toBe(true);
});

/** The run of chapters 21 to 32, with chapters missing after 24. */
async function gapInRun(page: Page, mode: string) {
  await page.route('**/api/chapters/24', async (route) => {
    const info = await (await route.fetch()).json();
    await route.fulfill({ json: { ...info, readerMode: mode, skipped: { from: 5, to: 7, hidden: false } } });
  });
  await page.route('**/api/chapters/25*', async (route) => {
    const info = await (await route.fetch()).json();
    await route.fulfill({ json: { ...info, readerMode: mode } });
  });
}

test('turning past the last page before a gap says so once, then goes on', async ({ page }) => {
  await gapInRun(page, 'ltr');
  const next = page.waitForResponse('**/api/chapters/25/pages');
  await page.goto('/#/read/24');
  await expect(page.locator('.stage img').first()).toBeVisible();
  await page.keyboard.press('End');
  // The next chapter comes into the run meanwhile, and must not take the turn past the word.
  await next;
  await page.waitForTimeout(300);
  await page.keyboard.press('ArrowRight');
  await expect(page.getByText('Chapters 5–7 missing here. Turn once more to go on.')).toBeVisible();
  await expect(page.getByRole('link', { name: 'Find elsewhere' })).toHaveAttribute('href', '#/search?q=Test%20manhwa&merge=9');
  await expect(page).toHaveURL(/read\/24/);
  await page.keyboard.press('ArrowRight');
  await expect(page).toHaveURL(/read\/25/);
});

test('a strip names the missing chapters before the next one', async ({ page }) => {
  await gapInRun(page, 'webtoon');
  await page.goto('/#/read/24');
  await expect(page.locator('.strip img').first()).toBeVisible();
  await page.keyboard.press('End');
  await expect(page.getByText('Chapters 5–7 missing').first()).toBeVisible();
});
