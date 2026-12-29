export function hash(text: string): number {
  let h = 0;
  for (let i = 0; i < text.length; i++) h = (h * 31 + text.charCodeAt(i)) >>> 0;
  return h;
}

/**
 * Puts text on the clipboard. Browsers offer the clipboard only to HTTPS pages and this
 * machine's own, so a Mango opened by its address on the network copies the old way.
 */
export async function copyText(text: string): Promise<boolean> {
  if (navigator.clipboard && window.isSecureContext) {
    return navigator.clipboard.writeText(text).then(
      () => true,
      () => false,
    );
  }
  const field = document.createElement('textarea');
  field.value = text;
  field.setAttribute('readonly', '');
  field.style.position = 'fixed';
  field.style.opacity = '0';
  document.body.append(field);
  field.select();
  try {
    return document.execCommand('copy');
  } catch {
    return false;
  } finally {
    field.remove();
  }
}

/** "3 h ago", from a time in seconds. */
export function ago(seconds: number): string {
  const diff = Math.max(0, Date.now() / 1000 - seconds);
  if (diff < 60) return 'just now';
  if (diff < 3600) return `${Math.floor(diff / 60)} min ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)} h ago`;
  if (diff < 86400 * 30) return `${Math.floor(diff / 86400)} d ago`;
  return new Date(seconds * 1000).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
}

/** A heading for a day: Today, Yesterday, or the date. From a time in seconds. */
export function dayLabel(seconds: number): string {
  const day = new Date(seconds * 1000);
  const start = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((start(new Date()) - start(day)) / 86_400_000);
  if (days === 0) return 'Today';
  if (days === 1) return 'Yesterday';
  return day.toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric', year: days > 300 ? 'numeric' : undefined });
}

/** Seconds since the epoch at the start of that day, to group by. */
export function dayKey(seconds: number): number {
  const d = new Date(seconds * 1000);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime() / 1000;
}

export const STATUS = ['Unknown', 'Ongoing', 'Completed', 'Licensed', 'Finished', 'Canceled', 'On hiatus'];

const names = typeof Intl.DisplayNames === 'function' ? new Intl.DisplayNames(undefined, { type: 'language' }) : null;

export function langName(code: string): string {
  if (code === 'all') return 'Multi';
  if (code === 'other') return 'Other';
  try {
    return names?.of(code) ?? code;
  } catch {
    return code;
  }
}

/** "Ch. 12.5" when the number is known, else the chapter's own name. */
export function chapterShort(chapter: { number: number; name: string }): string {
  return chapter.number >= 0 ? `Ch. ${+chapter.number.toFixed(2)}` : chapter.name;
}

/** Opens a chapter in the reader. `group` is the scanlation group to go on following, when the chapter is another one's, filling in for it. */
export const readAt = (chapter: number, group?: string) => `#/read/${chapter}${group === undefined ? '' : `?${new URLSearchParams({ group })}`}`;

/** "Chapter 41", or "Chapters 41–43". */
export function chapterRange({ from, to }: { from: number; to: number }): string {
  return from === to ? `Chapter ${from}` : `Chapters ${from}–${to}`;
}

/** Chapter numbers in order, runs of them joined: "1–3, 5, 7.5". At most `most` pieces. */
export function runs(numbers: number[], most = 8): string {
  const pieces: [number, number][] = [];
  for (const n of numbers) {
    const last = pieces[pieces.length - 1];
    if (last && n - last[1] <= 1) last[1] = n;
    else pieces.push([n, n]);
  }
  const shown = pieces.slice(0, most).map(([from, to]) => (from === to ? `${from}` : `${from}–${to}`));
  return shown.join(', ') + (pieces.length > most ? '…' : '');
}

/** Runs `run` each time the element comes near the viewport. For lists that load as they are scrolled. */
export function whenVisible(node: HTMLElement, run: () => void) {
  let current = run;
  const observer = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && current(), { rootMargin: '800px' });
  observer.observe(node);
  return {
    update(next: () => void) {
      current = next;
    },
    destroy() {
      observer.disconnect();
    },
  };
}

/** The address of a cover's small copy, as grids, lists and spines show it. */
export const smallCover = (src: string) => (/\/cover(\?|$)/.test(src) ? src + (src.includes('?') ? '&' : '?') + 'size=small' : src);

/** Gives a field the cursor as it comes up. `autofocus` does nothing while the button that was pressed for it still has the focus. */
export function takesFocus(node: HTMLElement, when = true) {
  if (when) node.focus();
}

/** Bytes the way a person reads them: "812 MB", "1.4 GB". Anything at all is at least 1 MB. */
export const sized = (bytes: number) =>
  bytes >= 1 << 30 ? `${(bytes / (1 << 30)).toFixed(1).replace(/\.0$/, '')} GB` : `${Math.max(bytes ? 1 : 0, Math.round(bytes / (1 << 20)))} MB`;

/**
 * Runs `run` every `ms` while the page is in view, and once more when it comes back into
 * view. A tab left open in the background then asks Mango nothing: on a hosted Mango that
 * lets an idle instance sleep. Returns what stops it.
 */
export function every(ms: number, run: () => void): () => void {
  let timer: ReturnType<typeof setInterval> | undefined;
  const start = () => {
    clearInterval(timer);
    timer = document.hidden ? undefined : setInterval(run, ms);
  };
  const back = () => {
    if (!document.hidden) run();
    start();
  };
  start();
  document.addEventListener('visibilitychange', back);
  return () => {
    clearInterval(timer);
    document.removeEventListener('visibilitychange', back);
  };
}
