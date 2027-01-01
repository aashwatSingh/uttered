import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../lib/api";
import type { MockApi } from "../lib/mock";
import type { MeetingWarning, SessionState, Settings } from "../lib/types";
import { Bar } from "./Bar";
import { together } from "./layout";

const mock = api as MockApi;
const pass = async (ms: number) => {
  for (let gone = 0; gone < ms; gone += 50) await act(() => vi.advanceTimersByTimeAsync(Math.min(50, ms - gone)));
};
const inside = mock as unknown as { settings: Settings };
const stop = () => screen.queryByRole("button", { name: "Stop recording the meeting" });
const scenes: SessionState[] = [
  { kind: "arming", mode: "hold" },
  { kind: "listening", mode: "hold", startedAt: 0, warnLimit: false },
  { kind: "listening", mode: "handsFree", startedAt: 0, warnLimit: false },
  { kind: "transcribing", mode: "hold" },
  { kind: "polishing", mode: "hold" },
  { kind: "inserted", words: 12, entryId: "a" },
  { kind: "copied", text: "some words", entryId: "a", reason: "noTextField" },
  { kind: "cancelled", canUndo: true },
  { kind: "notice", code: "internal", message: "Something went wrong.", action: "retry", entryId: "a" },
  { kind: "idle" },
];

// Nothing has a size in jsdom, so give what is measured one.
Object.defineProperties(HTMLElement.prototype, {
  offsetWidth: { configurable: true, get: () => 120 },
  offsetHeight: { configurable: true, get: () => 40 },
});

async function record() {
  void mock.startMeeting(null);
  await pass(600);
  expect(mock.meetings.current().kind).toBe("recording");
}

describe("the bar while a meeting is recorded", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(async () => {
    act(() => mock.setSession({ kind: "idle" }));
    cleanup();
    inside.settings.bar.visible = "always";
    mock.meetings.stop();
    await vi.advanceTimersByTimeAsync(20_000);
    vi.useRealTimers();
  });

  it("has the clock and Stop in every scene, and Stop works", async () => {
    render(<Bar />);
    await pass(200);
    await record();
    for (const s of scenes) {
      act(() => mock.setSession(s));
      await pass(1700);
      expect(stop(), s.kind).not.toBeNull();
      expect(screen.getByRole("button", { name: /^Recording, \d:\d\d\. Open the note$/ }), s.kind).not.toBeNull();
      expect(mock.barInteractive, `${s.kind} takes clicks`).toBe(true);
    }
    fireEvent.click(stop()!);
    await pass(100);
    expect(mock.meetings.current().kind).toBe("finishing");
  });

  it("stays on the screen when the bar is set to show only while dictating", async () => {
    inside.settings.bar.visible = "whileDictating";
    render(<Bar />);
    await pass(200);
    expect(mock.barInteractive).toBe(false);
    await record();
    expect(stop()).not.toBeNull();
    expect(stop()!.closest("[data-hidden]")).toBeNull();
    expect(mock.barInteractive).toBe(true);
  });

  it("leaves the scenes of a dictation as they are without a meeting", async () => {
    render(<Bar />);
    await pass(200);
    const look = async (s: SessionState) => {
      act(() => mock.setSession(s));
      await pass(1700);
      return document.querySelector(".bar:not(.bar-rec) .scene[data-here]")!.innerHTML;
    };
    const talking = scenes.filter((s) => s.kind !== "idle" && s.kind !== "listening");
    const before: string[] = [];
    for (const s of talking) before.push(await look(s));
    act(() => mock.setSession({ kind: "idle" }));
    await pass(1700);
    const plain = mock.barSizes.length;
    await record();
    const during: string[] = [];
    for (const s of talking) during.push(await look(s));
    expect(during).toEqual(before);
    expect(mock.barSizes.length).toBeGreaterThan(plain);
  });

  it("gives the window back as it was when the recording is over", async () => {
    render(<Bar />);
    await pass(800);
    const before = mock.barSizes.at(-1);
    await record();
    await pass(800);
    expect(mock.barSizes.at(-1)).toEqual([132, 52]);
    act(() => mock.meetings.stop());
    await pass(4000);
    expect(document.querySelector(".bar-rec")).toBeNull();
    expect(mock.barSizes.at(-1)).toEqual(before);
  });

  it("asks the two questions, and not during a dictation", async () => {
    render(<Bar />);
    await pass(200);
    await record();
    for (const [warning, text] of [["nobodyTalking", "Still recording?"], ["callOver", "Call over?"]] as [MeetingWarning, string][]) {
      act(() => mock.setSession({ kind: "listening", mode: "hold", startedAt: Date.now(), warnLimit: false }));
      act(() => mock.meetings.warn(warning));
      await pass(100);
      expect(document.querySelector(".bar-rec")!.textContent).not.toContain(text);
      act(() => mock.setSession({ kind: "idle" }));
      await pass(300);
      expect(document.querySelector(".bar-rec")!.textContent).toMatch(/It stops in \d:\d\d/);
      expect(document.querySelector(".bar-rec")!.textContent).toContain(text);
      expect(stop()).not.toBeNull();
      fireEvent.click(screen.getByRole("button", { name: "Keep recording" }));
      await pass(200);
      expect(mock.meetings.current()).toMatchObject({ kind: "recording", warning: null });
      expect(document.querySelector(".bar-rec")!.textContent).not.toContain(text);
    }
  });

  it("says why a recording ended by itself, and nothing when it was stopped", async () => {
    render(<Bar />);
    await pass(200);
    await record();
    act(() => mock.meetings.stop("quiet"));
    await pass(5000);
    expect(document.querySelector(".bar-rec")!.textContent).toContain("because nobody spoke for 15 minutes");
    await pass(6000);
    expect(document.querySelector(".bar-rec")).toBeNull();
    await record();
    fireEvent.click(stop()!);
    await pass(100);
    expect(document.querySelector(".rec-say")).toBeNull();
    await pass(3000);
    expect(document.querySelector(".bar-rec")).toBeNull();
  });
});

describe("the two pills side by side", () => {
  it("are in the middle together, never overlap, and the window is no larger than both", () => {
    for (const w of [40, 182, 277, 380]) {
      const main = { w, h: 40 };
      const mark = { w: 134, h: 40 };
      const at = together(main, mark, false);
      const edges = { left: at.main - w / 2, mainRight: at.main + w / 2, markLeft: at.mark - 67, right: at.mark + 67 };
      expect(edges.markLeft - edges.mainRight).toBe(6);
      expect(edges.left).toBe(-edges.right);
      expect(at.window).toEqual({ w: w + 6 + 134 + 12, h: 52 });
      expect(at.window.w).toBeLessThanOrEqual(560);
    }
    const alone = together({ w: 44, h: 10 }, { w: 134, h: 40 }, true);
    expect(alone).toEqual({ main: -67 - 6 - 22, mark: 0, window: { w: 146, h: 52 } });
  });
});
