import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CopiedReason, SessionState } from "../lib/types";
import { clip, clockText, LINE, MARGIN, SESSION_WINDOW, sessionLook, STAGE, type Live } from "./layout";
import { Presenter, SLOW_AFTER } from "./presenter";
import { copiedLine, spoken } from "./words";

const arming: SessionState = { kind: "arming", mode: "hold" };
const listening: SessionState = { kind: "listening", mode: "hold", startedAt: 1, warnLimit: false };
const inserted: SessionState = { kind: "inserted", words: 3, entryId: "a" };
const copied: SessionState = { kind: "copied", text: "x", entryId: "a", reason: "noTextField" };

describe("presenter", () => {
  let seen: string[];
  let presenter: Presenter;
  beforeEach(() => {
    vi.useFakeTimers();
    seen = [];
    presenter = new Presenter((s) => seen.push(s.kind), () => Date.now());
  });
  afterEach(() => vi.useRealTimers());

  it("shows every state of a dictation that finishes in no time, in order", () => {
    for (const s of [{ kind: "arming", mode: "hold" }, listening, { kind: "transcribing", mode: "hold" }, { kind: "polishing", mode: "hold" }, inserted, { kind: "idle" }] as SessionState[]) presenter.receive(s);
    vi.advanceTimersByTime(5000);
    expect(seen).toEqual(["arming", "listening", "transcribing", "polishing", "inserted", "idle"]);
  });
  it("lets a new dictation cut in at once and forgets what was waiting", () => {
    presenter.receive(listening);
    presenter.receive({ kind: "transcribing", mode: "hold" });
    presenter.receive(inserted);
    presenter.receive({ kind: "arming", mode: "hold" });
    expect(seen).toEqual(["listening", "transcribing", "arming"]);
    vi.advanceTimersByTime(5000);
    expect(seen.at(-1)).toBe("arming");
  });
  it("keeps a message while the pointer is on it, then lets it go", () => {
    presenter.receive(copied);
    presenter.hold(true);
    presenter.receive({ kind: "idle" });
    vi.advanceTimersByTime(60_000);
    expect(seen).toEqual(["copied"]);
    presenter.hold(false);
    expect(seen).toEqual(["copied", "idle"]);
  });
  it("does not keep an Undo that no longer works", () => {
    presenter.receive({ kind: "cancelled", canUndo: true });
    presenter.hold(true);
    vi.advanceTimersByTime(4000);
    presenter.receive({ kind: "idle" });
    expect(seen).toEqual(["cancelled", "idle"]);
  });
  it("closes at once when asked, even under the pointer", () => {
    presenter.receive(copied);
    presenter.hold(true);
    presenter.release();
    presenter.receive({ kind: "idle" });
    expect(seen).toEqual(["copied", "idle"]);
  });
  it("shows a side notice after the insertion", () => {
    presenter.receive(inserted);
    presenter.receive({ kind: "notice", code: "polishFailed", message: "m" });
    vi.advanceTimersByTime(899);
    expect(seen).toEqual(["inserted"]);
    vi.advanceTimersByTime(1);
    expect(seen).toEqual(["inserted", "notice"]);
  });
  it("ignores repeats", () => {
    presenter.receive(listening);
    presenter.receive({ ...listening });
    expect(seen).toEqual(["listening"]);
  });
});

