<script lang="ts">
  import { stepClip } from "../lib/halftone";

  /** A fortnight as fourteen columns of dots, today last: the small chart beside one of Home's
   *  figures. The days before today are three sheets of fixed dots, each shown through one stepped
   *  clip (the columns, their top dots, and the faint dot of a day with nothing to show, so the
   *  fourteen slots still read); today is a column of its own. Decoration for the figure it sits
   *  beside (which says the number), so it is hidden from assistive technology. */
  let {
    values,
    floor = 0,
  }: {
    /** One value a day, oldest first; null for a day with no dictation. */
    values: (number | null)[];
    /** Share of the smallest value the scale starts from (0 starts at zero): for figures that
     *  hover round a level, such as pace, so their small moves still show. */
    floor?: number;
  } = $props();

  const ROWS = 6;
  const PITCH = 5;
  const H = ROWS * PITCH;
  const cols = $derived.by(() => {
    const real = values.filter((v): v is number => v != null && v > 0);
    if (!real.length) return values.map(() => 0);
    const hi = Math.max(...real);
    const lo = floor ? Math.min(...real) * floor : 0;
    return values.map((v) => (v == null || v <= 0 ? 0 : Math.max(1, Math.round(((v - lo) / Math.max(1e-9, hi - lo)) * ROWS))));
  });
  const today = $derived(cols[cols.length - 1] ?? 0);
  const clips = $derived.by(() => {
    const past = cols.slice(0, -1);
    const base = past.map(() => H);
    return [
      stepClip(0, PITCH, past.map((r) => H - Math.max(1, r) * PITCH), base),
      stepClip(0, PITCH, past.map((r) => (r ? H - r * PITCH : H)), past.map((r) => (r ? H - (r - 1) * PITCH : H))),
      stepClip(0, PITCH, past.map((r) => (r ? H : H - PITCH)), base),
    ];
  });
</script>

<span class="spark" style:--w="{cols.length * PITCH}px" aria-hidden="true">
  {#each clips as c, k (k)}<i class="s{k}" style:clip-path={c}></i>{/each}
  <i class="now" class:none={!today} style:height="{Math.max(1, today) * PITCH}px"></i>
</span>

<style>
  /* Anchored at its right edge (today), so a narrower spark keeps the latest days. */
  .spark {
    --dot: rgb(255 255 255 / 0.3);
    --tip: rgb(255 255 255 / 0.62);
    --nil: rgb(255 255 255 / 0.12);
    position: relative;
    width: var(--w);
    height: 30px;
    flex: none;
    overflow: hidden;
  }
  /* No transitions: Reduced motion's 1ms rule would start one on every change of a clip. */
  .spark i {
    position: absolute;
    bottom: 0;
    transition: none;
  }
  .spark .s0,
  .spark .s1,
  .spark .s2 {
    right: 5px;
    width: calc(var(--w) - 5px);
    height: 30px;
    background: radial-gradient(circle at 2.5px 2.5px, var(--c) 0 var(--r), transparent calc(var(--r) + 0.45px)) 0 0 / 5px 5px;
  }
  .spark .s0 {
    --c: var(--dot);
    --r: 1.2px;
  }
  .spark .s1 {
    --c: var(--tip);
    --r: 1.5px;
  }
  .spark .s2 {
    --c: var(--nil);
    --r: 1.5px;
  }
  .spark .now {
    --dot: rgb(255 255 255 / 0.6);
    --tip: var(--text);
    right: 0;
    width: 5px;
    background:
      radial-gradient(circle at 2.5px 2.5px, var(--tip) 0 1.5px, transparent 1.95px) 0 0 / 5px 5px no-repeat,
      radial-gradient(circle at 2.5px 2.5px, var(--dot) 0 1.2px, transparent 1.65px) 0 0 / 5px 5px repeat-y;
  }
  .spark .now.none {
    --tip: var(--nil);
  }
  @media (forced-colors: active) {
    .spark {
      --dot: CanvasText;
      --tip: CanvasText;
      --nil: GrayText;
    }
    .spark .now {
      --dot: CanvasText;
      --tip: CanvasText;
    }
    .spark i {
      forced-color-adjust: none;
    }
  }
</style>
