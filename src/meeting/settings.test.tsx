import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../lib/api";
import { AppProvider } from "../lib/store";
import type { Meeting } from "../lib/types";
import { MeetingsSection } from "./MeetingsSection";

// jsdom has no modal dialogs.
HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
};
HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
  this.open = false;
};
const now = async () => (await api.getSettings()).meetings;
const pick = (name: string) => fireEvent.click(screen.getByRole("radio", { name }));

async function open() {
  render(
    <AppProvider waiting={() => null}>
      <MeetingsSection />
    </AppProvider>,
  );
  await screen.findByRole("radio", { name: "30 days" });
}

beforeEach(async () => {
  await api.updateSettings({ meetings: { keepAudioDays: 30, maxHours: 2, writer: "auto" } });
  await open();
});
afterEach(cleanup);

it("asks before sound that is there now can be deleted, and not when more is kept", async () => {
  pick("7 days");
  const dialog = await screen.findByRole("dialog");
  expect((await now()).keepAudioDays).toBe(30);
  fireEvent.click(within(dialog).getByRole("button", { name: "Keep it" }));
  expect((await now()).keepAudioDays).toBe(30);
  pick("7 days");
  fireEvent.click(screen.getByRole("button", { name: "Delete it" }));
  await waitFor(async () => expect((await now()).keepAudioDays).toBe(7));
  await waitFor(() => expect(screen.getByRole<HTMLInputElement>("radio", { name: "7 days" }).checked).toBe(true));
  pick("30 days");
  expect(screen.queryByRole("dialog")).toBeNull();
  await waitFor(async () => expect((await now()).keepAudioDays).toBe(30));
});

it("does not say that the sound of a meeting that failed is deleted now", async () => {
  pick("Do not keep it");
  const text = (await screen.findByRole("dialog")).textContent!;
  expect(text).toContain("The sound of every meeting that is written down is deleted now.");
  expect(text).toContain("Where that failed, it stays for 7 days.");
});

describe("when it is not known any more how long sound is kept", () => {
  const meeting = (audioUntil: number | null) => [{ hasAudio: true, audioUntil, status: "ready" }] as unknown as Meeting[];

  it("says so, and takes a click on what is marked already as the answer, after a question", async () => {
    const list = vi.spyOn(api, "listMeetings").mockResolvedValue(meeting(null));
    cleanup();
    await open();
    await screen.findByText(/Uttered no longer knows what you chose here/);
    const send = vi.spyOn(api, "updateSettings");
    pick("30 days");
    expect((await screen.findByRole("dialog")).textContent).toContain("The sound of meetings older than 30 days is deleted now.");
    expect(send).not.toHaveBeenCalled();
    list.mockResolvedValue(meeting(1));
    fireEvent.click(screen.getByRole("button", { name: "Yes, keep it so" }));
    await waitFor(() => expect(send).toHaveBeenCalledWith({ meetings: { keepAudioDays: 30 } }));
    expect(send).toHaveBeenCalledTimes(1);
    // Nothing tells the page that the sounds have an end again, so it looks.
    await waitFor(() => expect(screen.queryByText(/Uttered no longer knows/)).toBeNull());
  });

  it("is not claimed when every sound has an end", async () => {
    vi.spyOn(api, "listMeetings").mockResolvedValue(meeting(1));
    cleanup();
    await open();
    await screen.findByText(/An hour takes about 230 MB/);
    const send = vi.spyOn(api, "updateSettings");
    pick("7 days");
    fireEvent.click(await screen.findByRole("button", { name: "Keep it" }));
    pick("30 days");
    await waitFor(() => expect(send).toHaveBeenCalledWith({ meetings: { keepAudioDays: 30 } }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

it("keeps the longest recording and the writing model that are chosen", async () => {
  pick("3 hours");
  await waitFor(async () => expect((await now()).maxHours).toBe(3));
  expect((await screen.findByText("Small")).closest("li")!.textContent).toContain("In use");
  expect(screen.getByRole("button", { name: "Download Large" }).closest("li")!.textContent).toContain("2.5\u00a0GB");
});
