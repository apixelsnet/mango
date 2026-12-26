// How a chapter is shown, and where each answer comes from. Three layers, the later
// winning: what Mango ships for a kind of series, what Settings holds for that kind,
// and what the one title keeps for itself, set from inside the reader. The settings
// about the screen (BY_DEVICE) are kept again in each layer for each kind of device,
// and there the device's own answer wins.

import { DEVICES, thisDevice, type Device } from './display.svelte';
import { loadPrefs, pref, prefs, setPrefs, unread } from './prefs.svelte';
import { banded } from './theme.svelte';
import { fail } from './undoing.svelte';

export type Kind = 'manga' | 'manhwa' | 'manhua' | 'comic';
export type Mode = 'rtl' | 'ltr' | 'vertical' | 'webtoon' | 'sideways';

export type Prefs = {
  mode: Mode;
  fit: 'height' | 'width' | 'screen' | 'original';
  /** Two pages side by side: never, always, or when the screen is wider than tall. */
  spread: 'off' | 'on' | 'auto';
  /** The first page stands alone, which shifts every pair after it by one. */
  offset: boolean;
  /** Long strip: the widest a page gets, in pixels. */
  width: number;
  /** Long strip: the space between pages, in pixels. */
  gap: number;
  /** The plain margins round a scan are cut away. */
  crop: boolean;
  /** A page wider than tall is read as its two halves, one after the other. */
  split: boolean;
  /** How a page is scaled to the screen: smoothly, or keeping its edges hard. */
  scaling: 'smooth' | 'crisp' | 'pixelated';
  /** Sharpening, from none to strong. */
  sharpen: number;
  zones: 'sides' | 'kindle' | 'l' | 'off';
  flip: boolean;
  /** How far a tap or Space scrolls, in hundredths of the screen. */
  step: number;
  ahead: number;
  /** Auto-scroll: pixels a second down a strip, seconds a page otherwise. */
  autoSpeed: number;
  autoSeconds: number;
  autoNext: boolean;
  /** The next chapter follows on in the same reader, with no stop at the end of this one. */
  chain: boolean;
  /** Where one chapter ends and the next begins is marked between them. */
  breaks: boolean;
  ground: 'black' | 'gray' | 'white' | 'theme';
  brightness: number;
  contrast: number;
  saturation: number;
  hue: number;
  sepia: number;
  grayscale: boolean;
  invert: boolean;
  tintAmount: number;
  tint: string;
  blend: 'normal' | 'multiply' | 'screen' | 'overlay' | 'darken' | 'lighten';
  number: boolean;
  bar: boolean;
  /** Pages turn as paper does. Obi only. */
  paper: boolean;
  awake: boolean;
};

/** What one title keeps for itself: any of the settings, the kind it was told it is, and what it keeps on each kind of device. */
export type Own = Partial<Prefs> & { kind?: Kind; devices?: Partial<Record<Device, Partial<Prefs>>> };

/** The settings about the screen more than the series: a phone and a desk each keep their own, unless Settings says one for all. */
export const BY_DEVICE: (keyof Prefs)[] = ['fit', 'spread', 'width', 'zones', 'flip', 'step', 'ahead', 'autoSpeed'];

export const KINDS: { id: Kind; name: string; all: string }[] = [
  { id: 'manga', name: 'Manga', all: 'All manga' },
  { id: 'manhwa', name: 'Manhwa', all: 'All manhwa' },
  { id: 'manhua', name: 'Manhua', all: 'All manhua' },
  { id: 'comic', name: 'Comic', all: 'All comics' },
];

const BASE: Prefs = {
  mode: 'rtl',
  fit: 'height',
  spread: 'off',
  offset: false,
  width: 900,
  gap: 0,
  crop: false,
  split: false,
  scaling: 'smooth',
  sharpen: 0,
  zones: 'sides',
  flip: false,
  step: 85,
  ahead: 3,
  autoSpeed: 80,
  autoSeconds: 8,
  autoNext: true,
  chain: true,
  breaks: true,
  ground: 'black',
  brightness: 100,
  contrast: 100,
  saturation: 100,
  hue: 0,
  sepia: 0,
  grayscale: false,
  invert: false,
  tintAmount: 0,
  tint: '#ff9a3c',
  blend: 'multiply',
  number: false,
  bar: false,
  paper: true,
  awake: true,
};

