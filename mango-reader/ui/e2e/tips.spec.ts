import { expect, test, type Page } from '@playwright/test';

// What a setting does is a tip: beside a resting mouse, at a tap on the setting's name, or when
// the keyboard reaches its control. One at a time, whole on the screen, and with no mark on the row.

const about = (page: Page, name: string) => page.locator('button.mark').getByText(name, { exact: true });
const tips = (page: Page) => page.locator('[role=tooltip]:popover-open');

/** The one tip that is open lies wholly on the screen. */
async function whole(page: Page) {
  await expect(tips(page)).toHaveCount(1);
  const box = (await tips(page).boundingBox())!;
  const view = await page.evaluate(() => [document.documentElement.clientWidth, innerHeight]);
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.y).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width).toBeLessThanOrEqual(view[0]);
  expect(box.y + box.height).toBeLessThanOrEqual(view[1]);
}

test('a press on the name opens the tip, another press closes it', async ({ page, isMobile }) => {
  await page.goto('/#/settings/appearance');
  // What arrives late moves the rows, and a tip whose row moves goes away.
  await page.waitForLoadState('networkidle');
  const mark = about(page, 'Interface scale');
  await expect(tips(page)).toHaveCount(0);
  await (isMobile ? mark.tap() : mark.click());
  await expect(tips(page)).toHaveText('Scales text and controls together.');
  await expect(mark).toHaveAttribute('aria-expanded', 'true');
  await whole(page);
  await (isMobile ? mark.tap() : mark.click());
  await expect(tips(page)).toHaveCount(0);
});

test('the keyboard gets the tip with the control, and no stop more on the way', async ({ page, isMobile }) => {
  test.skip(isMobile, 'a phone has no Tab key');
  await page.goto('/#/settings/appearance');
  await page.getByRole('switch', { name: 'Section colors' }).focus();
  await page.keyboard.press('Tab');
  const next = page.getByRole('switch', { name: 'Halftone pattern' });
  await expect(next).toBeFocused();
  await expect(next).toHaveAccessibleDescription('Dotted texture behind covers and empty areas.');
  await expect(tips(page)).toHaveText('Dotted texture behind covers and empty areas.');
  await page.keyboard.press('Escape');
  await expect(tips(page)).toHaveCount(0);
  await expect(next).toBeFocused();
});

test('another tip takes the place of the open one, and a press elsewhere closes it', async ({ page, isMobile }) => {
  await page.goto('/#/settings/appearance');
  for (const name of ['Interface scale', 'Cover size']) await (isMobile ? about(page, name).tap() : about(page, name).click());
  await expect(tips(page)).toHaveCount(1);
  await expect(tips(page)).toContainText('three covers per row');
  await page.getByRole('switch', { name: 'Reduce motion' }).click();
  await expect(tips(page)).toHaveCount(0);
  await expect(page.getByRole('switch', { name: 'Reduce motion' })).toHaveAttribute('aria-checked', 'true');
});

test('a mouse that rests on a row opens its tip, and one that passes does not', async ({ page, isMobile }) => {
  test.skip(isMobile, 'a finger does not hover');
  await page.goto('/#/settings/appearance');
  const row = page.locator('[data-tips]', { has: about(page, 'Cover size') });
  await row.scrollIntoViewIfNeeded();
  await row.hover({ position: { x: 20, y: 12 } });
  await expect(tips(page)).toContainText('three covers per row');
  // It covers neither the row's own controls nor goes when the mouse moves on to it.
  const [tip, controls] = [(await tips(page).boundingBox())!, (await row.locator('.how').boundingBox())!];
  expect(tip.x + tip.width).toBeLessThanOrEqual(controls.x);
  await tips(page).hover();
  await page.waitForTimeout(300);
  await expect(tips(page)).toHaveCount(1);
  await page.mouse.move(2, 2);
  await expect(tips(page)).toHaveCount(0);

  await row.hover({ position: { x: 20, y: 12 } });
  await page.mouse.move(2, 2);
  await page.waitForTimeout(500);
  await expect(tips(page)).toHaveCount(0);
});

