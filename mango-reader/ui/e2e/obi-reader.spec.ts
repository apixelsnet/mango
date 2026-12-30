import { expect, test, type Page } from '@playwright/test';

// The reader in Obi, and what moves between the screens: pages that turn, a book that goes along
// to its own page. docs/features/07-themes.md says what each is for. Chapters 21 to 32 of the
// stand-in API are read one after another, six pages each.

const MOCK = 'http://127.0.0.1:8787';

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

async function open(page: Page, mode = 'ltr', chapter = 21) {
  await page.goto(`/#/read/${chapter}`);
  await expect(page.locator('.reader img').first()).toBeVisible();
  await page.keyboard.press('m');
  await page.getByRole('combobox', { name: 'Reading direction' }).selectOption(mode);
  await page.keyboard.press('Escape');
  await expect(page.locator('.bar.bottom')).toHaveCount(0);
}

/** Counts what is laid over the page for a moment: it may be gone before a test can look. */
const watch = (page: Page, mark: string) =>
  page.evaluate((mark) => {
    const held = window as unknown as { seen: number };
    held.seen = 0;
    new MutationObserver((changes) => {
      for (const change of changes) for (const node of change.addedNodes) if (node instanceof HTMLElement && node.hasAttribute(mark)) held.seen++;
    }).observe(document.body, { childList: true, subtree: true });
  }, mark);
const seen = (page: Page) => page.evaluate(() => (window as unknown as { seen: number }).seen);

for (const mode of ['ltr', 'rtl', 'vertical']) {
  test(`a page turns as paper does, and the next one is there at once (${mode})`, async ({ page }) => {
    await open(page, mode);
    await watch(page, 'data-turning');
    const [on, back] = mode === 'rtl' ? ['ArrowLeft', 'ArrowRight'] : ['ArrowRight', 'ArrowLeft'];
    await page.keyboard.press(on);
    await expect(page.getByRole('img', { name: 'Page 2 of 6' })).toBeVisible();
    expect(await seen(page)).toBe(1);
    await expect(page.locator('[data-turning]')).toHaveCount(0);
    await page.waitForTimeout(250);
    await page.keyboard.press(back);
    await expect(page.getByRole('img', { name: 'Page 1 of 6' })).toBeVisible();
    expect(await seen(page)).toBe(2);
    await expect(page.locator('[data-turning]')).toHaveCount(0);
  });
}

test('pages leafed through quickly change at once and end on the right one', async ({ page }) => {
  await open(page);
  await watch(page, 'data-turning');
  for (let k = 0; k < 4; k++) await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('img', { name: 'Page 5 of 6' })).toBeVisible();
  expect(await seen(page)).toBeLessThanOrEqual(2);
  await expect(page.locator('[data-turning]')).toHaveCount(0);
});

test('pages do not turn when that is switched off, nor when less motion is asked for', async ({ page }) => {
  await open(page);
  await page.keyboard.press('s');
  const sheet = page.getByRole('dialog', { name: 'Reader settings' });
  await sheet.getByRole('switch', { name: 'Turn pages like paper' }).click();
  await page.keyboard.press('Escape');
  await expect(sheet).toHaveCount(0);
  await watch(page, 'data-turning');
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('img', { name: 'Page 2 of 6' })).toBeVisible();
  expect(await seen(page)).toBe(0);

  await page.request.post(`${MOCK}/__reset`);
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.reload();
  await expect(page.locator('.reader img').first()).toBeVisible();
  await watch(page, 'data-turning');
  await page.keyboard.press('End');
  await expect(page.getByRole('img', { name: 'Page 6 of 6' })).toBeVisible();
  expect(await seen(page)).toBe(0);
});

test('a chapter is its pages side by side, and the slider over them works as before', async ({ page }) => {
  await open(page);
  await page.keyboard.press('m');
  const slider = page.getByRole('slider', { name: 'Page' });
  const read = page.locator('.pages .read');
  const all = await page.locator('.pages i').count();
  expect(await read.count()).toBeLessThan(all / 2);
  await expect(async () => {
    const [over, under] = [await slider.boundingBox(), await page.locator('.pages').boundingBox()];
    expect(over!.x).toBeLessThanOrEqual(under!.x);
    expect(over!.x + over!.width).toBeGreaterThanOrEqual(under!.x + under!.width - 1);
    expect(over!.height).toBeGreaterThanOrEqual(44);
  }).toPass();
  await slider.fill('5');
  await expect(slider).toHaveAttribute('aria-valuetext', 'Page 6 of 6');
  await expect(read).toHaveCount(all);
  await expect(page.locator('.count')).toHaveText('6 / 6');
});

