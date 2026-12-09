import { expect, test, type Page } from '@playwright/test';

// On a slow connection the paged reader loads more pages ahead than its own number (3).

const MOCK = 'http://127.0.0.1:8787';

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

/** The pages of chapter 1 asked for, by number. */
function watch(page: Page): Set<number> {
  const asked = new Set<number>();
  page.on('request', (request) => {
    const m = request.url().match(/\/api\/chapters\/1\/pages\/(\d+)/);
    if (m) asked.add(Number(m[1]));
  });
  return asked;
}

test('a fast connection loads the reader’s own number of pages ahead', async ({ page }) => {
  const asked = watch(page);
  await page.goto('/#/read/1');
  await expect.poll(() => asked.size).toBeGreaterThan(0);
  await page.waitForTimeout(1500);
  expect(Math.max(...asked)).toBeLessThanOrEqual(3);
});

test('a slow connection loads more pages ahead', async ({ page }) => {
  // Every page takes 1.2 s, as through a slow link.
  await page.request.post(`${MOCK}/__slow`, { data: { ms: 1200 } });
  const asked = watch(page);
  await page.goto('/#/read/1');
  await expect.poll(() => Math.max(0, ...asked), { timeout: 15_000 }).toBeGreaterThanOrEqual(5);
});
