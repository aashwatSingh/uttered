import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../lib/api";
import type { MockApi } from "../lib/mock";
import { AppProvider, forgetLists } from "../lib/store";
import { clearToasts } from "../lib/toast";
import type { Meeting, MeetingWarning, Note, Settings } from "../lib/types";
import { Notes } from "../pages/Notes";
import { Toaster } from "../ui/Toaster";

// jsdom has no modal dialogs, draws nothing and does not scroll.
HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
};
HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
  this.open = false;
};
Element.prototype.scrollIntoView = () => undefined;
Element.prototype.scrollTo = (() => undefined) as never;
window.scrollTo = (() => undefined) as never;
HTMLCanvasElement.prototype.getContext = (() => null) as never;

const mock = api as MockApi;
const asItWas = structuredClone((mock.meetings as unknown as { kept: Map<string, Meeting> }).kept.get("m1")!);
/** In small steps, because React only draws between them. */
const pass = async (ms: number) => {
  for (let gone = 0; gone < ms; gone += 50) await act(() => vi.advanceTimersByTimeAsync(Math.min(50, ms - gone)));
};
const inside = mock as unknown as { notes: Note[]; settings: Settings; meetings: { kept: Map<string, Meeting> } };
const saved = (id: string) => inside.notes.find((n) => n.id === id);
const state = () => mock.meetings.current();
const liveId = () => {
  const s = state();
  return s.kind === "idle" ? "" : s.noteId;
};

async function show(hash: string) {
  render(
    <AppProvider waiting={() => null}>
      <Notes />
      <Toaster />
    </AppProvider>,
  );
  await pass(50);
  window.location.hash = hash;
  act(() => void window.dispatchEvent(new Event("hashchange")));
  await pass(200);
}
const mine = () => screen.getByLabelText<HTMLTextAreaElement>("My notes", { selector: "textarea" });
const write = (text: string) => fireEvent.change(mine(), { target: { value: text } });
const press = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const openPart = () => screen.queryAllByRole("tab", { selected: true }).map((t) => t.textContent);
const pane = (name: string) => document.querySelector<HTMLElement>(`.pane-${name}`)!;

/** Starts a recording from the list and waits until it runs. */
async function recording() {
  press("Record a meeting");
  await pass(1200);
  expect(state().kind).toBe("recording");
}

beforeEach(() => {
  vi.useFakeTimers();
  inside.settings.meetings.told = true;
  Object.assign(inside.meetings.kept.get("m1")!, structuredClone(asItWas));
  forgetLists();
  clearToasts();
});
afterEach(async () => {
  cleanup();
  mock.flags.clear();
  if (state().kind === "recording") mock.meetings.stop();
  await vi.advanceTimersByTimeAsync(20_000);
  vi.useRealTimers();
});

