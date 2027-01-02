import { act, cleanup, render, screen, fireEvent } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../lib/api";
import type { MockApi } from "../lib/mock";
import type { SessionState } from "../lib/types";
import { Bar } from "./Bar";

describe("after an error on the bar", () => {
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("shows what the session is really doing, so Stop and Cancel stay while recording", async () => {
    vi.useFakeTimers();
    const mock = api as MockApi;
    render(<Bar />);
    await act(() => vi.advanceTimersByTimeAsync(100));
    act(() => mock.emit("session", { kind: "copied", text: "x", entryId: "a", reason: "noTextField" }));
    await act(() => vi.advanceTimersByTimeAsync(2000));
    vi.spyOn(mock, "copyText").mockRejectedValue("The clipboard is busy.");
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    await act(() => vi.advanceTimersByTimeAsync(2000));
    // A new dictation starts while the error is up, and the event for it is long past in five seconds.
    const recording = { kind: "listening", mode: "handsFree", startedAt: Date.now(), warnLimit: false } as const;
    vi.spyOn(mock, "getSession").mockResolvedValue(recording);
    act(() => mock.emit("session", recording));
    await act(() => vi.advanceTimersByTimeAsync(5000));
    expect(document.querySelector(".bar")!.getAttribute("data-scene")).toBe("live");
  });
});

describe("while the microphone opens", () => {
  const mock = api as MockApi;
  const say = (state: SessionState) => act(() => mock.emit("session", state));
  const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
  const arming = { kind: "arming", mode: "handsFree" } as const;
  const listening = () => ({ kind: "listening", mode: "handsFree", startedAt: Date.now(), warnLimit: false }) as const;
  const now = () => {
    const seen = (selector: string) => document.querySelector<HTMLElement>(`.scene[data-here] ${selector}`)!.style.visibility === "visible";
    return {
      said: screen.getByRole("status").textContent,
      starting: seen(".starting"),
      line: seen(".live-line"),
      clock: seen(".live-side") ? document.querySelector(".scene[data-here] .live-side")!.textContent : "",
    };
  };
  const waiting = { said: "Starting", starting: true, line: false, clock: "" };

  beforeEach(async () => {
    vi.useFakeTimers();
    render(<Bar />);
    await pass(100);
  });
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("changes nothing for a microphone that opens in no time", async () => {
    say(arming);
    expect(now()).toEqual({ said: "", starting: false, line: true, clock: "" });
    await pass(20);
    say(listening());
    for (let ms = 0; ms < 900; ms += 50) {
      expect(now()).toEqual({ said: "Listening", starting: false, line: true, clock: "0:00" });
      await pass(50);
    }
  });

  it("says Starting after 400 ms, without a clock, and Listening the moment it does", async () => {
    say(arming);
    await pass(399);
    expect(now()).toEqual({ said: "", starting: false, line: true, clock: "" });
    await pass(1);
    expect(now()).toEqual(waiting);
    await pass(3000);
    expect(now()).toEqual(waiting);
    const sizes = mock.barSizes.length;
    say(listening());
    expect(now()).toEqual({ said: "Listening", starting: false, line: true, clock: "0:00" });
    await pass(1000);
    expect(now().clock).toBe("0:01");
    expect(mock.barSizes.length, "the window is not resized").toBe(sizes);
  });

  it("can be cancelled or stopped meanwhile", async () => {
    const cancel = vi.spyOn(mock, "cancelSession").mockResolvedValue();
    const finish = vi.spyOn(mock, "finishSession").mockResolvedValue();
    say(arming);
    await pass(1000);
    expect(now()).toEqual(waiting);
    fireEvent.click(screen.getByRole("button", { name: "Finish and write it" }));
    expect(finish).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(cancel).toHaveBeenCalledOnce();
    say({ kind: "cancelled", canUndo: false });
    expect(screen.getByRole("status").textContent).toBe("Cancelled");
    await pass(4000);
    expect(document.querySelector(".starting"), "nothing of it is left").toBeNull();
  });

  it("starts clean the second time, also right after a cancel and while the last words are written", async () => {
    for (const between of [{ kind: "cancelled", canUndo: false }, { kind: "transcribing", mode: "handsFree" }] as SessionState[]) {
      say(arming);
      await pass(1000);
      expect(now()).toEqual(waiting);
      say(between);
      await pass(50);
      say(arming);
      expect(now()).toEqual({ said: "", starting: false, line: true, clock: "" });
      await pass(20);
      say(listening());
      await pass(1000);
      expect(now()).toEqual({ said: "Listening", starting: false, line: true, clock: "0:01" });
      say({ kind: "idle" });
      await pass(1000);
    }
  });
});

describe("when only “press enter” was said and there was nowhere to press it", () => {
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("says why, and offers neither to paste nor to copy what is not there", async () => {
    vi.useFakeTimers();
    const mock = api as MockApi;
    render(<Bar />);
    await act(() => vi.advanceTimersByTimeAsync(100));
    for (const [reason, why] of [
      ["noTextField", "No text box was selected."],
      ["insertFailed", "This app did not take the text."],
    ] as const) {
      act(() => mock.emit("session", { kind: "copied", text: "", entryId: "", reason }));
      await act(() => vi.advanceTimersByTimeAsync(2000));
      expect(document.querySelector(".card")!.textContent).toBe(why);
      expect(screen.getByRole("status").textContent).toBe(why);
      expect(screen.queryByRole("button", { name: "Copy" })).toBeNull();
    }
  });
});
