import { expect, test, type Page } from '@playwright/test';
import { crc32, deflateSync } from 'node:zlib';

// A source stopped by its site's check: the way to its web view from each place it shows, and
// the web view itself, whose page is made up here.

test.use({ serviceWorkers: 'block' });

const MOCK = 'http://127.0.0.1:8787';
const SOURCE = 'alpha-1';
const STOPPED = { error: { code: 'site_check', message: 'This site requires verification (Cloudflare). Open the web view to complete it.', webView: SOURCE } };

/** A picture of one color. */
function png(width: number, height: number, color: [number, number, number]): Buffer {
  const part = (name: string, data: Buffer) => {
    const body = Buffer.concat([Buffer.from(name), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body) >>> 0, body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width);
  head.writeUInt32BE(height, 4);
  head.set([8, 2, 0, 0, 0], 8);
  const row = Buffer.concat([Buffer.from([0]), Buffer.concat(Array.from({ length: width }, () => Buffer.from(color)))]);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), part('IHDR', head), part('IDAT', deflateSync(Buffer.concat(Array.from({ length: height }, () => row)))), part('IEND', Buffer.alloc(0))]);
}

type Deed = { type: string; x?: number; y?: number; dy?: number; text?: string; key?: string };

/** A site behind a check, and the server's browser on it. */
async function site(page: Page, how: { may?: boolean; banned?: boolean } = {}) {
  const here = { passed: false, closed: false, gone: false, opened: 0, left: 0, deeds: [] as Deed[] };
  let told: Record<string, unknown> = { check: !how.banned, banned: !!how.banned, passed: false, title: 'Just a moment…' };
  let [at, seen] = [1, 1];
  await page.route('**/api/auth', (route) =>
    route.fulfill({ json: { login: true, setup: false, setupCode: false, signup: false, signedIn: true, named: false, name: 'me', admin: how.may !== false, webView: how.may !== false } }),
  );
  await page.route(`**/api/sources/${SOURCE}/popular?*`, (route) =>
    here.passed ? route.fulfill({ json: { items: [{ id: 1, sourceId: SOURCE, title: 'Let in', cover: null, inLibrary: false }], hasNextPage: false } }) : route.fulfill({ status: 503, json: STOPPED }),
  );
  await page.route(`**/api/sources/${SOURCE}/web-view`, (route) => {
    here.opened++;
    here.gone = false;
    return route.fulfill({ json: { id: 'abc123' } });
  });
  await page.route('**/api/web-views/abc123**', async (route) => {
    const request = route.request();
    if (request.method() === 'DELETE') {
      here.left++;
      return route.fulfill({ status: 204 });
    }
    if (request.method() === 'POST') {
      here.deeds.push(...request.postDataJSON().events);
      if (!how.banned && here.deeds.some((deed) => deed.type === 'up') && !here.passed) {
        here.passed = true;
        told = { check: false, banned: false, passed: true, title: 'The site' };
        at++;
        seen++;
      }
      return route.fulfill({ status: 204 });
    }
    const asked = new URL(request.url()).searchParams;
    const [after, before] = [Number(asked.get('after')), Number(asked.get('seen'))];
    for (let i = 0; i < 40 && after >= at && before >= seen && !here.gone; i++) await new Promise((next) => setTimeout(next, 50));
    if (here.gone) return route.fulfill({ status: 404, json: { error: { code: 'web_view_closed', message: 'The web view was closed. Open it again.' } } }).catch(() => {});
    const news = Buffer.from(JSON.stringify({ at, seen, stage: 'open', url: 'https://site.example/start', loading: false, back: false, trouble: null, width: 60, height: 40, x: 0, y: 0, ...told }));
    const length = Buffer.alloc(4);
    length.writeUInt32BE(news.length);
    const picture = after < at ? png(60, 40, here.passed ? [0, 128, 0] : [200, 0, 0]) : Buffer.alloc(0);
    await route.fulfill({ body: Buffer.concat([length, news, picture]), contentType: 'application/octet-stream' }).catch(() => {});
  });
  return here;
}

