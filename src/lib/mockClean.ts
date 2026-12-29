// A small stand-in for crates/text, used only in the browser preview and in tests.
import type { CleanupPreview, DictionaryEntry, Edit, Settings, Snippet, Tone, Category } from "./types";

const VALUE = "(?:one|two|three|four|five|six|seven|eight|nine|ten|\\d+|monday|tuesday|wednesday|thursday|friday|saturday|sunday)";
const NUMBERS: [RegExp, string][] = [
  [/\bthree thirty\b/gi, "3:30"],
  [/\bfour fifteen\b/gi, "4:15"],
  [/\btwenty five\b/gi, "25"],
  [/\bforty two\b/gi, "42"],
  [/\bfifteen\b/gi, "15"],
  [/\btwenty\b/gi, "20"],
  [/\bten\b/gi, "10"],
];
const SPOKEN: [RegExp, string][] = [
  [/,?\s*\bnew paragraph\b[,.]?\s*/gi, "\n\n"],
  [/,?\s*\bnew line\b[,.]?\s*/gi, "\n"],
  [/\s*\bquestion mark\b/gi, "?"],
  [/\s*\bcomma\b/gi, ","],
];

export interface MockCleanOptions {
  cleanup: Settings["cleanup"];
  tone: Tone;
  category: Category;
  dictionary: DictionaryEntry[];
  snippets: Snippet[];
}

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const sentenceCase = (s: string) =>
  s.replace(/(^|[.!?]\s+|\n+(?:\d+\. )?)([a-z])/g, (_, before: string, letter: string) => before + letter.toUpperCase());

const KEEPS_CAPITAL = /^(?:I|(?:Mon|Tues|Wednes|Thurs|Fri|Satur|Sun)day|January|February|March|April|May|June|July|August|September|October|November|December)$/;
/** Lowercase style: sentences start small, apart from "I", days, months and acronyms. */
const lowerStarts = (s: string) =>
  s.replace(/(^|[.!?]\s+|\n+)([A-Z][a-z']*)(?![A-Za-z])/g, (all, before: string, word: string) =>
    KEEPS_CAPITAL.test(word.replace(/'.*$/, "")) ? all : before + word.charAt(0).toLowerCase() + word.slice(1));

export function mockClean(raw: string, o: MockCleanOptions): CleanupPreview {
  const edits: Edit[] = [];
  let text = raw.trim();

  for (const s of o.snippets) {
    const bare = text.toLowerCase().replace(/[.!?,]+$/, "");
    if (bare === s.trigger.toLowerCase()) return { text: s.expansion, edits: [{ kind: "snippet", from: text, to: s.expansion }] };
    text = text.replace(new RegExp(`\\b${escape(s.trigger)}\\b`, "gi"), (m) => {
      edits.push({ kind: "snippet", from: m, to: s.expansion });
      return s.expansion;
    });
  }
  for (const d of o.dictionary) {
    for (const form of [...d.soundsLike, d.word]) {
      if (!form.trim()) continue;
      text = text.replace(new RegExp(`(?<![\\w])${escape(form)}(?![\\w])`, "gi"), (m) => {
        if (m !== d.word) edits.push({ kind: "dictionary", from: m, to: d.word });
        return d.word;
      });
    }
  }
  if (o.cleanup.level === "none") return { text, edits };

  if (o.cleanup.removeFillers) {
    text = text.replace(/\b(?:um+|uh+|erm?|hmm+)\b,?\s*/gi, (m) => {
      edits.push({ kind: "filler", from: m.trim().replace(/,$/, ""), to: "" });
      return "";
    });
    text = text.replace(/\b(the|i|a|to|and|we) \1\b/gi, (m, w: string) => {
      edits.push({ kind: "filler", from: m, to: w });
      return w;
    });
  }
  if (o.cleanup.backtrack) {
    text = text.replace(new RegExp(`\\b(${VALUE}),? (?:actually|no wait|sorry) (${VALUE})\\b`, "gi"), (m, _a, b: string) => {
      edits.push({ kind: "backtrack", from: m, to: b });
      return b;
    });
    text = text.replace(/[^.!?\n]*?\bscratch that\b[,.]?\s*/gi, (m) => {
      edits.push({ kind: "backtrack", from: m.trim(), to: "" });
      return "";
    });
  }
  if (o.cleanup.lists && /\bfirst\b.+\bsecond\b/i.test(text)) {
    const [head, ...items] = text.split(/,?\s*\b(?:and )?(?:first|second|third)\b,?\s+/i);
    text = `${head!.replace(/[,:]?\s*$/, ":")}\n${items.map((item, i) => `${i + 1}. ${item.trim()}`).join("\n")}`;
    edits.push({ kind: "list", from: "first … second …", to: `${items.length} items` });
  }
  if (o.cleanup.spokenPunctuation) {
    for (const [pattern, mark] of SPOKEN) {
      text = text.replace(pattern, (m) => {
        edits.push({ kind: "punctuation", from: m.trim(), to: mark });
        return mark;
      });
    }
  }
  if (o.cleanup.numbers) {
    const clock = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
    text = text.replace(/\bat (one|two|three|four|five|six|seven|eight|nine)\b(?! (?:of|thirty|fifteen))/gi, (_, n: string) => {
      const digit = String(clock.indexOf(n.toLowerCase()) + 1);
      edits.push({ kind: "number", from: n, to: digit });
      return `at ${digit}`;
    });
    for (const [pattern, digits] of NUMBERS) {
      text = text.replace(pattern, (m) => {
        edits.push({ kind: "number", from: m, to: digits });
        return digits;
      });
    }
  }
  text = text
    .replace(/ {2,}/g, " ")
    .replace(/\s+([,.?!])/g, "$1")
    .replace(/\bi\b/g, "I")
    .replace(/\b(?:monday|tuesday|wednesday|thursday|friday|saturday|sunday|january|february|april|june|july|august|september|october|november|december|march(?= (?:is|was|and|to|\d))|may(?= \d))\b/g, (m) => m[0]!.toUpperCase() + m.slice(1))
    .trim();
  if (!text) return { text, edits };

  if (o.category !== "code") {
    text = o.tone === "veryCasual" ? lowerStarts(text) : sentenceCase(text);
    const ended = /[.!?:]$/.test(text);
    if (o.tone === "formal" && !ended) text += ".";
    if (o.tone !== "formal" && text.endsWith(".")) text = text.slice(0, -1);
    if (o.tone === "veryCasual") edits.push({ kind: "style", from: "Sentence case", to: "lowercase" });
  }
  return { text, edits };
}