/** Where a kind of series parts from the rest as Mango ships it. */
const SHIPPED: Record<Kind, Partial<Prefs>> = {
  manga: {},
  manhwa: { mode: 'webtoon', fit: 'width', zones: 'off' },
  manhua: { mode: 'webtoon', fit: 'width', zones: 'off' },
  comic: { mode: 'ltr' },
};

/** Where a kind of device parts from the rest as Mango ships it: a page fills a phone across. */
const SHIPPED_DEVICE: Record<Device, Partial<Prefs>> = {
  phone: { fit: 'width' },
  tablet: {},
  computer: {},
};

// ---------- the settings, as the controls and the checks both read them ----------

export const MODES: [Mode, string][] = [
  ['rtl', 'Right to left'],
  ['ltr', 'Left to right'],
  ['vertical', 'Vertical'],
  ['webtoon', 'Long strip'],
  ['sideways', 'Sideways strip'],
];
export const FITS: [Prefs['fit'], string][] = [
  ['height', 'Fit height'],
  ['width', 'Fit width'],
  ['screen', 'Fit screen'],
  ['original', 'Original size'],
];

export type Field = { key: keyof Prefs; label: string; hint?: string; when?: (p: Prefs) => boolean } & (
  | { type: 'choice'; options: [string, string][] }
  | { type: 'range'; min: number; max: number; step: number; unit: string }
  | { type: 'switch' }
  | { type: 'color' }
);

const paged = (p: Prefs) => p.mode !== 'webtoon' && p.mode !== 'sideways';
const strip = (p: Prefs) => p.mode === 'webtoon';
const continuous = (p: Prefs) => !paged(p);
const book = (p: Prefs) => p.mode === 'rtl' || p.mode === 'ltr';
const tinted = (p: Prefs) => p.tintAmount > 0;

