<script lang="ts" module>
  let uid = 0;

  // Compact bold Parchment Wisp silhouette tuned to stay razor-crisp at 18–26px notch bezel scale.
  const WISP_BODY =
    "M 21 72 C 23 64, 23 54, 23.5 46 C 24.5 27, 36.5 17, 51 17 C 63 17, 71.5 23.5, 74.8 32 " +
    "C 75.6 34.2, 74.0 36.2, 71.5 36.2 L 63.0 36.2 C 59.8 36.2, 59.8 42.0, 63.0 42.0 " +
    "L 77.6 42.0 C 80.8 42.0, 80.8 48.2, 77.6 48.2 L 61.2 48.2 C 58.0 48.2, 58.0 54.4, 61.2 54.4 " +
    "L 73.2 54.4 C 76.2 54.4, 76.2 60.4, 73.2 60.4 L 62.6 60.4 C 59.6 60.4, 59.6 66.4, 62.6 66.4 " +
    "L 65.5 66.4 C 61.5 75.5, 54.8 85.2, 44.5 85.2 L 24 85.2 Z";

  const WISP_CURL =
    "M 11.8 72.2 L 43.2 72.2 C 43.2 79.5, 46.8 83.4, 51.6 83.8 " +
    "C 49.0 85.6, 45.6 86.4, 41.6 86.4 L 24.2 86.4 C 16.5 86.4, 11.8 80.2, 11.8 72.2 Z";

  /* Celestial Meridian Globe, in a 32-unit box: a 10.4 sphere at the centre and an orbit
     (14.4 × 4.4, tilted 20°) split into the half behind the sphere and the half in front. */
  const ORBIT_BACK = "M 1.6 16 A 14.4 4.4 0 0 1 30.4 16";
  const ORBIT_FRONT = "M 1.6 16 A 14.4 4.4 0 0 0 30.4 16";
  /** One meridian: the sphere's right half-outline, pole to pole. Each copy is squeezed by
   *  scaleX(sin longitude), so it enters at the left limb, opens across the face and leaves at
   *  the right limb, where it meets the outline and hands over to the next one. */
  const MERIDIAN = "M 16 5.6 A 10.4 10.4 0 0 1 16 26.4";
  /** Three meridians 60° apart (the static pose under Reduced motion: squeeze and light). */
  const MERIDIANS = [
    { s: -0.94, o: 0.34 },
    { s: -0.26, o: 0.96 },
    { s: 0.71, o: 0.7 },
  ];
</script>

