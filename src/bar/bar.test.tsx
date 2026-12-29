import { act, cleanup, render, screen, fireEvent } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../lib/api";
import type { MockApi } from "../lib/mock";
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