export const GROUPS: { title: string; fields: Field[] }[] = [
  {
    title: 'Layout',
    fields: [
      { key: 'mode', label: 'Reading mode', type: 'choice', options: MODES },
      { key: 'fit', label: 'Page fit', type: 'choice', options: FITS, when: paged },
      {
        key: 'spread',
        label: 'Two-page view',
        hint: 'Shows pages side by side. Double-page spreads stay on their own.',
        type: 'choice',
        options: [
          ['off', 'Off'],
          ['on', 'On'],
          ['auto', 'Wide screens only'],
        ],
        when: book,
      },
      { key: 'offset', label: 'Offset first page', hint: 'Shifts the pairs by one page. Use it if spreads are split incorrectly.', type: 'switch', when: (p) => book(p) && p.spread !== 'off' },
      { key: 'width', label: 'Strip width', hint: 'Maximum page width on large screens.', type: 'range', min: 300, max: 3000, step: 50, unit: ' px', when: strip },
      { key: 'gap', label: 'Page spacing', type: 'range', min: 0, max: 100, step: 2, unit: ' px', when: continuous },
      { key: 'crop', label: 'Crop borders', hint: 'Removes plain white or black margins around the page.', type: 'switch' },
      { key: 'split', label: 'Split wide pages', hint: 'Shows each half of a double-page spread as a separate page.', type: 'switch', when: paged },
    ],
  },
  {
    title: 'Auto-scroll',
    fields: [
      { key: 'autoSpeed', label: 'Speed', hint: 'By default, press A to start or stop, and [ or ] to change the speed.', type: 'range', min: 20, max: 600, step: 10, unit: ' px/s', when: continuous },
      { key: 'autoSeconds', label: 'Time per page', hint: 'By default, press A to start or stop, and [ or ] to change the time.', type: 'range', min: 2, max: 60, step: 1, unit: ' s', when: paged },
      { key: 'autoNext', label: 'Continue to next chapter', type: 'switch' },
    ],
  },
  {
    title: 'Navigation',
    fields: [
      {
        key: 'zones',
        label: 'Tap zones',
        hint: 'Sides: the edges turn pages and the center opens the controls. Kindle: a narrow strip goes back. L shape: top and left go back, bottom and right go forward.',
        type: 'choice',
        options: [
          ['sides', 'Sides'],
          ['kindle', 'Kindle'],
          ['l', 'L shape'],
          ['off', 'Off'],
        ],
      },
      { key: 'flip', label: 'Invert tap zones', type: 'switch', when: (p) => p.zones !== 'off' },
      { key: 'paper', label: 'Turn pages like paper', hint: 'A page turns over its spine. Turned quickly, pages change at once.', type: 'switch', when: (p) => paged(p) && banded() },
      { key: 'step', label: 'Scroll distance', hint: 'How far a tap or Space scrolls when a page is taller than the screen.', type: 'range', min: 25, max: 100, step: 5, unit: '%' },
      { key: 'ahead', label: 'Preloaded pages', type: 'range', min: 1, max: 10, step: 1, unit: '', when: paged },
      {
        key: 'chain',
        label: 'Continuous chapters',
        hint: 'Loads the next chapter automatically at the end of the current one.',
        type: 'switch',
      },
      { key: 'breaks', label: 'Chapter dividers', hint: 'Shows a divider with both chapter names between chapters.', type: 'switch', when: (p) => p.chain },
    ],
  },
  {
    title: 'Image',
    fields: [
      {
        key: 'ground',
        label: 'Background',
        type: 'choice',
        options: [
          ['black', 'Black'],
          ['gray', 'Gray'],
          ['white', 'White'],
          ['theme', 'Theme background'],
        ],
      },
      {
        key: 'scaling',
        label: 'Image scaling',
        hint: 'Smooth suits most scans. Crisp keeps lines sharp when enlarged. Pixelated keeps individual pixels visible.',
        type: 'choice',
        options: [
          ['smooth', 'Smooth'],
          ['crisp', 'Crisp'],
          ['pixelated', 'Pixelated'],
        ],
      },
      { key: 'sharpen', label: 'Sharpen', hint: 'Enhances lines in soft or blurry scans.', type: 'range', min: 0, max: 100, step: 10, unit: '%' },
      { key: 'brightness', label: 'Brightness', type: 'range', min: 30, max: 150, step: 5, unit: '%' },
      { key: 'contrast', label: 'Contrast', type: 'range', min: 50, max: 200, step: 5, unit: '%' },
      { key: 'saturation', label: 'Saturation', type: 'range', min: 0, max: 200, step: 5, unit: '%' },
      { key: 'hue', label: 'Hue', type: 'range', min: 0, max: 355, step: 5, unit: '°' },
      { key: 'sepia', label: 'Sepia', hint: 'Adds a warm tone for comfortable night reading.', type: 'range', min: 0, max: 100, step: 5, unit: '%' },
      { key: 'grayscale', label: 'Grayscale', type: 'switch' },
      { key: 'invert', label: 'Invert colors', type: 'switch' },
      { key: 'tintAmount', label: 'Color overlay', type: 'range', min: 0, max: 80, step: 5, unit: '%' },
      { key: 'tint', label: 'Overlay color', type: 'color', when: tinted },
      {
        key: 'blend',
        label: 'Blend mode',
        type: 'choice',
        options: [
          ['normal', 'Normal'],
          ['multiply', 'Multiply'],
          ['screen', 'Screen'],
          ['overlay', 'Overlay'],
          ['darken', 'Darken'],
          ['lighten', 'Lighten'],
        ],
        when: tinted,
      },
    ],
  },
  {
    title: 'Display',
    fields: [
      { key: 'number', label: 'Page number', type: 'switch' },
      { key: 'bar', label: 'Progress bar', type: 'switch' },
      { key: 'awake', label: 'Keep screen on', type: 'switch' },
    ],
  },
];

