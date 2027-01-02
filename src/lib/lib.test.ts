import { describe, expect, it } from "vitest";
import { axisTop, fillDays, monthLabels } from "./chart";
import { diffWords, tokenize } from "./diff";
import { bytes, dayHeading, duration, hoursAndMinutes, languageName, plural, spokenHours, wordCount } from "./format";
import { appendPage, groupByDay, mergeHead, oneLine } from "./history";
import { codeToPart, DEFAULT_SHORTCUTS, HOLD_CHOICES, joinParts, keyLabels, spokenShortcut } from "./keys";
import { mockHistory } from "./mockData";
import { go, parseRoute } from "./route";
import { overlay } from "./overlay";

const joined = (list: { text: string }[]) => list.map((s) => s.text).join("");
const changed = (list: { text: string; changed: boolean }[]) => list.filter((s) => s.changed).map((s) => s.text);

describe("diff", () => {
  it("marks dropped and new words and ignores case and punctuation", () => {
    const { said, written } = diffWords("hi sam um can we meet at two actually three", "Hi Sam, can we meet at 3?");
    expect(changed(said)).toEqual(["um", "two actually three"]);
    expect(changed(written)).toEqual(["3?"]);
  });
  it("gives back every character of both sides", () => {
    const a = "  one two\n\nthree   four ";
    const b = "One,\n1. two\n2. five";
    const { said, written } = diffWords(a, b);
    expect(joined(said)).toBe(a);
    expect(joined(written)).toBe(b);
  });
  it("handles empty sides", () => {
    expect(diffWords("", "")).toEqual({ said: [], written: [] });
    expect(changed(diffWords("", "hello").written)).toEqual(["hello"]);
    expect(changed(diffWords("um", "").said)).toEqual(["um"]);
  });
  it("splits languages that have no spaces", () => {
    const { said, written } = diffWords("明日の会議は三時です", "明日の会議は四時です");
    expect(joined(written)).toBe("明日の会議は四時です");
    expect(changed(said).join("").length).toBeLessThan("明日の会議は三時です".length);
    expect(tokenize("明日の会議").length).toBeGreaterThan(1);
  });
  it("stays quick and finds the change in a 20 minute dictation", () => {
    const words = Array.from({ length: 4000 }, (_, i) => `word${i % 377}`);
    const other = words.flatMap((w, i) => (i % 40 === 7 ? ["um", w] : [w]));
    const start = performance.now();
    const { said, written } = diffWords(other.join(" "), words.join(" "));
    expect(performance.now() - start).toBeLessThan(700);
    expect(changed(written)).toEqual([]);
    expect(changed(said).filter((w) => w === "um")).toHaveLength(100);
  });
});

describe("keys", () => {
  it("names keys the way each system does", () => {
    const caps = (s: string, p: "macos" | "windows" | "linux") => keyLabels(s, p).map((k) => k.cap);
    expect(caps("Ctrl+Alt+Meta", "windows")).toEqual(["Ctrl", "Alt", "Win"]);
    expect(caps("Ctrl+Meta+Space", "linux")).toEqual(["Ctrl", "Super", "Space"]);
    expect(caps("Ctrl+Alt+Shift+Meta+V", "macos")).toEqual(["⌃", "⌥", "⇧", "⌘", "V"]);
    expect(caps("AltRight", "macos")).toEqual(["Right ⌥"]);
    expect(spokenShortcut("CtrlRight", "windows")).toBe("Right Control");
  });
  it("puts parts in the contract's order and drops repeats", () => {
    expect(joinParts(["V", "Meta", "Ctrl", "Ctrl"])).toBe("Ctrl+Meta+V");
    expect(joinParts(["Space", "Meta", "Fn"])).toBe("Fn+Meta+Space");
    expect(joinParts(["A", "B"])).toBe("B");
    expect(codeToPart("KeyQ")).toBe("Q");
    expect(codeToPart("MetaRight")).toBe("Meta");
  });
  it("never offers AltGr or its Ctrl+Alt twin where layouts need them", () => {
    for (const p of ["windows", "linux"] as const) {
      expect(HOLD_CHOICES[p]).toContain(DEFAULT_SHORTCUTS[p].hold);
      expect(HOLD_CHOICES[p]).not.toContain("AltRight");
      expect(HOLD_CHOICES[p]).not.toContain("Ctrl+Alt");
    }
  });
});

