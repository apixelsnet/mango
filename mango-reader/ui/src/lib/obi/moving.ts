// What moves in Obi. The rules are the ones at "motion" in app.css: told in seconds, only
// transform and opacity, and off with "Reduce motion" or the system's own setting.
// See docs/features/07-themes.md.

import { display } from '../display.svelte';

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
