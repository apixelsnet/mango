// Every color of a screen is worked out from the three a reader picks (src/lib/colors.ts), so
// what must be readable is checked for the themes Mango ships and for many nobody has seen.
// No browser is needed: these run in Node, beside the browser tests.

import { expect, test } from '@playwright/test';
import { AREAS, contrast, mix, print, quiet, readable } from '../src/lib/colors';

// As in PRESETS and SPOTS of src/lib/theme.svelte.ts, which only runs in a browser.
const THEMES: [string, string, string][] = [
  ['Paper', '#F1F1EC', '#111111'],
  ['Newsprint', '#E2E1DA', '#1A1A18'],
  ['Sepia', '#EDE1C9', '#2A2017'],
  ['Midnight', '#151513', '#F1F1EC'],
  ['Ink blue', '#0F1A2B', '#E9EEF7'],
  ['OLED black', '#000000', '#F5F5F0'],
];
const SPOTS = ['#FFC400', '#FF8A1F', '#FF6B8B', '#6EE7B7', '#6CC4FF', '#B9A2FF'];

/** The same colors on every run. */
let seed = 11;
const chance = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const color = () => '#' + Array.from({ length: 3 }, () => Math.floor(chance() * 256).toString(16).padStart(2, '0')).join('');

/** Everything a reader reads, on what it stands on. */
function read(paper: string, ink: string, spot: string, sections: boolean): [string, number, number][] {
  const p = print(paper, ink, spot, sections);
  const own = contrast(paper, ink);
  const found: [string, number, number][] = [
    ['the words on the band', contrast(spot, p.onSpot), 4.5],
    ['a button on the band', contrast(p.onSpot, p.offSpot), 4.5],
    ['the menu', contrast(p.bar, p.onBar), Math.min(4.5, own)],
    ['today', contrast(p.today, ink), Math.min(7, own)],
    ['quiet words today', contrast(p.today, quiet(p.today, ink, 0.8)), Math.min(4.5, own)],
    ['a panel', contrast(p.surface, ink), Math.min(7, own)],
  ];
  for (const area of AREAS) {
    found.push([`the books bound for ${area}`, contrast(p.cloths[area], paper), Math.min(3, own)]);
    found.push([`the words in ${area}`, contrast(p.papers[area], ink), Math.min(7, own)]);
    found.push([`quiet words in ${area}`, contrast(p.papers[area], quiet(p.papers[area], ink, 0.68)), Math.min(4.5, own)]);
    found.push([`the open tab of ${area}`, contrast(p.tabs[area], p.bar), Math.min(7, own)]);
  }
  return found;
}

// Colors are rounded to 1 in 255, which may cost a hair.
const HAIR = 0.02;

test.describe('the colors a theme is printed with', () => {
  test('every theme reads with every accent', () => {
    for (const [name, paper, ink] of THEMES)
      for (const spot of SPOTS)
        for (const sections of [true, false])
          for (const [what, has, needs] of read(paper, ink, spot, sections)) expect(has, `${name}, ${spot}: ${what}`).toBeGreaterThanOrEqual(needs - HAIR);
  });

  test('colors of the reader’s own never read worse than the two picked', () => {
    for (let i = 0; i < 400; i++) {
      const [paper, ink, spot] = [color(), color(), color()];
      for (const [what, has, needs] of read(paper, ink, spot, true)) expect(has, `${paper} ${ink} ${spot}: ${what}`).toBeGreaterThanOrEqual(needs - HAIR);
    }
  });

  test('without section colors every part is on the theme’s own paper', () => {
    for (const [, paper, ink] of THEMES) for (const area of AREAS) expect(print(paper, ink, SPOTS[0], false).papers[area]).toBe(paper);
  });

  test('a cover’s color is moved until the name on it reads', () => {
    for (let i = 0; i < 400; i++) {
      const [back, text] = [color(), chance() > 0.5 ? '#ffffff' : '#111111'];
      expect(contrast(readable(back, text), text), `${back} under ${text}`).toBeGreaterThanOrEqual(4.5 - HAIR);
    }
  });

  test('mixing none or all of a color gives one of the two', () => {
    expect(mix('#102030', '#ffffff', 0)).toBe('#102030');
    expect(mix('#102030', '#ffffff', 1)).toBe('#ffffff');
  });
});
