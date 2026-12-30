import { expect, test } from '@playwright/test';

test('a source is moved to a new folder, another to the same one, and out again', async ({ page }) => {
  const sent: unknown[] = [];
  await page.route('**/api/sources/*', (route) => {
    sent.push(route.request().postDataJSON());
    return route.fulfill({ json: { ok: true } });
  });
  await page.goto('/#/browse');
  const button = (name: string) => page.getByRole('button', { name: `Move ${name} to a folder` });
  const dialog = page.getByRole('dialog', { name: 'Move to folder' });

  await button('Alpha Scans').click();
  await expect(dialog).toContainText('Alpha Scans');
  await expect(dialog.getByRole('button', { name: 'Create' })).toBeDisabled();
  await dialog.getByLabel('New folder').fill('  Weekend ');
  await dialog.getByLabel('New folder').press('Enter');
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Weekend' })).toBeVisible();
  // The row stands elsewhere now, and the keyboard is still on it.
  await expect(button('Alpha Scans')).toBeFocused();

  await button('Beta Comics').click();
  await dialog.getByRole('button', { name: 'Weekend 1 source' }).click();
  await expect(page.getByText('in Weekend')).toHaveCount(2);

  // The same name in other letters is the same folder, and the one it is in is no change.
  await button('Alpha Scans').click();
  await expect(dialog.getByRole('button', { name: 'Weekend 2 sources' })).toHaveAttribute('aria-pressed', 'true');
  await dialog.getByLabel('New folder').fill('weekend');
  await dialog.getByRole('button', { name: 'Create' }).click();
  await expect(dialog).toHaveCount(0);

  await button('Alpha Scans').click();
  await dialog.getByRole('button', { name: 'Remove from folder' }).click();
  await expect(page.getByText('in Weekend')).toHaveCount(1);
  expect(sent).toEqual([{ folder: 'Weekend' }, { folder: 'Weekend' }, { folder: '' }]);
});

test('closed with Escape, its button or a press beside it, a source stays where it was', async ({ page, isMobile }) => {
  let sent = 0;
  await page.route('**/api/sources/*', (route) => (sent++, route.fulfill({ json: { ok: true } })));
  await page.goto('/#/browse');
  const open = page.getByRole('button', { name: 'Move Alpha Scans to a folder' });
  const dialog = page.getByRole('dialog', { name: 'Move to folder' });
  for (const close of [
    () => page.keyboard.press('Escape'),
    () => dialog.getByRole('button', { name: 'Close' }).click(),
    () => page.mouse.click(10, 10),
  ]) {
    await open.click();
    await dialog.getByLabel('New folder').fill('Weekend');
    await close();
    await expect(dialog).toHaveCount(0);
    await expect(open).toBeFocused();
  }
  expect(sent).toBe(0);
  // On a phone it lies on the bottom edge, as wide as the screen.
  await open.click();
  await expect(dialog).toBeVisible();
  await page.waitForTimeout(250);
  const box = (await dialog.boundingBox())!;
  const view = page.viewportSize()!;
  if (isMobile) expect(Math.round(box.y + box.height)).toBe(view.height);
  else expect(box.width).toBeLessThan(440);
});