const middle = (page: Page) => page.locator('canvas').evaluate((c: HTMLCanvasElement) => [...c.getContext('2d')!.getImageData(30, 20, 1, 1).data].slice(0, 3));

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

test('a source stopped by a check leads to its web view, and reads once it is passed', async ({ page, isMobile }) => {
  const here = await site(page);
  await page.goto(`/#/source/${SOURCE}`);
  const notice = page.getByRole('alert');
  await expect(notice).toContainText('requires verification');
  await expect(notice).toContainText('Also available from the globe button above.');
  await expect(page.getByRole('link', { name: 'Open the site in a web view' })).toBeVisible();

  await notice.getByRole('link', { name: 'Open web view' }).click();
  await expect(page.getByRole('heading', { name: 'Alpha Scans' })).toBeVisible();
  await expect(page.getByText('Verification required')).toBeVisible();
  await expect.poll(() => middle(page)).toEqual([200, 0, 0]);

  const canvas = page.locator('canvas');
  const box = (await canvas.boundingBox())!;
  if (isMobile) await canvas.tap({ position: { x: box.width / 2, y: 50 } });
  else await canvas.click({ position: { x: box.width / 2, y: 50 } });
  await expect(page.getByText('Verification complete')).toBeVisible();
  await expect.poll(() => middle(page)).toEqual([0, 128, 0]);
  const pressed = here.deeds.find((deed) => deed.type === 'down')!;
  expect(Math.abs(pressed.x! - box.width / 2)).toBeLessThan(3);
  expect(Math.abs(pressed.y! - 50)).toBeLessThan(3);

  await page.getByRole('button', { name: 'Go back' }).click();
  await expect(page.getByText('Let in')).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
  expect(here.left).toBe(1);
});

test('typing, keys and scrolling reach the page', async ({ page, isMobile }) => {
  const here = await site(page);
  await page.goto(`/#/web-view/${SOURCE}`);
  await expect(page.getByText('Loading the page')).toBeHidden();
  const canvas = page.locator('canvas');
  if (isMobile) await page.getByRole('button', { name: 'Keyboard' }).click();
  else await canvas.click({ position: { x: 40, y: 40 } });
  const field = page.getByRole('textbox', { name: /type here/ });
  await expect(field).toBeFocused();
  await page.keyboard.type('héllo');
  await page.keyboard.press('Backspace');
  await page.keyboard.press('Enter');
  await expect.poll(() => here.deeds.filter((deed) => deed.type === 'text' || deed.type === 'key').map((deed) => deed.text ?? deed.key)).toEqual(['h', 'é', 'l', 'l', 'o', 'Backspace', 'Enter']);
  if (!isMobile) {
    await page.mouse.wheel(0, 240);
    await expect.poll(() => here.deeds.filter((deed) => deed.type === 'wheel').reduce((sum, deed) => sum + deed.dy!, 0)).toBeGreaterThan(0);
  }
  // Tab belongs to the page; Escape is the way out.
  await page.keyboard.press('Escape');
  await expect(field).not.toBeFocused();
});

test('a web view that closed by itself opens again', async ({ page }) => {
  const here = await site(page);
  await page.goto(`/#/web-view/${SOURCE}`);
  await expect(page.getByText('Verification required')).toBeVisible();
  here.gone = true;
  await page.getByRole('button', { name: 'Reopen' }).click();
  await expect(page.locator('canvas')).toBeVisible();
  expect(here.opened).toBe(2);
});

test('a site that turns the server away says that a web view does not help', async ({ page }) => {
  await site(page, { banned: true });
  await page.goto(`/#/web-view/${SOURCE}`);
  await expect(page.getByText('Access blocked by the site')).toBeVisible();
  await expect(page.getByRole('link', { name: 'Open settings' })).toBeVisible();
});

test('who may not open one is told who can', async ({ page }) => {
  await site(page, { may: false });
  await page.goto(`/#/source/${SOURCE}`);
  await expect(page.getByRole('alert')).toContainText('Ask an admin to open the web view.');
  await expect(page.getByRole('link', { name: /web view/i })).toHaveCount(0);
});

