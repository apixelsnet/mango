// The theme: three colors picked by the owner, the rest derived.
// See docs/features/07-themes.md.

import { AREAS, contrast, luminance, mix, print, quiet, type Area } from './colors';
import { prefs, setPref } from './prefs.svelte';

export type Palette = { paper: string; ink: string; surface: string };

/** How Mango is drawn. Obi: paper bands, section papers, spines. Classic: ink boxes and hard shadows. */
export type Design = 'obi' | 'classic';

export type Theme = {
  design: Design;
  /** Which of the two palettes shows: the system's choice, or one fixed. */
  follow: 'system' | 'light' | 'dark';
  /** A preset name, or "Custom". */
  light: string;
  dark: string;
  spot: string;
  custom: { paper: string; ink: string };
  /** Classic only: the hard shadows. */
  shadows: boolean;
  /** Obi only: a paper of its own for each part of Mango. */
  sections: boolean;
  dots: boolean;
};

export const DESIGNS: [Design, string][] = [
  ['obi', 'Obi'],
  ['classic', 'Classic'],
];

export const PRESETS: Record<string, Palette> = {
  Paper: { paper: '#F1F1EC', ink: '#111111', surface: '#FFFFFF' },
  Newsprint: { paper: '#E2E1DA', ink: '#1A1A18', surface: '#F2F1EA' },
  Sepia: { paper: '#EDE1C9', ink: '#2A2017', surface: '#F7EEDB' },
  Midnight: { paper: '#151513', ink: '#F1F1EC', surface: '#232320' },
  'Ink blue': { paper: '#0F1A2B', ink: '#E9EEF7', surface: '#18263B' },
  'OLED black': { paper: '#000000', ink: '#F5F5F0', surface: '#141414' },
};

export const SPOTS: Record<string, string> = {
  Mango: '#FFC400',
  Tangerine: '#FF8A1F',
  Guava: '#FF6B8B',
  Mint: '#6EE7B7',
  Sky: '#6CC4FF',
  Lilac: '#B9A2FF',
};

export const DEFAULT_THEME: Theme = {
  design: 'obi',
  // Day until the reader picks otherwise; System and Night are a choice in Settings.
  follow: 'light',
  light: 'Paper',
  dark: 'Midnight',
  spot: '#FFC400',
  custom: { paper: '#F1F1EC', ink: '#111111' },
  shadows: true,
  sections: true,
  dots: true,
};

const KEY = 'mango.theme';
const system = matchMedia('(prefers-color-scheme: dark)');

export const isHex = (value: unknown): value is string => typeof value === 'string' && /^#[0-9a-fA-F]{6}$/.test(value);

/** Fills in what is missing or broken, so a half-saved or hand-edited theme still works. */
export function sound(raw: unknown): Theme {
  const t = { ...DEFAULT_THEME, ...(raw && typeof raw === 'object' ? (raw as Partial<Theme>) : {}) };
  const known = (name: unknown) => name === 'Custom' || (typeof name === 'string' && name in PRESETS);
  return {
    design: t.design === 'classic' ? 'classic' : 'obi',
    follow: t.follow === 'system' || t.follow === 'dark' ? t.follow : 'light',
    light: known(t.light) ? t.light : DEFAULT_THEME.light,
    dark: known(t.dark) ? t.dark : DEFAULT_THEME.dark,
    spot: isHex(t.spot) ? t.spot : DEFAULT_THEME.spot,
    custom: isHex(t.custom?.paper) && isHex(t.custom?.ink) ? { paper: t.custom.paper, ink: t.custom.ink } : DEFAULT_THEME.custom,
    shadows: t.shadows !== false,
    sections: t.sections !== false,
    dots: t.dots !== false,
  };
}

export function palette(theme: Theme, name: string): Palette {
  if (name !== 'Custom') return PRESETS[name] ?? PRESETS.Paper;
  const { paper, ink } = theme.custom;
  const light = luminance(paper) > 0.4;
  return { paper, ink, surface: light ? mix(paper, '#FFFFFF', 0.6) : mix(paper, ink, 0.08) };
}

function stored(): Theme {
  try {
    return sound(JSON.parse(localStorage.getItem(KEY) ?? 'null'));
  } catch {
    return DEFAULT_THEME;
  }
}

export const theme = $state<{ value: Theme }>({ value: stored() });

