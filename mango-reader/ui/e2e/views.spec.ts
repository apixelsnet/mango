import { expect, test, type Page } from '@playwright/test';

// The library's "Updated this week" filter, and views kept under a name: they open with their
// filters, order and search, show which one is open, and can be forgotten.

const MOCK = 'http://127.0.0.1:8787';
const DAY = 86_400;

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
  const now = Math.floor(Date.now() / 1000);
  const title = (id: number, name: string, latestAt: number, unread: number) => ({
    id,
    title: name,
    cover: null,
    sourceName: 'Mock source',
    author: null,
    artist: null,
    genre: null,
    status: 1,
    addedAt: now - 100 * DAY,
    total: 10,
    unread,
    downloaded: 0,
    lastReadAt: 0,
    latestAt,
    categories: [],
  });
  await page.route('**/api/library', (route) =>
    route.fulfill({
      json: {
        items: [title(1, 'Fresh one', now - DAY, 3), title(2, 'Old one', now - 30 * DAY, 0), title(3, 'Also fresh', now - 2 * DAY, 0)],
        categories: [],
        resume: null,
      },
    }),
  );
});

const openFilters = async (page: Page) => {
  const button = page.getByRole('button', { name: /^Filter/ });
  if ((await button.getAttribute('aria-expanded')) !== 'true') await button.click();
};

test('"Updated this week" shows only titles with a chapter out in the last seven days', async ({ page }) => {
  await page.goto('/#/');
  await expect(page.getByText('Old one')).toBeVisible();
  await openFilters(page);
  await page.getByRole('button', { name: 'Updated this week' }).click();
  await expect(page.getByText('Old one')).toHaveCount(0);
  await expect(page.getByText('Fresh one')).toBeVisible();
  await expect(page.getByText('Also fresh')).toBeVisible();
  await expect(page.getByRole('button', { name: /^Filter.* on$/ })).toBeVisible();
});

test('a view saved under a name opens again with its filters, and can be forgotten', async ({ page }) => {
  await page.goto('/#/');
  await openFilters(page);
  await page.getByRole('button', { name: 'Updated this week' }).click();
  await page.getByRole('button', { name: 'Unread', exact: true }).click();
  await page.getByRole('button', { name: 'Save this view' }).click();
  await page.getByRole('textbox', { name: 'Name for this view' }).fill('Fresh and unread');
  await page.getByRole('button', { name: 'Save', exact: true }).click();

  const views = page.getByRole('group', { name: 'Saved views' });
  const chip = views.getByRole('button', { name: 'Fresh and unread', exact: true });
  await expect(chip).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByText('Fresh one')).toBeVisible();
  await expect(page.getByText('Also fresh')).toHaveCount(0);

  // Leaving the view: the chip lets go of its mark; opening it puts every filter back.
  await page.getByRole('button', { name: 'Updated this week' }).click();
  await page.getByRole('button', { name: 'Unread', exact: true }).click();
  await expect(chip).toHaveAttribute('aria-pressed', 'false');
  await expect(page.getByText('Old one')).toBeVisible();
  await chip.click();
  await expect(chip).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByText('Old one')).toHaveCount(0);
  await expect(page.getByText('Also fresh')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Updated this week' })).toHaveAttribute('aria-pressed', 'true');

  // It is kept with the account's settings.
  const writes = await (await page.request.get(`${MOCK}/__writes`)).json();
  const kept = writes.filter((w: { path: string; body: Record<string, unknown> }) => w.path === '/api/settings' && 'library.saved' in w.body).pop();
  expect(kept.body['library.saved']).toEqual([
    { name: 'Fresh and unread', view: expect.objectContaining({ unread: true, recent: true }), text: '', category: null },
  ]);

  await views.getByRole('button', { name: 'Forget the saved view Fresh and unread' }).click();
  await expect(page.getByRole('group', { name: 'Saved views' })).toHaveCount(0);
});

test('a view needs a name, and naming can be called off', async ({ page }) => {
  await page.goto('/#/');
  await openFilters(page);
  await page.getByRole('button', { name: 'Save this view' }).click();
  await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeDisabled();
  await page.getByRole('button', { name: 'Don’t save' }).click();
  await expect(page.getByRole('button', { name: 'Save this view' })).toBeVisible();
  await expect(page.getByRole('group', { name: 'Saved views' })).toHaveCount(0);
});
