// Serves the dev harness and drives it in a headless browser, for the checks beside this file.
//
// Nothing here is a new dependency: the harness is served by Vite's own API on its own port, the
// browser is the Chrome or Edge already on this PC (CHROME=<path> picks one), and it is driven
// over the DevTools protocol with Node's built-in WebSocket and fetch (Node 22 or later). The
// browser runs with a throwaway profile on a port it picks itself, so it never meets a running
// Vellum or anybody's own browser.
import { createServer } from "vite";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
export const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const BROWSERS = [
  process.env.CHROME,
  "C:/Program Files/Google/Chrome/Application/chrome.exe",
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
].filter(Boolean);
const VK = { Enter: 13, Escape: 27, Delete: 46, ArrowDown: 40, ArrowUp: 38, Tab: 9, Backspace: 8 };

export async function start() {
  const vite = await createServer({ root, logLevel: "error", server: { port: 5347, strictPort: false } });
  await vite.listen();
  const base = vite.resolvedUrls.local[0].replace(/\/$/, "");
  const exe = BROWSERS.find((p) => existsSync(p));
  if (!exe) throw new Error("No Chrome or Edge found. Set CHROME to a browser's path.");
  const profile = mkdtempSync(join(tmpdir(), "vellum-checks-"));
  const proc = spawn(exe, ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--disable-extensions", "--window-size=1120,740", "about:blank"], { stdio: "ignore" });
  // The browser writes the port it took into its profile.
  const portFile = join(profile, "DevToolsActivePort");
  for (let i = 0; i < 200 && !existsSync(portFile); i++) await sleep(50);
  if (!existsSync(portFile)) throw new Error("The browser did not start.");
  const port = Number(readFileSync(portFile, "utf8").split("\n")[0]);

  /** Open a harness page ("/dev/harness.html?demo#history") and wait for the app in it. */
  async function open(path, { width = 1120, height = 740 } = {}) {
    const target = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" })).json();
    const ws = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((ok, no) => {
      ws.addEventListener("open", ok);
      ws.addEventListener("error", no);
    });
    let n = 0;
    const replies = new Map();
    const listeners = new Map();
    ws.addEventListener("message", (m) => {
      const d = JSON.parse(m.data);
      if (d.id) {
        const r = replies.get(d.id);
        replies.delete(d.id);
        if (r) d.error ? r.no(new Error(`${d.error.message}`)) : r.ok(d.result);
      } else listeners.get(d.method)?.(d.params);
    });
    const send = (method, params = {}) =>
      new Promise((ok, no) => {
        const id = ++n;
        replies.set(id, { ok, no });
        ws.send(JSON.stringify({ id, method, params }));
      });

    /** Run a function in the page with JSON arguments and return what it returns. */
    async function js(fn, ...args) {
      const r = await send("Runtime.evaluate", { expression: `(${fn})(${args.map((a) => JSON.stringify(a)).join(",")})`, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
      return r.result.value;
    }
    /** Wait until a function in the page returns something truthy, and return it. */
    async function wait(what, fn, ...args) {
      const until = Date.now() + 6000;
      for (;;) {
        const v = await js(fn, ...args);
        if (v) return v;
        if (Date.now() > until) throw new Error(`waited for ${what}`);
        await sleep(25);
      }
    }
    async function key(k, { ctrl = false } = {}) {
      const one = k.length === 1;
      const p = { key: k, code: one ? `Key${k.toUpperCase()}` : k, windowsVirtualKeyCode: one ? k.toUpperCase().charCodeAt(0) : VK[k], modifiers: ctrl ? 2 : 0 };
      if (k === "Enter") p.text = "\r";
      await send("Input.dispatchKeyEvent", { type: p.text ? "keyDown" : "rawKeyDown", ...p });
      await send("Input.dispatchKeyEvent", { type: "keyUp", ...p });
    }
    /** Type into whatever has the focus, the way the keyboard would (an input event per call). */
    const type = (text) => send("Input.insertText", { text });
    /** A real click in the middle of an element: one found by selector, or by selector and text. */
    async function click(selector, text = null) {
      const at = await wait(`${selector}${text ? ` "${text}"` : ""} to click`, (sel, txt) => {
        const all = [...document.querySelectorAll(sel)];
        const el = txt === null ? all[0] : all.find((x) => x.textContent.trim().replace(/\s+/g, " ").startsWith(txt));
        if (!el) return null;
        el.scrollIntoView({ block: "nearest" });
        const r = el.getBoundingClientRect();
        return r.width ? { x: r.left + r.width / 2, y: r.top + r.height / 2 } : null;
      }, selector, text);
      await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
      await send("Input.dispatchMouseEvent", { type: "mousePressed", x: at.x, y: at.y, button: "left", clickCount: 1 });
      await send("Input.dispatchMouseEvent", { type: "mouseReleased", x: at.x, y: at.y, button: "left", clickCount: 1 });
    }
    /** Who still holds some text, after a collection. Takes a heap snapshot and, for every
     *  string in it that contains `text`, looks for a way back to the roots:
     *    page     how many are held by the page itself: its state, caches, closures, or a node
     *             that is in the document. `path` is the way to the first, for the failure.
     *    removed  how many are reachable only through nodes that were taken out of the document,
     *             which the browser lets go in its own time and the page cannot hurry. */
    async function heldBy(text) {
      let json = "";
      listeners.set("HeapProfiler.addHeapSnapshotChunk", (p) => (json += p.chunk));
      await send("HeapProfiler.enable");
      for (let i = 0; i < 3; i++) await send("HeapProfiler.collectGarbage");
      await send("HeapProfiler.takeHeapSnapshot", { reportProgress: false });
      listeners.delete("HeapProfiler.addHeapSnapshotChunk");
      await send("HeapProfiler.disable");
      const { snapshot, nodes, edges, strings } = JSON.parse(json);
      const { node_fields, edge_fields, node_types, edge_types } = snapshot.meta;
      const NF = node_fields.length;
      const EF = edge_fields.length;
      const [nType, nName, nEdges, nDetached] = ["type", "name", "edge_count", "detachedness"].map((f) => node_fields.indexOf(f));
      const [eType, eName, eTo] = ["type", "name_or_index", "to_node"].map((f) => edge_fields.indexOf(f));
      const count = nodes.length / NF;
      const first = new Uint32Array(count + 1);
      for (let i = 0; i < count; i++) first[i + 1] = first[i] + nodes[i * NF + nEdges];
      const wanted = new Set();
      strings.forEach((s, i) => s.includes(text) && wanted.add(i));
      const targets = [];
      for (let i = 0; i < count; i++) if (wanted.has(nodes[i * NF + nName]) && /string/.test(node_types[0][nodes[i * NF + nType]])) targets.push(i);
      // Breadth first from the roots over edges that keep things alive; `throughRemoved` decides
      // whether a node taken out of the document (detachedness 2) may pass anything on.
      const reach = (throughRemoved) => {
        const from = new Int32Array(count).fill(-1);
        const via = new Int32Array(count).fill(-1);
        const seen = new Uint8Array(count);
        seen[0] = 1;
        for (let q = [0]; q.length; ) {
          const next = [];
          for (const n of q) {
            if (!throughRemoved && nDetached >= 0 && nodes[n * NF + nDetached] === 2) continue;
            for (let e = first[n]; e < first[n + 1]; e++) {
              if (edge_types[0][edges[e * EF + eType]] === "weak") continue;
              const to = edges[e * EF + eTo] / NF;
              if (seen[to]) continue;
              seen[to] = 1;
              from[to] = n;
              via[to] = e;
              next.push(to);
            }
          }
          q = next;
        }
        return { seen, from, via };
      };
      const own = reach(false);
      const any = reach(true);
      const state = ["", " (in the document)", " (removed)"];
      const name = (i) => `${node_types[0][nodes[i * NF + nType]]} ${JSON.stringify(String(strings[nodes[i * NF + nName]]).slice(0, 60))}${state[nodes[i * NF + nDetached]] ?? ""}`;
      const edge = (e) => {
        const t = edge_types[0][edges[e * EF + eType]];
        const n = edges[e * EF + eName];
        return t === "element" || t === "hidden" ? `[${n}]` : `.${strings[n]}`;
      };
      const held = targets.filter((t) => own.seen[t]);
      const path = [];
      for (let n = held[0] ?? -1; n > 0 && own.from[n] >= 0 && path.length < 14; n = own.from[n]) path.push(`${edge(own.via[n])} of ${name(own.from[n])}`);
      return { page: held.length, removed: targets.filter((t) => !own.seen[t] && any.seen[t]).length, path: path.join("\n          <- ") };
    }

    await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
    await send("Emulation.setFocusEmulationEnabled", { enabled: true });
    await send("Page.enable");
    await send("Runtime.enable");
    await send("Page.navigate", { url: base + path });
    const page = { send, js, wait, key, type, click, heldBy, close: () => fetch(`http://127.0.0.1:${port}/json/close/${target.id}`).catch(() => {}) };
    await wait(
      "the app to load",
      () =>
        !!window.__harness &&
        (!!document.querySelector('nav[aria-label="Sections"] .nav') ||
          !!document.querySelector("#overlay .stage") ||
          // The ink layer (?ink=): its page says it is ready once it has loaded.
          (!!document.querySelector("canvas#ink") && window.__harness.calls.some((c) => c.cmd === "ink_ready"))),
    );
    return page;
  }

  async function stop() {
    proc.kill();
    await vite.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
  return { open, stop, base };
}
