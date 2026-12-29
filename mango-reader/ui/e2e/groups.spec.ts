import { expect, test, type Locator, type Page } from '@playwright/test';

// The Scanlation groups panel of a title, and a list that shows one upload per chapter.

const MOCK = 'http://127.0.0.1:8787';

// The service worker would answer before what a test puts in the server's place.
test.use({ serviceWorkers: 'block' });

const upload = (id: number, n: number, group: string, more: object = {}) => ({
  id, name: `Chapter ${n}`, number: n, scanlator: group, dateUpload: 0, fetchedAt: 0, read: false, lastPageRead: 0, pageCount: null, downloaded: false, bookmark: false, mangaId: 1, volume: null, duplicate: false, ...more,
});

/** Title 1 by four groups, Scans B being read, and what the page sends about it. */
async function shared(page: Page, look: string) {
  await page.request.post(`${MOCK}/__reset`);
  await page.route('**/api/settings', (route) => route.fulfill({ json: { 'tour.done': true, 'tour.zones': true, theme: { design: look } } }));
  const plain = await (await page.request.get(`${MOCK}/api/manga/1`)).json();
  const chapters = [
    upload(31, 3, 'Scans A', { duplicate: true }),
    upload(32, 3, 'Scans B'),
    upload(33, 3, 'Scans C', { duplicate: true }),
    upload(21, 2, 'Scans A'),
    upload(23, 2, 'Scans C', { duplicate: true }),
    upload(14, 1, 'Scans D', { duplicate: true, read: true }),
    upload(11, 1, 'Scans A', { duplicate: true }),
    upload(12, 1, 'Scans B', { read: true }),
  ];
  const reading = { opened: 12, group: 'Scans B', way: [[12, 11, 14], [21, 23], [32, 31, 33]] };
  const title = { ...plain, chapters, reading, dedupe: true };
  const sent: { path: string; body: any }[] = [];
  await page.route(/\/api\/manga\/1(\/scanlators|\/chapters)?$/, (route) => {
    if (route.request().method() === 'PUT') sent.push({ path: new URL(route.request().url()).pathname, body: route.request().postDataJSON() });
    return route.fulfill({ json: title });
  });
  await page.goto('/#/title/1');
  return sent;
}

async function openPanel(page: Page) {
  await page.getByRole('button', { name: 'More actions' }).click();
  await page.getByRole('button', { name: 'Scanlation groups' }).click();
  const list = page.getByRole('list', { name: 'Scanlation groups, in order' });
  // Clear of what stands along the foot of a phone.
  await list.evaluate((all) => all.scrollIntoView({ block: 'center' }));
  return list;
}

const middle = async (it: Locator) => {
  const box = (await it.boundingBox())!;
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
};

const START = ['1. Scans B', '2. Scans A', '3. Scans C', '4. Scans D'];