const FIELDS = GROUPS.flatMap((group) => group.fields);

/** The settings in `given` that are ones Mango knows, with values it can use. The rest is dropped. */
export function sane(given: unknown): Partial<Prefs> {
  const out: Record<string, unknown> = {};
  if (!given || typeof given !== 'object') return out;
  for (const field of FIELDS) {
    let value = (given as Record<string, unknown>)[field.key];
    // Saved before the background's value was spelled the US way.
    if (field.key === 'ground' && value === 'grey') value = 'gray';
    const fits =
      field.type === 'choice'
        ? field.options.some(([option]) => option === value)
        : field.type === 'range'
          ? typeof value === 'number' && value >= field.min && value <= field.max
          : field.type === 'switch'
            ? typeof value === 'boolean'
            : typeof value === 'string' && /^#[0-9a-f]{6}$/i.test(value);
    if (fits) out[field.key] = value;
  }
  return out;
}

/** `base` with `patch` laid over it. A key the patch holds as undefined is let go of. */
export function merge<T extends object>(base: T, patch: Partial<T>): T {
  const out = { ...base, ...patch };
  for (const key of Object.keys(out) as (keyof T)[]) if (out[key] === undefined) delete out[key];
  return out;
}

// ---------- the layers ----------

type Profiles = Partial<Record<Kind, Partial<Prefs>>>;
type Devices = Partial<Record<Device, Profiles>>;

/** Whether each kind of device keeps its own BY_DEVICE settings. On unless Settings turns it off. */
export function byDevice(): boolean {
  return pref('reader.byDevice', true);
}

/** Only the BY_DEVICE settings of `given`, and only ones Mango can use. */
function screenOnly(given: unknown): Partial<Prefs> {
  const known = sane(given);
  return Object.fromEntries(Object.entries(known).filter(([key]) => BY_DEVICE.includes(key as keyof Prefs)));
}

/**
 * A change parted in two: what goes to every device, and what to this kind of device alone.
 * A setting let go of goes from both, or the shared answer would still hide the shipped one.
 */
function part(patch: Partial<Prefs>): [Partial<Prefs>, Partial<Prefs>] {
  if (!byDevice()) return [patch, {}];
  const shared: Record<string, unknown> = {};
  const device: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(patch)) {
    if (!BY_DEVICE.includes(key as keyof Prefs)) shared[key] = value;
    else {
      device[key] = value;
      if (value === undefined) shared[key] = undefined;
    }
  }
  return [shared as Partial<Prefs>, device as Partial<Prefs>];
}

/** How a kind of series is read on a kind of device when a title has nothing of its own to say. */
export function profile(kind: Kind, device: Device = thisDevice()): Prefs {
  // The one default Mango had before it told kinds apart still counts, for manga.
  const old = kind === 'manga' ? sane({ mode: pref<unknown>('reader.mode', undefined), fit: pref<unknown>('reader.fit', undefined) }) : {};
  const apart = byDevice();
  return {
    ...BASE,
    ...SHIPPED[kind],
    ...(apart ? SHIPPED_DEVICE[device] : {}),
    ...old,
    ...sane(pref<Profiles>('reader.profiles', {})[kind]),
    ...(apart ? screenOnly(pref<Devices>('reader.devices', {})[device]?.[kind]) : {}),
  };
}

let unsent: Record<string, unknown> = {};
let sending: ReturnType<typeof setTimeout> | undefined;

/**
 * Changes what Settings holds for a kind, on a kind of device for the BY_DEVICE settings.
 * No patch puts the kind back to how Mango ships it, on every device.
 */
