export interface Segment {
  text: string;
  changed: boolean;
}

interface Token {
  /** The word with the space after it, so joining tokens gives the text back. */
  text: string;
  key: string;
}

const UNSPACED = /[\u0e00-\u0e7f\u3040-\u30ff\u3400-\u9fff\uf900-\ufaff]/;
const EDGE = /^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu;

function keyOf(word: string): string {
  const bare = word.replace(EDGE, "").toLowerCase();
  return bare || word.trim();
}

export function tokenize(text: string): Token[] {
  if (UNSPACED.test(text) && typeof Intl !== "undefined" && "Segmenter" in Intl) {
    const out: Token[] = [];
    for (const { segment } of new Intl.Segmenter(undefined, { granularity: "word" }).segment(text)) {
      const last = out[out.length - 1];
      if (last && !/[\p{L}\p{N}]/u.test(segment)) last.text += segment;
      else out.push({ text: segment, key: keyOf(segment) });
    }
    return out;
  }
  return (text.match(/\s*\S+\s*/g) ?? []).map((word) => ({ text: word, key: keyOf(word) }));
}

/** Marks which tokens have no partner on the other side. Case and punctuation do not count. */
function align(a: Token[], b: Token[]): [Uint8Array, Uint8Array] {
  const left = new Uint8Array(a.length);
  const right = new Uint8Array(b.length);
  let start = 0;
  while (start < a.length && start < b.length && a[start]!.key === b[start]!.key) start++;
  let endA = a.length;
  let endB = b.length;
  while (endA > start && endB > start && a[endA - 1]!.key === b[endB - 1]!.key) {
    endA--;
    endB--;
  }
  const n = endA - start;
  const m = endB - start;
  if (n * m <= 4_000_000) lcs(a, b, start, n, m, left, right);
  else resync(a, b, start, endA, endB, left, right);
  return [left, right];
}

function lcs(a: Token[], b: Token[], start: number, n: number, m: number, left: Uint8Array, right: Uint8Array) {
  const width = m + 1;
  const table = new Uint16Array((n + 1) * width);
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      table[i * width + j] =
        a[start + i]!.key === b[start + j]!.key
          ? table[(i + 1) * width + j + 1]! + 1
          : Math.max(table[(i + 1) * width + j]!, table[i * width + j + 1]!);
    }
  }
  let i = 0;
  let j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && a[start + i]!.key === b[start + j]!.key) {
      i++;
      j++;
    } else if (j >= m || (i < n && table[(i + 1) * width + j]! >= table[i * width + j + 1]!)) {
      left[start + i++] = 1;
    } else {
      right[start + j++] = 1;
    }
  }
}

/** For very long dictations: walk both sides and look a little ahead for the next match. */
function resync(a: Token[], b: Token[], start: number, endA: number, endB: number, left: Uint8Array, right: Uint8Array) {
  const LOOK = 48;
  let i = start;
  let j = start;
  while (i < endA && j < endB) {
    if (a[i]!.key === b[j]!.key) {
      i++;
      j++;
      continue;
    }
    let skipA = -1;
    let skipB = -1;
    search: for (let total = 1; total <= LOOK; total++) {
      for (let x = 0; x <= total; x++) {
        const y = total - x;
        if (i + x < endA && j + y < endB && a[i + x]!.key === b[j + y]!.key) {
          skipA = x;
          skipB = y;
          break search;
        }
      }
    }
    if (skipA < 0) {
      skipA = 1;
      skipB = 1;
    }
    while (skipA-- > 0) left[i++] = 1;
    while (skipB-- > 0) right[j++] = 1;
  }
  while (i < endA) left[i++] = 1;
  while (j < endB) right[j++] = 1;
}

function paint(tokens: Token[], marks: Uint8Array): Segment[] {
  const out: Segment[] = [];
  for (let i = 0; i < tokens.length; i++) {
    const changed = marks[i] === 1;
    const last = out[out.length - 1];
    if (last && last.changed === changed) last.text += tokens[i]!.text;
    else out.push({ text: tokens[i]!.text, changed });
  }
  // Keep trailing spaces outside the mark, so a highlight hugs its words.
  return out.flatMap((s) => {
    if (!s.changed) return [s];
    const space = /\s+$/.exec(s.text)?.[0] ?? "";
    const word = space ? s.text.slice(0, -space.length) : s.text;
    return space ? [{ text: word, changed: true }, { text: space, changed: false }] : [s];
  });
}

export function diffWords(said: string, written: string): { said: Segment[]; written: Segment[] } {
  const a = tokenize(said);
  const b = tokenize(written);
  const [left, right] = align(a, b);
  return { said: paint(a, left), written: paint(b, right) };
}
