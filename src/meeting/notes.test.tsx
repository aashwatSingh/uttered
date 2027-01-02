import { act, cleanup, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { MeetingWarning, Recording, Writer } from "../lib/types";
import { inside, liveId, mine, mock, openPart, pane, pass, press, recording, saved, show, startClean, state, write } from "./testing";

startClean();
const m1 = () => inside.meetings.kept.get("m1")!;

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

  it("is read out once, and not with every second of the clock", async () => {
    await show("#/notes");
    await recording();
    const heard: string[] = [];
    const region = () => document.querySelector(".live-warning [role=status]")?.textContent ?? "";
    const listen = async (ms: number) => {
      for (let gone = 0; gone < ms; gone += 250) {
        await pass(250);
        if (region() && heard.at(-1) !== region()) heard.push(region());
      }
    };
    act(() => mock.meetings.warn("nobodyTalking"));
    await listen(6000);
    expect(document.querySelector(".live-warning")!.textContent).toMatch(/It stops in 4:5\d/);
    expect(heard).toEqual(["Still recording? Nobody has spoken for 10 minutes. It stops in 5 minutes."]);
    // The other side is still talking, so there is no end yet. Then there is one.
    const live = (endsAt: number | null) => act(() => mock.emit("meeting", { ...(state() as Recording), warning: "callOver", endsAt }));
    heard.length = 0;
    live(null);
    expect(document.querySelector(".live-warning")!.textContent).not.toContain("It stops in");
    expect(region()).toBe("Call over? Your call seems to have ended.");
    live(Date.now() + 120_000);
    expect(region()).toBe("Call over? Your call seems to have ended. It stops in 2 minutes.");
    live(null);
    live(Date.now() + 90_000);
    expect(region()).toBe("Call over? Your call seems to have ended. It stops in 2 minutes.");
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

  it("says before the download what the model needs, and that writing takes a while", async () => {
    mock.flags.add("noWriter");
    const writers = (inside.meetings as unknown as { writers: Writer[] }).writers;
    writers[0]!.state = "absent";
    m1().written = null;
    await show("#/notes/m1");
    const offer = pane("words").querySelector(".offer")!;
    expect(offer.textContent).toContain("about 4 GB of free memory while it writes");
    expect(offer.textContent).toContain("Writing takes some minutes");
    expect(within(offer as HTMLElement).getByRole("button").textContent).toMatch(/Download, 1\.1\sGB/);
    writers[0]!.state = "ready";
  });

  it("offers no download on a computer that cannot write, and says so", async () => {
    mock.flags.add("cannotWrite");
    m1().written = null;
    await show("#/notes/m1");
    expect(openPart()).toEqual(["Transcript"]);
    expect(pane("words").textContent).not.toContain("Download");
    expect(pane("summary").textContent).toContain("Uttered cannot write summaries on this computer");
    expect(pane("summary").textContent).not.toContain("Download");
  });

  it("says before a deletion that a changed summary is lost with it", async () => {
    m1().edited = true;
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

describe("a note that has just been started", () => {
  const address = () => act(() => void window.dispatchEvent(new Event("hashchange")));
  const type = (text: string) => fireEvent.change(screen.getByLabelText("Note", { selector: "textarea" }), { target: { value: text } });
  const notesWith = (text: string) => inside.notes.filter((n) => n.body === text).length;

  it("is deleted when Delete is pressed before it was ever saved", async () => {
    await show("#/notes/new");
    type("thrown away at once");
    press("Delete");
    address();
    await pass(10_000);
    expect(notesWith("thrown away at once")).toBe(0);
  });

  it("comes back with Undo, like any other note", async () => {
    await show("#/notes/new");
    type("kept after all");
    press("Delete");
    address();
    await pass(200);
    press("Undo");
    await pass(10_000);
    expect(notesWith("kept after all")).toBe(1);
  });

  it("is not saved later when it is deleted while saving fails", async () => {
    await show("#/notes/new");
    mock.flags.add("failSave");
    type("thrown away for good");
    press("Delete");
    address();
    await pass(500);
    mock.flags.clear();
    await pass(10_000);
    expect(notesWith("thrown away for good")).toBe(0);
  });
});

describe("the note that is open when the address names none", () => {
  const address = () => act(() => void window.dispatchEvent(new Event("hashchange")));
  const go = async (hash: string) => {
    window.location.hash = hash;
    address();
    await pass(200);
  };
  const title = () => screen.getByLabelText<HTMLInputElement>("Title").value;
  // As if another window or the tray had made it. Pinned and newest, it goes to the top of the list.
  const appears = async (name: string) => {
    act(() => void mock.saveNote({ id: "", title: name, body: "", updatedAt: 0, pinned: true }));
    await pass(200);
  };
  // Only the notes made here, so that their order is known.
  beforeEach(() => void (inside.notes = []));

  it("stays open when it moves down the list, until another is picked", async () => {
    await appears("Below");
    await appears("On top");
    await show("#/notes");
    expect(title()).toBe("On top");
    press("Keep at the top");
    await pass(1000);
    expect(title()).toBe("On top");
    await go(`#/notes/${inside.notes.find((n) => n.title === "Below")!.id}`);
    await appears("Newer still");
    await go("#/notes");
    expect(title()).toBe("Below");
  });

  it("keeps the cursor when another note appears", async () => {
    await appears("Being written");
    await show("#/notes");
    const open = title();
    const body = document.querySelector<HTMLTextAreaElement>(".editor-body")!;
    body.focus();
    await appears("From elsewhere");
    expect(title()).toBe(open);
    expect(document.activeElement).toBe(body);
  });

  it("is the newest one again on the next visit", async () => {
    await appears("There before");
    await show("#/notes");
    cleanup();
    await appears("Made while away");
    await show("#/notes");
    expect(title()).toBe("Made while away");
  });

  it("is open again after a delete and its Undo", async () => {
    await appears("Older");
    await appears("Deleted by mistake");
    await show("#/notes");
    press("Delete");
    address();
    await pass(200);
    expect(title()).not.toBe("Deleted by mistake");
    press("Undo");
    await pass(200);
    expect(title()).toBe("Deleted by mistake");
  });
});
