import { expect, test } from '@playwright/test';

test('a source is moved to a new folder, another to the same one, and out again', async ({ page }) => {
  const sent: unknown[] = [];
  await page.route('**/api/sources/*', (route) => {
    sent.push(route.request().postDataJSON());
    return route.fulfill({ json: { ok: true } });
  });
  await page.goto('/#/browse');
  const button = (name: string) => page.getByRole('button', { name: `Move ${name} to a folder` });
  const dialog = page.getByRole('dialog', { name: 'Move to folder' });

  await button('Alpha Scans').click();
  await expect(dialog).toContainText('Alpha Scans');
  await expect(dialog.getByRole('button', { name: 'Create' })).toBeDisabled();
  await dialog.getByLabel('New folder').fill('  Weekend ');
  await dialog.getByLabel('New folder').press('Enter');
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Weekend' })).toBeVisible();
  // The row stands elsewhere now, and the keyboard is still on it.
  await expect(button('Alpha Scans')).toBeFocused();

  await button('Beta Comics').click();
  await dialog.getByRole('button', { name: 'Weekend 1 source' }).click();
  await expect(page.getByText('in Weekend')).toHaveCount(2);

  // The same name in other letters is the same folder, and the one it is in is no change.
  await button('Alpha Scans').click();
  await expect(dialog.getByRole('button', { name: 'Weekend 2 sources' })).toHaveAttribute('aria-pressed', 'true');
  await dialog.getByLabel('New folder').fill('weekend');
  await dialog.getByRole('button', { name: 'Create' }).click();
  await expect(dialog).toHaveCount(0);

  await button('Alpha Scans').click();
  await dialog.getByRole('button', { name: 'Remove from folder' }).click();
  await expect(page.getByText('in Weekend')).toHaveCount(1);
  expect(sent).toEqual([{ folder: 'Weekend' }, { folder: 'Weekend' }, { folder: '' }]);
});

test('closed with Escape, its button or a press beside it, a source stays where it was', async ({ page, isMobile }) => {
  let sent = 0;
  await page.route('**/api/sources/*', (route) => (sent++, route.fulfill({ json: { ok: true } })));
  await page.goto('/#/browse');
  const open = page.getByRole('button', { name: 'Move Alpha Scans to a folder' });
  const dialog = page.getByRole('dialog', { name: 'Move to folder' });
  for (const close of [
    () => page.keyboard.press('Escape'),
    () => dialog.getByRole('button', { name: 'Close' }).click(),
    () => page.mouse.click(10, 10),
  ]) {
    await open.click();
    await dialog.getByLabel('New folder').fill('Weekend');
    await close();
    await expect(dialog).toHaveCount(0);
    await expect(open).toBeFocused();
  }
  expect(sent).toBe(0);
  // On a phone it lies on the bottom edge, as wide as the screen.
  await open.click();
  await expect(dialog).toBeVisible();
  await page.waitForTimeout(250);
  const box = (await dialog.boundingBox())!;
  const view = page.viewportSize()!;
  if (isMobile) expect(Math.round(box.y + box.height)).toBe(view.height);
  else expect(box.width).toBeLessThan(440);
});

/** Six sources: two pinned, one of them in a folder with a third, one hidden in it, one in a folder in another language. */
const SOURCES = [
  { id: '1', name: 'Pinned one', lang: 'en', pinned: true, hidden: false, folder: null },
  { id: '2', name: 'Pinned and filed', lang: 'en', pinned: true, hidden: false, folder: 'Weekend & more' },
  { id: '3', name: 'Filed', lang: 'en', pinned: false, hidden: false, folder: 'Weekend & more' },
  { id: '4', name: 'Hidden and filed', lang: 'en', pinned: false, hidden: true, folder: 'Weekend & more' },
  { id: '5', name: 'Of another language', lang: 'fr', pinned: false, hidden: false, folder: 'French' },
  { id: '6', name: 'Plain', lang: 'en', pinned: false, hidden: false, folder: null },
].map((s) => ({ pkg: s.id, baseUrl: null, supportsLatest: true, ...s }));

test('folders stand between the pinned sources and the others', async ({ page }) => {
  await page.route('**/api/sources', (route) => route.fulfill({ json: { sources: SOURCES } }));
  await page.goto('/#/browse');
  await expect(page.getByRole('heading', { level: 2 })).toHaveText(['Pinned', 'Weekend & more', 'Sources']);
});

