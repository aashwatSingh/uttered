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

const listOf = (w: Written, key: SectionKey): WrittenItem[] => (key === "summary" ? w.summary.map(plain) : w[key]);
const withList = (w: Written, key: SectionKey, items: WrittenItem[]): Written => (key === "summary" ? { ...w, summary: items.map((i) => i.text) } : { ...w, [key]: items });
const same = (a: WrittenItem | undefined, b: WrittenItem) => a !== undefined && a.text === b.text && a.owner === b.owner && a.due === b.due && a.from.join() === b.from.join();

// A summary can change while someone works on a line of it. So a line is found by what it says, and
// each change is made to the summary as it is by then, never to an older copy of it.

/** Where a line is now. It was at `at`. -1 if it is not there any more. */
export function placeOf(w: Written, key: SectionKey, item: WrittenItem, at: number): number {
  const list = listOf(w, key);
  return same(list[at], item) ? at : list.findIndex((x) => same(x, item));
}

/** With that line changed, or taken out for null. Null if it is not there any more. */
export function changeItem(w: Written, key: SectionKey, item: WrittenItem, at: number, next: WrittenItem | null): Written | null {
  const place = placeOf(w, key, item, at);
  if (place < 0) return null;
  return withList(w, key, listOf(w, key).flatMap((x, i) => (i !== place ? [x] : next ? [next] : [])));
}

export const addItem = (w: Written, key: SectionKey, item: WrittenItem): Written => withList(w, key, [...listOf(w, key), item]);

/** Puts one line back among the others, where it was in `before`. */
export function putBack(w: Written, key: SectionKey, at: number, before: Written): Written {
  const old = listOf(before, key);
  const item = old[at];
  const list = listOf(w, key);
  if (!item || list.some((x) => same(x, item))) return w;
  const find = (x: WrittenItem) => list.findIndex((y) => same(y, x));
  const next = old.slice(at + 1).map(find).find((i) => i >= 0);
  const last = old.slice(0, at).map(find).filter((i) => i >= 0).pop();
  const place = next ?? (last === undefined ? Math.min(at, list.length) : last + 1);
  return withList(w, key, [...list.slice(0, place), item, ...list.slice(place)]);
}
