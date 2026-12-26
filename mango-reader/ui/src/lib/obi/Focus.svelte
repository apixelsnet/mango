<!-- The lines a panel is drawn with around what matters most in it. Only ever behind the band. -->
<script lang="ts" module>
  type Field = { wide: number; high: number; x: number; y: number; ring: number; lines: number };
  /** Around what stands at the left of a wide band, or in the middle of a small one. */
  const LEFT: Field = { wide: 1280, high: 232, x: 140, y: 116, ring: 330, lines: 150 };
  const MIDDLE: Field = { wide: 640, high: 200, x: 320, y: 100, ring: 140, lines: 110 };

  /** Each line runs in to a ragged ring and stops. Drawn once, always the same. */
  function draw({ wide, x, y, ring, lines }: Field): string {
    let seed = 7;
    const next = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
    const at = (angle: number, far: number) => `${Math.round(x + Math.cos(angle) * far)} ${Math.round(y + Math.sin(angle) * far)}`;
    let path = '';
    for (let i = 0; i < lines; i++) {
      const angle = ((i + next() * 0.8) / lines) * Math.PI * 2;
      const half = 0.003 + next() * 0.009;
      const from = ring * (1 + next() * 1.1);
      path += `M${at(angle, from)}L${at(angle - half, wide * 1.3)}L${at(angle + half, wide * 1.3)}Z`;
    }
    return path;
  }
  const PATHS = { left: draw(LEFT), middle: draw(MIDDLE) };
</script>

<script lang="ts">
  let { middle = false }: { middle?: boolean } = $props();
  const field = $derived(middle ? MIDDLE : LEFT);
</script>

<svg viewBox="0 0 {field.wide} {field.high}" preserveAspectRatio="{middle ? 'xMid' : 'xMin'}YMid slice" aria-hidden="true"><path d={middle ? PATHS.middle : PATHS.left} /></svg>

<style>
  svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }

  path {
    fill: var(--rays);
    fill-opacity: 0.13;
  }

  :global(:root[data-dots='off']) svg {
    display: none;
  }
</style>