test.describe('with the answers about signing in made up', () => {
  test.use({ serviceWorkers: 'block' });

  test('every tip of every settings screen fits the screen, at the largest size too', async ({ page }) => {
    test.setTimeout(90_000);
    await page.addInitScript(() => localStorage.setItem('mango.display', JSON.stringify({ size: 1.25 })));
    const auth = { login: true, setup: false, setupCode: false, signup: true, signedIn: true, named: true, name: 'me', admin: true, password: true, passkeys: false };
    await page.route('**/api/auth', (route) => route.fulfill({ json: auth }));
    await page.route('**/api/version', (route) => route.fulfill({ json: { api: 1, current: '1.7.0', commit: 'abc1234', platform: 'linux-x86_64', docker: true, canCheck: true, checkHours: 24, checkedAt: 1797900000, error: null, updateAvailable: false, latest: null, releases: [] } }));
    let seen = 0;
    for (const tab of ['appearance', 'reader', 'library', 'downloads', 'sources', 'trackers', 'account', 'about']) {
      await page.goto(`/#/settings/${tab}`);
      await expect(page.locator('.pane .head').first()).toBeVisible();
      for (const mark of await page.locator('button.mark').all()) {
        await mark.evaluate((node) => node.scrollIntoView({ block: 'center' }));
        await page.waitForTimeout(40);
        await mark.evaluate((node) => (node as HTMLElement).click());
        await whole(page);
        seen++;
        await page.keyboard.press('Escape');
      }
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    }
    expect(seen).toBeGreaterThan(35);
  });
});

test('Escape in the reader closes the tip and leaves the panel open', async ({ page }) => {
  await page.goto('/#/read/40');
  await expect(page.locator('.reader img').first()).toBeVisible();
  await page.keyboard.press('s');
  const panel = page.getByRole('dialog', { name: 'Reader settings' });
  await panel.getByRole('button', { name: 'Tap zones' }).click();
  await expect(tips(page)).toHaveCount(1);
  await page.keyboard.press('Escape');
  await expect(tips(page)).toHaveCount(0);
  await expect(panel).toBeVisible();
});

test('nothing moves with Reduce motion on, or when the system asks for less', async ({ page }) => {
  const moving = () =>
    page.evaluate(() => document.getAnimations().filter((one) => one.playState === 'running' && !(one.effect as KeyframeEffect).target?.matches('.dots, .spinner')).length);
  await page.addInitScript(() => localStorage.setItem('mango.display', JSON.stringify({ still: true })));
  await page.goto('/#/settings/appearance');
  await expect(page.locator('.pane .card').first()).toBeVisible();
  expect(await moving()).toBe(0);
  expect(await page.locator('.pane .card').first().evaluate((node) => getComputedStyle(node).animationName)).toBe('none');
  await page.addInitScript(() => localStorage.removeItem('mango.display'));
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.reload();
  await expect(page.locator('.pane .card').first()).toBeVisible();
  expect(await page.locator('.pane .card').first().evaluate((node) => getComputedStyle(node).animationName)).toBe('none');
});

test('what moves is told in time and only moves or fades, so any refresh rate draws it alike', async ({ page }) => {
  await page.goto('/#/settings/library');
  await expect(page.locator('.pane .card').first()).toBeVisible();
  const laid = await page.evaluate(() => {
    const found: string[] = [];
    // `visibility` is switched at one moment, not drawn.
    const moved = ['transform', 'translate', 'rotate', 'scale', 'opacity', 'visibility'];
    const walk = (rules: CSSRuleList) => {
      for (const rule of rules) {
        if (rule instanceof CSSKeyframesRule) {
          for (const frame of rule.cssRules) for (const name of (frame as CSSKeyframeRule).style) if (!moved.includes(name) && !name.startsWith('background-position')) found.push(`${rule.name}: ${name}`);
        } else if (rule instanceof CSSStyleRule) {
          // A shorthand with a variable in it has no parts of its own: its names are read from the text.
          const names = rule.style.transitionProperty || rule.style.getPropertyValue('transition').replace(/\([^()]*\)/g, '').split(',').map((each) => each.trim().split(/\s+/)[0]).join(',');
          for (const name of names.split(',').map((each) => each.trim())) if (name && ![...moved, 'none'].includes(name)) found.push(`${rule.selectorText}: ${name}`);
        }
        if ('cssRules' in rule && !(rule instanceof CSSKeyframesRule)) walk(rule.cssRules as CSSRuleList);
      }
    };
    for (const sheet of document.styleSheets) walk(sheet.cssRules);
    return found;
  });
  expect(laid).toEqual([]);
});
