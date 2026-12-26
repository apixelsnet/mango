import { expect, test } from '@playwright/test';

// Backups copied off the server, under Settings › Sources: the form for each kind, a place
// that turns the check away, the secret kept but never shown, and stopping.

const MOCK = 'http://127.0.0.1:8787';

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

test('a bucket is set, the secret is kept but not shown, and copying can stop', async ({ page }) => {
  await page.goto('/#/settings/sources');
  const card = page.locator('section', { has: page.getByRole('heading', { name: 'Remote backups' }) });
  await card.getByRole('combobox', { name: 'Backup destination' }).selectOption('s3');
  await card.getByRole('textbox', { name: 'Endpoint URL' }).fill('https://s3.example.org');
  await card.getByRole('textbox', { name: 'Bucket name' }).fill('mango');
  await card.getByRole('textbox', { name: 'Bucket region' }).fill('auto');
  await card.getByRole('textbox', { name: 'Access key' }).fill('key-id');
  await card.getByLabel('Secret key').fill('very-secret');
  await card.getByRole('button', { name: 'Save' }).click();
  await expect(card.getByRole('status')).toContainText('Last copied');

  const writes = await (await page.request.get(`${MOCK}/__writes`)).json();
  expect(writes.filter((w: { path: string }) => w.path === '/api/backups/remote').pop().body).toEqual({
    kind: 's3',
    url: 'https://s3.example.org',
    bucket: 'mango',
    region: 'auto',
    prefix: '',
    user: 'key-id',
    secret: 'very-secret',
  });

  // Coming back: the place shows, the secret field is empty and says it is kept.
  await page.reload();
  await expect(card.getByRole('combobox', { name: 'Backup destination' })).toHaveValue('s3');
  await expect(card.getByRole('textbox', { name: 'Bucket name' })).toHaveValue('mango');
  await expect(card.getByLabel('Secret key')).toHaveValue('');
  await expect(card.getByLabel('Secret key')).toHaveAttribute('placeholder', 'Saved');

  const disable = card.getByLabel('Disable remote backups');
  await disable.click();
  await expect(disable).toHaveText('Really disable?');
  await disable.click();
  await expect(card.getByRole('combobox', { name: 'Backup destination' })).toHaveValue('');
  await expect(disable).toHaveCount(0);
});

test('a kept secret is asked for again when the address or the name changes', async ({ page }) => {
  await page.goto('/#/settings/sources');
  const card = page.locator('section', { has: page.getByRole('heading', { name: 'Remote backups' }) });
  await card.getByRole('combobox', { name: 'Backup destination' }).selectOption('webdav');
  const [folder, name, password] = [card.getByRole('textbox', { name: 'Folder URL' }), card.getByRole('textbox', { name: 'User name' }), card.getByLabel('Password')];
  await folder.fill('https://cloud.example.org/dav');
  await name.fill('me');
  await password.fill('secret');
  // Enter saves from any of the rows.
  await folder.press('Enter');
  await expect(card.getByRole('status')).toContainText('Last copied');
  await expect(password).toHaveAttribute('placeholder', 'Saved');

  const sent = async () => (await (await page.request.get(`${MOCK}/__writes`)).json()).filter((w: { path: string }) => w.path === '/api/backups/remote').length;
  await folder.fill('https://other.example.org/dav');
  await expect(password).toHaveAttribute('placeholder', 'Enter the password again');
  await card.getByRole('button', { name: 'Save' }).click();
  expect(await sent()).toBe(1);
  await folder.fill('https://cloud.example.org/dav/');
  await expect(password).toHaveAttribute('placeholder', 'Saved');
  await card.getByRole('button', { name: 'Save' }).click();
  await expect.poll(sent).toBe(2);
});

test('a destination picked before the saved one has loaded stays picked', async ({ page }) => {
  // The answer about what is saved comes when the test says so.
  let answer = () => {};
  await page.route('**/api/backups/remote', async (route) => {
    if (route.request().method() === 'GET') await new Promise<void>((resolve) => (answer = resolve));
    await route.continue();
  });
  const card = page.locator('section', { has: page.getByRole('heading', { name: 'Remote backups' }) });
  const [kind, folder, name, password] = [card.getByRole('combobox', { name: 'Backup destination' }), card.getByRole('textbox', { name: 'Folder URL' }), card.getByRole('textbox', { name: 'User name' }), card.getByLabel('Password')];
  const arrives = async () => {
    const came = page.waitForResponse('**/api/backups/remote');
    answer();
    await (await came).finished();
    await page.waitForTimeout(100);
  };

  await page.goto('/#/settings/sources');
  await kind.selectOption('webdav');
  await folder.fill('https://cloud.example.org/dav');
  await arrives();
  await expect(kind).toHaveValue('webdav');
  await expect(folder).toHaveValue('https://cloud.example.org/dav');
  await name.fill('me');
  await password.fill('secret');
  await card.getByRole('button', { name: 'Save' }).click();
  await expect(card.getByRole('status')).toContainText('Last copied');

  // With one saved, the rest of it fills in around what was picked.
  await page.reload();
  await kind.selectOption('webdav');
  await folder.fill('https://other.example.org/dav');
  await arrives();
  await expect(folder).toHaveValue('https://other.example.org/dav');
  await expect(name).toHaveValue('me');
  await expect(card.getByRole('status')).toContainText('Last copied');
  await expect(password).toHaveAttribute('placeholder', 'Enter the password again');
});

test('a WebDAV folder that turns the check away says why and keeps nothing', async ({ page }) => {
  await page.goto('/#/settings/sources');
  const card = page.locator('section', { has: page.getByRole('heading', { name: 'Remote backups' }) });
  await card.getByRole('combobox', { name: 'Backup destination' }).selectOption('webdav');
  await expect(card.getByRole('textbox', { name: 'Bucket name' })).toHaveCount(0);
  await card.getByRole('textbox', { name: 'Folder URL' }).fill('https://refused.example.org/dav/Mango');
  await card.getByRole('textbox', { name: 'User name' }).fill('me');
  await card.getByLabel('Password').fill('wrong');
  await card.getByRole('button', { name: 'Save' }).click();
  await expect(card.getByText('it did not take the user name and password')).toBeVisible();
  await page.reload();
  await expect(card.getByRole('combobox', { name: 'Backup destination' })).toHaveValue('');
});
