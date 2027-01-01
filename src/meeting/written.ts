// The shape of a summary, seen as lists of lines. Only this file knows which of them carry their sources.
import type { Written, WrittenItem } from "../lib/types";

export type SectionKey = keyof Written;

export interface WrittenSection {
  key: SectionKey;
  title: string | null;
  items: WrittenItem[];
}

const plain = (text: string): WrittenItem => ({ text, owner: null, due: null, from: [] });

/** What there is to show. A part with nothing in it is left out. */
export function sectionsOf(w: Written): WrittenSection[] {
  const all: WrittenSection[] = [
    { key: "summary", title: null, items: w.summary.map(plain) },
    { key: "decisions", title: "Decisions", items: w.decisions },
    { key: "actions", title: "Action items", items: w.actions },
    { key: "questions", title: "Open questions", items: w.questions },
  ];
  return all.filter((s) => s.items.length);
}

/** The same summary with one line changed, or without it. */
export function withItem(w: Written, key: SectionKey, at: number, item: WrittenItem | null): Written {
  const swap = <T,>(list: T[], value: T | null) => list.flatMap((x, i) => (i !== at ? [x] : value === null ? [] : [value]));
  if (key === "summary") return { ...w, summary: swap(w.summary, item && item.text) };
  return { ...w, [key]: swap(w[key], item) };
}
