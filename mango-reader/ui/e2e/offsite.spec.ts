import { expect, test } from '@playwright/test';

// Backups copied off the server, under Settings › Sources: the form for each kind, a place
// that turns the check away, the secret kept but never shown, and stopping.

const MOCK = 'http://127.0.0.1:8787';

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

test('a bucket is set, the secret is kept but not shown, and copying can stop', async ({ page }) => {
  await page.goto('/#/settings/sources');
  const card = page.locator('section', { has: page.getByRole('heading', { name: 'Copy backups elsewhere' }) });
  await card.getByRole('combobox', { name: 'Where to copy backups' }).selectOption('s3');
  await card.getByRole('textbox', { name: 'The service’s address' }).fill('https://s3.example.org');
  await card.getByRole('textbox', { name: 'The bucket’s name' }).fill('mango');
  await card.getByRole('textbox', { name: 'The bucket’s region' }).fill('auto');
  await card.getByRole('textbox', { name: 'The access key' }).fill('key-id');
  await card.getByLabel('The secret key').fill('very-secret');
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
  await expect(card.getByRole('combobox', { name: 'Where to copy backups' })).toHaveValue('s3');
  await expect(card.getByRole('textbox', { name: 'The bucket’s name' })).toHaveValue('mango');
  await expect(card.getByLabel('The secret key')).toHaveValue('');
  await expect(card.getByLabel('The secret key')).toHaveAttribute('placeholder', 'Kept');

  await card.getByRole('button', { name: 'Stop copying' }).click();
  await expect(card.getByRole('combobox', { name: 'Where to copy backups' })).toHaveValue('');
  await expect(card.getByRole('button', { name: 'Stop copying' })).toHaveCount(0);
});

test('a WebDAV folder that turns the check away says why and keeps nothing', async ({ page }) => {
  await page.goto('/#/settings/sources');
  const card = page.locator('section', { has: page.getByRole('heading', { name: 'Copy backups elsewhere' }) });
  await card.getByRole('combobox', { name: 'Where to copy backups' }).selectOption('webdav');
  await expect(card.getByRole('textbox', { name: 'The bucket’s name' })).toHaveCount(0);
  await card.getByRole('textbox', { name: 'The folder’s address' }).fill('https://refused.example.org/dav/Mango');
  await card.getByRole('textbox', { name: 'The user name' }).fill('me');
  await card.getByLabel('The password').fill('wrong');
  await card.getByRole('button', { name: 'Save' }).click();
  await expect(card.getByText('it did not take the user name and password')).toBeVisible();
  await page.reload();
  await expect(card.getByRole('combobox', { name: 'Where to copy backups' })).toHaveValue('');
});