describe("a microphone that is slow to open", () => {
  let seen: string[];
  let presenter: Presenter;
  beforeEach(() => {
    vi.useFakeTimers();
    seen = [];
    presenter = new Presenter((s) => seen.push(s.kind === "arming" ? `${s.slow ? "starting" : "arming"} ${s.mode}` : s.kind), () => Date.now());
  });
  afterEach(() => vi.useRealTimers());

  it("is not mentioned if it opens in time", () => {
    for (const ms of [0, 20, SLOW_AFTER - 1]) {
      seen = [];
      presenter.receive(arming);
      vi.advanceTimersByTime(ms);
      presenter.receive(listening);
      vi.advanceTimersByTime(5000);
      expect(seen, `${ms} ms`).toEqual(["arming hold", "listening"]);
      presenter.receive({ kind: "idle" });
    }
  });
  it("is said to be starting until the moment it listens", () => {
    presenter.receive(arming);
    vi.advanceTimersByTime(SLOW_AFTER);
    expect(seen).toEqual(["arming hold", "starting hold"]);
    vi.advanceTimersByTime(4000);
    presenter.receive(listening);
    expect(seen).toEqual(["arming hold", "starting hold", "listening"]);
  });
  it("is forgotten when the dictation is cancelled, before or after it was mentioned", () => {
    for (const [ms, said] of [[100, ["arming hold"]], [900, ["arming hold", "starting hold"]]] as const) {
      seen = [];
      presenter.receive(arming);
      vi.advanceTimersByTime(ms);
      presenter.receive({ kind: "cancelled", canUndo: false });
      vi.advanceTimersByTime(4000);
      presenter.receive({ kind: "idle" });
      expect(seen).toEqual([...said, "cancelled", "idle"]);
    }
  });
  it("gets its full time again in the next dictation, however soon that is", () => {
    presenter.receive(arming);
    vi.advanceTimersByTime(3000);
    for (const before of [{ kind: "idle" }, { kind: "transcribing", mode: "hold" }] as SessionState[]) {
      presenter.receive(before);
      seen = [];
      presenter.receive(arming);
      vi.advanceTimersByTime(SLOW_AFTER - 1);
      expect(seen).toEqual(["arming hold"]);
      vi.advanceTimersByTime(1);
      expect(seen).toEqual(["arming hold", "starting hold"]);
    }
  });
  it("does not count time from a dictation that was cancelled just before", () => {
    presenter.receive(arming);
    vi.advanceTimersByTime(200);
    presenter.receive({ kind: "arming", mode: "handsFree" });
    vi.advanceTimersByTime(100);
    presenter.receive({ kind: "cancelled", canUndo: false });
    seen = [];
    presenter.receive(arming);
    vi.advanceTimersByTime(SLOW_AFTER - 1);
    expect(seen).toEqual(["arming hold"]);
  });
  it("is one wait, even if hold turns into hands-free in the middle", () => {
    presenter.receive(arming);
    vi.advanceTimersByTime(300);
    presenter.receive({ kind: "arming", mode: "handsFree" });
    vi.advanceTimersByTime(100);
    expect(seen).toEqual(["arming hold", "arming handsFree", "starting handsFree"]);
    presenter.receive({ kind: "arming", mode: "command" });
    expect(seen.at(-1)).toBe("starting command");
  });
  it("stops counting when the bar goes away", () => {
    presenter.receive(arming);
    presenter.stop();
    vi.advanceTimersByTime(5000);
    expect(seen).toEqual(["arming hold"]);
  });
});

