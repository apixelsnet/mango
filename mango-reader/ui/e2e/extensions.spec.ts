import { expect, test } from '@playwright/test';

// Extension updates: Browse counts them on its Extensions button, and updating one or all of
// them shows the work while it goes on, and what failed and why when it is over.

const MOCK = 'http://127.0.0.1:8787';

test.beforeEach(async ({ page }) => {
  await page.request.post(`${MOCK}/__reset`);
});

test('Browse counts the extensions that have an update', async ({ page }) => {
  await page.goto('/#/browse');
  const button = page.getByRole('link', { name: /Extensions/ });
  await expect(button.locator('.badge')).toHaveText(/2$/);
  await expect(button).toHaveAccessibleName(/updates available: 2/);
});

test('updating one extension shows it is at work, then that it is done', async ({ page }) => {
  await page.goto('/#/extensions');
  await page.getByRole('button', { name: 'Update to 1.4.2' }).first().click();
  const working = page.getByRole('button', { name: 'Updating…' });
  await expect(working).toBeVisible();
  await expect(working).toBeDisabled();
  await expect(working.locator('.spinner')).toBeVisible();
  await expect(page.getByText('Updated', { exact: true })).toBeVisible();
  await expect(working).toHaveCount(0);
});

test('update all goes one by one, with how far it got, and says what failed', async ({ page }) => {
  await page.goto('/#/extensions');
  await page.getByRole('button', { name: 'Update all (2)' }).click();
  const status = page.locator('.working');
  await expect(page.getByRole('button', { name: /Updating 1 of 2/ })).toBeDisabled();
  await expect(status).toContainText('Updating Alpha Scans');
  await expect(page.getByRole('button', { name: 'Waiting…' })).toBeVisible();
  await expect(page.getByRole('button', { name: /Updating 2 of 2/ })).toBeVisible();
  await expect(status).toContainText('Updating Broken Source');

  await expect(page.getByText('1 of 2 extensions could not be updated')).toBeVisible();
  await expect(page.getByText('Could not update: The download of the extension failed.')).toBeVisible();
  await expect(page.getByText('Updated', { exact: true })).toBeVisible();
  await expect(status).toHaveCount(0);
  // The one that failed can be tried again.
  await expect(page.getByRole('button', { name: 'Update all (1)' })).toBeVisible();

  // Browse counts what is left.
  await page.goto('/#/browse');
  await expect(page.getByRole('link', { name: /Extensions/ }).locator('.badge')).toHaveText(/1$/);
});
