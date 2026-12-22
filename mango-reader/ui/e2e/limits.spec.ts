import { expect, test } from '@playwright/test';

// The answers are made up here, which a service worker would pass by.
test.use({ serviceWorkers: 'block' });

const status = { login: true, setup: false, setupCode: false, signup: false, signedIn: true, named: true, name: 'owner', id: 1, admin: true, limited: false };
const user = (id: number, name: string, admin: boolean) => ({ id, name, admin, createdAt: 0, hasPassword: true, twoStep: false });

test('an admin sets what an account may read', async ({ page }) => {
  let limits: Record<string, unknown> = { content: 'everything', sources: null };
  await page.route('**/api/auth', (route) => route.fulfill({ json: status }));
  await page.route('**/api/users', (route) => route.fulfill({ json: { users: [user(1, 'owner', true), user(2, 'kid', false), user(3, 'other', true)] } }));
  await page.route('**/api/users/2/limits', (route) => {
    if (route.request().method() === 'PUT') limits = route.request().postDataJSON();
    const offered = [
      { id: '0', name: 'Local', lang: 'other', extension: 'Local source', contentWarning: 0 },
      { id: '5', name: 'Fine', lang: 'en', extension: 'Fine', contentWarning: 1 },
      { id: '6', name: 'Late', lang: 'en', extension: 'Late', contentWarning: 3 },
    ];
    return route.fulfill({ json: { ...limits, offered } });
  });
  await page.goto('/#/settings/account');
  // Only the reader has any: an admin has no limits.
  await expect(page.getByRole('button', { name: 'Limits', exact: true })).toHaveCount(1);
  await page.getByRole('button', { name: 'Limits', exact: true }).click();
  const box = page.getByRole('group', { name: 'Limits of kid' });
  await box.getByRole('button', { name: 'Only those picked' }).click();
  await expect(box.getByRole('button', { name: /^Late/ })).toBeVisible();
  await box.getByLabel('Content').selectOption('mixed');
  await expect(box.getByRole('button', { name: /^Late/ })).toHaveCount(0);
  await box.getByRole('button', { name: /^Fine/ }).click();
  await box.getByRole('button', { name: 'Save limits' }).click();
  await expect(box).toHaveCount(0);
  expect(limits).toEqual({ content: 'mixed', sources: ['5'] });

  await page.getByRole('button', { name: 'Limits', exact: true }).click();
  await expect(box.getByRole('button', { name: /^Fine/ })).toHaveAttribute('aria-pressed', 'true');
});

test('a limited account is not sent to the extensions', async ({ page }) => {
  await page.route('**/api/auth', (route) => route.fulfill({ json: { ...status, name: 'kid', id: 2, admin: false, limited: true } }));
  await page.route('**/api/sources', (route) => route.fulfill({ json: { sources: [] } }));
  await page.goto('/#/browse');
  await expect(page.getByText('An admin of this Mango picks yours.')).toBeVisible();
  await expect(page.locator('a[href="#/extensions"]')).toHaveCount(0);
  await page.goto('/#/settings/sources');
  await expect(page.getByText('An admin of this Mango looks after these for your account.')).toBeVisible();
});