test('a key pressed while the bars slide away is for the pages, not for the slider in them', async ({ page }) => {
  await open(page);
  for (let k = 0; k < 3; k++) {
    await page.keyboard.press('m');
    await page.getByRole('slider', { name: 'Page' }).focus();
    await page.keyboard.press('Escape');
    await page.keyboard.press('n');
    await expect(page).toHaveURL(new RegExp(`#/read/${22 + k}`));
    await expect(page.locator('.bar.bottom')).toHaveCount(0);
  }
  await page.keyboard.press('s');
  await expect(page.getByRole('dialog', { name: 'Reader settings' })).toBeVisible();
  await page.keyboard.press('Escape');
  await page.keyboard.press('p');
  await expect(page).toHaveURL(/#\/read\/23/);
});

test('a saved page wears a ribbon', async ({ page }) => {
  await open(page);
  await expect(page.locator('.ribbon')).toHaveCount(0);
  await page.keyboard.press('b');
  await expect(page.locator('.ribbon')).toHaveCount(1);
  await page.keyboard.press('ArrowRight');
  await expect(page.locator('.ribbon')).toHaveCount(0);
  await page.keyboard.press('ArrowLeft');
  await expect(page.locator('.ribbon')).toHaveCount(1);
  await page.keyboard.press('b');
  await expect(page.locator('.ribbon')).toHaveCount(0);
});

test('the chapter that begins is named on the band, and the band leaves again', async ({ page }) => {
  await open(page);
  await page.keyboard.press('End');
  await expect(page.getByRole('img', { name: 'Page 6 of 6' })).toBeVisible();
  await page.waitForTimeout(250);
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('status').filter({ hasText: 'Chapter 2' })).toHaveClass(/arrives/);
  await expect(page.locator('.arrives')).toHaveCount(0);
});

test('the bars leave the title its room, and every tool is there at each size', async ({ page, isMobile }) => {
  // A manga: a long strip has no tap zones to show.
  await open(page, 'rtl', 5);
  await page.keyboard.press('m');
  const title = await page.locator('.bar.top .what').boundingBox();
  const width = page.viewportSize()!.width;
  expect(title!.width).toBeGreaterThan(width * (isMobile ? 0.6 : 0.5));
  for (const name of [/^Save page 1/, 'Show the tap zones', 'Reader settings', 'Hide the controls']) await expect(page.getByRole('button', { name })).toBeVisible();
  for (const bar of ['.bar.top', '.bar.bottom']) expect(await page.locator(bar).evaluate((node) => node.scrollWidth - node.clientWidth)).toBeLessThanOrEqual(0);
});

test('lists in the settings sheet have their arrow', async ({ page }) => {
  await open(page);
  await page.keyboard.press('s');
  const lists = page.getByRole('dialog', { name: 'Reader settings' }).locator('select.btn');
  await expect(lists.first()).toBeVisible();
  for (const list of await lists.all()) expect(await list.evaluate((node) => getComputedStyle(node).backgroundImage)).toContain('gradient');
});

test('a main button in a box is ink, with its text in paper', async ({ page }) => {
  await page.goto('/#/migrate/many?ids=1,2');
  const main = page.locator('.panel .btn.spot, .panel .btn.ink').first();
  await expect(main).toBeVisible();
  const [ground, ink] = await main.evaluate((node) => {
    const probe = document.createElement('i');
    probe.style.color = 'var(--ink)';
    document.body.append(probe);
    return [getComputedStyle(node).backgroundColor, getComputedStyle(probe).color];
  });
  expect(ground).toBe(ink);
});

test('in Classic the reader is as it was: no pages that turn, no switch for it', async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem('mango.theme', JSON.stringify({ design: 'classic' })));
  await page.route('**/api/settings', async (route) => {
    if (route.request().method() !== 'GET') return route.fallback();
    const settings = await (await route.fetch()).json();
    await route.fulfill({ json: { ...settings, theme: { ...settings.theme, design: 'classic' } } });
  });
  await open(page);
  expect(await page.evaluate(() => document.documentElement.dataset.design)).toBe('classic');
  await watch(page, 'data-turning');
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('img', { name: 'Page 2 of 6' })).toBeVisible();
  expect(await seen(page)).toBe(0);
  await page.keyboard.press('m');
  await expect(page.locator('.pages')).toHaveCount(0);
  await page.keyboard.press('Escape');
  await page.keyboard.press('s');
  await expect(page.getByRole('switch', { name: 'Crop borders' })).toBeVisible();
  await expect(page.getByRole('switch', { name: 'Turn pages like paper' })).toHaveCount(0);
});

test('a book taken from the shelf goes along to its own page', async ({ page }) => {
  await page.goto('/#/');
  const book = page.locator('.title-card a.face').first();
  await expect(book).toBeVisible();
  await watch(page, 'data-carried');
  await book.click();
  await expect(page.locator('.opening .art .cover')).toBeVisible();
  expect(await seen(page)).toBe(1);
  await expect(page.locator('[data-carried]')).toHaveCount(0);
  await expect(page.locator('.opening .art .cover')).toHaveCSS('opacity', '1');
});

test.describe('with no service worker, which would answer first', () => {
  test.use({ serviceWorkers: 'block' });

  test('a book whose page does not come is let go of, and nothing is left on the screen', async ({ page }) => {
    await page.route(/\/api\/manga\/\d+$/, (route) => route.fulfill({ status: 500, json: { error: 'No' } }));
    await page.goto('/#/');
    await page.locator('.title-card a.face').first().click();
    await expect(page.getByRole('button', { name: 'Try again' })).toBeVisible();
    await expect(page.locator('[data-carried]')).toHaveCount(0, { timeout: 5000 });
  });
});

test('a field that a button brings up has the cursor in it', async ({ page, isMobile }) => {
  await page.goto('/#/browse');
  const folder = page.getByRole('button', { name: /^Put .* in a folder$/ }).first();
  // It showed three lines once, and was taken for a handle to drag the source by.
  await expect(folder.locator('svg')).toHaveAttribute('data-icon', 'folder');
  await folder.click();
  await expect(page.getByPlaceholder('Folder, or empty for none')).toBeFocused();
  if (!isMobile) return;
  await page.goto('/#/');
  await page.getByRole('button', { name: 'Search the library' }).click();
  await expect(page.getByPlaceholder('Search the library')).toBeFocused();
});
