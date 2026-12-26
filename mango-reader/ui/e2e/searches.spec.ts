import { expect, test, type Page } from '@playwright/test';

// The answers are made up here, which a service worker would pass by.
test.use({ serviceWorkers: 'block' });

const MOCK = 'http://127.0.0.1:8787';

const FILTERS = [
  { type: 'select', name: 'Order', values: ['Newest', 'Oldest'], state: 0 },
  { type: 'group', name: 'Genres', filters: [{ type: 'checkbox', name: 'Romance', state: false }, { type: 'tristate', name: 'Horror', state: 0 }] },
];

/** A source with filters; gives the searches it was asked. */
async function source(page: Page) {
  const asked: { q: string | null; filters: string | null }[] = [];
  const kept: Record<string, unknown> = { 'tour.zones': true, 'tour.done': true };
  await page.route('**/api/settings', async (route) => {
    if (route.request().method() === 'PUT') Object.assign(kept, route.request().postDataJSON());
    await route.fulfill({ json: kept });
  });
  await page.route('**/api/sources/5/**', (route) => {
    const url = new URL(route.request().url());
    if (url.pathname.endsWith('/filters')) return route.fulfill({ json: { filters: FILTERS } });
    if (url.pathname.endsWith('/search')) asked.push({ q: url.searchParams.get('q'), filters: url.searchParams.get('filters') });
    return route.fulfill({ json: { items: [], hasNextPage: false } });
  });
  return asked;
}

test('a search is kept under a name and opens again with its filters', async ({ page }) => {
  const asked = await source(page);
  await page.goto('/#/source/5');
  await expect(page.getByRole('button', { name: 'Save this search' })).toHaveCount(0);

  await page.getByRole('button', { name: 'Filter' }).click();
  await page.getByText('Genres').click();
  await page.getByRole('button', { name: 'Romance' }).click();
  await page.getByRole('button', { name: 'Horror' }).click();
  await page.getByRole('searchbox').fill('love');
  await page.locator('form.filters').getByRole('button', { name: 'Search' }).click();
  await page.getByRole('button', { name: 'Save this search' }).click();
  await page.getByPlaceholder('Name, e.g. Finished romance').fill('Sweet');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  const saved = page.getByRole('group', { name: 'Saved searches' });
  await expect(saved.getByRole('button', { name: 'Sweet', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('button', { name: 'Save this search' })).toHaveCount(0);

  // Opened anew, one tap asks the same, and the filters show what it is narrowed by.
  await page.reload();
  await saved.getByRole('button', { name: 'Sweet', exact: true }).click();
  await expect.poll(() => asked.length).toBe(2);
  expect(asked[1]).toEqual(asked[0]);
  expect(asked[0].q).toBe('love');
  await page.getByRole('button', { name: 'Filter on' }).click();
  await page.getByText('Genres').click();
  await expect(page.getByRole('button', { name: 'Romance' })).toHaveAttribute('aria-pressed', 'true');

  await saved.getByRole('button', { name: 'Forget the saved search Sweet' }).click();
  await expect(saved.getByRole('button', { name: 'Sweet', exact: true })).toHaveCount(0);
});

test('a note and a rating are kept on a title', async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
  await page.goto('/#/title/1');
  await page.getByLabel('My rating').selectOption('8');
  await page.getByRole('button', { name: 'Write a note' }).click();
  await page.getByLabel('My note, seen only in this account').fill('Lent by a friend.\nVolume 3 is the best.');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.locator('.my-note')).toContainText('Lent by a friend.');
  // The note shows at once, before it has been sent.
  const sent = async () => ((await (await page.request.get(`${MOCK}/__writes`)).json()) as { path: string; body: unknown }[]).filter((w) => w.path === '/api/manga/1/note').map((w) => w.body);
  await expect.poll(sent).toEqual([
    { note: '', rating: 8 },
    { note: 'Lent by a friend.\nVolume 3 is the best.', rating: 8 },
  ]);
});
