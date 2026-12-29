import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { AppProvider } from "../lib/store";
import { SettingsPage } from "./Settings";
import { Styles } from "./Styles";

const show = (page: React.ReactNode) => render(<AppProvider waiting={() => null}>{page}</AppProvider>);

describe("the names of the choices", () => {
  afterEach(cleanup);

  it("styles are Proper, Relaxed and Lowercase, with the same values underneath", async () => {
    show(<Styles />);
    for (const [name, value] of [["Proper", "formal"], ["Relaxed", "casual"], ["Lowercase", "veryCasual"]]) {
      expect((await screen.findByRole<HTMLInputElement>("radio", { name: new RegExp(`^${name}`) })).value).toBe(value);
    }
  });

  it("clean-up levels are Off, Tidy, Smooth and Rewrite, and the last two point to AI polish", async () => {
    show(<SettingsPage />);
    const group = await screen.findByRole("radiogroup", { name: "How much to clean up" });
    expect(group.textContent).toBe("OffTidySmoothRewrite");
    const row = () => group.closest(".setting")!;
    for (const name of ["Smooth", "Rewrite"]) {
      fireEvent.click(screen.getByRole("radio", { name }));
      expect(row().textContent).toContain("Only works with AI polish on");
      expect(row().querySelector('a[href$="polish"]')).not.toBeNull();
    }
    fireEvent.click(screen.getByRole("radio", { name: "Tidy" }));
    expect(row().textContent).not.toContain("Only works with AI polish on");
  });
});