<script lang="ts">
  /** Living Vellum Companion Badge: renders our Parchment Wisp icon with voice-level reactive
   *  dissolve dashes and breathing presence, and seamlessly transitions into Vellum's sculpted
   *  Celestial Meridian Globe while web searching or researching. Zero canvas, zero idle CPU:
   *  every loop below runs only in a live state and only on transform and opacity. */
  let {
    size = 22,
    state: mode = "idle",
    level = 0,
  }: {
    size?: number;
    state?: "idle" | "listening" | "thinking" | "speaking" | "searching";
    /** Live RMS audio level (0..1) while listening. */
    level?: number;
  } = $props();

  const id = `vo${uid++}`;
  const isSearching = $derived(mode === "searching");
  let morph = $state<"idle" | "to-globe" | "to-wisp">("idle");
  /** True only when mounted directly in `searching` (no morph played); prevents replaying `g-in`
   *  when a `to-globe` morph finishes and `morph` returns to `"idle"`. */
  let globeFresh = $state(false);
  let prevSearching = false;
  let initialized = false;
  let activeMorph: "idle" | "to-globe" | "to-wisp" = "idle";
  let morphStartedAt = 0;

  $effect(() => {
    const now = isSearching;
    if (!initialized) {
      initialized = true;
      prevSearching = now;
      globeFresh = now;
      return;
    }
    if (now === prevSearching) return;
    prevSearching = now;
    globeFresh = false;
    if (typeof document !== "undefined" && document.documentElement.classList.contains("calm")) {
      activeMorph = "idle";
      morph = "idle";
      return;
    }
    const elapsed = performance.now() - morphStartedAt;
    // Fast flip before midpoint (< 240 ms): settle straight back to idle instead of popping the
    // outgoing SVG from opacity 0 to 1. Read non-reactive `activeMorph` so `$effect` only tracks `isSearching`.
    if ((!now && activeMorph === "to-globe" && elapsed < 240) || (now && activeMorph === "to-wisp" && elapsed < 240)) {
      activeMorph = "idle";
      morph = "idle";
      return;
    }
    morphStartedAt = performance.now();
    activeMorph = now ? "to-globe" : "to-wisp";
    morph = activeMorph;
    const t = setTimeout(() => {
      activeMorph = "idle";
      morph = "idle";
    }, now ? 560 : 520);
    return () => clearTimeout(t);
  });

  const showWisp = $derived(!isSearching || morph === "to-globe");
  const showGlobe = $derived(isSearching || morph === "to-wisp");
  const showHalo = $derived(morph !== "idle");

  const clamped = $derived(Math.min(1, Math.max(0, level)));
  const dashShift = $derived(mode === "listening" ? clamped * 4.2 : 0);
  const lift = $derived(mode === "listening" ? -clamped * 1.4 : 0);
  const scale = $derived(mode === "listening" ? 1 + clamped * 0.08 : 1);
  /** The head's specular catch brightens with the voice while listening. */
  const sheen = $derived(mode === "listening" ? 0.42 + clamped * 0.5 : 0.5);
</script>

<span
  class="v-badge {mode}"
  class:to-globe={morph === "to-globe"}
  class:to-wisp={morph === "to-wisp"}
  style:width="{size}px"
  style:height="{size}px"
  style:--lift="{lift.toFixed(2)}px"
  style:--scale={scale.toFixed(3)}
  style:--dash-dx="{dashShift.toFixed(2)}px"
  style:--sheen={sheen.toFixed(2)}
  aria-hidden="true"
