// Preferences kept on the server, so they are the same on every device.

import { get, send } from './api';

/** `ready` once Mango has answered with them. Until then the defaults show, and are not taken for what is saved. */
export const prefs = $state<{ ready: boolean; values: Record<string, unknown> }>({ ready: false, values: {} });

/** What Mango holds, as far as this page knows: a change it refuses goes back to this. */
let saved: Record<string, unknown> = {};
let loading: Promise<void> | null = null;

/** Reads the settings. When that fails the defaults do for now, and `ready` stays false. */
export function loadPrefs(): Promise<void> {
  loading ??= get<Record<string, unknown>>('/settings')
    .then((values) => {
      saved = values;
      prefs.values = { ...values };
      prefs.ready = true;
    })
    .catch(() => {})
    .finally(() => (loading = null));
  return loading;
}

export function pref<T>(key: string, fallback: T): T {
  const value = prefs.values[key];
  return value === undefined || value === null ? fallback : (value as T);
}

/** The languages Browse and Search keep to: English until others are picked, if a source has it. None means every language. */
export function browseLangs(sources: { lang: string }[]): string[] {
  return pref<string[] | null>('browse.langs', null) ?? (sources.some((s) => s.lang === 'en') ? ['en'] : []);
}

/** Why a change to settings that have not been read is refused: made from the defaults, it would replace all that is saved. */
export const unread = () => new Error('Your settings could not be read yet, so nothing was changed. Try again.');

// Which change to each setting is the newest: only that one puts it back when it is refused.
const newest: Record<string, number> = {};
let count = 0;

/** Changes settings: shown at once, and put back when Mango does not take them. Throws then. */
export async function setPrefs(values: Record<string, unknown>) {
  if (!prefs.ready) {
    await loadPrefs();
    // A plain value stands on its own. A list or a group was put together from what was shown.
    if (!prefs.ready || Object.values(values).some((value) => value !== null && typeof value === 'object')) throw unread();
  }
  const mine = ++count;
  const sent = $state.snapshot(values);
  for (const key of Object.keys(sent)) newest[key] = mine;
  Object.assign(prefs.values, sent);
  try {
    await send('PUT', '/settings', sent);
    saved = { ...saved, ...sent };
  } catch (e) {
    for (const key of Object.keys(sent)) if (newest[key] === mine) prefs.values[key] = saved[key];
    throw e;
  }
}

export const setPref = (key: string, value: unknown) => setPrefs({ [key]: value });
