import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { api } from "../lib/api";
import type { HistoryKeep } from "../lib/types";
import { AppProvider } from "../lib/store";
import { Home } from "./Home";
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

describe("searching history", () => {
  // jsdom lays nothing out, so nothing is ever near.
  beforeAll(() => {
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        observe() {}
        disconnect() {}
      },
    );
    return () => vi.unstubAllGlobals();
  });

  async function search() {
    render(
      <AppProvider waiting={() => null}>
        <Home />
      </AppProvider>,
    );
    const box = await screen.findByRole<HTMLInputElement>("searchbox", { name: "Search history" });
    await waitFor(() => expect(document.querySelector(".row")).not.toBeNull());
    box.focus();
    return box;
  }
  const type = (box: HTMLInputElement, value: string) => fireEvent.change(box, { target: { value } });

  it("keeps its field, and the cursor in it, when a search without hits is cleared", async () => {
    const box = await search();
    type(box, "zzzz");
    await screen.findByText(/Nothing matches “zzzz”/);
    type(box, "");
    // Before the answer has come: the rows of the empty search are not known yet.
    expect(box.isConnected).toBe(true);
    expect(screen.queryByText(/Try it now/)).toBeNull();
    await waitFor(() => expect(document.querySelector(".row")).not.toBeNull());
    expect(document.activeElement).toBe(box);
  });

  it("says that a search failed, and does not pass the old rows off as found", async () => {
    const box = await search();
    vi.spyOn(api, "listHistory").mockRejectedValue({ code: "storage", message: "Could not read your history." });
    type(box, "zzzz");
    expect((await screen.findByRole("alert")).textContent).toContain("Could not read your history.");
    expect(document.querySelector(".row")).toBeNull();
    expect(document.querySelector(".history [role=status]")!.textContent).toBe("");
    // The words that were there before the search are still theirs.
    type(box, "");
    await waitFor(() => expect(document.querySelector(".row")).not.toBeNull());
  });
});
