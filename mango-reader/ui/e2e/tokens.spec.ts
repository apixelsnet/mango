import { expect, test } from '@playwright/test';

// The answers for app passwords are made up here, which a service worker would pass by.
test.use({ serviceWorkers: 'block' });

test('a token for scripts can be made to only read', async ({ page }) => {
  const made: unknown[] = [];
  const list: Record<string, unknown>[] = [];
  await page.route('**/api/auth/apps', async (route) => {
    if (route.request().method() !== 'POST') return route.fulfill({ json: { apps: list } });
    const asked = route.request().postDataJSON();
    made.push(asked);
    const app = { id: list.length + 1, name: asked.name, api: asked.api, readOnly: asked.readOnly, createdAt: 1797900000, usedAt: null };
    list.unshift(app);
    await route.fulfill({ json: { ...app, password: 'abcdefghijkmnpqr' } });
  });
  await page.goto('/#/settings/account');
  const name = page.getByPlaceholder('What it is for, such as KOReader');
  const reads = page.getByRole('button', { name: 'Read only' });
  await expect(name).toBeVisible();
  await expect(reads).toHaveCount(0);

  await name.fill('Phone');
  await page.getByRole('button', { name: 'For scripts (API)' }).click();
  await reads.click();
  await page.getByRole('button', { name: 'Make a token' }).click();
  await expect(page.getByText('Phone · API token, read only')).toBeVisible();

  // The next one starts as a plain app password again.
  await name.fill('Reader');
  await page.getByRole('button', { name: 'Make a password' }).click();
  await expect(page.getByText('The password for Reader')).toBeVisible();
  expect(made).toEqual([
    { name: 'Phone', api: true, readOnly: true },
    { name: 'Reader', api: false, readOnly: false },
  ]);
});