>
  {#if showHalo}
    <span class="morph-halo"></span>
  {/if}
  {#if showGlobe}
    <!-- Celestial Meridian Globe: an obsidian-glass sphere turning on its axis inside a tilted
         orbit whose spark passes in front of it and behind it. -->
    <svg class="globe-svg" class:fresh={globeFresh} viewBox="0 0 32 32">
      <defs>
        <radialGradient id="{id}gb" cx="34%" cy="28%" r="78%">
          <stop offset="0" stop-color="#444456" />
          <stop offset="0.38" stop-color="#22222f" />
          <stop offset="0.76" stop-color="#0e0e15" />
          <stop offset="1" stop-color="#060609" />
        </radialGradient>
        <radialGradient id="{id}gd" cx="68%" cy="78%" r="62%">
          <stop offset="0" style:stop-color="var(--live, #8b7af0)" stop-opacity="0.54" />
          <stop offset="0.56" style:stop-color="var(--live-deep, #5e4cc7)" stop-opacity="0.18" />
          <stop offset="1" style:stop-color="var(--live-deep, #5e4cc7)" stop-opacity="0" />
        </radialGradient>
        <radialGradient id="{id}gf" cx="50%" cy="50%" r="50%">
          <stop offset="0.68" stop-color="#ffffff" stop-opacity="0" />
          <stop offset="0.9" style:stop-color="var(--live-2, #b4a7ff)" stop-opacity="0.28" />
          <stop offset="1" style:stop-color="var(--live-pale, #ddd6ff)" stop-opacity="0.48" />
        </radialGradient>
        <radialGradient id="{id}gs" cx="50%" cy="50%" r="50%">
          <stop offset="0" stop-color="#ffffff" stop-opacity="0.72" />
          <stop offset="0.55" stop-color="#ffffff" stop-opacity="0.2" />
          <stop offset="1" stop-color="#ffffff" stop-opacity="0" />
        </radialGradient>
        <linearGradient id="{id}gr" x1="0.15" y1="0.08" x2="0.85" y2="0.95">
          <stop offset="0" stop-color="#ffffff" stop-opacity="0.95" />
          <stop offset="0.42" style:stop-color="var(--live-pale, #ddd6ff)" stop-opacity="0.6" />
          <stop offset="0.78" style:stop-color="var(--live-2, #b4a7ff)" stop-opacity="0.34" />
          <stop offset="1" stop-color="#ffffff" stop-opacity="0.52" />
        </linearGradient>
        <linearGradient id="{id}gc" x1="0" y1="1" x2="1" y2="0">
          <stop offset="0" stop-color="#ffffff" stop-opacity="0" />
          <stop offset="0.55" stop-color="#fffaf0" stop-opacity="0.95" />
          <stop offset="1" stop-color="#ffffff" stop-opacity="0" />
        </linearGradient>
        <linearGradient id="{id}gm" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color="#ffffff" stop-opacity="1" />
          <stop offset="0.52" stop-color="#f4f4f6" stop-opacity="0.92" />
          <stop offset="1" style:stop-color="var(--live-pale, #ddd6ff)" stop-opacity="0.76" />
        </linearGradient>
        <linearGradient id="{id}go" x1="0" y1="0" x2="1" y2="0">
          <stop offset="0" style:stop-color="var(--live-2, #b4a7ff)" stop-opacity="0.36" />
          <stop offset="0.34" style:stop-color="var(--live-pale, #ddd6ff)" stop-opacity="0.86" />
          <stop offset="0.56" stop-color="#fff8ec" stop-opacity="1" />
          <stop offset="1" style:stop-color="var(--live-2, #b4a7ff)" stop-opacity="0.34" />
        </linearGradient>
        <radialGradient id="{id}gh" cx="50%" cy="50%" r="50%">
          <stop offset="0" style:stop-color="var(--live-2, #b4a7ff)" stop-opacity="0.66" />
          <stop offset="0.45" style:stop-color="var(--live, #8b7af0)" stop-opacity="0.22" />
          <stop offset="1" style:stop-color="var(--live, #8b7af0)" stop-opacity="0" />
        </radialGradient>
        <clipPath id="{id}gk"><circle cx="16" cy="16" r="10.4" /></clipPath>
        <g id="{id}spark">
          <circle cx="16" cy="16" r="3.0" fill="url(#{id}gh)" />
          <circle cx="16" cy="16" r="1.65" style:fill="var(--live-pale, #ddd6ff)" fill-opacity="0.58" />
          <circle cx="16" cy="16" r="1.05" fill="#fff8ec" />
          <circle cx="16" cy="16" r="0.5" fill="#ffffff" />
        </g>
      </defs>

      <!-- The far half of the orbit and the spark travelling it, both behind the sphere. -->
      <path class="g-orbit back" d={ORBIT_BACK} transform="rotate(-20 16 16)" />
      <g transform="rotate(-20 16 16)">
        <g class="g-ox"><g class="g-oy"><use class="g-spark back" href="#{id}spark" /></g></g>
      </g>

      <!-- Obsidian glass: body, inner depth, then the turning grid, rim light and sheen. -->
      <circle class="g-body" cx="16" cy="16" r="10.4" fill="url(#{id}gb)" />
      <circle cx="16" cy="16" r="10.4" fill="url(#{id}gd)" />
      <g clip-path="url(#{id}gk)" fill="none" stroke-linecap="round">
        <path class="g-lat eq" d="M 5.6 16 A 10.4 2.1 0 0 0 26.4 16" />
        <path class="g-lat" d="M 7.48 10.03 A 8.52 1.7 0 0 0 24.52 10.03" />
        <path class="g-lat" d="M 7.48 21.97 A 8.52 1.7 0 0 0 24.52 21.97" />
        {#each MERIDIANS as m, i (i)}
          <path
            class="g-mer m{i}"
            d={MERIDIAN}
            stroke="url(#{id}gm)"
            vector-effect="non-scaling-stroke"
            style:--s={m.s}
            style:--o={m.o}
          />
        {/each}
      </g>
      <circle cx="16" cy="16" r="10.4" fill="url(#{id}gf)" />
      <ellipse cx="12.3" cy="11.1" rx="4.7" ry="2.6" fill="url(#{id}gs)" transform="rotate(-32 12.3 11.1)" />
      <path class="g-catch" d="M 6.73 13.52 A 9.6 9.6 0 0 1 11.94 7.3" stroke="url(#{id}gc)" />
      <circle class="g-rim" cx="16" cy="16" r="10.4" stroke="url(#{id}gr)" />

      <!-- The near half of the orbit, then the spark again: lit only while it is in front. -->
      <path class="g-orbit front" d={ORBIT_FRONT} stroke="url(#{id}go)" transform="rotate(-20 16 16)" />
      <g transform="rotate(-20 16 16)">
        <g class="g-ox"><g class="g-oy"><use class="g-spark front" href="#{id}spark" /></g></g>
      </g>
    </svg>
  {/if}
  {#if showWisp}
    <!-- Living Parchment Wisp companion mark -->
    <svg class="wisp-svg" viewBox="4 8 92 86">
      <defs>
        <clipPath id="{id}wb"><path d={WISP_BODY} /></clipPath>
        <linearGradient id="{id}wm" gradientUnits="userSpaceOnUse" x1="18" y1="84" x2="76" y2="18">
          <stop offset="0" style:stop-color="var(--live-deep, #3422b4)" />
          <stop offset="0.34" style:stop-color="var(--mark-2, #8266ff)" />
          <stop offset="0.68" style:stop-color="var(--mark-1, #d4b0ff)" />
          <stop offset="0.92" stop-color="#fff0d9" />
          <stop offset="1" stop-color="#fff9ec" />
        </linearGradient>
        <radialGradient id="{id}wc" cx="68%" cy="27%" r="44%">
          <stop offset="0" stop-color="#fff4d6" stop-opacity="0.98" />
          <stop offset="0.46" stop-color="#f9e4ff" stop-opacity="0.6" />
          <stop offset="1" stop-color="#8266ff" stop-opacity="0" />
        </radialGradient>
        <radialGradient id="{id}wd" cx="28%" cy="76%" r="44%">
          <stop offset="0" style:stop-color="var(--live-deep, #2a1b96)" stop-opacity="0.9" />
          <stop offset="0.54" style:stop-color="var(--mark-3, #5f44e8)" stop-opacity="0.44" />
          <stop offset="1" style:stop-color="var(--mark-2, #8266ff)" stop-opacity="0" />
        </radialGradient>
        <radialGradient id="{id}ws" cx="40%" cy="26%" r="30%">
          <stop offset="0" stop-color="#ffffff" stop-opacity="0.7" />
          <stop offset="0.5" stop-color="#f3eaff" stop-opacity="0.22" />
          <stop offset="1" stop-color="#ffffff" stop-opacity="0" />
        </radialGradient>
        <linearGradient id="{id}wg" x1="0" y1="0" x2="1" y2="0">
          <stop offset="0" stop-color="#ffffff" stop-opacity="0" />
          <stop offset="0.5" stop-color="#fff6e6" stop-opacity="0.5" />
          <stop offset="1" stop-color="#ffffff" stop-opacity="0" />
        </linearGradient>
        <linearGradient id="{id}wcurl" gradientUnits="userSpaceOnUse" x1="12" y1="79" x2="54" y2="79">
          <stop offset="0" style:stop-color="var(--live-deep, #281990)" />
          <stop offset="0.36" style:stop-color="var(--mark-3, #4a34ce)" />
          <stop offset="0.7" style:stop-color="var(--mark-2, #8a6eff)" />
          <stop offset="0.9" style:stop-color="var(--mark-1, #dec9ff)" />
          <stop offset="1" stop-color="#fff7ea" />
        </linearGradient>
        <linearGradient id="{id}wdash" gradientUnits="userSpaceOnUse" x1="76" y1="38" x2="92" y2="62">
          <stop offset="0" stop-color="#fff1dd" />
          <stop offset="0.35" style:stop-color="var(--mark-1, #d4b0ff)" />
          <stop offset="1" style:stop-color="var(--mark-2, #8d72ff)" />
        </linearGradient>
      </defs>
      <g class="w-group">
        <g clip-path="url(#{id}wb)">
          <rect x="14" y="14" width="74" height="76" fill="url(#{id}wm)" />
          <rect x="14" y="14" width="74" height="76" fill="url(#{id}wd)" />
          <rect x="14" y="14" width="74" height="76" fill="url(#{id}wc)" />
          <!-- Specular catch on the crown: brightens with the voice, breathes while speaking. -->
          <rect class="w-sheen" x="14" y="14" width="74" height="76" fill="url(#{id}ws)" />
          {#if mode === "thinking"}
            <!-- One slow pass of light across the body while the answer is being worked out. -->
            <g transform="skewX(-16)"><rect class="w-glint" x="-4" y="12" width="20" height="80" fill="url(#{id}wg)" /></g>
          {/if}
        </g>
        <path d={WISP_CURL} fill="url(#{id}wcurl)" />
        <g class="w-eyes" fill="#09090b">
          <g transform="translate(34.2 45.4) rotate(11)"><rect class="w-eye" x="-3.2" y="-7.4" width="6.4" height="14.8" rx="3.2" /></g>
          <g transform="translate(46.0 45.4) rotate(11)"><rect class="w-eye" x="-3.2" y="-7.4" width="6.4" height="14.8" rx="3.2" /></g>
        </g>
        <g class="w-dashes" fill="url(#{id}wdash)">
          <rect class="w-dash d1" x="81.4" y="42.0" width="8.8" height="6.2" rx="3.1" />
          <rect class="w-dash d2" x="77.4" y="54.4" width="10.0" height="6.0" rx="3.0" />
        </g>
      </g>
    </svg>
  {/if}
</span>

<style>
  .v-badge {
    position: relative;
    display: inline-grid;
    place-items: center;
    flex: none;
    overflow: visible;
  }
  .wisp-svg,
  .globe-svg,
  .morph-halo {
    grid-area: 1 / 1;
  }
  .wisp-svg,
  .globe-svg {
    width: 100%;
    height: 100%;
    display: block;
    overflow: visible;
    transform-origin: center;
  }
  /* Midpoint luminous ring pulse for the 3D rotational Wisp <-> Meridian Globe turn
     (crisp ring, no haze; fits cleanly inside the 38px bezel header without clipping y = 0). */
  .morph-halo {
    box-sizing: border-box;
    width: 114%;
    height: 114%;
    border-radius: 999px;
    pointer-events: none;
    border: 1.25px solid color-mix(in oklch, var(--live-pale, #ddd6ff) 72%, #ffffff);
    background: radial-gradient(
      circle,
      color-mix(in oklch, var(--live-2, #b4a7ff) 24%, transparent) 0%,
      transparent 68%
    );
    opacity: 0;
  }
  .v-badge.to-globe .morph-halo {
    animation: v-morph-halo 560ms cubic-bezier(0.37, 0, 0.63, 1) forwards;
  }
  .v-badge.to-wisp .morph-halo {
    animation: v-morph-halo 520ms cubic-bezier(0.37, 0, 0.63, 1) forwards;
  }
  /* Wisp -> Meridian Globe: anticipation gather, edge-on 3D turn, midpoint halo, globe unfold. */
  .v-badge.to-globe .wisp-svg {
    animation: v-wisp-out 560ms cubic-bezier(0.42, 0.04, 0.58, 0.96) forwards;
  }
  .v-badge.to-globe .w-eye {
    animation: v-morph-blink 240ms ease-in-out forwards;
  }
  .v-badge.to-globe .w-dash {
    animation: v-morph-tuck 240ms ease-in-out forwards;
  }
  .v-badge.to-globe .globe-svg {
    animation: v-globe-in 560ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
  }
  /* Meridian Globe -> Wisp: symmetric reverse 3D turn back to the companion mark. */
  .v-badge.to-wisp .globe-svg {
    animation: v-globe-out 520ms cubic-bezier(0.42, 0.04, 0.58, 0.96) forwards;
  }
  .v-badge.to-wisp .wisp-svg {
    animation: v-wisp-in 520ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
  }
  .w-group,
  .w-eye,
  .w-dash {
    transform-box: fill-box;
    transform-origin: center;
  }
  .w-sheen {
    opacity: var(--sheen, 0.5);
  }

  /* Listening: live voice energy buoys the Parchment Wisp and stretches its acoustic dissolve
     dashes. Each reading (every 47ms) starts a transition a little longer than the gap to the
     next, so the mark glides between readings instead of stepping. */
  .v-badge.listening .w-group {
    transform: translateY(var(--lift, 0px)) scale(var(--scale, 1));
    transition: transform 130ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .v-badge.listening .w-sheen {
    transition: opacity 160ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .v-badge.listening .w-dash.d1 {
    transform: translateX(var(--dash-dx, 0px));
    transition: transform 110ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .v-badge.listening .w-dash.d2 {
    transform: translateX(calc(var(--dash-dx, 0px) * 0.72));
    transition: transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  /* Thinking & speaking: calm companion levitation, acoustic dash ripple, occasional attentive blink */
  .v-badge.thinking .w-group {
    animation: v-float 1.8s ease-in-out infinite;
  }
  .v-badge.thinking .w-dash.d1 {
    animation: v-ripple 1.05s ease-in-out infinite;
  }
  .v-badge.thinking .w-dash.d2 {
    animation: v-ripple 1.05s ease-in-out -0.35s infinite;
  }
  .v-badge.thinking .w-eye {
    animation: v-blink 4.2s ease-in-out infinite;
  }
  .w-glint {
    animation: v-glint 2.8s cubic-bezier(0.45, 0, 0.2, 1) 0.3s infinite backwards;
  }
  .v-badge.speaking .w-group {
    animation: v-speak 1.25s ease-in-out infinite;
  }
  .v-badge.speaking .w-sheen {
    animation: v-sheen 1.25s ease-in-out infinite;
  }
  .v-badge.speaking .w-dash.d1 {
    animation: v-ripple 0.78s ease-in-out infinite;
  }
  .v-badge.speaking .w-dash.d2 {
    animation: v-ripple 0.78s ease-in-out -0.26s infinite;
  }

  /* ---------- Searching: the Celestial Meridian Globe ----------
     Meridians turn one way only (left limb → face → right limb, then the next takes over), the
     spark rides an ellipse built from two sine-eased translations a quarter-turn apart, and a
     second copy of the spark drawn over the sphere is lit only for the near half of the orbit,
     so the far half is hidden behind the glass. Transform and opacity only; no filters. */
  .globe-svg.fresh {
    animation: g-in 260ms cubic-bezier(0.22, 1, 0.36, 1) backwards;
  }
  .g-orbit {
    fill: none;
    stroke-linecap: round;
  }
  .g-orbit.back {
    stroke: rgb(255 255 255 / 0.24);
    stroke-width: 0.7;
  }
  .g-orbit.front {
    stroke-width: 1.05;
  }
  .g-rim {
    fill: none;
    stroke-width: 0.85;
  }
  .g-catch {
    fill: none;
    stroke-width: 0.68;
    stroke-linecap: round;
  }
  .g-lat {
    stroke: rgb(244 244 246 / 0.28);
    stroke-width: 0.6;
  }
  .g-lat.eq {
    stroke: rgb(244 244 246 / 0.44);
    stroke-width: 0.72;
  }
  .g-mer {
    stroke-width: 0.9;
    transform-box: view-box;
    transform-origin: 16px 16px;
    transform: scaleX(var(--s, 0.5));
    opacity: var(--o, 0.6);
    animation:
      g-sweep 3.4s cubic-bezier(0.37, 0, 0.63, 1) infinite,
      g-lum 3.4s infinite;
  }
  .g-mer.m1 {
    animation-delay: -1.133s;
  }
  .g-mer.m2 {
    animation-delay: -2.267s;
  }
  .g-ox {
    animation: g-ox 1.4s cubic-bezier(0.37, 0, 0.63, 1) infinite alternate;
  }
  .g-oy {
    animation: g-oy 1.4s cubic-bezier(0.37, 0, 0.63, 1) -0.7s infinite alternate;
  }
  .g-spark.back {
    opacity: 0.42;
    transform-box: fill-box;
    transform-origin: center;
    transform: scale(0.84);
  }
  .g-spark.front {
    transform-box: fill-box;
    transform-origin: center;
    animation: g-near 2.8s linear infinite;
  }

  @keyframes v-float {
    0%,
    100% {
      transform: translateY(0);
    }
    50% {
      transform: translateY(-2.4px);
    }
  }
  @keyframes v-speak {
    0%,
    100% {
      transform: translateY(0) scale(1);
    }
    30% {
      transform: translateY(-2px) scale(1.05);
    }
    65% {
      transform: translateY(0.5px) scale(0.98);
    }
  }
  @keyframes v-ripple {
    0%,
    100% {
      opacity: 1;
      transform: translateX(0);
    }
    50% {
      opacity: 0.42;
      transform: translateX(3px);
    }
  }
  @keyframes v-blink {
    0%,
    90%,
    100% {
      transform: scaleY(1);
    }
    95% {
      transform: scaleY(0.14);
    }
  }
  @keyframes v-glint {
    0% {
      transform: translateX(0);
      opacity: 0;
    }
    8% {
      opacity: 1;
    }
    50% {
      transform: translateX(96px);
      opacity: 1;
    }
    56%,
    100% {
      transform: translateX(96px);
      opacity: 0;
    }
  }
  @keyframes v-sheen {
    0%,
    100% {
      opacity: 0.46;
    }
    30% {
      opacity: 0.86;
    }
  }
  @keyframes g-in {
    from {
      opacity: 0;
      transform: scale(0.84);
    }
  }
  @keyframes v-morph-halo {
    0% {
      opacity: 0;
      transform: scale(0.76);
    }
    48% {
      opacity: 0.78;
      transform: scale(1.06);
    }
    100% {
      opacity: 0;
      transform: scale(1.18);
    }
  }
  @keyframes v-morph-blink {
    0% {
      transform: scaleY(1);
    }
    55%,
    100% {
      transform: scaleY(0.14);
    }
  }
  @keyframes v-morph-tuck {
    0% {
      transform: translateX(0);
    }
    100% {
      transform: translateX(-2.6px);
    }
  }
  @keyframes v-wisp-out {
    0% {
      opacity: 1;
      transform: translateY(0) rotate(0deg) scale(1, 1);
    }
    16% {
      opacity: 1;
      transform: translateY(0.5px) rotate(-0.8deg) scale(1.04, 0.94);
    }
    42% {
      opacity: 0.72;
      transform: translateY(0) rotate(-3.6deg) scale(0.32, 0.92);
    }
    52%,
    100% {
      opacity: 0;
      transform: translateY(0) rotate(-4.5deg) scale(0.05, 0.9);
    }
  }
  @keyframes v-globe-in {
    0%,
    44% {
      opacity: 0;
      transform: rotate(4.5deg) scale(0.05, 0.9);
    }
    58% {
      opacity: 0.9;
      transform: rotate(2.4deg) scale(0.48, 0.94);
    }
    84% {
      opacity: 1;
      transform: rotate(0.3deg) scale(1.02, 1.01);
    }
    100% {
      opacity: 1;
      transform: rotate(0deg) scale(1, 1);
    }
  }
  @keyframes v-globe-out {
    0% {
      opacity: 1;
      transform: rotate(0deg) scale(1, 1);
    }
    14% {
      opacity: 1;
      transform: rotate(0.8deg) scale(1.03, 0.96);
    }
    40% {
      opacity: 0.72;
      transform: rotate(3.6deg) scale(0.32, 0.92);
    }
    50%,
    100% {
      opacity: 0;
      transform: rotate(4.5deg) scale(0.05, 0.9);
    }
  }
  @keyframes v-wisp-in {
    0%,
    44% {
      opacity: 0;
      transform: rotate(-4.5deg) scale(0.05, 0.9);
    }
    60% {
      opacity: 0.9;
      transform: rotate(-2.2deg) scale(0.54, 0.95);
    }
    86% {
      opacity: 1;
      transform: rotate(-0.3deg) scale(1.02, 1.01);
    }
    100% {
      opacity: 1;
      transform: rotate(0deg) scale(1, 1);
    }
  }
  @keyframes g-sweep {
    from {
      transform: scaleX(-1);
    }
    to {
      transform: scaleX(1);
    }
  }
  /* Brightest crossing the face, gone at either limb (cos of the longitude). */
  @keyframes g-lum {
    0% {
      opacity: 0;
      animation-timing-function: cubic-bezier(0.33, 1, 0.68, 1);
    }
    50% {
      opacity: 1;
      animation-timing-function: cubic-bezier(0.32, 0, 0.67, 0);
    }
    100% {
      opacity: 0;
    }
  }
  @keyframes g-ox {
    from {
      transform: translateX(-14.4px);
    }
    to {
      transform: translateX(14.4px);
    }
  }
  @keyframes g-oy {
    from {
      transform: translateY(-4.4px);
    }
    to {
      transform: translateY(4.4px);
    }
  }
  /* The near half of the orbit is the first half of each turn; the hand-overs at the limbs
     happen while the spark is clear of the sphere's outline. */
  @keyframes g-near {
    0% {
      opacity: 0.5;
      transform: scale(0.86);
    }
    4% {
      opacity: 1;
    }
    25% {
      transform: scale(1.12);
    }
    46% {
      opacity: 1;
    }
    50% {
      transform: scale(0.86);
    }
    54%,
    96% {
      opacity: 0;
    }
    100% {
      opacity: 0.5;
      transform: scale(0.86);
    }
  }

  :global(:root.calm) .w-group,
  :global(:root.calm) .w-dash,
  :global(:root.calm) .w-eye,
  :global(:root.calm) .wisp-svg,
  :global(:root.calm) .globe-svg,
  :global(:root.calm) .morph-halo {
    animation: none !important;
    transform: none !important;
  }
  :global(:root.calm) .morph-halo {
    display: none;
  }
  :global(:root.calm) .w-sheen {
    animation: none !important;
  }
  :global(:root.calm) .w-glint {
    display: none;
  }
  /* Reduced motion holds the globe in one pose: three meridians at their resting longitudes and
     the spark on the near side of its orbit. */
  :global(:root.calm) .g-mer {
    animation: none;
  }
  :global(:root.calm) .g-ox {
    animation: none;
    transform: translateX(6px);
  }
  :global(:root.calm) .g-oy {
    animation: none;
    transform: translateY(4px);
  }
  :global(:root.calm) .g-spark.front {
    animation: none;
    opacity: 1;
  }
  @media (forced-colors: active) {
    .morph-halo {
      display: none;
    }
    .w-group rect:not(.w-eye),
    .w-group path {
      fill: CanvasText !important;
    }
    .w-sheen,
    .w-glint {
      display: none;
    }
    .w-eye {
      fill: Canvas !important;
    }
    .g-body {
      fill: Canvas;
    }
    .globe-svg path,
    .globe-svg .g-rim {
      stroke: CanvasText !important;
    }
    .globe-svg ellipse {
      display: none;
    }
    .g-spark {
      fill: CanvasText;
    }
  }
</style>
