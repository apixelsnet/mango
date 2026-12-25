// Every color of a screen, worked out from the three a reader picks: paper, ink and spot.
// Plain functions with nothing of the browser in them, so they are tested on their own
// (e2e/colors.spec.ts). See docs/features/07-themes.md.

function channels(hex: string): number[] {
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

export function luminance(hex: string): number {
  const [r, g, b] = channels(hex).map((c) => {
    const v = c / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** WCAG contrast ratio, 1 to 21. */
export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** `a` with a share of `b` in it, from 0 to 1. */
export function mix(a: string, b: string, share: number): string {
  const [from, to] = [channels(a), channels(b)];
  return '#' + from.map((c, i) => Math.round(c + (to[i] - c) * share).toString(16).padStart(2, '0')).join('');
}

/** The parts of Mango that are printed on paper of their own. */
export const AREAS = ['library', 'updates', 'browse', 'downloads', 'history'] as const;
export type Area = (typeof AREAS)[number];

type Hue = Exclude<Area, 'library'> | 'today';
const HUES: Record<'light' | 'dark', Record<Hue, string>> = {
  light: { updates: '#ff8399', browse: '#79c985', downloads: '#62abfd', history: '#a88dec', today: '#e2596b' },
  dark: { updates: '#ff3d6e', browse: '#15af53', downloads: '#0c8bff', history: '#8b55ff', today: '#d8485f' },
};

/** What the books in Stats are bound in: a full color of the part they tell of. */
const CLOTHS: Record<Exclude<Area, 'library'>, string> = { updates: '#c93d55', browse: '#2a8653', downloads: '#2a6bbd', history: '#6a4bc0' };

/** A full color that stands out from the paper, 3:1 or more, as a shape without words must. */
export function bound(paper: string, hue: string): string {
  const away = contrast(paper, '#000000') > contrast(paper, '#ffffff') ? '#000000' : '#ffffff';
  let k = 0;
  while (k < 1 && contrast(mix(hue, away, k), paper) < 3) k += 0.02;
  return mix(hue, away, Math.min(1, k));
}

/** A color laid on the paper, as strong as the text on it allows: 7:1, or what the reader's own two colors give. */
export function tinted(paper: string, ink: string, hue: string, share: number): string {
  const need = Math.min(7, contrast(paper, ink));
  let k = share;
  while (k > 0 && contrast(mix(paper, hue, k), ink) < need) k -= 0.01;
  return k > 0 ? mix(paper, hue, k) : paper;
}

/** Text that steps back, but never under 4.5:1 while the ink itself is over it. */
export function quiet(paper: string, ink: string, share: number): string {
  let k = share;
  while (k < 1 && contrast(mix(paper, ink, k), paper) < 4.5) k += 0.02;
  return mix(paper, ink, Math.min(1, k));
}

/** A color darkened or lightened just until the text on it reads. */
export function readable(back: string, text: string): string {
  const away = luminance(text) > luminance(back) ? '#000000' : '#ffffff';
  let k = 0;
  while (k < 1 && contrast(mix(back, away, k), text) < 4.5) k += 0.02;
  return mix(back, away, Math.min(1, k));
}

export type Print = {
  dark: boolean;
  /** Text on the band, and what a button on it is written in. */
  onSpot: string;
  offSpot: string;
  /** The lines over the band, and its two rules. */
  rays: string;
  edge: string;
  /** The menu: its ground, what is written on it, and a tab that is not open. */
  bar: string;
  onBar: string;
  fill: string;
  /** The paper of each part, and the edge its tab shows of it. */
  papers: Record<Area, string>;
  tabs: Record<Area, string>;
  /** The day that is not over yet, in Updates. */
  today: string;
  cloths: Record<Area, string>;
  surface: string;
};

/** What a theme is printed with. `sections` gives each part of Mango a paper of its own. */
export function print(paper: string, ink: string, spot: string, sections = true): Print {
  const dark = luminance(paper) < luminance(ink);
  const [low, high] = dark ? [paper, ink] : [ink, paper];
  const hues = HUES[dark ? 'dark' : 'light'];
  const on = <T>(make: (area: Exclude<Area, 'library'>) => T, plain: T) =>
    Object.fromEntries(AREAS.map((area) => [area, sections && area !== 'library' ? make(area) : plain])) as Record<Area, T>;
  const papers = on((area) => tinted(paper, ink, hues[area], dark ? 0.12 : 0.3), paper);
  // The tabs keep their light paper at night too, so that the open one is easy to find.
  const tabs = on((area) => tinted(high, low, HUES.light[area], 0.3), high);
  const today = sections ? tinted(papers.updates, ink, hues.today, dark ? 0.14 : 0.27) : paper;
  // Dark or white on the band, whichever reads better, and full black where near-black is not enough.
  let onSpot = contrast(spot, '#111111') >= contrast(spot, '#ffffff') ? '#111111' : '#ffffff';
  if (contrast(spot, onSpot) < 4.5) onSpot = contrast(spot, '#000000') >= contrast(spot, '#ffffff') ? '#000000' : '#ffffff';
  const offSpot = onSpot === '#ffffff' ? '#111111' : '#ffffff';
  return {
    dark,
    onSpot,
    offSpot,
    // Lines over the band go dark or light, whichever leaves its words clearer.
    rays: contrast(spot, onSpot) >= 7 ? onSpot : offSpot,
    // Ink by day. At night the band shines alone, unless its color is close to the paper.
    edge: dark && [today, ...Object.values(papers)].every((p) => contrast(spot, p) >= 3) ? paper : ink,
    bar: low,
    onBar: high,
    fill: mix(low, high, 0.12),
    papers,
    tabs,
    today,
    cloths: Object.fromEntries(AREAS.map((area) => [area, sections && area !== 'library' ? bound(paper, CLOTHS[area]) : ink])) as Record<Area, string>,
    surface: luminance(paper) > 0.4 ? tinted(paper, ink, '#ffffff', 0.6) : tinted(paper, ink, ink, 0.08),
  };
}
