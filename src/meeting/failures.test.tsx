import { act, fireEvent, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { inside, mock, openPart, pane, pass, press, show, startClean } from "./testing";

startClean();

const m1 = () => inside.meetings.kept.get("m1")!;
const all = () => document.body.textContent!;

/** The speech model stopped before everything was written down. */
function unfinished(lines: number) {
  const m = m1();
  m.lines = m.lines.slice(0, lines);
  Object.assign(m, {
    status: "failed",
    error: "The speech model stopped.",
    written: null,
    hasAudio: true,
    unwrittenFromMs: lines ? m.lines.at(-1)!.endMs : 0,
    audioUntil: new Date(2027, 0, 8, 12).getTime(),
  });
}

describe("when writing down the words failed", () => {
  it("never says that nobody spoke: the transcript is missing, the sound is kept until a day, and it can be tried again", async () => {
    unfinished(0);
    const write = vi.spyOn(mock, "writeMeeting").mockResolvedValue();
    await show("#/notes/m1");
    expect(openPart()).toEqual(["Transcript"]);
    expect(all()).not.toContain("Nobody spoke");
    expect(all()).not.toContain("The summary was not written");
    expect(screen.queryByRole("button", { name: /^Delete recording/ })).toBeNull();
    for (const part of ["words", "summary"]) {
      expect(pane(part).textContent).toContain("The transcript is missing.");
      expect(pane(part).textContent).toContain("The sound is kept until Friday, January 8.");
    }
    fireEvent.click(within(pane("words")).getByRole("button", { name: "Try again" }));
    await pass(50);
    expect(write).toHaveBeenCalledWith("m1");
  });

  it("says from when on words are missing if there are some", async () => {
    unfinished(5);
    await show("#/notes/m1");
    expect(pane("words").textContent).toMatch(/The rest of the transcript is missing\. The recording is only written down up to \d:\d\d\./);
    expect(pane("words").textContent).toContain("Hi, can you hear me all right?");
  });

  it("writes down the rest when it is tried again", async () => {
    unfinished(5);
    await show("#/notes/m1");
    fireEvent.click(within(pane("words")).getByRole("button", { name: "Try again" }));
    await pass(12_000);
    expect(pane("words").textContent).not.toContain("is missing");
    expect(pane("words").textContent).toContain("Talk to you on Monday.");
    expect(pane("summary").textContent).toContain("Decisions");
  });

  it("asks before the sound goes, and says what is lost with it", async () => {
    unfinished(5);
    const gone = vi.spyOn(mock, "deleteMeetingAudio");
    await show("#/notes/m1");
    press("Delete the sound");
    expect(screen.getByRole("dialog").textContent).toMatch(/What was said after \d:\d\d has not been written down yet\. Without the sound those words are lost for good\./);
    await pass(100);
    expect(gone).not.toHaveBeenCalled();
    press("Keep it");
    press("Delete the sound");
    press("Delete it");
    await pass(200);
    expect(gone).toHaveBeenCalledTimes(1);
    expect(all()).not.toContain("The words stay");
    // It was recorded, so nothing may say that it was not.
    expect(document.querySelector(".facts-line")!.textContent).toMatch(/Your side was recorded but not written down from \d:\d\d to \d+:\d\d\./);
    expect(all()).not.toContain("was not recorded");
  });

  it("does not ask when everything is written down", async () => {
    m1().hasAudio = true;
    await show("#/notes/m1");
    fireEvent.click(screen.getByRole("tab", { name: "Transcript" }));
    press("Delete the sound");
    await pass(200);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(all()).toContain("The sound is deleted. The words stay.");
  });
});

describe("a deleted line", () => {
  async function remove(text: string) {
    fireEvent.click(screen.getByText(text).closest(".word-line")!.querySelector("button")!);
    press("Delete this line");
    expect(screen.queryByText(text)).toBeNull();
  }

  it("is in no copy, whichever button is pressed right after it", async () => {
    m1().edited = true;
    await show("#/notes/m1");
    fireEvent.click(screen.getByRole("tab", { name: "Transcript" }));
    await remove("I will ask her.");
    fireEvent.click(within(pane("words")).getByRole("button", { name: /^Copy/ }));
    await pass(300);
    expect(mock.copied.at(-1)).toContain("Twice is better anyway");
    expect(mock.copied.at(-1)).not.toContain("I will ask her.");
    await remove("True.");
    fireEvent.click(screen.getByRole("tab", { name: "Summary" }));
    press(/^Copy everything/);
    await pass(300);
    expect(mock.copied.at(-1)).toContain("## Transcript");
    expect(mock.copied.at(-1)).not.toContain("True.");
  });

  it("is waited for when its deletion is on the way already", async () => {
    await show("#/notes/m1");
    let done: () => void = () => undefined;
    const order: string[] = [];
    vi.spyOn(mock, "deleteMeetingLines").mockImplementation(
      () =>
        new Promise((yes) => {
          done = () => {
            order.push("deleted");
            yes(m1());
          };
        }),
    );
    vi.spyOn(mock, "copyMeeting").mockImplementation(async () => void order.push("copied"));
    fireEvent.click(screen.getByRole("tab", { name: "Transcript" }));
    await remove("All right.");
    await pass(6100);
    fireEvent.click(within(pane("words")).getByRole("button", { name: /^Copy/ }));
    await pass(300);
    expect(order).toEqual([]);
    await act(async () => done());
    await pass(50);
    expect(order).toEqual(["deleted", "copied"]);
  });
});
