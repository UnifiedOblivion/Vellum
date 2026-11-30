/** Word-level diff between a raw transcript and its cleaned text, for showing what cleanup did.
 *  Words that only differ in case or punctuation count as equal (shown in their clean form). */

export type Piece =
  | { kind: "same"; text: string }
  | { kind: "struck"; text: string } // removed by cleanup
  | { kind: "changed"; from: string; to: string } // replaced: what was said, what was written
  | { kind: "added"; text: string }; // written by cleanup, or "\n" for a new line it started

const norm = (w: string) => (w === "\n" ? "\n" : w.toLowerCase().replace(/[^\p{L}\p{N}']/gu, ""));
/** Words plus explicit line breaks, so "new line" -> break shows as a correction. */
const tokens = (s: string) => s.replace(/\n/g, " \n ").split(/[ \t\r]+/).filter(Boolean);

export function wordDiff(raw: string, clean: string, maxWords = 1500): Piece[] | null {
  const ta = tokens(raw);
  const tb = tokens(clean);
  if (ta.length > maxWords || tb.length > maxWords) return null;
  const nta = ta.map(norm);
  const ntb = tb.map(norm);
  // Words both ends share need no table: only the changed middle pays the n*m cost.
  let head = 0;
  while (head < ta.length && head < tb.length && nta[head] === ntb[head] && nta[head] !== "") head++;
  let tail = 0;
  while (tail < ta.length - head && tail < tb.length - head && nta[ta.length - 1 - tail] === ntb[tb.length - 1 - tail] && nta[ta.length - 1 - tail] !== "") tail++;
  const a = ta.slice(head, ta.length - tail);
  const b = tb.slice(head, tb.length - tail);
  const na = nta.slice(head, nta.length - tail);
  const nb = ntb.slice(head, ntb.length - tail);
  const n = a.length;
  const m = b.length;
  // LCS table (n+1)*(m+1), filled from the end.
  const dp = new Uint16Array((n + 1) * (m + 1));
  const at = (i: number, j: number) => i * (m + 1) + j;
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      dp[at(i, j)] = na[i] === nb[j] && na[i] !== "" ? dp[at(i + 1, j + 1)] + 1 : Math.max(dp[at(i + 1, j)], dp[at(i, j + 1)]);
    }
  }
  const out: Piece[] = tb.slice(0, head).map((text) => ({ kind: "same" as const, text }));
  let i = 0;
  let j = 0;
  const removed: string[] = [];
  const added: string[] = [];
  const flush = () => {
    // Pair removed words with added words as changes; the rest are plain strikes or insertions.
    // Line breaks never pair with a word: they close the run, after everything it struck.
    const words = added.filter((t) => t !== "\n");
    const breaks = added.length - words.length;
    const k = Math.min(removed.length, words.length);
    for (let x = 0; x < k; x++) out.push({ kind: "changed", from: removed[x], to: words[x] });
    for (let x = k; x < removed.length; x++) out.push({ kind: "struck", text: removed[x] });
    for (let x = k; x < words.length; x++) out.push({ kind: "added", text: words[x] });
    for (let x = 0; x < breaks; x++) out.push({ kind: "added", text: "\n" });
    removed.length = 0;
    added.length = 0;
  };
  while (i < n && j < m) {
    if (na[i] === nb[j] && na[i] !== "") {
      flush();
      out.push({ kind: "same", text: b[j] });
      i++;
      j++;
    } else if (dp[at(i + 1, j)] >= dp[at(i, j + 1)]) {
      removed.push(a[i++]);
    } else {
      added.push(b[j++]);
    }
  }
  while (i < n) removed.push(a[i++]);
  while (j < m) added.push(b[j++]);
  flush();
  for (const text of tb.slice(tb.length - tail)) out.push({ kind: "same", text });
  return out;
}

export function changeCount(pieces: Piece[] | null): number {
  return pieces ? pieces.filter((p) => p.kind !== "same").length : 0;
}
