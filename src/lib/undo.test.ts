import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { clearToasts, toast, useToasts } from "./toast";
import { deleteWithUndo } from "./undo";

describe("a delete that is still waiting", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => {
    clearToasts();
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  it("keeps its Undo on the screen, however many messages follow", async () => {
    const { result, unmount } = renderHook(() => useToasts());
    const shown = () => result.current.map((t) => t.text);
    const send = vi.fn(async () => undefined);
    act(() => {
      for (const n of [1, 2, 3, 4]) deleteWithUndo("word", [`w${n}`], `Word ${n} deleted.`, send);
    });
    expect(shown()).toEqual(["Word 1 deleted.", "Word 2 deleted.", "Word 3 deleted.", "Word 4 deleted."]);
    // Messages without a button still make room for each other, and the newest is always shown.
    act(() => {
      toast({ text: "Copied." });
      toast({ text: "Saved." });
    });
    expect(shown().slice(4)).toEqual(["Saved."]);
    await act(() => vi.advanceTimersByTimeAsync(10_000));
    act(() => {
      clearToasts();
      for (const n of [1, 2, 3, 4]) toast({ text: `Said ${n}.` });
    });
    expect(shown()).toEqual(["Said 2.", "Said 3.", "Said 4."]);
    unmount();
  });

  const leave: Record<string, () => void> = {
    "loses focus": () => window.dispatchEvent(new Event("blur")),
    "is hidden": () => {
      vi.spyOn(document, "hidden", "get").mockReturnValue(true);
      document.dispatchEvent(new Event("visibilitychange"));
    },
    closes: () => window.dispatchEvent(new Event("beforeunload")),
    "goes away": () => window.dispatchEvent(new Event("pagehide")),
  };

  for (const [what, happen] of Object.entries(leave)) {
    it(`is sent once when the window ${what}`, async () => {
      const send = vi.fn(async () => undefined);
      deleteWithUndo("note", [what], "Note deleted.", send);
      happen();
      expect(send).toHaveBeenCalledTimes(1);
      for (const again of Object.values(leave)) again();
      await vi.advanceTimersByTimeAsync(10_000);
      expect(send).toHaveBeenCalledTimes(1);
    });
  }
});
