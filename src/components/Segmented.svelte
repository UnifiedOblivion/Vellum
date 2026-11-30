<script lang="ts" generics="T extends string">
  let {
    value = $bindable(),
    options,
    label,
    onchange,
    cumulative = false,
  }: {
    value: T;
    /** `hint` is a plain tooltip (e.g. why an option is off); `desc` gives the option a rich
     *  tooltip headed by its label. */
    options: { value: T; label: string; hint?: string; desc?: string; disabled?: boolean }[];
    label: string;
    onchange?: (v: T) => void;
    /** Each option includes the ones before it (after the first, which means "none"): the thumb
     *  spans every included step and each carries a check, so "both on" reads at a glance. */
    cumulative?: boolean;
  } = $props();

  let el = $state<HTMLDivElement>();
  let x = $state(0);
  let w = $state(0);
  let ready = $state(false);

  const index = $derived(options.findIndex((o) => o.value === value));
  /** Options lit by the current value. */
  const lit = (i: number) => (cumulative && index > 0 ? i >= 1 && i <= index : i === index);

  // One thumb slides to the chosen option (or, cumulative, stretches over every included one),
  // measured from the buttons themselves so labels of any length line up. The first placement
  // is instant; only changes animate.
  function measure(i: number) {
    const bs = el?.querySelectorAll<HTMLButtonElement>("button");
    const end = bs?.[i];
    if (!bs || !end) return;
    const start = cumulative && i > 0 ? bs[1] : end;
    x = start.offsetLeft;
    w = end.offsetLeft + end.offsetWidth - start.offsetLeft;
    if (!ready && w > 0) requestAnimationFrame(() => (ready = true));
  }
  $effect(() => measure(index));
  // A control that mounts hidden (inside a closed dialog or a collapsed section) measures zero;
  // measure again once it has a size.
  $effect(() => {
    if (!el) return;
    const ro = new ResizeObserver(() => measure(options.findIndex((o) => o.value === value)));
    ro.observe(el);
    return () => ro.disconnect();
  });

  function pick(v: T) {
    value = v;
    onchange?.(v);
  }
  function key(e: KeyboardEvent) {
    const i = options.findIndex((o) => o.value === value);
    if (e.key === "ArrowRight" || e.key === "ArrowDown") {
      e.preventDefault();
      pick(options[(i + 1) % options.length].value);
    } else if (e.key === "ArrowLeft" || e.key === "ArrowUp") {
      e.preventDefault();
      pick(options[(i - 1 + options.length) % options.length].value);
    }
  }
</script>

<!-- "short" (two options) lets a narrow settings row keep the control beside its label. -->
<div class="seg" class:cumulative class:short={options.length <= 2} role="radiogroup" aria-label={label} tabindex="-1" onkeydown={key} bind:this={el}>
  <span class="thumb" class:ready class:shown={w > 0} class:neutral={cumulative && index === 0} style:transform="translateX({x - 2}px)" style:width="{w}px" aria-hidden="true"></span>
  {#each options as o, i (o.value)}
    <button
      type="button"
      role="radio"
      aria-checked={o.value === value}
      tabindex={o.value === value ? 0 : -1}
      class:on={lit(i)}
      class:joined={cumulative && lit(i) && i > 1}
      class:muted={o.disabled}
      title={o.hint ?? (o.desc ? o.label : undefined)}
      data-tip-desc={o.hint ? undefined : o.desc}
      onclick={() => pick(o.value)}
      >{#if cumulative && i > 0}<svg class="tick" viewBox="0 0 12 12" aria-hidden="true"><path d="M2.5 6.4 4.9 8.7 9.5 3.6" /></svg>{/if}{o.label}</button
    >
  {/each}
</div>

<style>
  /* A recessed 30px track; one raised thumb slides to the choice. */
  .seg {
    position: relative;
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    border-radius: var(--r-md);
    background: var(--bg-well);
    border: 1px solid var(--border);
  }
  .thumb {
    position: absolute;
    top: 2px;
    left: 2px;
    height: 24px;
    border-radius: var(--r-sm);
    background: var(--bg-raised);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.1),
      var(--bevel-top),
      0 1px 1px rgb(0 0 0 / 0.4); /* the key caps' shadow, so the two share one kind of paint */
    opacity: 0;
    pointer-events: none;
  }
  .thumb.shown {
    opacity: 1;
  }
  .thumb.ready {
    transition:
      transform 220ms var(--ease-snap),
      width 220ms var(--ease-snap);
  }
  button {
    position: relative;
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--text-3);
    font: 500 12.5px / 1 var(--face-ui);
    letter-spacing: -0.005em;
    height: 24px;
    padding: 0 10px;
    border-radius: var(--r-sm);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-std) var(--ease-std);
    white-space: nowrap;
  }
  button:hover:not(.on) {
    color: var(--text);
    background: rgb(255 255 255 / 0.04);
  }
  button.on {
    color: var(--text);
    font-weight: 550;
  }
  button.muted:not(.on) {
    opacity: 0.45;
  }
  button:focus-visible {
    outline-offset: 0;
  }

  /* ---- cumulative: one capsule over every included step ---- */
  .thumb.neutral {
    background: var(--bg-surface);
    box-shadow: inset 0 0 0 1px var(--border);
  }
  .cumulative button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .cumulative button:hover:not(.on) {
    background: transparent;
  }
  /* The check keeps its slot when off, so labels never shift as the capsule grows. */
  .tick {
    width: 11px;
    height: 11px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
    color: var(--text-4);
    opacity: 0.55;
    transition:
      color var(--dur-panel),
      opacity var(--dur-panel);
  }
  .on .tick {
    color: var(--accent);
    opacity: 1;
  }
  .joined .tick {
    color: var(--accent);
  }
  /* a hairline between steps that share the capsule */
  .joined::before {
    content: "";
    position: absolute;
    left: -1.5px;
    top: 6px;
    bottom: 6px;
    width: 1px;
    background: rgb(255 255 255 / 0.1);
  }
  /* Windows high contrast: the system's selection colours draw the choice, since the thumb's
     own fill is forced to the page's background there. */
  @media (forced-colors: active) {
    .seg {
      border-color: CanvasText;
    }
    .thumb,
    .thumb.neutral {
      forced-color-adjust: none;
      background: Highlight;
      box-shadow: none;
    }
    button.on {
      forced-color-adjust: none;
      color: HighlightText;
    }
    .on .tick,
    .joined .tick {
      color: HighlightText;
    }
  }
</style>