test.describe('what a search asks', () => {
  // The answers are made up here, which a service worker would pass by.
  test.use({ serviceWorkers: 'block' });
  const asked: string[] = [];

  test.beforeEach(async ({ page }) => {
    asked.length = 0;
    await page.route('**/api/sources', (route) => route.fulfill({ json: { sources: SOURCES } }));
    await page.route('**/api/sources/*/search?*', (route) => {
      asked.push(new URL(route.request().url()).pathname.split('/')[3]);
      return route.fulfill({ json: { items: [], hasNextPage: false } });
    });
  });

  test('is all sources, the pinned ones or a folder, picked on Browse', async ({ page }) => {
    await page.goto('/#/browse');
    const pick = page.getByRole('group', { name: 'Sources to search' });
    const list = page.getByRole('dialog', { name: 'Search in folder' });
    await expect(pick.getByRole('button')).toHaveText(['All', 'Pinned', 'Folder']);
    await expect(pick.getByRole('button', { name: 'All' })).toHaveAttribute('aria-pressed', 'true');
    await expect(page.getByRole('searchbox', { name: 'Search all sources' })).toBeVisible();

    await pick.getByRole('button', { name: 'Choose a folder' }).click();
    // A folder with nothing to show in the languages picked is not offered.
    await expect(list.getByRole('listitem')).toHaveCount(1);
    await list.getByRole('button', { name: 'Weekend & more 2 sources' }).click();
    await page.getByRole('searchbox', { name: 'Search in Weekend & more' }).fill('naruto');
    await page.keyboard.press('Enter');
    await expect(page.getByText('“naruto” in Weekend & more')).toBeVisible();
    await expect.poll(() => asked.sort()).toEqual(['2', '3']);

    // Another set, and other words in it, from the results.
    await pick.getByRole('button', { name: 'All' }).click();
    await expect(page.getByText('“naruto” in all sources in your languages')).toBeVisible();
    await expect.poll(() => asked.splice(2).sort()).toEqual(['1', '2', '3', '6']);
    // Words typed and not asked yet go along.
    await page.getByRole('searchbox').fill('bleach');
    await pick.getByRole('button', { name: 'Pinned' }).click();
    await expect(page.getByText('“bleach” in your pinned sources')).toBeVisible();
    await page.getByRole('searchbox').fill('one piece');
    await page.keyboard.press('Enter');
    await expect(page.getByText('“one piece” in your pinned sources')).toBeVisible();

    // Browse still has what was picked there.
    await page.getByRole('link', { name: 'Browse' }).first().click();
    await expect(pick.getByRole('button', { name: 'Folder: Weekend & more' })).toHaveAttribute('aria-pressed', 'true');
  });

  test('is the same choice for a title that moves, and all sources when a folder is gone', async ({ page }) => {
    await page.goto('/#/search?q=naruto&for=1&in=folder%3AGone');
    await expect(page.getByText('“naruto” in all sources in your languages')).toBeVisible();
    await expect.poll(() => asked.sort()).toEqual(['1', '2', '3', '6']);
    await page.getByRole('group', { name: 'Sources to search' }).getByRole('button', { name: 'Pinned' }).click();
    await expect(page.getByRole('heading', { name: 'Move' })).toBeVisible();
    await expect(page.getByText('“naruto” in your pinned sources')).toBeVisible();
    expect(new URLSearchParams(page.url().split('?')[1]).get('for')).toBe('1');
  });

  test('is found in the list by its name when there are many folders', async ({ page }) => {
    const many = Array.from({ length: 14 }, (_, i) => ({ ...SOURCES[5], id: `${i + 10}`, name: `Source ${i + 1}`, folder: `Folder ${i + 1}` }));
    many.push({ ...SOURCES[5], id: '40', name: 'Source 15', folder: 'Series to read when there is nothing new anywhere' });
    await page.route('**/api/sources', (route) => route.fulfill({ json: { sources: [SOURCES[0], ...many] } }));
    await page.goto('/#/browse');
    const pick = page.getByRole('group', { name: 'Sources to search' });
    await expect(pick.getByRole('button')).toHaveText(['All', 'Pinned', 'Folder']);
    const line = (await pick.boundingBox())!;
    expect(line.height).toBeLessThan(60);

    await pick.getByRole('button', { name: 'Choose a folder' }).click();
    const list = page.getByRole('dialog', { name: 'Search in folder' });
    await expect(list.getByRole('listitem')).toHaveCount(15);
    // The window keeps its size while a name is typed.
    const tall = (await list.boundingBox())!.height;
    await list.getByRole('searchbox', { name: 'Find a folder' }).fill('nowhere');
    await expect(list).toContainText('No folder with that name.');
    expect(Math.abs((await list.boundingBox())!.height - tall)).toBeLessThan(2);
    await list.getByRole('searchbox').fill('folder 12');
    await expect(list.getByRole('listitem')).toHaveCount(1);
    await page.keyboard.press('Enter');
    await expect(list).toHaveCount(0);

    await expect(pick.getByRole('button', { name: 'Folder: Folder 12' })).toHaveAttribute('aria-pressed', 'true');
    await page.getByRole('searchbox', { name: 'Search in Folder 12' }).fill('naruto');
    await page.keyboard.press('Enter');
    await expect(page.getByText('“naruto” in Folder 12')).toBeVisible();
    await expect.poll(() => asked).toEqual(['21']);
    await expect(pick.getByRole('button')).toHaveText(['All', 'Pinned', 'Folder 12']);
    // A long name does not take a second line.
    await pick.getByRole('button', { name: 'Folder: Folder 12' }).click();
    await list.getByRole('button', { name: /^Series to read/ }).click();
    await expect(page.getByText(/^“naruto” in Series to read/)).toBeVisible();
    expect((await pick.boundingBox())!.height).toBeLessThan(60);
    // Nor in Classic, whose buttons have frames.
    await page.evaluate(() => (document.documentElement.dataset.design = 'classic'));
    expect((await pick.boundingBox())!.height).toBeLessThan(60);
    await page.evaluate(() => (document.documentElement.dataset.design = 'obi'));
    // Moving a source has the same list.
    await page.goto('/#/browse');
    await page.getByRole('button', { name: 'Move Source 3 to a folder' }).click();
    await expect(page.getByRole('dialog', { name: 'Move to folder' }).getByRole('button', { name: 'Folder 3 1 source' })).toBeInViewport();
    await expect(page.getByRole('dialog').getByRole('button', { name: 'Remove from folder' })).toBeInViewport();
  });

  test('is not asked about when there is nothing to choose from', async ({ page }) => {
    await page.route('**/api/sources', (route) => route.fulfill({ json: { sources: [SOURCES[5]] } }));
    await page.goto('/#/browse');
    await expect(page.getByRole('searchbox', { name: 'Search all sources' })).toBeVisible();
    await expect(page.getByRole('group', { name: 'Sources to search' })).toHaveCount(0);
  });
});
