import { describe, expect, it, vi } from "vitest";
import { clockTime } from "../lib/format";
import type { Line, Meeting, Written } from "../lib/types";
import { LineFeed } from "./data";
import { markText, missingText } from "./words";
import { changeItem, putBack, sectionsOf } from "./written";

const line = (n: number, startMs = n * 1000, text = `line ${n}`): Line => ({ n, side: n % 2 ? "them" : "you", startMs, endMs: startMs + 900, text, echo: false });
const settle = () => new Promise((done) => setTimeout(done, 0));

/** A backend whose answers can be held back. */
function backend(lines: Line[]) {
  const waiting: (() => void)[] = [];
  const held = { on: false };
  const load = vi.fn(async (after: number) => {
    const answer = lines.filter((l) => l.n > after);
    if (held.on) await new Promise<void>((go) => waiting.push(go));
    return answer;
  });
  return { lines, load, held, letGo: () => waiting.splice(0).forEach((go) => go()) };
}

describe("the lines of a meeting", () => {
  it("asks only for what is new, and shows lines by when they were said", async () => {
    const b = backend([line(1), line(2)]);
    const feed = new LineFeed(b.load, () => undefined);
    feed.ask(0);
    await settle();
    // Line 4 was ready later and began earlier.
    b.lines.push(line(3, 6000), line(4, 2500));
    feed.ask(2);
    await settle();
    expect(b.load.mock.calls.map(([after]) => after)).toEqual([0, 2]);
    expect(feed.lines!.map((l) => l.n)).toEqual([1, 2, 4, 3]);
  });

  it("loses no line that arrives while an answer is on its way, and never shows one twice", async () => {
    const b = backend([line(1)]);
    const feed = new LineFeed(b.load, () => undefined);
    feed.ask(0);
    await settle();
    b.held.on = true;
    b.lines.push(line(2));
    feed.ask(1);
    b.lines.push(line(3));
    feed.ask(2);
    b.lines.push(line(4));
    feed.ask(3);
    for (let i = 0; i < 4; i++) {
      b.letGo();
      await settle();
    }
    expect(feed.lines!.map((l) => l.n)).toEqual([1, 2, 3, 4]);
  });

  it("drops what was deleted, also when the deletion comes while new lines are being read", async () => {
    const b = backend([1, 2, 3, 4, 5].map((n) => line(n)));
    const feed = new LineFeed(b.load, () => undefined);
    feed.ask(0);
    await settle();
    b.held.on = true;
    b.lines.push(line(6));
    feed.ask(5);
    b.lines.splice(2);
    feed.ask(2);
    for (let i = 0; i < 3; i++) {
      b.letGo();
      await settle();
    }
    expect(feed.lines!.map((l) => l.n)).toEqual([1, 2]);
  });

  it("keeps what it has when reading fails, and catches up the next time", async () => {
    const b = backend([line(1)]);
    const feed = new LineFeed(b.load, () => undefined);
    feed.ask(0);
    await settle();
    b.lines.push(line(2));
    b.load.mockRejectedValueOnce({ code: "storage", message: "The file is in use." });
    feed.ask(1);
    await settle();
    expect(feed.lines!.map((l) => l.n)).toEqual([1]);
    expect(feed.error).toBe("The file is in use.");
    b.lines.push(line(3));
    feed.ask(2);
    await settle();
    expect(feed.lines!.map((l) => l.n)).toEqual([1, 2, 3]);
    expect(feed.error).toBeNull();
  });
});

describe("a summary as lines", () => {
  const item = (text: string) => ({ text, owner: null, due: null, from: [1] });
  const written: Written = { summary: ["a", "b"], decisions: [item("c"), item("d")], actions: [], questions: [item("e")] };

  it("leaves out what is empty", () => {
    expect(sectionsOf(written).map((s) => s.key)).toEqual(["summary", "decisions", "questions"]);
  });
  it("changes or removes one line and nothing else", () => {
    expect(changeItem(written, "summary", { ...item("b"), from: [] }, 1, item("B"))!.summary).toEqual(["a", "B"]);
    const less = changeItem(written, "decisions", item("c"), 0, null)!;
    expect(less.decisions.map((d) => d.text)).toEqual(["d"]);
    expect({ ...less, decisions: [] }).toEqual({ ...written, decisions: [] });
    expect(written.decisions).toHaveLength(2);
  });
  it("finds a line where it is now, and says if it is gone", () => {
    const less = changeItem(written, "decisions", item("c"), 0, null)!;
    expect(changeItem(less, "decisions", item("d"), 1, item("D"))!.decisions.map((d) => d.text)).toEqual(["D"]);
    expect(changeItem(less, "decisions", item("c"), 0, item("C"))).toBeNull();
  });
  it("puts lines back in their old order, whichever comes back first", () => {
    const full: Written = { ...written, decisions: ["a", "b", "c", "d"].map(item) };
    const one = changeItem(full, "decisions", item("b"), 1, null)!;
    const two = changeItem(one, "decisions", item("c"), 1, null)!;
    const names = (w: Written) => w.decisions.map((d) => d.text).join("");
    expect(names(putBack(putBack(two, "decisions", 1, full), "decisions", 1, one))).toBe("abcd");
    expect(names(putBack(putBack(two, "decisions", 1, one), "decisions", 1, full))).toBe("abcd");
    // What was changed since stays changed.
    const changed = changeItem(two, "decisions", item("d"), 1, item("D"))!;
    expect(names(putBack(changed, "decisions", 1, full))).toBe("abD");
    expect(names(putBack(full, "decisions", 1, full))).toBe("abcd");
  });
});

describe("words", () => {
  it("writes clocks for any length", () => {
    expect([0, 59_999, 60_000, 3_599_999, 3_600_000, 7_325_000].map(clockTime)).toEqual(["0:00", "0:59", "1:00", "59:59", "1:00:00", "2:02:05"]);
  });
  it("says which side is missing, and when", () => {
    const meeting = { durationMs: 60_000, missing: [{ side: "them", fromMs: 190_000, toMs: 412_000, unwritten: false }, { side: "you", fromMs: 0, toMs: 60_000, unwritten: false }] } as Meeting;
    expect(missingText(meeting)).toEqual(["The other side was not recorded from 3:10 to 6:52.", "Your side was not recorded."]);
  });
  it("names every mark", () => {
    const mark = (text: string, ms: number) => markText({ ...line(1, 0), side: "mark", text, endMs: ms });
    expect(mark("asleep", 125_000)).toBe("The computer was asleep for 2 minutes 5 seconds");
    expect(mark("device", 0)).toBe("A device changed, and nothing was recorded");
    for (const kind of ["paused", "dictated"]) expect(mark(kind, 0)).not.toBe(kind);
  });
});
