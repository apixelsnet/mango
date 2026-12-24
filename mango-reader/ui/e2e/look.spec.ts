import { expect, test, type Page } from '@playwright/test';

// What every screen shares: one switch, one way back, rows that make room for their buttons,
// and bars at the foot that stay clear of the tabs. docs/conventions.md says why.

const MOCK = 'http://127.0.0.1:8787';

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

const wide = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

test('a screen under another names the way back, once', async ({ page, isMobile }) => {
  for (const [path, name] of [['/stats', 'Library'], ['/extensions', 'Browse'], ['/import', 'Settings'], ['/source/1', 'Browse']]) {
    await page.goto(`/#${path}`);
    await expect(page.locator('h1')).toBeVisible();
    // On a phone the arrow in the bar is the way back.
    const crumb = page.locator('main .crumb');
    if (isMobile) {
      await expect(crumb).toBeHidden();
      await expect(page.getByRole('button', { name: 'Back', exact: true })).toHaveCount(1);
    } else {
      await expect(crumb).toHaveText(name);
    }
  }
});

test('the catalog is narrowed to a language from a list', async ({ page }) => {
  await page.goto('/#/extensions');
  const offered = page.locator('.cells > li');
  await expect(offered).toHaveCount(3);
  const list = page.getByRole('combobox', { name: 'Language' });
  await expect(list.locator('option')).toHaveText(['All languages', 'English', 'Japanese', 'Spanish']);
  await list.selectOption({ label: 'Japanese' });
  await expect(offered).toHaveCount(1);
  await expect(offered).toContainText('Gamma Manga');
  await list.selectOption({ label: 'All languages' });
  await expect(offered).toHaveCount(3);
});

test('a row with many buttons keeps its text readable and nothing runs off the side', async ({ page }) => {
  await page.goto('/#/extensions');
  const row = page.locator('.rows > li').filter({ has: page.getByRole('button', { name: 'Update to 1.4.2' }) }).first();
  await expect(row).toBeVisible();
  const text = (await row.locator('.main').first().boundingBox())!;
  expect(text.width).toBeGreaterThanOrEqual(125);
  expect(await wide(page)).toBeLessThanOrEqual(0);
});

test('what floats at the foot is clear of the tabs, also at the largest size', async ({ page, isMobile }) => {
  test.skip(!isMobile, 'only a phone has the tabs');
  await page.route('**/api/settings', (route) => (route.request().method() === 'PUT' ? route.fulfill({ status: 500, json: { error: { code: 'internal', message: 'No.' } } }) : route.fallback()));
  await page.goto('/#/settings/library');
  for (const zoom of [1, 1.25]) {
    await page.evaluate((z) => document.documentElement.style.setProperty('--zoom', String(z)), zoom);
    await page.getByRole('switch', { name: 'Expand summaries' }).click();
    const bar = page.locator('.afloat').first();
    await expect(bar).toBeVisible();
    await expect(page.getByRole('switch', { name: 'Expand summaries' })).toHaveAttribute('aria-checked', 'false');
    const foot = await bar.evaluate((e) => e.getBoundingClientRect().bottom);
    const tabs = await page.locator('nav').last().evaluate((e) => e.getBoundingClientRect().top);
    expect(foot).toBeLessThanOrEqual(tabs);
  }
});
