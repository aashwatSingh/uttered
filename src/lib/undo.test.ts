import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { clearToasts } from "./toast";
import { deleteWithUndo } from "./undo";

describe("a delete that is still waiting", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => {
    clearToasts();
    vi.restoreAllMocks();
    vi.useRealTimers();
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
