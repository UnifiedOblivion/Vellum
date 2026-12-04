// Brand marks for the connectors gallery. Most come from Simple Icons (CC0 SVG paths with each
// brand's colour); the four it doesn't carry use the service's own site icon, copied into
// src/assets/brands on 2026-11-26. Microsoft's four squares are drawn here.
import {
  siAirtable,
  siAtlassian,
  siClaude,
  siClickup,
  siCloudflare,
  siCursor,
  siDropbox,
  siFigma,
  siGithub,
  siGmail,
  siGooglecalendar,
  siGooglegemini,
  siHostinger,
  siLinear,
  siMeta,
  siMiro,
  siNotion,
  siOpencode,
  siProtonmail,
  siSentry,
  siStrava,
  siStripe,
  siSupabase,
  siTodoist,
  siTrello,
  siVercel,
  siZapier,
} from "simple-icons";
import canva from "../assets/brands/canva.png";
import granola from "../assets/brands/granola.png";
import monday from "../assets/brands/monday.png";
import context7 from "../assets/brands/context7.png";
import kiro from "../assets/brands/kiro.svg";

export type Brand =
  /** One-colour SVG path on a 24-unit box (or `box`, a viewBox), drawn in `hex`. */
  | { kind: "path"; path: string; hex: string; box?: string }
  /** Several coloured shapes on a 24-unit box. */
  | { kind: "shapes"; shapes: { d: string; fill: string }[] }
  /** The site's own icon. `full` fills the tile (it brings its own background). */
  | { kind: "image"; src: string; full: boolean };

const p = (icon: { path: string; hex: string }): Brand => ({ kind: "path", path: icon.path, hex: `#${icon.hex}` });

