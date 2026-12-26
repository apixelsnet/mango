// The color of a book's back. It is the one its cover shows most of, so that a title is known
// by it on the shelf. The cover is read in the browser, once it is there anyway: no request more,
// but for the little shelves of the categories, whose covers may not have been on the screen.

import { SvelteMap } from 'svelte/reactivity';
import { luminance, mix, readable } from '../colors';
import { pref } from '../prefs.svelte';
import { hash, smallCover } from '../util';

export type Back = { back: string; text: string };

/** For a title without a cover, and until its cover has come. */
const PRINTS: Back[] = [
  { back: '#1b2150', text: '#ffd9a0' },
  { back: '#0f5b5f', text: '#c6ebe4' },
  { back: '#b0452e', text: '#fbe7cb' },
  { back: '#1f3a34', text: '#f3e2b0' },
  { back: '#3c2a62', text: '#ffcfae' },
  { back: '#9c4720', text: '#fbe3c4' },
  { back: '#1d3450', text: '#a9dce3' },
  { back: '#7b1f33', text: '#fbd3c6' },
];
export const printOf = (title: string): Back => PRINTS[hash(title) % PRINTS.length];

// Kept as long as the page lives, by the cover's address, which changes with the cover.
const known = new SvelteMap<string, Back>();

export const backOf = (src: string | null, title: string): Back => (src && known.get(src)) || printOf(title);

const [WIDE, HIGH] = [16, 24];
let pen: CanvasRenderingContext2D | null | undefined;

// Reading a picture decodes it, so it waits for a moment in which nothing else is done.
const waiting = new Map<string, HTMLImageElement>();
const soon = (run: () => void) => ('requestIdleCallback' in window ? requestIdleCallback(run, { timeout: 2000 }) : setTimeout(run, 60));

/** Reads the color off a cover that has loaded, when there is time. */
export function readBack(src: string, picture: HTMLImageElement) {
  if (known.has(src) || waiting.has(src)) return;
  waiting.set(src, picture);
  if (waiting.size === 1) soon(readNext);
}

// Covers fetched for their color alone: once each, a few at a time, after what the page itself needs.
const AT_ONCE = 4;
const asked = new Set<string>();
const line: string[] = [];
let going = 0;

/** Sees to it that a title's color is its cover's own, where its cover is not shown. */
export function wantBack(src: string | null) {
  if (!src || known.has(src) || asked.has(src)) return;
  asked.add(src);
  line.push(src);
  fetchNext();
}

function fetchNext() {
  while (going < AT_ONCE && line.length) {
    const src = line.shift()!;
    const picture = new Image();
    picture.fetchPriority = 'low';
    picture.onload = picture.onerror = () => {
      going--;
      if (picture.naturalWidth) readBack(src, picture);
      fetchNext();
    };
    going++;
    picture.src = smallCover(src);
  }
}

function readNext() {
  const [next] = waiting;
  if (!next) return;
  waiting.delete(next[0]);
  read(...next);
  if (waiting.size) soon(readNext);
}

function read(src: string, picture: HTMLImageElement) {
  if (pen === undefined) {
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = [WIDE, HIGH];
    pen = canvas.getContext('2d', { willReadFrequently: true });
  }
  if (!pen || !picture.naturalWidth) return;
  try {
    pen.clearRect(0, 0, WIDE, HIGH);
    pen.drawImage(picture, 0, 0, WIDE, HIGH);
    known.set(src, dress(mostOf(pen.getImageData(0, 0, WIDE, HIGH).data)));
  } catch {
    // A picture the browser does not let be read keeps the printed color.
  }
}

/** The color there is most of. A lively one counts for more than a gray: it is what the eye remembers. */
export function mostOf(pixels: Uint8ClampedArray): string {
  const heaps = new Map<number, { weight: number; sum: [number, number, number] }>();
  for (let i = 0; i < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    const rgb = [pixels[i], pixels[i + 1], pixels[i + 2]] as const;
    const [hi, lo] = [Math.max(...rgb), Math.min(...rgb)];
    const lively = hi ? (hi - lo) / hi : 0;
    const weight = 0.25 + lively * (hi / 255);
    // Eight steps of each channel: near colors share a heap.
    const heap = ((rgb[0] >> 5) << 6) | ((rgb[1] >> 5) << 3) | (rgb[2] >> 5);
    const at = heaps.get(heap) ?? { weight: 0, sum: [0, 0, 0] };
    at.weight += weight;
    rgb.forEach((c, k) => (at.sum[k] += c * weight));
    heaps.set(heap, at);
  }
  const best = [...heaps.values()].sort((a, b) => b.weight - a.weight)[0];
  if (!best) return '#444444';
  return '#' + best.sum.map((c) => Math.round(c / best.weight).toString(16).padStart(2, '0')).join('');
}

/** Gives a color its text, light or dark with a touch of the color itself, and makes sure it reads. */
export function dress(color: string): Back {
  const text = luminance(color) < 0.4 ? mix('#ffffff', color, 0.14) : mix('#111111', color, 0.14);
  return { back: readable(color, text), text };
}

/** From this many chapters on, a book stands a step taller. */
const STEPS = [25, 60, 120, 250];
/** How tall a book stands for its chapters, from 0 to 1 in five steps: on the little shelves of the categories. */
export const level = (chapters: number) => STEPS.filter((from) => chapters >= from).length / STEPS.length;
/** The same for the books of the library itself, which are all of one size unless Settings › Library says otherwise. */
export const stand = (chapters: number) => (pref('library.tall', false) ? level(chapters) : 0.5);
