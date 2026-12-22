import { expect, test, type Page } from '@playwright/test';

// The answers about signing in are made up here, which a service worker would pass by.
test.use({ serviceWorkers: 'block' });

const HOST = 'http://localhost:4173';

/** Mango as whoever is signed out, or in, finds it. */
async function auth(page: Page, more: Record<string, unknown>) {
  const base = { login: true, setup: false, setupCode: false, signup: false, signedIn: false, named: false, name: null, admin: false, password: true, passkeys: false };
  await page.route('**/api/auth', (route) => route.fulfill({ json: { ...base, ...more } }));
}

/** A device that has passkeys and unlocks by itself. Chromium only. */
async function device(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('WebAuthn.enable');
  await cdp.send('WebAuthn.addVirtualAuthenticator', {
    options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true },
  });
}

test('a passkey is added in Settings and signs in', async ({ page, browserName }) => {
  test.skip(browserName !== 'chromium', 'only Chromium has a stand-in for the device');
  await device(page);
  const sent: Record<string, any> = {};
  await auth(page, { signedIn: true, name: 'me' });
  await page.route('**/api/auth/passkeys', async (route) => {
    if (route.request().method() === 'POST') sent.made = route.request().postDataJSON();
    const passkeys = sent.made ? [{ id: 1, name: sent.made.name, host: 'localhost', createdAt: 1797900000, usedAt: null }] : [];
    await route.fulfill({ json: { passkeys } });
  });
  await page.route('**/api/auth/passkeys/new', (route) => {
    sent.password = route.request().postDataJSON().password;
    return route.fulfill({ json: { challenge: 'AAECAwQFBgc', host: 'localhost', user: { id: 'b3duZXI', name: 'me' }, algorithms: [-7, -257], known: [] } });
  });
  await page.goto(`${HOST}/#/settings/account`);
  await page.getByPlaceholder('Name, such as Phone').fill('This device');
  await page.getByLabel('Your password, to add a passkey').fill('secret words');
  await page.getByRole('button', { name: 'Add a passkey' }).click();
  await expect(page.getByText('This device', { exact: true })).toBeVisible();
  expect(sent.password).toBe('secret words');
  expect(sent.made.algorithm).toBe(-7);
  const client = JSON.parse(Buffer.from(sent.made.clientData, 'base64url').toString());
  expect(client).toMatchObject({ type: 'webauthn.create', challenge: 'AAECAwQFBgc', origin: HOST });

  // Signed out, the same device opens the account.
  await auth(page, { passkeys: true });
  await page.route('**/api/auth/passkeys/challenge', (route) => route.fulfill({ json: { challenge: 'CAkKCwwNDg8', host: 'localhost' } }));
  await page.route('**/api/auth/passkeys/login', async (route) => {
    sent.answer = route.request().postDataJSON();
    await auth(page, { signedIn: true, name: 'me' });
    await route.fulfill({ json: { ok: true } });
  });
  await page.reload();
  await page.getByRole('button', { name: 'Use a passkey' }).click();
  await expect(page.getByRole('heading', { name: 'Passkeys' })).toBeVisible();
  expect(JSON.parse(Buffer.from(sent.answer.clientData, 'base64url').toString())).toMatchObject({ type: 'webauthn.get', challenge: 'CAkKCwwNDg8' });
  expect(sent.answer.signature).not.toBe('');
});

test('passkeys are not offered where the browser has none for Mango', async ({ page }) => {
  await auth(page, { passkeys: true });
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Use a passkey' })).toHaveCount(0);

  await auth(page, { signedIn: true, name: 'me' });
  await page.route('**/api/auth/passkeys', (route) => route.fulfill({ json: { passkeys: [] } }));
  await page.goto('/#/settings/account');
  await page.reload();
  await expect(page.getByText('Open Mango by its name')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Add a passkey' })).toHaveCount(0);
});

test('the provider signs in, and says when it did not', async ({ page }) => {
  await auth(page, { provider: 'Example' });
  const asked: unknown[] = [];
  await page.route('**/api/auth/provider', (route) => {
    asked.push(route.request().postDataJSON());
    // Back at once, as when no account here is joined.
    return route.fulfill({ json: { url: '/?signin=provider_unknown' } });
  });
  await page.goto('/');
  await page.getByRole('button', { name: 'Sign in with Example' }).click();
  await expect(page.getByText('No account here is connected to that sign-in')).toBeVisible();
  expect(asked).toEqual([{ folder: '/' }]);
  // Said once: the address no longer carries it.
  expect(new URL(page.url()).search).toBe('');
});

test('a connection that did not work is told where it was asked for', async ({ page }) => {
  await auth(page, { signedIn: true, name: 'me', provider: 'Example' });
  await page.route('**/api/auth/passkeys', (route) => route.fulfill({ json: { passkeys: [] } }));
  await page.route('**/api/auth/provider', (route) => route.fulfill({ json: { joined: null } }));
  await page.goto('/?signin=provider_taken#/settings/account');
  await expect(page.getByText('Another account here is connected to that sign-in')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Connect Example' })).toBeVisible();
  expect(new URL(page.url()).search).toBe('');
});

test('an account made through the provider sets its first password', async ({ page }) => {
  await auth(page, { signedIn: true, name: 'ada', password: false, provider: 'Example' });
  await page.route('**/api/auth/passkeys', (route) => route.fulfill({ json: { passkeys: [] } }));
  await page.route('**/api/auth/provider', (route) => route.fulfill({ json: { joined: 'ada' } }));
  await page.route('**/api/auth/password', (route) => route.fulfill({ json: { ok: true } }));
  await page.goto('/#/settings/account');
  await expect(page.getByText('Connected to ada')).toBeVisible();
  await expect(page.getByPlaceholder('Current password')).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Two-factor' })).toHaveCount(0);
  await page.getByPlaceholder('New password').fill('a new password');
  await page.getByRole('button', { name: 'Set a password' }).click();
  await expect(page.getByPlaceholder('Current password')).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Two-factor' })).toBeVisible();
});
