import { dayKey } from "./format";
import type { EditKind, HistoryEntry, HistoryPage } from "./types";

/** Puts a freshly read first page on top of what is already on screen. */
export function mergeHead(shown: HistoryEntry[], head: HistoryPage): { entries: HistoryEntry[]; more: boolean | null } {
  if (!head.more) return { entries: head.entries, more: false };
  const oldest = head.entries[head.entries.length - 1];
  if (!oldest) return { entries: [], more: false };
  const fresh = new Set(head.entries.map((e) => e.id));
  const rest = shown.filter((e) => e.createdAt < oldest.createdAt && !fresh.has(e.id));
  return { entries: [...head.entries, ...rest], more: null };
}

export function appendPage(shown: HistoryEntry[], page: HistoryPage): HistoryEntry[] {
  const known = new Set(shown.map((e) => e.id));
  return [...shown, ...page.entries.filter((e) => !known.has(e.id))];
}

export interface Day {
  key: string;
  entries: HistoryEntry[];
}

export function groupByDay(entries: HistoryEntry[]): Day[] {
  const days: Day[] = [];
  for (const entry of entries) {
    const key = dayKey(entry.createdAt);
    const last = days[days.length - 1];
    if (last?.key === key) last.entries.push(entry);
    else days.push({ key, entries: [entry] });
  }
  return days;
}

export const EDIT_NAMES: Record<EditKind, string> = {
  filler: "Filler",
  backtrack: "Correction",
  punctuation: "Punctuation",
  dictionary: "Dictionary",
  snippet: "Snippet",
  list: "List",
  number: "Number",
  style: "Style",
  polish: "AI polish",
};

/** One line of plain text for a row. */
export const oneLine = (text: string) => text.slice(0, 400).replace(/\s+/g, " ").trim();
