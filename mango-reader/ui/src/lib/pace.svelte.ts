// How fast pages arrive on this connection, so a slow one loads more of them ahead. Timed by the
// reader itself, from asking for a page to the image having loaded, the same way in every browser
// (the browser's own resource timings are blank for images in some engines). A page the browser
// already kept comes at once and says nothing about the connection, so it is left out.

/** How many of the latest pages are looked at. */
const KEPT = 8;
/** Fewer than this says nothing yet. */
const ENOUGH = 3;
/** Faster than this, in milliseconds, a page came from the browser's own copy. */
const KEPT_BY_BROWSER = 25;
/** Median times, in milliseconds, past which a connection counts as slow and as very slow. */
const SLOW = 1000;
const VERY_SLOW = 2500;

const recent: number[] = [];
export const pace = $state({ level: 0 });

/** Takes in how long one page took. */
export function timed(ms: number) {
  if (ms < KEPT_BY_BROWSER) return;
  recent.push(ms);
  if (recent.length > KEPT) recent.shift();
  if (recent.length < ENOUGH) return;
  const sorted = [...recent].sort((a, b) => a - b);
  const median = sorted[Math.floor(sorted.length / 2)];
  const level = median > VERY_SLOW ? 2 : median > SLOW ? 1 : 0;
  if (level !== pace.level) pace.level = level;
}

/** Starts timing a page; call what it gives back once the page has loaded. */
export function stopwatch(): () => void {
  const from = performance.now();
  return () => timed(performance.now() - from);
}

/** Times an image element from when it is put in the page to its load. */
export function timing(node: HTMLImageElement) {
  const done = stopwatch();
  node.addEventListener('load', done, { once: true });
  return { destroy: () => node.removeEventListener('load', done) };
}

/** How many pages a paged reader loads ahead: the reader's own number, more on a slow connection. */
export const aheadFor = (base: number) => Math.min(10, base + pace.level * 2);

/** How far past the screen a strip keeps its images, in percent of the screen: 250, more on a slow connection. */
export const marginFor = () => 250 + pace.level * 150;
