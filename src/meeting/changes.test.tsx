import { act, fireEvent, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { inside, mine, mock, openPart, pane, pass, press, show, startClean } from "./testing";

startClean();

const m1 = () => inside.meetings.kept.get("m1")!;
const summary = () => pane("summary").textContent!;
const change = (from: string, to: string) => {
  press(`Change: ${from}`);
  fireEvent.change(screen.getByLabelText("Line"), { target: { value: to } });
};
const undo = (nth: number) => fireEvent.click(screen.getAllByRole("button", { name: "Undo" })[nth]!);

describe("the person's own changes to a summary", () => {
  it("are not replaced by Try again without a question", async () => {
    Object.assign(m1(), { status: "failed", error: "Out of memory.", edited: false });
    const write = vi.spyOn(mock, "writeMeeting");
    await show("#/notes/m1");
    change("Book the small tent", "Book the small tent today");
    press("Save");
    await pass(300);
    fireEvent.click(within(pane("summary")).getByRole("button", { name: "Try again" }));
    expect(screen.getByRole("dialog").textContent).toContain("your changes are lost");
    await pass(100);
    expect(write).not.toHaveBeenCalled();
    press("Keep mine");
    expect(summary()).toContain("Book the small tent today");
    fireEvent.click(within(pane("summary")).getByRole("button", { name: "Try again" }));
    press("Write it again");
    await pass(100);
    expect(write).toHaveBeenCalledTimes(1);
  });

  it("stay when a line that was removed before them comes back", async () => {
    await show("#/notes/m1");
    press("Remove: Book the small tent");
    await pass(200);
    change("Count the maps that are left in the shed", "Count the maps on Friday");
    press("Save");
    await pass(200);
    undo(0);
    await pass(200);
    expect(summary()).toContain("Book the small tent");
    expect(summary()).toContain("Count the maps on Friday");
    expect(summary()).not.toContain("that are left in the shed");
  });

  it("is saved once, also with Enter pressed twice or a double click on Save", async () => {
    await show("#/notes/m1");
    change("Book the small tent", "Book the small tent today");
    fireEvent.keyDown(screen.getByLabelText("Line"), { key: "Enter" });
    fireEvent.keyDown(screen.getByLabelText("Line"), { key: "Enter" });
    await pass(300);
    change("Book the small tent today", "Book the big tent");
    press("Save");
    press("Save");
    await pass(300);
    const texts = m1().written!.actions.map((a) => a.text);
    expect(texts.filter((t) => t.includes("tent"))).toEqual(["Book the big tent"]);
  });

  it("can be undone one by one, and everything is where it was", async () => {
    const before = structuredClone(m1().written);
    await show("#/notes/m1");
    press("Remove: Book the small tent");
    press("Remove: Count the maps that are left in the shed");
    await pass(300);
    expect(m1().written!.actions).toHaveLength(before!.actions.length - 2);
    undo(0);
    await pass(200);
    undo(0);
    await pass(200);
    expect(m1().written).toEqual(before);
  });

  it("survive a new summary that arrives while they are typed", async () => {
    await show("#/notes/m1");
    press("Write again");
    await pass(600);
    change("Book the small tent", "Book the small tent, and pay for it");
    // The new one says it in other words.
    act(() => {
      m1().written!.actions = [{ text: "Get a tent", owner: null, due: null, from: [] }];
      m1().status = "ready";
      mock.emit("meetingsChanged", null);
    });
    await pass(200);
    expect(summary()).toContain("Get a tent");
    expect(screen.getByLabelText<HTMLTextAreaElement>("Line").value).toBe("Book the small tent, and pay for it");
    expect(summary()).toContain("The summary was written again while you were changing this line.");
    press("Save");
    await pass(200);
    expect(m1().written!.actions.map((a) => a.text)).toEqual(["Get a tent", "Book the small tent, and pay for it"]);
    expect(screen.queryByLabelText("Line")).toBeNull();
  });

  it("do not take the cursor away from someone who went on to something else", async () => {
    await show("#/notes/m1");
    change("Book the small tent", "Book it");
    screen.getByLabelText("Title").focus();
    act(() => {
      m1().written!.actions = [];
      mock.emit("meetingsChanged", null);
    });
    await pass(200);
    expect(screen.getByLabelText<HTMLTextAreaElement>("Line").value).toBe("Book it");
    expect(document.activeElement).toBe(screen.getByLabelText("Title"));
  });
});

describe("before and after something is deleted", () => {
  const ask = async () => {
    fireEvent.click(screen.getByRole("tab", { name: "Transcript" }));
    press("Delete recording and transcript");
    return screen.getByRole("dialog").textContent!;
  };

  it("says that the note stays if its title was typed, and it does", async () => {
    await show("#/notes/m1");
    fireEvent.change(mine(), { target: { value: "" } });
    expect(await ask()).toContain("The note stays, with its title.");
    press("Delete it");
    await pass(300);
    expect(inside.notes.some((n) => n.id === "m1")).toBe(true);
    expect(document.body.textContent).toContain("Your note is still here.");
    expect(openPart()).toEqual([]);
  });

  it("says that the note goes too if nothing in it is the person's own, and it does", async () => {
    const note = { id: "m9", title: "Meeting 1 Jan 2027, 15:13", body: "", updatedAt: 1, pinned: false };
    inside.notes.push(note);
    inside.meetings.kept.set("m9", { ...structuredClone(m1()), noteId: "m9", autoTitle: note.title });
    await show("#/notes/m9");
    expect(await ask()).toContain("The note goes as well, because nothing in it is from you.");
    press("Delete it");
    await pass(300);
    expect(inside.notes.some((n) => n.id === "m9")).toBe(false);
    expect(window.location.hash).toBe("#/notes");
  });
});

describe("when a meeting could not be deleted", () => {
  const why = "The sound is deleted, but the words could not be deleted now. Uttered does it at the next start.";

  it("the page repeats what really happened, and does not add that nothing was deleted", async () => {
    vi.spyOn(mock, "deleteNote").mockRejectedValue({ code: "disk", message: why });
    await show("#/notes/m1");
    press("Delete note");
    await pass(6500);
    expect(document.body.textContent).toContain(why);
    expect(document.body.textContent).not.toContain("Nothing was deleted");
    expect(screen.getByRole("link", { name: /Kestrel Bay open day/ })).not.toBeNull();
  });

  it("the meeting stays open, with the reason", async () => {
    vi.spyOn(mock, "discardMeeting").mockRejectedValue({ code: "disk", message: why });
    await show("#/notes/m1");
    fireEvent.click(screen.getByRole("tab", { name: "Transcript" }));
    press("Delete recording and transcript");
    press("Delete it");
    await pass(300);
    expect(document.body.textContent).toContain(why);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(pane("words").textContent).toContain("Hi, can you hear me all right?");
  });
});

describe("a line deleted under a summary", () => {
  it("is said to be repeated there, perhaps, if the person had changed it", async () => {
    m1().edited = true;
    await show("#/notes/m1");
    fireEvent.click(screen.getByRole("tab", { name: "Transcript" }));
    fireEvent.click(document.querySelector('[data-n="12"]')!);
    press("Delete this line");
    expect(document.body.textContent).toContain("Line deleted. Your summary may still repeat it.");
  });
});
