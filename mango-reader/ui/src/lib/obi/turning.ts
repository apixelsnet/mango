// A page of the reader turned as paper is: over its spine, with the next one already beneath.
// What turns is a copy laid over the reader for as long as it takes; the page itself is there at
// once, so nothing waits for it and a second press only cuts it short.

import { moves } from './moving';

export type Way = 1 | -1;
type Place = { x: number; y: number; w: number; h: number };
type Page = { img: HTMLImageElement; at: Place };

/** Turned faster than this, pages are leafed through: they change without turning. */
const LEAFING = 220;
/** How long the old page stays for a new one that is not there yet. */
const PATIENCE = 160;
const LIFT = 'cubic-bezier(0.45, 0.05, 0.8, 0.6)';
const LAY = 'cubic-bezier(0.2, 0.5, 0.4, 1)';

let last = 0;
let drop: (() => void) | null = null;

/** Where a picture is drawn, in hundredths of the stage: its element may be larger than it. */
function placeOf(img: HTMLImageElement, stage: DOMRect): Place {
  const box = img.getBoundingClientRect();
  const { objectFit, objectPosition } = getComputedStyle(img);
  let [w, h] = [box.width, box.height];
  if (objectFit === 'contain') {
    const size = Math.min(w / img.naturalWidth, h / img.naturalHeight);
    [w, h] = [img.naturalWidth * size, img.naturalHeight * size];
  }
  const side = objectFit === 'contain' ? parseFloat(objectPosition) / 100 : 0;
  const x = box.left - stage.left + (box.width - w) * side;
  const y = box.top - stage.top + (box.height - h) / 2;
  return { x: (x / stage.width) * 100, y: (y / stage.height) * 100, w: (w / stage.width) * 100, h: (h / stage.height) * 100 };
}

/** The pages up, from left to right. */
function pagesOn(stage: HTMLElement): Page[] {
  const box = stage.getBoundingClientRect();
  return [...stage.querySelectorAll('img')].filter((img) => img.complete && img.naturalWidth).map((img) => ({ img, at: placeOf(img, box) })).sort((a, b) => a.at.x - b.at.x);
}

/** A copy of a page, and the shade that falls on it as it turns. Its edge shows on a page of the same color. */
function copy({ img, at }: Page, layer: HTMLElement) {
  const page = document.createElement('div');
  page.style.cssText = `position:absolute;left:${at.x}%;top:${at.y}%;width:${at.w}%;height:${at.h}%;overflow:hidden;backface-visibility:hidden;outline:1px solid rgb(128 128 128 / 0.6)`;
  const picture = img.cloneNode() as HTMLImageElement;
  const { filter, imageRendering } = getComputedStyle(img);
  picture.removeAttribute('class');
  picture.alt = '';
  picture.style.cssText = `display:block;width:100%;height:100%;filter:${filter};image-rendering:${imageRendering}`;
  const shade = document.createElement('div');
  shade.style.cssText = 'position:absolute;inset:0;background:#000;opacity:0';
  page.append(picture, shade);
  layer.append(page);
  return { page, shade };
}

const arrived = (stage: HTMLElement) =>
  Promise.race([Promise.all([...stage.querySelectorAll('img')].map((img) => img.decode().catch(() => {}))).then(() => true), new Promise<boolean>((done) => setTimeout(() => done(false), PATIENCE))]);

/**
 * Takes hold of the page that is up. Call what it gives once the next one is in its place, or
 * with false when it turned out to be the same page.
 */
export function turnOver(stage: HTMLElement, way: Way, how: 'rtl' | 'ltr' | 'vertical'): ((turned: boolean) => void) | null {
  const now = performance.now();
  const leafing = now - last < LEAFING;
  last = now;
  drop?.();
  const old = pagesOn(stage);
  if (leafing || !moves() || !old.length || !stage.parentElement) return null;

  const layer = document.createElement('div');
  layer.setAttribute('aria-hidden', 'true');
  layer.dataset.turning = '';
  layer.style.cssText = `position:absolute;inset:0;z-index:0;overflow:hidden;pointer-events:none;perspective:${Math.round(stage.clientWidth * 1.6 + 900)}px`;
  const held = old.map((page) => copy(page, layer));
  // Right over the pages: the tint, the page number and the bars stay on top of it.
  stage.after(layer);
  const runs: Animation[] = [];
  const end = () => {
    runs.forEach((run) => run.cancel());
    layer.remove();
    if (drop === end) drop = null;
  };
  drop = end;

  /** One page about one of its edges, from an angle to another. */
  function swing({ page, shade }: ReturnType<typeof copy>, edge: 'left' | 'right', from: number, to: number, timing: KeyframeAnimationOptions) {
    page.style.transformOrigin = `${edge} center`;
    const how: KeyframeAnimationOptions = { fill: 'both', ...timing };
    const dark = (angle: number) => Math.min(0.32, Math.abs(angle) / 280);
    runs.push(page.animate([{ transform: `rotateY(${from}deg)` }, { transform: `rotateY(${to}deg)` }], how), shade.animate([{ opacity: dark(from) }, { opacity: dark(to) }], how));
  }

  return async (turned) => {
    if (!turned || !(await arrived(stage)) || drop !== end) return void (drop === end && end());
    const next = pagesOn(stage);
    if (how === 'vertical') {
      // A sheet taken off the pile, or put back on it.
      const { page } = way > 0 ? held[0] : copy(next[0] ?? old[0], layer);
      const { y, h } = (way > 0 ? old[0] : (next[0] ?? old[0])).at;
      const gone = { transform: `translateY(${(-(y + h + 4) / h) * 100}%) rotate(-3deg)` };
      const there = { transform: 'none' };
      runs.push(page.animate(way > 0 ? [there, gone] : [gone, there], { duration: 340, easing: way > 0 ? LIFT : LAY, fill: 'both' }));
    } else {
      // Which way the paper goes on the screen, whatever way the book is read.
      const toLeft = (how === 'ltr') === way > 0;
      if (old.length === 2 && next.length === 2) {
        // The near page goes up to the spine, and its other side comes down over the far one.
        const [up, down] = toLeft ? [held[1], copy(next[0], layer)] : [held[0], copy(next[1], layer)];
        swing(up, toLeft ? 'left' : 'right', 0, toLeft ? -90 : 90, { duration: 190, easing: LIFT });
        swing(down, toLeft ? 'right' : 'left', toLeft ? 90 : -90, 0, { duration: 230, delay: 190, easing: LAY });
      } else {
        const spine = how === 'ltr' ? 'left' : 'right';
        const open = how === 'ltr' ? -96 : 96;
        if (way > 0) held.forEach((each) => swing(each, spine, 0, open, { duration: 340, easing: 'cubic-bezier(0.35, 0.1, 0.5, 0.9)' }));
        else next.forEach((each) => swing(copy(each, layer), spine, open, 0, { duration: 340, easing: LAY }));
      }
    }
    await Promise.allSettled(runs.map((run) => run.finished));
    end();
  };
}
