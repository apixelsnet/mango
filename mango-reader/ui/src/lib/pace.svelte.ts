// How fast pages arrive on this connection, so a slow one loads more of them ahead. Read from
// the browser's own timing of each page it fetched over the network: a page it already kept
// costs nothing and says nothing about the connection, so it is left out.

const PAGE = /\/api\/chapters\/\d+\/pages\/\d+/;
/** How many of the latest pages are looked at. */
const KEPT = 8;
/** Fewer than this says nothing yet. */
const ENOUGH = 3;
/** Median times, in milliseconds, past which a connection counts as slow and as very slow. */
const SLOW = 1000;
const VERY_SLOW = 2500;

const recent: number[] = [];
export const pace = $state({ level: 0 });

/** Takes in how long one page took. */
export function timed(ms: number) {
  recent.push(ms);
  if (recent.length > KEPT) recent.shift();
  if (recent.length < ENOUGH) return;
  const sorted = [...recent].sort((a, b) => a - b);
  const median = sorted[Math.floor(sorted.length / 2)];
  const level = median > VERY_SLOW ? 2 : median > SLOW ? 1 : 0;
  if (level !== pace.level) pace.level = level;
}

/** How many pages a paged reader loads ahead: the reader's own number, more on a slow connection. */
export const aheadFor = (base: number) => Math.min(10, base + pace.level * 2);

/** How far past the screen a strip keeps its images, in percent of the screen: 250, more on a slow connection. */
export const marginFor = () => 250 + pace.level * 150;

let watching = false;
/** Starts listening to page timings, once. Where the browser cannot tell, nothing changes. */
export function watchPace() {
  if (watching || typeof PerformanceObserver === 'undefined') return;
  watching = true;
  try {
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries() as PerformanceResourceTiming[]) {
        if (!PAGE.test(entry.name) || entry.responseEnd <= 0) continue;
        // Kept by the browser, or answered from a copy kept on this device: no network crossed.
        const worker = entry.workerStart > 0;
        if (!worker && entry.transferSize === 0) continue;
        const ms = entry.responseEnd - entry.startTime;
        if (worker && entry.transferSize === 0 && ms < 20) continue;
        timed(ms);
      }
    }).observe({ type: 'resource', buffered: true });
  } catch {
    // An old browser without resource timing: the reader's own number stays.
  }
}