describe("starting", () => {
  it("says first that the others must be told, and starts only when asked to", async () => {
    inside.settings.meetings.told = false;
    const start = vi.spyOn(mock, "startMeeting");
    await show("#/notes");
    press("Record a meeting");
    expect(screen.getByRole("dialog").textContent).toContain("Tell the others first");
    await pass(5000);
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Not now" }));
    await pass(100);
    expect(start).not.toHaveBeenCalled();
    press("Record a meeting");
    press("Start recording");
    await pass(1000);
    expect(start.mock.calls).toEqual([[null]]);
    expect(state().kind).toBe("recording");
    expect(window.location.hash).toBe(`#/notes/${liveId()}`);
    press("Stop");
    await pass(9000);
    // Only the first time.
    press("Record a meeting");
    await pass(1000);
    expect(start).toHaveBeenCalledTimes(2);
  });

  it("only explains when the tray asks for it, and nothing starts by itself", async () => {
    const start = vi.spyOn(mock, "startMeeting");
    await show("#/notes/record");
    expect(screen.getByRole("dialog").textContent).toContain("Before you record");
    expect(window.location.hash).toBe("#/notes");
    await pass(10_000);
    expect(start).not.toHaveBeenCalled();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  it("records into the open note from its own button, with what was typed a moment ago", async () => {
    await show("#/notes/n2");
    fireEvent.change(screen.getByLabelText("Note", { selector: "textarea" }), { target: { value: "typed just now" } });
    press("Record a meeting into this note");
    await pass(1200);
    expect(liveId()).toBe("n2");
    expect(mine().value).toBe("typed just now");
    expect(saved("n2")!.body).toBe("typed just now");
  });

  it("opens the note while the devices are still opening, and goes back if they do not", async () => {
    await show("#/notes");
    let answer: (error?: unknown) => void = () => undefined;
    vi.spyOn(mock, "startMeeting").mockImplementation(
      () =>
        new Promise((_, no) => {
          mock.meetings.start(null);
          answer = no;
        }),
    );
    press("Record a meeting");
    await pass(300);
    expect(window.location.hash).toBe(`#/notes/${liveId()}`);
    expect(screen.getByRole("button", { name: "Stop" })).not.toBeNull();
    const id = liveId();
    await act(async () => {
      mock.meetings.discard(id);
      answer({ code: "micMissing", message: "No microphone found." });
    });
    await pass(300);
    expect(window.location.hash).toBe("#/notes");
    expect(document.body.textContent).toContain("No microphone found.");
    expect(document.body.textContent).not.toContain("not here any more");
  });

  it("says why it could not start, and leaves the notes alone", async () => {
    mock.flags.add("noSpace");
    await show("#/notes");
    press("Record a meeting");
    await pass(200);
    expect(document.body.textContent).toContain("less than 1 GB free");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(state().kind).toBe("idle");
  });
});

describe("while it records", () => {
  it("keeps every word the person types, saves as they type, and never writes in their notes", async () => {
    const save = vi.spyOn(mock, "saveNote");
    await show("#/notes");
    await recording();
    const id = liveId();
    const box = mine();
    let text = "";
    for (const word of ["small", " tent", " on", " the", " sixteenth"]) {
      text += word;
      write(text);
      mock.meetings.arrive("them", `They said ${word.trim()}`);
      await pass(600);
      expect(mine()).toBe(box);
      expect(box.value).toBe(text);
      // Within half a second of the last key, whatever arrives meanwhile.
      expect(saved(id)!.body).toBe(text);
    }
    expect(screen.getByRole("list", { name: "Transcript" }).textContent).toContain("They said sixteenth");
    press("Stop");
    await pass(2500);
    write(`${text}!`);
    await pass(12_000);
    expect(pane("summary").textContent).toContain("open day");
    expect(mine()).toBe(box);
    expect(box.value).toBe("small tent on the sixteenth!");
    expect(saved(id)!.body).toBe("small tent on the sixteenth!");
    expect([...new Set(save.mock.calls.map(([note]) => note.body))]).toEqual(["small", "small tent", "small tent on", "small tent on the", "small tent on the sixteenth", "small tent on the sixteenth!"]);
  });

  it("always has Stop, and it works", async () => {
    await show("#/notes");
    await recording();
    const there = (when: string) => {
      const stop = screen.queryByRole<HTMLButtonElement>("button", { name: "Stop" });
      expect(stop, when).not.toBeNull();
      expect(stop!.disabled, when).toBe(false);
    };
    there("recording");
    for (const warning of ["youSilent", "themSilent", "youLost", "themLost", "diskLow", "nobodyTalking", "callOver", "nearLimit", "behind"] as MeetingWarning[]) {
      act(() => mock.meetings.warn(warning));
      there(warning);
    }
    press("Pause");
    await pass(200);
    there("paused");
    press("Carry on");
    await pass(200);
    act(() => mock.setSession({ kind: "listening", mode: "handsFree", startedAt: Date.now(), warnLimit: false }));
    there("dictating");
    expect(document.querySelector(".meters")!.textContent).toContain("dictating");
    press("Stop");
    await pass(300);
    expect(state().kind).toBe("finishing");
    act(() => mock.setSession({ kind: "idle" }));
  });

  it("asks whether to go on, says when it stops, and goes on when told to", async () => {
    await show("#/notes");
    await recording();
    act(() => mock.meetings.warn("nobodyTalking"));
    const ask = document.querySelector(".live-warning")!;
    expect(ask.textContent).toMatch(/Still recording\?.*It stops in 4:59|5:00/);
    press("Keep recording");
    await pass(200);
    expect(state()).toMatchObject({ kind: "recording", warning: null, endsAt: null });
    expect(document.querySelector(".live-warning")).toBeNull();
  });

  it("leaves someone who is typing where they are when it stops by itself", async () => {
    await show("#/notes");
    await recording();
    mine().focus();
    write("half a sent");
    act(() => mock.meetings.stop("limit"));
    await pass(100);
    expect(openPart()).toEqual(["My notes"]);
    expect(document.activeElement).toBe(mine());
    await pass(12_000);
    // The summary is there, and is only mentioned.
    expect(openPart()).toEqual(["My notes"]);
    expect(document.activeElement).toBe(mine());
  });
});

describe("afterwards", () => {
  it("opens the lines a decision came from, and marks only those", async () => {
    await show("#/notes/m1");
    fireEvent.click(within(pane("summary")).getByRole("button", { name: /^The open day is on Saturday the sixteenth\.\s*Said at 1:57/ }));
    await pass(100);
    expect(openPart()).toEqual(["Transcript"]);
    expect([...document.querySelectorAll(".word-line.said .word-at")].map((b) => b.getAttribute("data-n"))).toEqual(["5", "6"]);
    expect(document.activeElement!.getAttribute("data-n")).toBe("5");
  });

  it("writes again without a question, but asks first once the summary was changed", async () => {
    const again = vi.spyOn(mock, "writeMeeting");
    await show("#/notes/m1");
    press("Write again");
    expect(screen.queryByRole("dialog")).toBeNull();
    await pass(9000);
    expect(again).toHaveBeenCalledTimes(1);

    press("Change: Book the small tent");
    fireEvent.change(screen.getByLabelText("Line"), { target: { value: "Book the small tent today" } });
    press("Save");
    await pass(300);
    expect(pane("summary").textContent).toContain("Book the small tent today");
    press("Write again");
    expect(screen.getByRole("dialog").textContent).toContain("your changes are lost");
    press("Keep mine");
    await pass(300);
    expect(again).toHaveBeenCalledTimes(1);
    expect(pane("summary").textContent).toContain("Book the small tent today");
    press("Write again");
    press("Write it again");
    await pass(9000);
    expect(again).toHaveBeenCalledTimes(2);
    expect(pane("summary").textContent).not.toContain("Book the small tent today");
  });

  it("takes a line out of the summary, and Undo puts it back", async () => {
    await show("#/notes/m1");
    press("Remove: Book the small tent");
    await pass(200);
    expect(pane("summary").textContent).not.toContain("Book the small tent");
    press("Undo");
    await pass(200);
    expect(pane("summary").textContent).toContain("Book the small tent");
  });

  it("keeps the old summary when a new one fails", async () => {
    await show("#/notes/m1");
    mock.flags.add("writeFails");
    press("Write again");
    await pass(9000);
    expect(pane("summary").textContent).toContain("the old one is still here");
    expect(pane("summary").textContent).toContain("The open day is on Saturday the sixteenth");
  });

  it("says when too little was said, and not when the writing was stopped", async () => {
    mock.flags.add("tooLittle");
    await show("#/notes");
    await recording();
    act(() => mock.meetings.arrive("them", "hello"));
    press("Stop");
    await pass(2200);
    fireEvent.click(within(pane("summary")).getByRole("button", { name: "Stop" }));
    await pass(300);
    expect(pane("summary").textContent).toContain("There is no summary of this meeting yet.");
    fireEvent.click(within(pane("summary")).getByRole("button", { name: "Write it" }));
    await pass(9000);
    expect(pane("summary").textContent).toContain("Too little was said for a summary.");
    expect(within(pane("summary")).queryByRole("button")).toBeNull();
  });

  it("offers no download on a computer that cannot write, and says so", async () => {
    mock.flags.add("cannotWrite");
    const m1 = inside.meetings.kept.get("m1")!;
    m1.written = null;
    await show("#/notes/m1");
    expect(openPart()).toEqual(["Transcript"]);
    expect(pane("words").textContent).not.toContain("Download");
    expect(pane("summary").textContent).toContain("This computer cannot run a writing model");
    expect(pane("summary").textContent).not.toContain("Download");
  });

  it("says before a deletion that a changed summary is lost with it", async () => {
    const m1 = inside.meetings.kept.get("m1")!;
    m1.edited = true;
    await show("#/notes/m1");
    fireEvent.click(document.querySelector('[data-n="50"]')!);
    press("Delete from here to the end");
    expect(screen.getByRole("dialog").textContent).toContain("The summary is written again, and your changes to it are lost.");
    press("Keep it");
    expect(pane("summary").textContent).toContain("Book the small tent");
  });

  it("deletes from a line to the end by time, and only after a yes", async () => {
    await show("#/notes");
    await recording();
    const id = liveId();
    act(() => {
      mock.meetings.arrive("them", "before", 100, 200);
      mock.meetings.arrive("them", "later but ready first", 5000, 6000);
      mock.meetings.arrive("you", "from here", 4000, 4900);
    });
    await pass(100);
    const gone = vi.spyOn(mock, "deleteMeetingLines");
    fireEvent.click(document.querySelector('[data-n="3"]')!);
    press("Delete from here to the end");
    expect(screen.getByRole("dialog").textContent).toContain("2 lines go");
    expect(gone).not.toHaveBeenCalled();
    press("Delete");
    await pass(200);
    expect(gone.mock.calls).toEqual([[id, 3, null]]);
    const list = screen.getByRole("list", { name: "Transcript" }).textContent!;
    expect(list).toContain("before");
    expect(list).not.toContain("later but ready first");
    expect(list).not.toContain("from here");
  });
});
