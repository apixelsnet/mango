// A book taken from a shelf goes along to its own page: its cover stays in sight while the page
// loads, and lands where the page has it. Nothing waits for it, and it is only a copy.

import { banded } from '../theme.svelte';
import { GLIDE, moves } from './moving';

type Held = { id: string; copy: HTMLElement; from: DOMRect; timer: ReturnType<typeof setTimeout> };
let held: Held | null = null;

/** No page took it in this time: it is let go of. */
const PATIENCE = 2500;

function letGo(book: Held, duration = 160) {
  clearTimeout(book.timer);
  if (held === book) held = null;
  book.copy.animate([{ opacity: 1 }, { opacity: 0 }], { duration, fill: 'forwards' }).finished.finally(() => book.copy.remove()).catch(() => {});
}

function take(event: MouseEvent) {
  if (!banded() || !moves() || event.defaultPrevented || event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
  const link = (event.target as Element | null)?.closest?.<HTMLAnchorElement>('a[href^="#/title/"]');
  const cover = (link?.querySelector('.cover') ?? link?.closest('.title-card')?.querySelector('.cover')) as HTMLElement | null | undefined;
  const id = link?.getAttribute('href')?.match(/^#\/title\/(\d+)$/)?.[1];
  if (!cover || !id) return;
  const from = cover.getBoundingClientRect();
  if (from.width < 40 || from.bottom < 0 || from.top > innerHeight) return;
  if (held) letGo(held, 0);
  const copy = document.createElement('div');
  copy.setAttribute('aria-hidden', 'true');
  copy.dataset.carried = '';
  // In hundredths of the screen, so that it holds at every size the reader picked.
  const part = (n: number, of: number) => `${(n / of) * 100}%`;
  const inner = document.createElement('div');
  copy.style.cssText = 'position:fixed;inset:0;z-index:5;pointer-events:none;overflow:hidden';
  inner.style.cssText = `position:absolute;left:${part(from.left, innerWidth)};top:${part(from.top, innerHeight)};width:${part(from.width, innerWidth)};height:${part(from.height, innerHeight)};transform-origin:0 0;background:${getComputedStyle(cover).backgroundColor}`;
  const img = cover.querySelector('img');
  if (img?.complete && img.naturalWidth) {
    const picture = img.cloneNode() as HTMLImageElement;
    picture.removeAttribute('class');
    picture.loading = 'eager';
    picture.style.cssText = 'display:block;width:100%;height:100%;object-fit:cover';
    inner.append(picture);
  }
  copy.append(inner);
  document.body.append(copy);
  const book: Held = { id, copy, from, timer: setTimeout(() => letGo(book), PATIENCE) };
  held = book;
}

/** Listens for books being taken, on every screen. */
export function carries() {
  addEventListener('click', take);
  return () => removeEventListener('click', take);
}

/** The place on a title's page where its cover belongs: `use:lands={id}`. */
export function lands(node: HTMLElement, id: number | string) {
  const book = held;
  if (!book) return;
  if (book.id !== String(id)) return void letGo(book, 0);
  const cover = node.querySelector<HTMLElement>('.cover') ?? node;
  const to = cover.getBoundingClientRect();
  if (!to.width) return void letGo(book, 0);
  clearTimeout(book.timer);
  const { from } = book;
  cover.style.opacity = '0';
  (book.copy.firstElementChild as HTMLElement)
    .animate([{ transform: 'none' }, { transform: `translate(${((to.left - from.left) / from.width) * 100}%, ${((to.top - from.top) / from.height) * 100}%) scale(${to.width / from.width}, ${to.height / from.height})` }], { duration: 420, easing: GLIDE, fill: 'forwards' })
    .finished.catch(() => {})
    .finally(() => {
      cover.style.opacity = '';
      letGo(book);
    });
}
