// What moves in Obi. The rules are the ones at "motion" in app.css: told in seconds, only
// transform and opacity, and off with "Reduce motion" or the system's own setting.
// See docs/features/07-themes.md.

import { display } from '../display.svelte';
import { banded } from '../theme.svelte';

const asked = matchMedia('(prefers-reduced-motion: reduce)');

/** Whether anything may move. Asked each time, since both settings can change while Mango is open. */
export const moves = () => !display.value.still && !asked.matches;

/** A slow end after a quick start; and one that goes a little past it and comes back. */
export const GLIDE = 'cubic-bezier(0.2, 0.8, 0.3, 1)';

/** The band leaving a book: down and off. For `out:`. */
export function slipOff(_: Element, { duration = 300 }: { duration?: number } = {}) {
  return { duration: moves() ? duration : 0, css: (t: number, u: number) => `opacity: ${t}; transform: translateY(${u * 60}px)` };
}

/**
 * Off the way it came: a bar or a sheet that closes, by hundredths of its own size. For `out:`, in either design.
 * It is still on the page while it leaves, so it lets go of the focus first: a key pressed meanwhile is for what is under it.
 */
export function away(node: Element, { x = 0, y = 0, duration = 180 }: { x?: number; y?: number; duration?: number } = {}) {
  const held = document.activeElement;
  if (held instanceof HTMLElement && node.contains(held)) held.blur();
  return { duration: banded() && moves() ? duration : 0, css: (_t: number, u: number) => `transform: translate(${x * u}%, ${y * u}%)` };
}

/** Marks what comes into sight for the first time with `in`, so that it can be drawn in then and not before. */
export function enters(node: HTMLElement) {
  const eye = new IntersectionObserver((seen) => seen.some((each) => each.isIntersecting) && (node.classList.add('in'), eye.disconnect()), { threshold: 0.15 });
  eye.observe(node);
  return { destroy: () => eye.disconnect() };
}

/** How many pixels a second a long name slides, slow enough to be read on the way, and how long it rests at each end. */
const READ = 80;
const REST = 600;

/**
 * A name cut short on its one line slides to its end and back while the mouse, or the keyboard's
 * focus, is on the card around it. For the box that cuts it, with the words in one element inside.
 * A name that is all there stays where it is, and so does one written on several lines.
 */
export function slides(node: HTMLElement) {
  const words = node.firstElementChild as HTMLElement;
  const card = node.parentElement!;
  const heard = new AbortController();
  let run: Animation | undefined;
  let going = false;

  function go(event: Event) {
    // A finger is gone as soon as it has pressed; the focus counts where its ring is seen.
    if (event instanceof PointerEvent ? event.pointerType === 'touch' : !(event.target as Element).matches(':focus-visible')) return;
    if (going || !moves()) return;
    lie();
    const over = node.scrollWidth - node.clientWidth;
    if (over < 1) return;
    going = true;
    // What stands in a line as text cannot be moved; this also takes the "…" away.
    words.style.display = 'inline-block';
    const whole = (over / READ) * 1000 + 2 * REST;
    const [from, to] = ['0px', `${-over}px`];
    run = words.animate({ translate: [from, from, to, to], offset: [0, REST / whole, 1 - REST / whole, 1] }, { duration: whole, iterations: Infinity, direction: 'alternate' });
  }
  function back() {
    if (!going) return;
    going = false;
    const at = getComputedStyle(words).translate;
    run?.cancel();
    run = words.animate({ translate: [at, '0px'] }, { duration: moves() ? 240 : 0, easing: GLIDE });
    run.onfinish = lie;
  }
  function lie() {
    run?.cancel();
    words.style.display = '';
  }

  for (const name of ['pointerenter', 'focusin']) card.addEventListener(name, go, { signal: heard.signal });
  for (const name of ['pointerleave', 'focusout']) card.addEventListener(name, back, { signal: heard.signal });
  return {
    destroy() {
      heard.abort();
      run?.cancel();
    },
  };
}

/**
 * A shelf that scrolls sideways. Its books lean with the speed and stand up again one after
 * another once it rests; a mouse can drag it. What leans is each child, by `--lean` (obi.css).
 */
export function shelf(node: HTMLElement) {
  let at = 0;
  let left = node.scrollLeft;
  let rest: ReturnType<typeof setTimeout> | undefined;
  let held: { x: number; from: number; moved: boolean } | null = null;
  const say = (values: Record<string, string>) => Object.entries(values).forEach(([name, value]) => node.style.setProperty(name, value));

  function lean() {
    const now = performance.now();
    const gone = now - at;
    const by = node.scrollLeft - left;
    [at, left] = [now, node.scrollLeft];
    if (!moves()) return;
    // The first event after a rest says nothing of the speed.
    const angle = gone > 200 ? 0 : Math.max(-10, Math.min(10, (by / Math.max(8, gone)) * 6));
    say({ '--lean': `${angle.toFixed(2)}deg`, '--settle': '0.16s', '--wave': '0' });
    // They lean on the corner they move away from.
    if (Math.abs(angle) > 1) say({ '--heel': angle > 0 ? '100%' : '0%' });
    clearTimeout(rest);
    rest = setTimeout(() => say({ '--lean': '0deg', '--settle': '0.5s', '--wave': '1' }), 70);
  }

  const zoom = () => node.getBoundingClientRect().width / node.offsetWidth || 1;
  function down(event: PointerEvent) {
    if (event.pointerType === 'mouse' && event.button === 0) held = { x: event.clientX, from: node.scrollLeft, moved: false };
  }
  function move(event: PointerEvent) {
    if (!held) return;
    const by = (event.clientX - held.x) / zoom();
    if (!held.moved && Math.abs(by) < 5) return;
    if (!held.moved) node.setPointerCapture(event.pointerId);
    held.moved = true;
    node.scrollLeft = held.from - by;
  }
  function up() {
    // The click that ends a drag opens nothing.
    if (held?.moved) addEventListener('click', stop, { capture: true, once: true });
    setTimeout(() => removeEventListener('click', stop, { capture: true }), 0);
    held = null;
  }
  const stop = (event: Event) => (event.preventDefault(), event.stopPropagation());
  const still = (event: Event) => event.preventDefault();

  node.addEventListener('scroll', lean, { passive: true });
  node.addEventListener('pointerdown', down);
  node.addEventListener('pointermove', move);
  node.addEventListener('pointerup', up);
  node.addEventListener('pointercancel', up);
  node.addEventListener('dragstart', still);
  return {
    destroy() {
      clearTimeout(rest);
    },
  };
}