for (const look of ['obi', 'classic']) {
  test.describe(look, () => {
    test('a mouse drags a group to its place, and Save keeps the order', async ({ page }) => {
      const sent = await shared(page, look);
      const list = await openPanel(page);
      const rows = list.getByRole('listitem');
      await expect(rows).toHaveText(START);
      // One under the other, on any screen.
      expect(new Set(await rows.evaluateAll((all) => all.map((row) => Math.round(row.getBoundingClientRect().left)))).size).toBe(1);

      const [from, onto] = [await middle(page.getByRole('button', { name: 'Move Scans C' })), await middle(rows.first())];
      await page.mouse.move(from.x, from.y);
      await page.mouse.down();
      await page.mouse.move(from.x, (from.y + onto.y) / 2, { steps: 4 });
      await page.mouse.move(from.x, onto.y - 4, { steps: 4 });
      await expect(rows, 'the numbers tell where it would land').toHaveText(['2. Scans B', '3. Scans A', '1. Scans C', '4. Scans D']);
      await page.mouse.up();
      await expect(rows).toHaveText(['1. Scans C', '2. Scans B', '3. Scans A', '4. Scans D']);
      await expect(page.getByRole('button', { name: 'Move Scans C up' }), 'the end of a drag is not a press').toHaveCount(0);

      // Escape puts a row back.
      const again = await middle(rows.nth(3));
      await page.mouse.move(again.x, again.y);
      await page.mouse.down();
      await page.mouse.move(again.x, again.y - 90, { steps: 5 });
      await page.keyboard.press('Escape');
      await page.mouse.up();
      await expect(rows).toHaveText(['1. Scans C', '2. Scans B', '3. Scans A', '4. Scans D']);

      await page.getByRole('button', { name: 'Save', exact: true }).click();
      await expect.poll(() => sent).toEqual([{ path: '/api/manga/1/scanlators', body: { order: ['Scans C', 'Scans B', 'Scans A', 'Scans D'], dedupe: true, groupOnly: false } }]);
    });

    test('a finger drags a group by its handle, and scrolls anywhere else', async ({ page, browserName, hasTouch }) => {
      test.skip(browserName !== 'chromium' || !hasTouch, 'fingers are made up through Chromium');
      await shared(page, look);
      const rows = (await openPanel(page)).getByRole('listitem');
      const cdp = await page.context().newCDPSession(page);
      const swipe = async (from: { x: number; y: number }, by: number) => {
        const touch = (type: string, y?: number) => cdp.send('Input.dispatchTouchEvent', { type: type as 'touchStart', touchPoints: y === undefined ? [] : [{ x: from.x, y }] });
        await touch('touchStart', from.y);
        for (let step = 1; step <= 8; step++) await touch('touchMove', from.y + (by * step) / 8);
        await touch('touchEnd');
      };
      const high = (await rows.first().boundingBox())!.height;
      const top = await page.evaluate(() => scrollY);
      await swipe(await middle(page.getByRole('button', { name: 'Move Scans B' })), high * 2);
      await expect(rows).toHaveText(['1. Scans A', '2. Scans C', '3. Scans B', '4. Scans D']);
      expect(await page.evaluate(() => scrollY), 'the page stays where it is').toBe(top);

      const name = (await rows.nth(1).locator('strong').boundingBox())!;
      await swipe({ x: name.x + 10, y: name.y + name.height / 2 }, -high * 2);
      await expect.poll(() => page.evaluate(() => scrollY)).not.toBe(top);
      await expect(rows).toHaveText(['1. Scans A', '2. Scans C', '3. Scans B', '4. Scans D']);
    });

    test('groups move without dragging, by key and by button', async ({ page }) => {
      await shared(page, look);
      const list = await openPanel(page);
      const rows = list.getByRole('listitem');
      const handle = page.getByRole('button', { name: 'Move Scans D', exact: true });
      await handle.focus();
      await page.keyboard.press('ArrowUp');
      await expect(rows).toHaveText(['1. Scans B', '2. Scans A', '3. Scans D', '4. Scans C']);
      await expect(handle).toBeFocused();
      await expect(page.getByText('Scans D: 3 of 4')).toHaveAttribute('role', 'status');
      await page.keyboard.press('Home');
      await expect(rows.first()).toHaveText('1. Scans D');
      await expect(handle).toBeFocused();

      const box = (await handle.boundingBox())!;
      expect(Math.min(box.width, box.height)).toBeGreaterThanOrEqual(44);
      await handle.click();
      await expect(page.getByRole('button', { name: 'Move Scans D up' })).toBeDisabled();
      await page.getByRole('button', { name: 'Move Scans D down' }).click();
      await expect(rows).toHaveText(['1. Scans B', '2. Scans D', '3. Scans A', '4. Scans C']);
      await handle.click();
      await expect(page.getByRole('button', { name: 'Move Scans D down' })).toHaveCount(0);
    });

    test('the two settings are switches that say what they do', async ({ page, hasTouch }) => {
      const sent = await shared(page, look);
      await openPanel(page);
      const [one, stay] = [page.getByRole('switch', { name: 'One upload per chapter' }), page.getByRole('switch', { name: 'Stay with one group' })];
      await expect(one).toBeChecked();
      await expect(stay).not.toBeChecked();
      await expect(one).toHaveAccessibleDescription(/What the chapter list shows/);
      const [first, second] = [page.getByRole('tooltip').filter({ hasText: 'What the chapter list shows' }), page.getByRole('tooltip').filter({ hasText: 'that chapter is skipped' })];
      await expect(first).toBeHidden();
      if (hasTouch) await page.getByRole('button', { name: 'One upload per chapter' }).tap();
      else await one.hover();
      await expect(first).toBeVisible();
      if (hasTouch) await page.getByRole('button', { name: 'Stay with one group' }).tap();
      else await stay.hover();
      await expect(second).toBeVisible();
      await expect(first).toBeHidden();

      await stay.click();
      await page.getByRole('button', { name: 'Save', exact: true }).click();
      await expect.poll(() => sent[0]?.body).toEqual({ order: ['Scans B', 'Scans A', 'Scans C', 'Scans D'], dedupe: true, groupOnly: true });
    });

    test('each chapter is listed once, and a group picked shows its own uploads', async ({ page }) => {
      const sent = await shared(page, look);
      const rows = page.locator('li', { has: page.locator('a[href^="#/read/"]') });
      await expect(rows).toHaveCount(3);
      await expect(rows.first()).toContainText('Scans B');

      const pick = page.getByLabel('Translated by');
      if (!(await pick.isVisible())) await page.getByRole('button', { name: /filter/i }).first().click();
      await pick.selectOption('Scans C');
      await expect(rows).toHaveCount(2);
      await expect(rows.first()).toContainText('Scans C');
      await pick.selectOption('');

      // Marked unread, a chapter is unread in the uploads that do not show as well. It is sent as the page is left.
      const read = rows.filter({ hasText: 'Chapter 1' });
      await read.getByRole('button', { name: 'More for Chapter 1' }).click();
      await read.getByRole('button', { name: 'Mark unread', exact: true }).click();
      await page.evaluate(() => (location.hash = '#/history'));
      await expect.poll(() => sent).toEqual([{ path: '/api/manga/1/chapters', body: { ids: [12, 14, 11], read: false } }]);
    });
  });
}
