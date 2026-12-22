import { expect, test } from '@playwright/test';

// The answers are made up here, which a service worker would pass by.
test.use({ serviceWorkers: 'block' });

const tracker = { id: 2, name: 'AniList', login: 'token', signedIn: true, userName: 'Ann', statuses: [], scoreScale: 10, scoreStep: 0.5 };
const match = (mediaId: number, title: string, more = {}) => ({ mediaId, title, names: [], summary: '', kind: 'manga', year: 2019, totalChapters: 12, url: `https://example.org/${mediaId}`, ...more });

test('the library is looked for on a tracker, and only what is confirmed is linked', async ({ page }) => {
  const wanted = [
    { id: 1, title: 'Alpha Hunter', cover: null, author: null },
    { id: 2, title: 'Beta', cover: null, author: null },
    { id: 3, title: 'Gamma: A Very Long Name', cover: null, author: null },
  ];
  const asked: string[] = [];
  const linked: [string, number][] = [];
  await page.route('**/api/trackers', (route) => route.fulfill({ json: { trackers: [tracker] } }));
  await page.route('**/api/trackers/2/unlinked', (route) => route.fulfill({ json: { titles: wanted } }));
  await page.route('**/api/trackers/2/search?*', (route) => {
    const q = new URL(route.request().url()).searchParams.get('q')!;
    asked.push(q);
    const results: Record<string, unknown[]> = {
      // The novel of the same name is not the one, and the comic goes by another main name.
      'Alpha Hunter': [match(10, 'Alpha Hunter', { kind: 'novel' }), match(11, 'Arufa', { names: ['ALPHA HUNTER!'] })],
      // A short name that is only another title's nickname.
      Beta: [match(20, 'Beta Two', { names: ['Beta'] })],
      Gamma: [match(30, 'Gamma')],
    };
    return route.fulfill({ json: { results: results[q] ?? [] } });
  });
  await page.route('**/api/manga/*/tracks/2', (route) => {
    linked.push([new URL(route.request().url()).pathname.split('/')[3], route.request().postDataJSON().mediaId]);
    return route.fulfill({ json: {} });
  });
  await page.goto('/#/link/2');
  await page.getByRole('button', { name: 'Find 3 titles' }).click();

  await expect(page.getByLabel('Alpha Hunter on AniList')).toHaveValue('11');
  await expect(page.getByRole('button', { name: 'Link Alpha Hunter' })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('button', { name: 'Link Beta' })).toHaveAttribute('aria-pressed', 'false');
  await expect(page.getByLabel('Gamma: A Very Long Name on AniList')).toHaveValue('30', { timeout: 15_000 });
  expect(asked).toEqual(['Alpha Hunter', 'Beta', 'Gamma: A Very Long Name', 'Gamma']);
  expect(linked).toEqual([]);

  await page.getByRole('button', { name: 'Link 1 title' }).click();
  await expect(page.getByText('Linked to Arufa.')).toBeVisible();
  expect(linked).toEqual([['1', 11]]);
});

test('more like this comes from the library and from the source by its own filters', async ({ page }) => {
  const title = { id: 1, sourceId: '5', sourceName: 'Source', title: 'Alpha', author: 'Ann Lee', artist: null, genres: ['Action', 'Cooking', 'Adaptation'] };
  await page.route('**/api/manga/1', async (route) => {
    const answer = await route.fetch();
    return route.fulfill({ json: { ...(await answer.json()), ...title } });
  });
  await page.route('**/api/library', async (route) => {
    const answer = await (await route.fetch()).json();
    const [a, b, c] = answer.items;
    // The second shares both genres; the third only the common one, and a word that is no genre.
    return route.fulfill({ json: { ...answer, items: [a, { ...b, title: 'Kitchen War', genre: 'Action, Cooking' }, { ...c, title: 'Just Action', genre: 'Action, Adaptation' }] } });
  });
  const asked: string[] = [];
  await page.route('**/api/sources/5/**', (route) => {
    const url = new URL(route.request().url());
    if (url.pathname.endsWith('/filters'))
      return route.fulfill({
        json: {
          filters: [
            { type: 'text', name: 'Author', state: '' },
            { type: 'group', name: 'Genres', filters: [{ type: 'tristate', name: 'Action', state: 0 }, { type: 'tristate', name: 'Cooking', state: 0 }] },
          ],
        },
      });
    const filters = url.searchParams.get('filters')!;
    asked.push(filters);
    const names = filters.includes('Ann Lee') ? ['Alpha', 'Omega'] : ['Omega', 'Sigma', 'Tau'];
    const items = names.map((name) => ({ id: 100 + name.charCodeAt(0), sourceId: '5', title: name, cover: null, inLibrary: false }));
    return route.fulfill({ json: { items, hasNextPage: false } });
  });
  await page.goto('/#/title/1');
  await page.getByRole('button', { name: 'More like this' }).click();
  const similar = page.getByRole('region', { name: 'More like this' });
  await expect(similar.getByRole('heading', { name: 'Cooking, Action' })).toBeVisible();
  await expect(similar.getByRole('heading', { name: 'By Ann Lee' })).toBeVisible();
  await expect(similar.locator('a[href*="title/"]').filter({ hasText: 'Kitchen War' })).toHaveCount(1);
  await expect(similar.getByText('Just Action')).toHaveCount(0);
  // Not the title itself, and nothing twice.
  await expect(similar.getByText('Alpha', { exact: true })).toHaveCount(0);
  await expect(similar.locator('a[href*="title/"]').filter({ hasText: 'Omega' })).toHaveCount(1);
  expect(JSON.parse(asked[0])).toEqual([{ position: 0, state: 'Ann Lee' }]);
  expect(JSON.parse(asked[1])).toEqual([{ position: 1, state: [{ position: 1, state: 1 }, { position: 0, state: 1 }] }]);
});
