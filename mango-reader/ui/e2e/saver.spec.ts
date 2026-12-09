import { expect, test, type Page } from '@playwright/test';

// Data saver follows the browser until it is chosen on the device: a browser asking sites to
// save data (navigator.connection.saveData) gets smaller pages, and a choice made in Settings
// wins over it either way.

const MOCK = 'http://127.0.0.1:8787';
const SWITCH = 'Data saver on this device';
const WHY = 'On because this browser asks sites to save data.';

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

/** Makes the browser ask sites to save data, as a phone's data saver does. */
const browserSaves = (page: Page) =>
  page.addInitScript(() => {
    Object.defineProperty(navigator, 'connection', { configurable: true, value: { saveData: true } });
  });

/** Sets what was chosen on this device before Mango first starts; null leaves nothing chosen. */
const chosen = (page: Page, value: string | null) =>
  page.addInitScript((value) => {
    if (sessionStorage.getItem('saver-set')) return;
    sessionStorage.setItem('saver-set', '1');
    if (value === null) localStorage.removeItem('mango.dataSaver');
    else localStorage.setItem('mango.dataSaver', value);
  }, value);

/** Opens a chapter and answers the addresses its pages were asked for at. */
async function pagesAsked(page: Page): Promise<string[]> {
  const asked: string[] = [];
  page.on('request', (request) => {
    if (/\/api\/chapters\/\d+\/pages\/\d+/.test(request.url())) asked.push(request.url());
  });
  await page.goto('/#/read/40');
  await expect(page.locator('img').first()).toBeVisible();
  await expect.poll(() => asked.length).toBeGreaterThan(0);
  return asked;
}

const toggle = (page: Page) => page.getByRole('switch', { name: SWITCH });

test('a browser asking to save data gets smaller pages, and Settings says why', async ({ page }) => {
  await browserSaves(page);
  await chosen(page, null);
  const asked = await pagesAsked(page);
  expect(asked.every((url) => url.includes('light=1'))).toBe(true);

  await page.goto('/#/settings/reader');
  await expect(toggle(page)).toHaveAttribute('aria-checked', 'true');
  await expect(page.getByText(WHY)).toBeVisible();
});

test('turning data saver off wins over the browser, after a reload too', async ({ page }) => {
  await browserSaves(page);
  await chosen(page, null);
  await page.goto('/#/settings/reader');
  await toggle(page).click();
  await expect(toggle(page)).toHaveAttribute('aria-checked', 'false');
  await expect(page.getByText(WHY)).toHaveCount(0);

  await page.reload();
  await expect(toggle(page)).toHaveAttribute('aria-checked', 'false');
  await expect(page.getByText(WHY)).toHaveCount(0);
  const asked = await pagesAsked(page);
  expect(asked.some((url) => url.includes('light=1'))).toBe(false);
});

test('with no ask from the browser and nothing chosen, pages come whole', async ({ page }) => {
  await chosen(page, null);
  const asked = await pagesAsked(page);
  expect(asked.some((url) => url.includes('light=1'))).toBe(false);

  await page.goto('/#/settings/reader');
  await expect(toggle(page)).toHaveAttribute('aria-checked', 'false');
  await expect(page.getByText(WHY)).toHaveCount(0);
});

test('turned on by hand it stays on, and a setting kept by an older Mango still counts', async ({ page }) => {
  await chosen(page, '1');
  const asked = await pagesAsked(page);
  expect(asked.every((url) => url.includes('light=1'))).toBe(true);

  await page.goto('/#/settings/reader');
  await expect(toggle(page)).toHaveAttribute('aria-checked', 'true');
  await expect(page.getByText(WHY)).toHaveCount(0);
  await toggle(page).click();
  await expect(toggle(page)).toHaveAttribute('aria-checked', 'false');
  await toggle(page).click();
  await page.reload();
  await expect(toggle(page)).toHaveAttribute('aria-checked', 'true');
});