describe("format", () => {
  it("counts, sizes and lengths", () => {
    expect(plural(1, "word")).toBe("1 word");
    expect(plural(1234, "word")).toBe("1,234 words");
    expect(bytes(487_000_000)).toBe("487\u00a0MB");
    expect(bytes(1_030_000_000)).toBe("1.0\u00a0GB");
    expect(duration(61_400)).toBe("1:01");
    expect(hoursAndMinutes(95)).toBe("1 h 35 min");
    expect(spokenHours(45)).toBe("45 minutes");
    expect(spokenHours(150)).toBe("2 and a half hours");
    expect(spokenHours(540)).toBe("9 hours");
    expect(wordCount("  a  b\nc ")).toBe(3);
  });
  it("says today and yesterday across midnight and years", () => {
    const now = new Date(2026, 0, 1, 0, 5).getTime();
    expect(dayHeading(new Date(2026, 0, 1, 0, 1).getTime(), now)).toBe("Today");
    expect(dayHeading(new Date(2025, 11, 31, 23, 59).getTime(), now)).toBe("Yesterday");
    expect(dayHeading(new Date(2025, 11, 30, 9).getTime(), now)).toBe("Tuesday, December 30, 2025");
  });
  it("does not trip over an unknown language code", () => {
    expect(languageName("fr")).toBe("French");
    expect(languageName("auto")).toBe("Detect automatically");
    expect(languageName("not a code!")).toBe("not a code!");
  });
});

describe("history", () => {
  const all = mockHistory(Date.UTC(2026, 5, 1, 12), 30);
  it("groups by day without losing or reordering anything", () => {
    const days = groupByDay(all);
    expect(days.flatMap((d) => d.entries)).toEqual(all);
    expect(new Set(days.map((d) => d.key)).size).toBe(days.length);
  });
  it("keeps older pages when the first page is read again", () => {
    const shown = all.slice(1, 25);
    const merged = mergeHead(shown, { entries: all.slice(0, 10), more: true });
    expect(merged.entries.map((e) => e.id)).toEqual(all.slice(0, 25).map((e) => e.id));
    expect(merged.more).toBeNull();
  });
  it("drops everything when history was cleared, and entries deleted from the first page", () => {
    expect(mergeHead(all, { entries: [], more: false })).toEqual({ entries: [], more: false });
    const without = all.filter((e) => e.id !== "h3");
    expect(mergeHead(all, { entries: without.slice(0, 10), more: true }).entries.some((e) => e.id === "h3")).toBe(false);
  });
  it("never shows an entry twice when pages overlap", () => {
    const ids = appendPage(all.slice(0, 10), { entries: all.slice(8, 20), more: true }).map((e) => e.id);
    expect(ids).toEqual(all.slice(0, 20).map((e) => e.id));
  });
  it("makes one line of a long text", () => {
    expect(oneLine("a\n\n b  c")).toBe("a b c");
    expect(oneLine("x".repeat(100_000)).length).toBeLessThanOrEqual(400);
  });
});

describe("chart", () => {
  const now = new Date(2026, 2, 30, 1).getTime(); // the day after clocks change in Europe
  it("always has 84 different days, ending today", () => {
    const days = fillDays([{ day: "2026-03-30", words: 5 }, { day: "1999-01-01", words: 9 }], 84, now);
    expect(days).toHaveLength(84);
    expect(new Set(days.map((d) => d.day)).size).toBe(84);
    expect(days[83]).toEqual({ day: "2026-03-30", words: 5 });
    expect(days[0]!.words).toBe(0);
  });
  it("picks a round top at or above the largest value", () => {
    for (const n of [1, 9, 88, 412, 1088, 4999, 73_000]) expect(axisTop(n)).toBeGreaterThanOrEqual(n);
    expect(axisTop(1088)).toBe(1200);
    expect(axisTop(0)).toBe(100);
  });
  it("keeps month names apart", () => {
    const labels = monthLabels(fillDays([], 84, now));
    for (let i = 1; i < labels.length; i++) expect(labels[i]!.at - labels[i - 1]!.at).toBeGreaterThanOrEqual(8);
  });
});

describe("routes", () => {
  it("understands what the tray, bar and shell may say", () => {
    expect(parseRoute("models")).toEqual({ page: "settings", part: "models" });
    expect(parseRoute("#/settings/polish")).toEqual({ page: "settings", part: "polish" });
    expect(parseRoute("History")).toEqual({ page: "home", part: null });
    expect(parseRoute("../../etc")).toEqual({ page: "home", part: null });
  });
  it("goes there", () => {
    go("notes/n1");
    expect(window.location.hash).toBe("#/notes/n1");
  });
});

describe("overlay", () => {
  it("changes only what the patch names and replaces lists whole", () => {
    const base = { a: { b: 1, c: 2 }, list: [1, 2, 3], n: null as string | null };
    expect(overlay(base, { a: { b: 5 }, list: [9] })).toEqual({ a: { b: 5, c: 2 }, list: [9], n: null });
    expect(overlay<typeof base>({ ...base, n: "x" }, { n: null })).toEqual({ ...base, n: null });
    expect(base).toEqual({ a: { b: 1, c: 2 }, list: [1, 2, 3], n: null });
  });
});

