<script lang="ts" module>
  /* Halftone textures for Vellum's hero surfaces, drawn once on a canvas (and again only when
   * the box changes size), so they cost nothing while the app sits still.
   *
   *  horizon: a voice horizon — ridges like a waveform's envelope, built from dots that swell
   *           where the "light" falls, fading into mist above the ridge line.
   *  flow:    hatched flow lines whose angle follows a smooth field, like a contour etching.
   *
   * Tone runs from graphite in the shadows through silver to white on the crests. */

  function hash(x: number, y: number, seed: number) {
    let h = (x * 374761393 + y * 668265263 + seed * 2147483647) | 0;
    h = Math.imul(h ^ (h >>> 13), 1274126177);
    return ((h ^ (h >>> 16)) >>> 0) / 4294967295;
  }
  /** Smooth value noise in 0..1. */
  function noise(x: number, y: number, seed: number) {
    const xi = Math.floor(x);
    const yi = Math.floor(y);
    const xf = x - xi;
    const yf = y - yi;
    const s = (t: number) => t * t * (3 - 2 * t);
    const a = hash(xi, yi, seed);
    const b = hash(xi + 1, yi, seed);
    const c = hash(xi, yi + 1, seed);
    const d = hash(xi + 1, yi + 1, seed);
    const u = s(xf);
    const v = s(yf);
    return a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v;
  }
  function fbm(x: number, y: number, seed: number) {
    return noise(x, y, seed) * 0.55 + noise(x * 2.1, y * 2.1, seed + 7) * 0.3 + noise(x * 4.3, y * 4.3, seed + 13) * 0.15;
  }

  type RGB = [number, number, number];
  const STOPS: RGB[] = [
    [38, 38, 42], // shadow
    [86, 86, 92], // graphite
    [146, 146, 154], // pewter
    [204, 204, 210], // silver
    [250, 250, 252], // crest
  ];
  function ramp(t: number): RGB {
    const x = Math.max(0, Math.min(0.9999, t)) * (STOPS.length - 1);
    const i = Math.floor(x);
    const f = x - i;
    const a = STOPS[i];
    const b = STOPS[i + 1];
    return [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";

  let {
    variant = "horizon",
    seed = 3,
    /** 0..1 of the box height where the tallest crest sits (horizon). */
    crest = 0.38,
    /** Dot pitch in CSS px. */
    pitch = 5,
    reveal = true,
    class: cls = "",
  }: { variant?: "horizon" | "flow"; seed?: number; crest?: number; pitch?: number; reveal?: boolean; class?: string } = $props();

  let host: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  let drawn = $state(false);

  function drawHorizon(g: CanvasRenderingContext2D, w: number, h: number) {
    const step = pitch;
    const cols = Math.ceil(w / step) + 1;
    const rows = Math.ceil(h / step) + 1;
    // Three ridge layers, back to front: far (pale, low), mid, near (tall, at the sides).
    const ridge = (x: number, layer: number) => {
      const u = x / w;
      const env = layer === 2 ? 0.55 + 0.45 * Math.abs(Math.cos(u * Math.PI)) ** 1.6 : 0.6 + 0.4 * Math.sin(u * Math.PI);
      const n = fbm(u * (3 + layer * 1.5), layer * 3.7, seed + layer);
      const wave = 0.5 + 0.5 * Math.sin(u * (9 + layer * 5) + seed + layer);
      const height = (layer === 0 ? 0.32 : layer === 1 ? 0.45 : 0.62) * env * (0.55 + 0.45 * n) * (0.8 + 0.2 * wave);
      return h * (1 - height * (1 - crest) * 1.6);
    };
    const buckets = new Map<string, number[]>();
    const put = (r: number, g2: number, b: number, a: number, x: number, y: number, rad: number) => {
      const key = `${Math.round(r / 12) * 12},${Math.round(g2 / 12) * 12},${Math.round(b / 12) * 12},${Math.round(a * 10) / 10}`;
      let list = buckets.get(key);
      if (!list) buckets.set(key, (list = []));
      list.push(x, y, rad);
    };
    for (let i = 0; i < cols; i++) {
      const x = i * step;
      const tops = [ridge(x, 0), ridge(x, 1), ridge(x, 2)];
      for (let j = 0; j < rows; j++) {
        const y = j * step + (i % 2 ? step / 2 : 0);
        // The nearest layer this dot belongs to (front-most whose ridge is above it).
        let layer = -1;
        for (let l = 2; l >= 0; l--) if (y >= tops[l]) {
          layer = l;
          break;
        }
        if (layer < 0) {
          // Mist above the far ridge: sparse, faint, thinning upward.
          const d = (tops[0] - y) / h;
          const m = fbm(x / 90, y / 70, seed + 21) - d * 2.2;
          if (m > 0.42 && hash(i, j, seed) > 0.55) put(190, 190, 196, Math.min(0.35, (m - 0.42) * 1.6), x, y, step * 0.16);
          continue;
        }
        const depth = (y - tops[layer]) / (h - tops[layer] + 1); // 0 at the crest, 1 at the foot
        // Light comes from the upper left: slopes facing it are bright, the rest fall to cobalt.
        const slope = (ridge(x + step * 2, layer) - ridge(x - step * 2, layer)) / (step * 4);
        const lit = 0.5 - slope * 0.9 + (fbm(x / 60, y / 40, seed + layer * 5) - 0.5) * 0.9;
        const tone = Math.max(0, Math.min(1, lit * (1 - depth * 0.85) + (layer === 0 ? 0.25 : layer === 1 ? 0.1 : 0)));
        const fade = Math.min(1, (1 - depth) * 1.6) * (layer === 0 ? 0.55 : layer === 1 ? 0.78 : 1);
        const rad = step * (0.12 + 0.4 * tone) * (0.55 + 0.45 * fade);
        if (rad < 0.35) continue;
        const [r, g2, b] = ramp(tone * 0.9 + 0.08);
        put(r, g2, b, 0.25 + 0.75 * fade, x, y, rad);
      }
    }
    for (const [key, list] of buckets) {
      const [r, g2, b, a] = key.split(",").map(Number);
      g.fillStyle = `rgba(${r},${g2},${b},${a})`;
      g.beginPath();
      for (let k = 0; k < list.length; k += 3) {
        g.moveTo(list[k] + list[k + 2], list[k + 1]);
        g.arc(list[k], list[k + 1], list[k + 2], 0, Math.PI * 2);
      }
      g.fill();
    }
  }

  function drawFlow(g: CanvasRenderingContext2D, w: number, h: number) {
    const step = pitch;
    const len = step * 0.95;
    g.lineCap = "round";
    const buckets = new Map<string, number[]>();
    for (let y = step / 2; y < h; y += step) {
      for (let x = step / 2; x < w; x += step) {
        const a = (fbm(x / 210, y / 170, seed) - 0.5) * Math.PI * 2.4;
        const v = fbm(x / 150 + 9, y / 120, seed + 4);
        // Light pools in bands; the bottom third falls away to black so text can sit on it.
        const fall = Math.min(1, (h - y) / (h * 0.45));
        const tone = Math.max(0, (v - 0.32) * 1.9) * fall;
        if (tone < 0.06) continue;
        const [r, g2, b] = ramp(0.1 + tone * 0.75);
        const key = `${Math.round(r / 16) * 16},${Math.round(g2 / 16) * 16},${Math.round(b / 16) * 16},${Math.round(Math.min(1, 0.2 + tone) * 10) / 10}`;
        let list = buckets.get(key);
        if (!list) buckets.set(key, (list = []));
        const dx = Math.cos(a) * len * 0.5;
        const dy = Math.sin(a) * len * 0.5;
        list.push(x - dx, y - dy, x + dx, y + dy);
      }
    }
    g.lineWidth = 1;
    for (const [key, list] of buckets) {
      const [r, g2, b, al] = key.split(",").map(Number);
      g.strokeStyle = `rgba(${r},${g2},${b},${al})`;
      g.beginPath();
      for (let k = 0; k < list.length; k += 4) {
        g.moveTo(list[k], list[k + 1]);
        g.lineTo(list[k + 2], list[k + 3]);
      }
      g.stroke();
    }
  }

  function draw() {
    const box = host.getBoundingClientRect();
    const w = Math.max(1, Math.round(box.width));
    const h = Math.max(1, Math.round(box.height));
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    const g = canvas.getContext("2d");
    if (!g) return;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    if (variant === "flow") drawFlow(g, w, h);
    else drawHorizon(g, w, h);
    drawn = true;
  }

  onMount(() => {
    let last = "";
    let timer: number | undefined;
    const ro = new ResizeObserver(() => {
      const b = host.getBoundingClientRect();
      const k = `${Math.round(b.width)}x${Math.round(b.height)}`;
      if (k === last || b.width < 2) return;
      const first = !last;
      last = k;
      clearTimeout(timer);
      // Draw at once the first time; after that, wait for the resize to settle.
      if (first) draw();
      else timer = window.setTimeout(draw, 140);
    });
    ro.observe(host);
    return () => {
      ro.disconnect();
      clearTimeout(timer);
    };
  });
</script>

<div class="field {cls}" class:reveal class:drawn bind:this={host} aria-hidden="true">
  <canvas bind:this={canvas}></canvas>
</div>

<style>
  .field {
    position: absolute;
    inset: 0;
    pointer-events: none;
    overflow: hidden;
  }
  canvas {
    display: block;
    width: 100%;
    height: 100%;
  }
  /* The field rises into view from its foot once, then holds still. */
  .reveal.drawn canvas {
    animation: dots-rise 1400ms var(--ease-out) backwards;
  }
  @keyframes dots-rise {
    from {
      opacity: 0;
      clip-path: inset(55% 0 0 0);
      transform: translateY(14px);
    }
  }
</style>
