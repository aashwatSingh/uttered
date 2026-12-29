import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { api } from "../lib/api";
import type { HistoryKeep } from "../lib/types";
import { AppProvider } from "../lib/store";
import { SettingsPage } from "./Settings";

// jsdom has no modal dialogs.
HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
};
HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
  this.open = false;
};
afterEach(cleanup);

async function choose(from: HistoryKeep, to: HistoryKeep) {
  await api.updateSettings({ history: { keep: from } });
  render(
    <AppProvider waiting={() => null}>
      <SettingsPage />
    </AppProvider>,
  );
  const select = await screen.findByLabelText<HTMLSelectElement>("Keep history for");
  await waitFor(() => expect(select.value).toBe(from));
  fireEvent.change(select, { target: { value: to } });
}
const kept = async () => (await api.getSettings()).history.keep;

describe("choosing how long history is kept", () => {
  // After a damaged settings file the page says "Do not keep it" while older entries are still there.
  it("asks before anything older can be deleted, also when it was off", async () => {
    for (const to of ["24h", "30d"] as const) {
      await choose("never", to);
      expect(await screen.findByRole("dialog")).toBeTruthy();
      expect(await kept()).toBe("never");
      cleanup();
    }
    await choose("forever", "24h");
    expect(await screen.findByRole("dialog")).toBeTruthy();
    expect(await kept()).toBe("forever");
  });

  it("does not ask when nothing can be lost", async () => {
    await choose("never", "forever");
    await waitFor(async () => expect(await kept()).toBe("forever"));
    cleanup();
    await choose("24h", "30d");
    await waitFor(async () => expect(await kept()).toBe("30d"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