const brands: Record<string, Brand> = {
  notion: p(siNotion),
  linear: p(siLinear),
  todoist: p(siTodoist),
  atlassian: p(siAtlassian),
  github: p(siGithub),
  clickup: p(siClickup),
  trello: p(siTrello),
  airtable: p(siAirtable),
  dropbox: p(siDropbox),
  figma: p(siFigma),
  miro: p(siMiro),
  sentry: p(siSentry),
  vercel: p(siVercel),
  cloudflare: p(siCloudflare),
  supabase: p(siSupabase),
  stripe: p(siStripe),
  zapier: p(siZapier),
  strava: p(siStrava),
  canva: { kind: "image", src: canva, full: true },
  granola: { kind: "image", src: granola, full: true },
  context7: { kind: "image", src: context7, full: true },
  monday: { kind: "image", src: monday, full: true },
  "microsoft-learn": {
    kind: "shapes",
    shapes: [
      { d: "M1 1h10.5v10.5H1z", fill: "#f25022" },
      { d: "M12.5 1H23v10.5H12.5z", fill: "#7fba00" },
      { d: "M1 12.5h10.5V23H1z", fill: "#00a4ef" },
      { d: "M12.5 12.5H23V23H12.5z", fill: "#ffb900" },
    ],
  },
  // The Assistant's coding agents, by lab. Simple Icons carries Claude, Gemini, Meta, OpenCode
  // and Cursor; OpenAI's blossom (openai.com/favicon.svg), Grok's mark (grok.com's logo) and
  // Kiro's icon (kiro.dev/icon.svg) are the labs' own, copied on 2026-11-27.
  claude: p(siClaude),
  gemini: p(siGooglegemini),
  meta: p(siMeta),
  opencode: p(siOpencode),
  cursor: p(siCursor),
  openai: {
    kind: "path",
    hex: "#000000",
    box: "29.5 29.5 121 121",
    path: "M75.91 73.628V62.232c0-.96.36-1.68 1.199-2.16l22.912-13.194c3.119-1.8 6.838-2.639 10.676-2.639 14.394 0 23.511 11.157 23.511 23.032 0 .839 0 1.799-.12 2.758l-23.752-13.914c-1.439-.84-2.879-.84-4.318 0L75.91 73.627Zm53.499 44.383v-27.23c0-1.68-.72-2.88-2.159-3.719L97.142 69.55l9.836-5.638c.839-.48 1.559-.48 2.399 0l22.912 13.195c6.598 3.839 11.035 11.995 11.035 19.912 0 9.116-5.397 17.513-13.915 20.992v.001Zm-60.577-23.99-9.836-5.758c-.84-.48-1.2-1.2-1.2-2.16v-26.39c0-12.834 9.837-22.55 23.152-22.55 5.039 0 9.716 1.679 13.676 4.678L70.993 55.516c-1.44.84-2.16 2.039-2.16 3.719v34.787-.002Zm21.173 12.234L75.91 98.339V81.546l14.095-7.917 14.094 7.917v16.793l-14.094 7.916Zm9.056 36.467c-5.038 0-9.716-1.68-13.675-4.678l23.631-13.676c1.439-.839 2.159-2.038 2.159-3.718V85.863l9.956 5.757c.84.48 1.2 1.2 1.2 2.16v26.389c0 12.835-9.957 22.552-23.27 22.552v.001Zm-28.43-26.75L47.72 102.778c-6.599-3.84-11.036-11.996-11.036-19.913 0-9.236 5.518-17.513 14.034-20.992v27.35c0 1.68.72 2.879 2.16 3.718l29.989 17.393-9.837 5.638c-.84.48-1.56.48-2.399 0Zm-1.318 19.673c-13.555 0-23.512-10.196-23.512-22.792 0-.959.12-1.919.24-2.879l23.63 13.675c1.44.84 2.88.84 4.32 0l30.108-17.392v11.395c0 .96-.361 1.68-1.2 2.16l-22.912 13.194c-3.119 1.8-6.837 2.639-10.675 2.639Zm29.748 14.274c14.515 0 26.63-10.316 29.39-23.991 13.434-3.479 22.071-16.074 22.071-28.91 0-8.396-3.598-16.553-10.076-22.43.6-2.52.96-5.039.96-7.557 0-17.153-13.915-29.99-29.989-29.99-3.239 0-6.358.48-9.477 1.56-5.398-5.278-12.835-8.637-20.992-8.637-14.515 0-26.63 10.316-29.39 23.991-13.434 3.48-22.07 16.074-22.07 28.91 0 8.396 3.598 16.553 10.075 22.431-.6 2.519-.96 5.038-.96 7.556 0 17.154 13.915 29.989 29.99 29.989 3.238 0 6.357-.479 9.476-1.559 5.397 5.278 12.835 8.637 20.992 8.637Z",
  },
  grok: {
    kind: "path",
    hex: "#000000",
    box: "0 -0.5 34 34",
    path: "M13.2371 21.0407L24.3186 12.8506C24.8619 12.4491 25.6384 12.6057 25.8973 13.2294C27.2597 16.5185 26.651 20.4712 23.9403 23.1851C21.2297 25.8989 17.4581 26.4941 14.0108 25.1386L10.2449 26.8843C15.6463 30.5806 22.2053 29.6665 26.304 25.5601C29.5551 22.3051 30.562 17.8683 29.6205 13.8673L29.629 13.8758C28.2637 7.99809 29.9647 5.64871 33.449 0.844576C33.5314 0.730667 33.6139 0.616757 33.6964 0.5L29.1113 5.09055V5.07631L13.2343 21.0436M10.9503 23.0313C7.07343 19.3235 7.74185 13.5853 11.0498 10.2763C13.4959 7.82722 17.5036 6.82767 21.0021 8.2971L24.7595 6.55998C24.0826 6.07017 23.215 5.54334 22.2195 5.17313C17.7198 3.31926 12.3326 4.24192 8.67479 7.90126C5.15635 11.4239 4.0499 16.8403 5.94992 21.4622C7.36924 24.9165 5.04257 27.3598 2.69884 29.826C1.86829 30.7002 1.0349 31.5745 0.36364 32.5L10.9474 23.0341",
  },
  kiro: { kind: "image", src: kiro, full: true },
  // Agents only T3 Code runs: Vercel's fx (fx.sh/brand/fx-logo-black.svg) and Earendil's Pi
  // (pi.dev/favicon.svg), copied on 2026-11-27. Both are black marks, so tiles draw them white.
  fx: {
    kind: "path",
    hex: "#000000",
    box: "166.241 0 155.861 156",
    path: "M237.89 0C243.18 0 249.38 1.42 253.03 3.07L255.09 4.01L250.08 18.63L247.68 17.75C244.9 16.72 241.94 15.8 238.49 15.8C234.98 15.8 232.79 16.56 231.08 18.32C229.23 20.23 227.63 23.64 226.23 29.76L226.23 29.76L226.23 29.76L225.14 34.85H241.67L260.43 34.95L260.69 34.95L260.84 35.17L278.85 61.63L296.74 34.95H320.87L291.68 76.74L322.1 119.75H299.33L299.18 119.55L241.14 40.48L239.35 49.4H222.07L205.69 127.21C203.93 135.71 201.19 142.84 196.78 147.87C192.27 153.01 186.2 155.75 178.34 155.75C174.18 155.75 170.75 155.11 167.91 154.11L166.24 153.52V137.18L166.9 137.4L169.53 138.28C172.18 139.16 174.41 139.8 177.14 139.8C178.53 139.8 179.7 139.53 180.73 138.98C181.76 138.43 182.68 137.6 183.52 136.44C185.3 133.99 186.72 130.13 187.9 124.67L203.76 49.4H189.87L191.76 39.44L192.04 39.35L206.82 34.47L208.15 28.64C210.52 18.21 213.77 10.94 218.71 6.32C223.74 1.61 230.13 0 237.89 0ZM273.99 99.08L260.07 120.25H234.54L261 82.02L273.99 99.08Z",
  },
  pi: {
    kind: "path",
    hex: "#000000",
    box: "0 0 560 560",
    path: "M420 280H280V140H0V0H420V280ZM560 560H420V280H560V560ZM140 560H0V140H140V280H280V420H140V560Z",
  },
  // Settings → Calendar's providers.
  "google-calendar": p(siGooglecalendar),
  // Connectors → Mail presets.
  gmail: p(siGmail),
  proton: p(siProtonmail),
  hostinger: p(siHostinger),
  microsoft: {
    kind: "shapes",
    shapes: [
      { d: "M1 1h10.5v10.5H1z", fill: "#f25022" },
      { d: "M12.5 1H23v10.5H12.5z", fill: "#7fba00" },
      { d: "M1 12.5h10.5V23H1z", fill: "#00a4ef" },
      { d: "M12.5 12.5H23V23H12.5z", fill: "#ffb900" },
    ],
  },
};

export const brandFor = (id: string): Brand | undefined => brands[id];

/** Relative luminance (0–1) of a #rrggbb colour. */
function luminance(hex: string): number {
  const n = parseInt(hex.slice(1), 16);
  const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * ch[0] + 0.7152 * ch[1] + 0.0722 * ch[2];
}

/** Brands whose colour is near-black (Notion, GitHub, Vercel, Miro, Sentry) would vanish on a dark
 *  tile, so they draw in white; every other mark keeps its own colour. */
export const isDarkMark = (hex: string) => luminance(hex) < 0.05;