export function setProfile(kind: Kind, patch: Partial<Prefs> | null, device: Device = thisDevice()) {
  if (!prefs.ready) {
    loadPrefs();
    return fail(unread());
  }
  const all: Profiles = { ...pref<Profiles>('reader.profiles', {}) };
  const devices: Devices = { ...pref<Devices>('reader.devices', {}) };
  if (patch) {
    const [shared, mine] = part(patch);
    all[kind] = merge(all[kind] ?? {}, shared);
    if (Object.keys(mine).length) devices[device] = { ...devices[device], [kind]: merge(devices[device]?.[kind] ?? {}, mine) };
  } else {
    delete all[kind];
    for (const [each] of DEVICES) {
      if (!devices[each]) continue;
      devices[each] = { ...devices[each] };
      delete devices[each][kind];
    }
  }
  const values: Record<string, unknown> = { 'reader.profiles': all, 'reader.devices': devices };
  if (!patch && kind === 'manga') values['reader.mode'] = values['reader.fit'] = null;
  Object.assign(prefs.values, values);
  // A slider says a lot while it is dragged: write once it rests.
  Object.assign(unsent, values);
  clearTimeout(sending);
  sending = setTimeout(() => {
    setPrefs(unsent).catch(fail);
    unsent = {};
  }, 300);
}

/** What a title keeps for itself, out of what the server holds for it. */
export function owned(info: { readerMode: string | null; readerFit: string | null; readerPrefs: Record<string, unknown> | null }): Own {
  const raw = info.readerPrefs ?? {};
  const kind = KINDS.find((entry) => entry.id === raw.kind)?.id;
  const kept = (raw.devices && typeof raw.devices === 'object' ? raw.devices : {}) as Record<string, unknown>;
  const devices = tidy(Object.fromEntries(DEVICES.map(([device]) => [device, screenOnly(kept[device])])));
  return {
    ...sane({ ...raw, mode: info.readerMode ?? undefined, fit: info.readerFit ?? undefined }),
    ...(kind ? { kind } : {}),
    ...(devices ? { devices } : {}),
  };
}

/** The devices that keep something, or nothing when none does. */
function tidy(devices: Partial<Record<Device, Partial<Prefs>>>): Own['devices'] {
  const out = Object.fromEntries(Object.entries(devices).filter(([, kept]) => kept && Object.keys(kept).length));
  return Object.keys(out).length ? out : undefined;
}

/** What a title keeps once `patch` is laid over it: the BY_DEVICE settings for this kind of device alone. */
export function keep(own: Own, patch: Partial<Prefs>, device: Device = thisDevice()): Own {
  const [shared, mine] = part(patch);
  const out = merge(own, shared);
  if (!Object.keys(mine).length) return out;
  return merge(out, { devices: tidy({ ...own.devices, [device]: merge(own.devices?.[device] ?? {}, mine) }) });
}

/** How a title is read: as its kind is, then as it says for itself, on every device and then on this one. */
export function resolve(kind: Kind, own: Own, device: Device = thisDevice()): Prefs {
  const { kind: _, devices, ...shared } = own;
  return { ...profile(kind, device), ...shared, ...(byDevice() ? devices?.[device] : {}) };
}

// ---------- what the settings come to ----------

/** The CSS filter the pages wear, or `none`. Sharpening is the SVG filter the reader draws, by its id. */
export function filterOf(p: Prefs): string {
  const parts = [
    p.sharpen > 0 && 'url(#mango-sharpen)',
    p.brightness !== 100 && `brightness(${p.brightness}%)`,
    p.contrast !== 100 && `contrast(${p.contrast}%)`,
    p.saturation !== 100 && `saturate(${p.saturation}%)`,
    p.hue !== 0 && `hue-rotate(${p.hue}deg)`,
    p.sepia !== 0 && `sepia(${p.sepia}%)`,
    p.grayscale && 'grayscale(1)',
    p.invert && 'invert(1)',
  ].filter(Boolean);
  return parts.join(' ') || 'none';
}