test('without a web view here, a check says so and leads nowhere', async ({ page }) => {
  await site(page, { may: false });
  const none = { error: { code: 'site_check', message: 'This site requires verification (Cloudflare). The web view is not available here.' } };
  await page.route(`**/api/sources/${SOURCE}/popular?*`, (route) => route.fulfill({ status: 503, json: none }));
  await page.goto(`/#/source/${SOURCE}`);
  await expect(page.getByRole('alert')).toContainText('The web view is not available here.');
  await expect(page.getByRole('alert')).not.toContainText('Ask an admin');
  await expect(page.getByRole('link', { name: /web view|plan/i })).toHaveCount(0);
});

test('a hosted reader whose plan has no web view is shown the plans', async ({ page }) => {
  await site(page, { may: false });
  const none = { error: { code: 'site_check', message: 'This site requires verification (Cloudflare). The web view is not available here.' } };
  await page.route('**/api/auth', (route) =>
    route.fulfill({ json: { login: true, setup: false, setupCode: false, signup: false, signedIn: true, named: true, name: 'me', admin: false, webView: false, account: 'https://mango.example/account/' } }),
  );
  let webView: boolean | undefined = false;
  await page.route('**/api/plan', (route) => route.fulfill({ json: { name: 'Free', storage: null, full: false, opds: false, trackers: false, autoDownload: false, proxy: false, webView, updatesEvery: 12 } }));
  await page.route(`**/api/sources/${SOURCE}/popular?*`, (route) => route.fulfill({ status: 503, json: none }));
  await page.route('**/api/chapters/1/pages', (route) => route.fulfill({ status: 503, json: none }));
  for (const at of [`/#/source/${SOURCE}`, '/#/read/1']) {
    await page.goto(at);
    await expect(page.getByRole('alert').getByRole('link', { name: 'Not in your plan' })).toHaveAttribute('href', 'https://mango.example/account/');
    await expect(page.getByRole('alert')).toContainText('The web view lets you complete this verification yourself.');
  }
  // A service from before the web view says nothing of it: nothing is locked.
  webView = undefined;
  await page.goto(`/#/source/${SOURCE}`);
  await page.reload();
  await expect(page.getByRole('alert')).toContainText('The web view is not available here.');
  await expect(page.getByRole('link', { name: 'Not in your plan' })).toHaveCount(0);
});

test('the reader, a title and Updates lead there too', async ({ page }) => {
  await site(page);
  await page.route('**/api/chapters/1/pages', (route) => route.fulfill({ status: 503, json: STOPPED }));
  await page.goto('/#/read/1');
  await expect(page.getByRole('link', { name: 'Open web view' })).toHaveAttribute('href', `#/web-view/${SOURCE}`);

  await page.route('**/api/manga/1/refresh', (route) => route.fulfill({ status: 503, json: STOPPED }));
  await page.goto('/#/title/1');
  await page.getByRole('button', { name: /^(More|•••)/ }).first().click();
  await page.getByRole('button', { name: /check for chapters|refresh/i }).first().click();
  await expect(page.getByRole('alert').getByRole('link', { name: 'Open web view' })).toBeVisible();

  const now = Math.floor(Date.now() / 1000);
  const problem = { sourceId: SOURCE, sourceName: 'Alpha Scans', pkg: 'alpha', kind: 'check', error: STOPPED.error.message, since: now - 9000, retryAt: null, updateAvailable: false, titles: [{ mangaId: 1, title: 'Test title 1', kind: 'check', error: STOPPED.error.message, at: now }] };
  await page.route('**/api/updates', (route) =>
    route.fulfill({ json: { items: [], next: null, errors: [], problems: [problem], fresh: 0, status: { running: false, stopped: false, done: 0, total: 0, waiting: 0, found: 0, failed: 0, startedAt: null, finishedAt: null } } }),
  );
  await page.goto('/#/updates');
  const panel = page.getByRole('region', { name: 'Could not be checked' });
  await expect(panel).toContainText('The site requires verification');
  await expect(panel.getByRole('link', { name: 'Open web view' })).toBeVisible();
});
