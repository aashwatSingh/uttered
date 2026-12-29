import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { MockApi } from "../lib/mock";
import { api } from "../lib/api";
import { AppProvider } from "../lib/store";
import { SettingsPage } from "./Settings";

describe("the pretend backend keeps a key with its host", () => {
  async function ready() {
    const mock = new MockApi("");
    await mock.updateSettings({ polish: { provider: "openai", baseUrl: "https://api.openai.com/v1" } });
    await mock.setPolishKey("sk-test");
    await mock.updateSettings({ polish: { enabled: true } });
    return mock;
  }

  it("forgets the key and turns polish off for another provider or host", async () => {
    for (const polish of [{ provider: "custom" as const }, { baseUrl: "https://example.com/v1" }]) {
      const mock = await ready();
      expect((await mock.updateSettings({ polish })).polish).toMatchObject({ enabled: false, hasKey: false });
    }
  });

  it("keeps both when only the path changes", async () => {
    const mock = await ready();
    expect((await mock.updateSettings({ polish: { baseUrl: "https://api.openai.com/v2" } })).polish).toMatchObject({ enabled: true, hasKey: true });
  });

  it("turns another provider on only with a safe address", async () => {
    const mock = new MockApi("");
    for (const [baseUrl, on] of [["", false], ["http://example.com", false], ["ftp://localhost", false], ["http://localhost:1234", true], ["http://127.0.0.1:1234", true], ["https://example.com", true]] as const) {
      await mock.updateSettings({ polish: { provider: "custom", baseUrl } });
      expect((await mock.updateSettings({ polish: { enabled: true } })).polish.enabled, baseUrl).toBe(on);
    }
  });
});

describe("AI polish settings", () => {
  // jsdom has no modal dialogs.
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
    this.open = true;
  };
  HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
    this.open = false;
  };
  afterEach(cleanup);
  const show = async () => {
    render(
      <AppProvider waiting={() => null}>
        <SettingsPage />
      </AppProvider>,
    );
    return screen.findByRole("switch", { name: "Use AI polish" });
  };

  it("says polish went off, asks for the new key and names the new host before turning on", async () => {
    await api.updateSettings({ polish: { provider: "openai", baseUrl: "https://api.openai.com/v1" } });
    await api.setPolishKey("sk-test");
    await api.updateSettings({ polish: { enabled: true } });
    const toggle = await show();
    fireEvent.click(screen.getByRole("radio", { name: "Anthropic" }));
    await waitFor(() => expect(toggle.getAttribute("aria-checked")).toBe("false"));
    await screen.findByText(/AI polish is off and the saved key was removed/);
    expect(document.body.textContent).toContain("Add the key for api.anthropic.com");
    expect(screen.getByLabelText("API key").getAttribute("placeholder")).toBe("Paste it here");
    fireEvent.click(toggle);
    expect(screen.getByRole("dialog").textContent).toContain("api.anthropic.com");
    fireEvent.click(screen.getByRole("button", { name: "Not now" }));
  });

  it("cannot turn on another provider that has no address", async () => {
    await api.updateSettings({ polish: { provider: "custom", baseUrl: "" } });
    const toggle = await show();
    expect((toggle as HTMLButtonElement).disabled).toBe(true);
    expect(document.body.textContent).toContain("Type the address first");
  });
});