/** Whether Obi is the design on screen: for the parts that are built another way, not only drawn. */
export const banded = () => theme.value.design === 'obi';

/** The palette name in use right now. */
export function activeName(t: Theme = theme.value): string {
  const dark = t.follow === 'dark' || (t.follow === 'system' && system.matches);
  return dark ? t.dark : t.light;
}

/** The part of Mango on screen: with Obi it decides the paper. */
let area: Area = 'library';

/** Tells which part of Mango is on screen (App.svelte). Answers whether that changed the paper. */
export function setArea(next: Area): boolean {
  if (next === area) return false;
  const before = document.documentElement.style.getPropertyValue('--paper');
  area = next;
  apply();
  return document.documentElement.style.getPropertyValue('--paper') !== before;
}

/** What only Obi is drawn with; Classic takes these off again. */
function obi(t: Theme, colors: Palette): Record<string, string> {
  const p = print(colors.paper, colors.ink, t.spot, t.sections);
  const paper = p.papers[area];
  return {
    '--paper': paper,
    '--surface': activeName(t) === 'Custom' ? p.surface : colors.surface,
    '--on-spot': p.onSpot,
    '--bar': p.bar,
    '--off-spot': p.offSpot,
    '--edge': p.edge,
    '--rays': p.rays,
    '--on-bar': p.onBar,
    '--fill': p.fill,
    '--quiet': quiet(paper, colors.ink, 0.68),
    '--rule': mix(paper, colors.ink, 0.24),
    '--hair': p.dark ? 'rgb(255 255 255 / 0.2)' : 'rgb(0 0 0 / 0.3)',
    '--today': p.today,
    '--today-quiet': quiet(p.today, colors.ink, 0.8),
    '--today-rule': mix(p.today, colors.ink, 0.3),
    ...Object.fromEntries(AREAS.flatMap((id) => [[`--tab-${id}`, p.tabs[id]], [`--cloth-${id}`, p.cloths[id]]])),
  };
}

export function apply(t: Theme = theme.value) {
  const colors = palette(t, activeName(t));
  const root = document.documentElement;
  const night = luminance(colors.paper) < luminance(colors.ink);
  const plain: Record<string, string> = {
    '--paper': colors.paper,
    '--ink': colors.ink,
    '--surface': colors.surface,
    '--spot': t.spot,
    // Text on the spot color is whichever of dark and light reads better.
    '--on-spot': contrast(t.spot, '#111111') >= contrast(t.spot, '#FFFFFF') ? '#111111' : '#FFFFFF',
    // A phone draws its own clock in white over an app opened from its home screen: the band behind it is the darker of the two.
    '--bar': night ? colors.paper : colors.ink,
  };
  const extra = obi(t, colors);
  for (const [name, value] of Object.entries(t.design === 'obi' ? { ...plain, ...extra } : plain)) root.style.setProperty(name, value);
  if (t.design !== 'obi') for (const name of Object.keys(extra)) if (!(name in plain)) root.style.removeProperty(name);
  for (const meta of document.querySelectorAll('meta[name="theme-color"]')) meta.setAttribute('content', root.style.getPropertyValue('--paper'));
  root.style.colorScheme = luminance(colors.paper) < 0.4 ? 'dark' : 'light';
  root.dataset.themed = 'yes';
  root.dataset.design = t.design;
  root.dataset.shadows = t.shadows ? 'on' : 'off';
  root.dataset.dots = t.dots ? 'on' : 'off';
}

function remember() {
  try {
    localStorage.setItem(KEY, JSON.stringify(theme.value));
  } catch {
    // Private windows may refuse storage; the server copy still holds.
  }
}

export function initTheme() {
  apply();
  system.addEventListener('change', () => apply());
}

/** The server's copy wins once it arrives: it is the one every device shares. */
export function adoptServerTheme() {
  if (prefs.values.theme === undefined) return;
  theme.value = sound(prefs.values.theme);
  remember();
  apply();
}

/** Shows a theme at once and saves it. One Mango does not take goes back to the one before. */
export async function saveTheme(next: Theme) {
  const before = theme.value;
  const mine = sound(next);
  const show = (which: Theme) => {
    theme.value = which;
    remember();
    apply();
  };
  show(mine);
  const shown = theme.value;
  try {
    await setPref('theme', mine);
  } catch (e) {
    if (theme.value === shown) prefs.values.theme === undefined ? show(before) : adoptServerTheme();
    throw e;
  }
}
