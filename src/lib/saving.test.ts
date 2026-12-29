import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { NoteSaver, sortNotes } from "./noteSaver";
import { clearToasts } from "./toast";
import { deleteWithUndo, flushDeletes } from "./undo";
import type { Note } from "./types";

const blank: Note = { id: "", title: "", body: "", updatedAt: 0, pinned: false };

describe("note saver", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  function backend() {
    const notes: Note[] = [{ ...blank, id: "old", title: "Old", updatedAt: 5 }];
    let next = 1;
    const send = vi.fn(async (note: Note) => {
      await new Promise((r) => setTimeout(r, 50));
      const at = Date.now();
      if (!note.id) notes.push({ ...note, id: `n${next++}`, updatedAt: at });
      else notes.splice(notes.findIndex((n) => n.id === note.id), 1, { ...note, updatedAt: at });
      return notes.map((n) => ({ ...n }));
    });
    return { notes, send };
  }

  it("waits for a pause, within half a second", async () => {
    const { send } = backend();
    const saver = new NoteSaver({ ...blank, id: "old" }, send, () => undefined);
    saver.edit({ body: "a" });
    await vi.advanceTimersByTimeAsync(300);
    saver.edit({ body: "ab" });
    await vi.advanceTimersByTimeAsync(399);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0]![0].body).toBe("ab");
  });
  it("creates a new note once, even when typing goes on during the first save", async () => {
    const { notes, send } = backend();
    const saver = new NoteSaver(blank, send, () => undefined);
    saver.edit({ body: "first" });
    void saver.flush();
    await vi.advanceTimersByTimeAsync(10);
    saver.edit({ body: "first and more" });
    void saver.flush();
    await vi.advanceTimersByTimeAsync(500);
    expect(notes.filter((n) => n.id !== "old")).toHaveLength(1);
    expect(notes.at(-1)!.body).toBe("first and more");
    expect(saver.note.id).toBe("n1");
    expect(saver.state).toBe("saved");
  });
  it("does not keep an empty new note", async () => {
    const { send } = backend();
    const saver = new NoteSaver(blank, send, () => undefined);
    saver.edit({ body: "x" });
    saver.edit({ body: "" });
    await saver.flush();
    expect(send).not.toHaveBeenCalled();
  });
  it("says so and tries again when saving fails", async () => {
    const { send, notes } = backend();
    send.mockRejectedValueOnce({ code: "storage", message: "no" });
    const states: string[] = [];
    const saver = new NoteSaver({ ...blank, id: "old" }, send, (s) => states.push(s.state));
    saver.edit({ body: "keep me" });
    await saver.flush();
    expect(states.at(-1)).toBe("failed");
    await vi.advanceTimersByTimeAsync(4100);
    expect(notes[0]!.body).toBe("keep me");
    expect(states.at(-1)).toBe("saved");
  });
  it("sorts pinned first, then newest", () => {
    const list = [{ ...blank, id: "a", updatedAt: 1 }, { ...blank, id: "b", updatedAt: 3 }, { ...blank, id: "c", updatedAt: 0, pinned: true }];
    expect(sortNotes(list).map((n) => n.id)).toEqual(["c", "b", "a"]);
  });
});

describe("delete with undo", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => {
    clearToasts();
    vi.useRealTimers();
  });
  it("sends the delete after a few seconds, once", async () => {
    const send = vi.fn(async () => undefined);
    deleteWithUndo("t", ["1"], "Deleted", send);
    await vi.advanceTimersByTimeAsync(5900);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(200);
    expect(send).toHaveBeenCalledTimes(1);
    await flushDeletes();
    expect(send).toHaveBeenCalledTimes(1);
  });
  it("sends it at once when the window goes away", async () => {
    const send = vi.fn(async () => undefined);
    deleteWithUndo("t", ["2"], "Deleted", send);
    window.dispatchEvent(new Event("pagehide"));
    expect(send).toHaveBeenCalledTimes(1);
  });
});
