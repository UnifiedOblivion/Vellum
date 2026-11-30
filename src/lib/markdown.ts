/** A small Markdown reader for notes: headings, bullet, numbered and task lists, quotes, rules,
 *  code blocks, bold, italic, inline code and links. Every piece of text is escaped before any
 *  markup is added, so a note can never inject HTML. Links carry `data-href` and only ever
 *  https; the page opens them through the app. Task boxes carry `data-task-line`, the source
 *  line `toggleTask` flips. */

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

function inline(raw: string): string {
  let s = esc(raw);
  // Code spans first, held aside so nothing inside them is formatted.
  const codes: string[] = [];
  s = s.replace(/`([^`]+)`/g, (_, c: string) => {
    codes.push(c);
    return `\u0000${codes.length - 1}\u0000`;
  });
  // Links are held aside too, so bold and italic never reach into an address ("/_drafts_/" would
  // otherwise put <em> inside the href). A link's own text is still formatted.
  const links: string[] = [];
  const hold = (html: string) => {
    links.push(html);
    return `\u0001${links.length - 1}\u0001`;
  };
  s = s.replace(/\[([^\]]+)\]\((https:\/\/[^\s)]+)\)/g, (_, t: string, u: string) => hold(`<a href="${u}" data-href="${u}">${emphasis(t)}</a>`));
  s = s.replace(/(^|[\s(])(https:\/\/[^\s<)]+[^\s<).,;:!?])/g, (_, pre: string, u: string) => `${pre}${hold(`<a href="${u}" data-href="${u}">${u}</a>`)}`);
  s = emphasis(s);
  s = s.replace(/\u0001(\d+)\u0001/g, (_, i: string) => links[+i]);
  return s.replace(/\u0000(\d+)\u0000/g, (_, i: string) => `<code>${codes[+i]}</code>`);
}

function emphasis(s: string): string {
  s = s.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  s = s.replace(/(^|[^*\w])\*([^*\s][^*]*?)\*(?![*\w])/g, "$1<em>$2</em>");
  return s.replace(/(^|[^\w])_([^_\s][^_]*?)_(?!\w)/g, "$1<em>$2</em>");
}

/** A task line: "- [ ] text" or "- [x] text" (also * and •). */
// A character outside Latin-1 is written as an escape in a regular expression (here the bullet,
// with the u flag its escape needs): the bundler escapes such characters in strings but not in a
// regex, and one of them in the built script makes the WebView hold all of it as a two-byte string
// (vite.config.ts).
const TASK = /^(\s*[-*\u{2022}]\s+\[)([ xX])(\]\s+)(.*)$/u;

/** Lines as the renderer counts them, with their line breaks kept so a toggle can put them back. */
const splitLines = (src: string) => src.split(/(\r\n?|\n)/);

/** Tick or untick the task on line `n` (counted as renderMarkdown counts, from 0). Returns the
 *  note unchanged when that line isn't a task. */
export function toggleTask(src: string, n: number): string {
  const parts = splitLines(src);
  const at = n * 2;
  const m = at < parts.length ? TASK.exec(parts[at]) : null;
  if (!m) return src;
  parts[at] = `${m[1]}${m[2] === " " ? "x" : " "}${m[3]}${m[4]}`;
  return parts.join("");
}

export function renderMarkdown(src: string): string {
  const out: string[] = [];
  let list: "ul" | "ol" | null = null;
  let para: string[] = [];
  let quote: string[] = [];
  let code: string[] | null = null;
  const flush = () => {
    if (para.length) out.push(`<p>${para.map(inline).join("<br>")}</p>`);
    para = [];
    // Consecutive "> " lines are one quote; an empty "> " line starts a new paragraph inside it.
    if (quote.length) {
      const paras = quote
        .join("\n")
        .split(/\n\s*\n/)
        .map((p) => p.split("\n").filter((l) => l.trim()))
        .filter((p) => p.length);
      out.push(`<blockquote>${paras.map((p) => `<p>${p.map(inline).join("<br>")}</p>`).join("")}</blockquote>`);
    }
    quote = [];
  };
  const close = () => {
    if (list) out.push(`</${list}>`);
    list = null;
  };
  const open = (kind: "ul" | "ol") => {
    flush();
    if (list !== kind) {
      close();
      out.push(`<${kind}>`);
      list = kind;
    }
  };
  const lines = src.replace(/\r\n?/g, "\n").split("\n");
  for (let n = 0; n < lines.length; n++) {
    const raw = lines[n];
    if (code) {
      if (/^\s*```/.test(raw)) {
        out.push(`<pre><code>${esc(code.join("\n"))}</code></pre>`);
        code = null;
      } else code.push(raw);
      continue;
    }
    const line = raw.trimEnd();
    let m: RegExpExecArray | null;
    if ((m = /^\s*>\s?(.*)$/.exec(line))) {
      if (para.length) flush();
      close();
      quote.push(m[1]);
      continue;
    }
    if (quote.length) flush();
    if (/^\s*```/.test(line)) {
      flush();
      close();
      code = [];
    } else if (!line.trim()) {
      flush();
      close();
    } else if ((m = /^(#{1,6})\s+(.*)$/.exec(line))) {
      flush();
      close();
      const level = Math.min(m[1].length + 2, 5);
      out.push(`<h${level}>${inline(m[2])}</h${level}>`);
    } else if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      flush();
      close();
      out.push("<hr>");
    } else if ((m = TASK.exec(line))) {
      open("ul");
      const done = m[2] !== " ";
      // The box is a real checkbox: the page toggles line n of the note through its autosave.
      out.push(
        `<li class="task${done ? " done" : ""}"><button type="button" class="box" role="checkbox" aria-checked="${done}" data-task-line="${n}" aria-label="${esc(m[4].replace(/\*\*|`/g, ""))}"></button><span>${inline(m[4])}</span></li>`,
      );
    } else if ((m = /^\s*[-*\u{2022}]\s+(.*)$/u.exec(line))) {
      open("ul");
      out.push(`<li>${inline(m[1])}</li>`);
    } else if ((m = /^\s*\d+[.)]\s+(.*)$/.exec(line))) {
      open("ol");
      out.push(`<li>${inline(m[1])}</li>`);
    } else {
      close();
      para.push(line.trim());
    }
  }
  if (code) out.push(`<pre><code>${esc(code.join("\n"))}</code></pre>`);
  flush();
  close();
  return out.join("");
}

/** A note's sources (research notes): a JSON list of URLs or {url, title}. */
export function parseSources(json: string): { url: string; title: string }[] {
  if (!json.trim()) return [];
  try {
    const v = JSON.parse(json);
    if (!Array.isArray(v)) return [];
    return v
      .map((x) => (typeof x === "string" ? { url: x, title: "" } : { url: String(x?.url ?? ""), title: String(x?.title ?? "") }))
      .filter((x) => x.url.startsWith("https://"));
  } catch {
    return [];
  }
}
