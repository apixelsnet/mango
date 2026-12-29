import { expect, test, type Page } from '@playwright/test';

// Resume on a title's page and in the library, for a title that several scanlation groups upload.
// The server says how reading goes through it (`reading`); the title page goes by that by itself.

const MOCK = 'http://127.0.0.1:8787';

// The service worker would answer before what a test puts in the server's place.
test.use({ serviceWorkers: 'block' });

const upload = (id: number, n: number, group: string, read = false) => ({
  id, name: `Chapter ${n}`, number: n, scanlator: group, dateUpload: 0, fetchedAt: 0, read, lastPageRead: 0, pageCount: null, downloaded: false, bookmark: false, mangaId: 1, volume: null, duplicate: false,
});

/** Title 1, read to chapter 2 from Scans A, which has not uploaded chapter 4. */
async function shared(page: Page, look: string, reading: object | undefined = { opened: 21, group: 'Scans A', way: [[11], [21, 22, 23], [31, 33], [42]] }) {
  await page.request.post(`${MOCK}/__reset`);
  await page.route('**/api/settings', (route) => route.fulfill({ json: { 'tour.done': true, 'tour.zones': true, theme: { design: look } } }));
  const plain = await (await page.request.get(`${MOCK}/api/manga/1`)).json();
  const chapters = [
    upload(42, 4, 'Scans B'),
    upload(31, 3, 'Scans A'),
    upload(33, 3, 'Scans C'),
    upload(23, 2, 'Scans C'),
    upload(22, 2, 'Scans B'),
    upload(21, 2, 'Scans A', true),
    upload(11, 1, 'Scans A', true),
  ];
  await page.route('**/api/manga/1', (route) => route.fulfill({ json: { ...plain, chapters, reading } }));
}

for (const look of ['obi', 'classic']) {
  test.describe(look, () => {
    test('Resume goes on to the next chapter of the group read, and moves on with what is marked', async ({ page }) => {
      await shared(page, look);
      await page.goto('/#/title/1');
      const resume = page.getByRole('link', { name: /^Resume/ });
      await expect(resume).toHaveText(/Ch\. 3/);
      await expect(resume).toHaveAttribute('href', '#/read/31');

      // Another group's upload of chapter 3 is marked read: the chapter is read. Scans A has no
      // chapter 4, so Scans B fills in, and the reader is told whom it fills in for.
      const row = page.locator('li', { hasText: 'Scans C' }).filter({ hasText: 'Chapter 3' });
      await row.getByRole('button', { name: 'More for Chapter 3' }).click();
      await row.getByRole('button', { name: 'Mark read', exact: true }).click();
      await expect(resume).toHaveAttribute('href', '#/read/42?group=Scans+A');
      await page.getByRole('button', { name: 'Undo' }).click();
      await expect(resume).toHaveAttribute('href', '#/read/31');
    });

    test('with everything marked unread, reading starts over', async ({ page }) => {
      await shared(page, look);
      await page.goto('/#/title/1');
      await page.getByRole('button', { name: 'More actions' }).click();
      await page.getByRole('button', { name: 'Mark all unread' }).click();
      await expect(page.getByRole('link', { name: /^Start/ })).toHaveAttribute('href', '#/read/11');
    });

    test('Continue reading tells the reader which group it follows', async ({ page }) => {
      await shared(page, look);
      const going = { mangaId: 1, title: 'Test title 1', cover: null, chapterId: 42, chapterName: 'Chapter 4', group: 'Scans A', page: 0, pageCount: null };
      await page.route('**/api/library', (route) => route.fulfill({ json: { items: [], categories: [], resume: going, open: [] } }));
      await page.goto('/#/');
      const asked = page.waitForRequest((request) => /\/api\/chapters\/42\?/.test(request.url()));
      await page.getByRole('region', { name: 'Continue reading' }).getByRole('link', { name: /^Resume/ }).first().click();
      expect(new URL((await asked).url()).searchParams.get('group')).toBe('Scans A');
    });
  });
}

test('a title kept from before Mango said how reading goes still has its Resume', async ({ page }) => {
  await shared(page, 'obi');
  const old = await (await page.request.get(`${MOCK}/api/manga/1`)).json();
  await page.route('**/api/manga/1', (route) => route.fulfill({ json: { ...old, reading: undefined } }));
  await page.goto('/#/title/1');
  await expect(page.getByRole('link', { name: /^Resume/ })).toHaveAttribute('href', '#/read/3');
});