describe("layout", () => {
  const live: [Live, string][] = [
    [{ kind: "arming", mode: "hold" }, "0:00"],
    [{ kind: "listening", mode: "hold", startedAt: 1, warnLimit: false }, "0:07"],
    [{ kind: "listening", mode: "handsFree", startedAt: 1, warnLimit: false }, "12:07"],
    [{ kind: "listening", mode: "handsFree", startedAt: 1, warnLimit: true }, "0:58 left"],
    [{ kind: "listening", mode: "command", startedAt: 1, warnLimit: false }, "0:02"],
    [{ kind: "transcribing", mode: "handsFree" }, ""],
    [{ kind: "polishing", mode: "hold" }, ""],
  ];
  it("keeps every piece inside the pill and the pill inside its window", () => {
    for (const [state, clock] of live) {
      const look = sessionLook(state, clock);
      const half = look.size.w / 2;
      expect(look.size.w + MARGIN * 2, state.kind).toBeLessThanOrEqual(SESSION_WINDOW.w);
      const edges: [number, number][] = [[look.line.x, LINE.w]];
      if (look.cancel.on) edges.push([look.cancel.x, 28]);
      if (look.finish.on) edges.push([look.finish.x, 28]);
      if (look.side.on) edges.push([look.side.x, look.side.w]);
      edges.sort((a, b) => a[0] - b[0]);
      for (const [x, w] of edges) expect(Math.abs(x) + w / 2, state.kind).toBeLessThanOrEqual(half);
      for (let i = 1; i < edges.length; i++) expect(edges[i]![0] - edges[i]![1] / 2).toBeGreaterThan(edges[i - 1]![0] + edges[i - 1]![1] / 2);
    }
  });
  it("offers Cancel whenever there is something to cancel by hand", () => {
    expect(sessionLook({ kind: "transcribing", mode: "hold" }, "").cancel.on).toBe(true);
    expect(sessionLook({ kind: "polishing", mode: "command" }, "").cancel.on).toBe(true);
    expect(sessionLook({ kind: "listening", mode: "handsFree", startedAt: 1, warnLimit: false }, "0:01").cancel.on).toBe(true);
  });
  it("keeps the size of the live bar while a slow microphone opens, and puts the word where the line and the clock go", () => {
    const word = 90; // "Starting" and its ring, with room to spare
    for (const mode of ["hold", "handsFree", "command"] as const) {
      const wait = sessionLook({ kind: "arming", mode, slow: true }, "0:00");
      const live = sessionLook({ kind: "listening", mode, startedAt: 1, warnLimit: false }, "0:00");
      expect(wait.size, mode).toEqual(live.size);
      expect([wait.cancel, wait.finish, wait.tag], mode).toEqual([live.cancel, live.finish, live.tag]);
      expect([wait.starting.on, wait.line.on, wait.side.on], mode).toEqual([true, false, false]);
      expect([live.starting.on, live.line.on, live.side.on], mode).toEqual([false, true, mode === "handsFree"]);
      expect(sessionLook({ kind: "arming", mode }, "0:00").starting.on, mode).toBe(false);
      expect(wait.starting.x - word / 2, mode).toBeGreaterThan(live.line.x - LINE.w / 2);
      expect(wait.starting.x + word / 2, mode).toBeLessThan(live.side.x + live.side.w / 2);
    }
  });
  it("clips from the edge the bar sits on", () => {
    expect(clip({ w: 100, h: 40 }, false)).toBe(`inset(${STAGE.h - 40}px 210px 0px 210px round 20px)`);
    expect(clip({ w: 100, h: 40 }, true)).toBe(`inset(0px 210px ${STAGE.h - 40}px 210px round 20px)`);
  });
  it("counts up, then counts down at the end", () => {
    expect(clockText(0, false, 65_900)).toBe("1:05");
    expect(clockText(0, true, 19 * 60_000)).toBe("1:00 left");
    expect(clockText(0, true, 25 * 60_000)).toBe("0:00 left");
    expect(clockText(5000, false, 0)).toBe("0:00");
  });
});

describe("words", () => {
  it("tells a screen reader that it is starting only when the bar shows it", () => {
    expect(spoken({ kind: "arming", mode: "hold" }, "windows")).toBe("");
    expect(spoken({ kind: "arming", mode: "hold", slow: true }, "windows")).toBe("Starting");
    expect(spoken(listening, "windows")).toBe("Listening");
  });
  const reasons: CopiedReason[] = ["noTextField", "insertFailed", "passwordField", "elevatedWindow", "focusChanged", "selectionChanged", "micLost", "noPasteTool"];
  it("has a different short line for each reason", () => {
    const lines = reasons.map((r) => copiedLine(r, "windows"));
    expect(new Set(lines).size).toBe(reasons.length);
    for (const line of lines) expect(line.length).toBeLessThan(80);
    expect(copiedLine("noTextField", "macos")).toContain("⌘V");
    expect(copiedLine("noTextField", "windows")).toContain("Ctrl+V");
  });
});