/** What a tap at `x`, `y` asks for, both from 0 to 1 across and down the page area. */
export function zone(p: Prefs, x: number, y: number): 'next' | 'prev' | 'menu' {
  let hit: 'next' | 'prev' | 'menu' = 'menu';
  if (p.zones === 'sides') {
    // Along the way the pages go: across for a book or a sideways strip, down for a column.
    const along = p.mode === 'vertical' || p.mode === 'webtoon' ? y : p.mode === 'rtl' ? 1 - x : x;
    hit = along > 0.7 ? 'next' : along < 0.3 ? 'prev' : 'menu';
  } else if (p.zones === 'kindle') {
    hit = y < 0.2 ? 'menu' : x < 0.3 ? 'prev' : 'next';
  } else if (p.zones === 'l') {
    hit = y < 0.25 || (x < 0.3 && y < 0.75) ? 'prev' : y > 0.75 || x > 0.7 ? 'next' : 'menu';
  }
  if (p.flip && hit !== 'menu') return hit === 'next' ? 'prev' : 'next';
  return hit;
}

/** The kernel of the sharpening filter: the center pixel against its four neighbors. */
export function sharpenKernel(amount: number): string {
  const k = (amount / 100) * 1.2;
  return `0 ${-k} 0 ${-k} ${1 + 4 * k} ${-k} 0 ${-k} 0`;
}

// ---------- the keys ----------

export type Action =
  | 'next'
  | 'prev'
  | 'menu'
  | 'settings'
  | 'auto'
  | 'faster'
  | 'slower'
  | 'spread'
  | 'fit'
  | 'zoomIn'
  | 'zoomOut'
  | 'zoomReset'
  | 'mark'
  | 'nextChapter'
  | 'prevChapter'
  | 'retry'
  | 'keys';

/** What each key does unless the owner says otherwise. Arrows, Space, Home, End and Escape always do what they do. */
export const ACTIONS: { id: Action; label: string; keys: string[] }[] = [
  { id: 'next', label: 'Scroll forward or next page', keys: ['j', 'PageDown'] },
  { id: 'prev', label: 'Scroll back or previous page', keys: ['k', 'PageUp'] },
  { id: 'nextChapter', label: 'Next chapter', keys: ['n'] },
  { id: 'prevChapter', label: 'Previous chapter', keys: ['p'] },
  { id: 'menu', label: 'Toggle controls', keys: ['m', 'Enter'] },
  { id: 'settings', label: 'Open reader settings', keys: ['s'] },
  { id: 'auto', label: 'Toggle auto-scroll', keys: ['a'] },
  { id: 'faster', label: 'Increase auto-scroll speed', keys: [']'] },
  { id: 'slower', label: 'Decrease auto-scroll speed', keys: ['['] },
  { id: 'spread', label: 'Toggle two-page view', keys: ['d'] },
  { id: 'fit', label: 'Cycle page fit', keys: ['f'] },
  { id: 'zoomIn', label: 'Zoom in', keys: ['+', '='] },
  { id: 'zoomOut', label: 'Zoom out', keys: ['-'] },
  { id: 'zoomReset', label: 'Reset zoom', keys: ['0'] },
  { id: 'mark', label: 'Save this page', keys: ['b'] },
  { id: 'retry', label: 'Reload failed pages', keys: ['r'] },
  { id: 'keys', label: 'Show keyboard shortcuts', keys: ['?'] },
];

/** Keys that keep their own work whatever is set: moving about, and leaving. */
export const FIXED = ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', ' ', 'Home', 'End', 'Escape', 'Tab'];

/** A key as it is stored and matched: a letter in lower case. */
export function keyName(key: string): string {
  return key.length === 1 ? key.toLowerCase() : key;
}

/** Each key to what it does, with the owner's own keys (`reader.keys`) in place of the shipped ones. */
export function keymap(): Map<string, Action> {
  const own = pref<Partial<Record<Action, string[]>>>('reader.keys', {});
  const map = new Map<string, Action>();
  for (const action of ACTIONS) for (const key of own[action.id] ?? action.keys) map.set(keyName(key), action.id);
  return map;
}
