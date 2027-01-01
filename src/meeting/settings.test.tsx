import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { api } from "../lib/api";
import { AppProvider } from "../lib/store";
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

beforeEach(async () => {
  await api.updateSettings({ meetings: { keepAudioDays: 30, maxHours: 2, writer: "auto" } });
  render(
    <AppProvider waiting={() => null}>
      <MeetingsSection />
    </AppProvider>,
  );
  await screen.findByRole("radio", { name: "30 days" });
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

it("keeps the longest recording and the writing model that are chosen", async () => {
  pick("3 hours");
  await waitFor(async () => expect((await now()).maxHours).toBe(3));
  expect((await screen.findByText("Small")).closest("li")!.textContent).toContain("In use");
  expect(screen.getByRole("button", { name: "Download Large" }).closest("li")!.textContent).toContain("2.5\u00a0GB");
});
