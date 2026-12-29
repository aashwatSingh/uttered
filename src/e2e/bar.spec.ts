import { expect, test, type Page } from "@playwright/test";
import type { SessionState } from "../lib/types";
import { open } from "./help";

test.use({ viewport: { width: 560, height: 340 } });
const set = (page: Page, state: SessionState) => page.evaluate((s) => window.__utteredMock!.setSession(s), state);
const scene = (page: Page) => page.locator(".bar");

test("hands-free by pointer: open, start, count, finish, written", async ({ page }) => {
  const bar = await open(page, "/bar.html");
  await expect(scene(page)).toHaveAttribute("data-scene", "idle");
  await page.mouse.move(280, 330);
  await expect(page.getByRole("button", { name: "Start hands-free dictation" })).toBeVisible();
  await expect(page.locator(".scene[data-here] .key")).toHaveText(["Ctrl", "Win"]);
  await page.getByRole("button", { name: "Start hands-free dictation" }).click();
  await expect(page.locator(".live-view")).toHaveAttribute("data-kind", "listening");
  await expect(page.getByText("0:01")).toBeVisible();
  await page.getByRole("button", { name: "Finish and write it" }).click();
  await expect(page.getByRole("status")).toHaveText("Writing");
  // Nothing on this page can take text, so the card comes up.
  await expect(page.locator(".card")).toContainText("No text box was selected. Paste it with Ctrl+V.");
  await page.locator(".card").getByRole("button", { name: "Copy" }).click();
  await expect(page.locator(".card")).toContainText("Copied again");
  await page.locator(".card").getByRole("button", { name: "Dismiss" }).click();
  await expect(scene(page)).toHaveAttribute("data-scene", "idle");
  bar.quiet();
});

test("cancel and undo", async ({ page }) => {
  await open(page, "/bar.html");
  await page.evaluate(() => window.__utteredMock!.startSession("handsFree"));
  await page.getByRole("button", { name: "Cancel" }).click();
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(page.locator(".card")).toBeVisible();
});

test("a password box shows no text and no Copy", async ({ page }) => {
  await open(page, "/bar.html");
  await set(page, { kind: "copied", text: "", entryId: "", reason: "passwordField" });
  await expect(page.locator(".card")).toContainText("password box");
  await expect(page.getByRole("button", { name: "Copy" })).toHaveCount(0);
  await expect(page.locator(".card-text")).toHaveCount(0);
});

test("a notice has one action, which opens the right page", async ({ page }) => {
  await open(page, "/bar.html");
  await page.evaluate(() => {
    const w = window as unknown as { went: string[] };
    w.went = [];
    window.__utteredMock!.on("navigate", ({ page: p }) => w.went.push(p));
  });
  await set(page, { kind: "notice", code: "polishNotSetUp", message: "Commands need an AI provider. Set one up first.", action: "openPolish" });
  await page.getByRole("button", { name: "AI settings" }).click();
  expect(await page.evaluate(() => (window as unknown as { went: string[] }).went)).toEqual(["settings/polish"]);
  await expect(scene(page)).toHaveAttribute("data-scene", "idle");
});

test("one minute before the end it counts down", async ({ page }) => {
  await open(page, "/bar.html?mock=nearLimit");
  await page.evaluate(() => window.__utteredMock!.startSession("handsFree"));
  await expect(page.getByText(/0:5\d left/)).toBeVisible();
  await expect(page.getByRole("status")).toHaveText("One minute left");
});

test("states that arrive together all get shown, and it ends at rest", async ({ page }) => {
  await open(page, "/bar.html");
  const seen = await page.evaluate(async () => {
    const list: string[] = [];
    const bar = document.querySelector(".bar")!;
    const status = document.querySelector("[role=status]")!;
    const watch = new MutationObserver(() => {
      const text = status.textContent!;
      if (text && list.at(-1) !== text) list.push(text);
    });
    watch.observe(bar, { subtree: true, childList: true, characterData: true });
    const m = window.__utteredMock!;
    m.setSession({ kind: "arming", mode: "hold" });
    m.setSession({ kind: "listening", mode: "hold", startedAt: Date.now(), warnLimit: false });
    await new Promise((r) => setTimeout(r, 30));
    m.setSession({ kind: "transcribing", mode: "hold" });
    m.setSession({ kind: "polishing", mode: "hold" });
    m.setSession({ kind: "inserted", words: 12, entryId: "a" });
    m.setSession({ kind: "idle" });
    await new Promise((r) => setTimeout(r, 2200));
    return list;
  });
  expect(seen).toEqual(["Listening", "Writing", "Polishing", "12 words written"]);
  await expect(scene(page)).toHaveAttribute("data-scene", "idle");
  expect(await page.locator(".scene").count()).toBe(1);
});

test("the window is always at least as large as the pill, and lets clicks through while you hold the key", async ({ page }) => {
  await open(page, "/bar.html");
  const mock = () => page.evaluate(() => ({ size: window.__utteredMock!.barSizes.at(-1)!, touch: window.__utteredMock!.barInteractive }));
  const pill = () =>
    page.evaluate(() => {
      const [top, right, , left = right] = /inset\(([^)]*)round/.exec((document.querySelector(".bar-pill") as HTMLElement).style.clipPath)![1]!.trim().split(" ").map(parseFloat) as [number, number, number, number?];
      return [520 - left - right, 320 - top];
    });
  const states: [SessionState, boolean][] = [
    [{ kind: "listening", mode: "hold", startedAt: Date.now(), warnLimit: false }, false],
    [{ kind: "listening", mode: "handsFree", startedAt: Date.now() - 19 * 60_000, warnLimit: true }, true],
    [{ kind: "transcribing", mode: "hold" }, true],
    [{ kind: "inserted", words: 1200, entryId: "a" }, false],
    [{ kind: "notice", code: "internal", message: "A long message that has to run over more than one line because the bar is only so wide, and then some.", action: "retry", entryId: "a" }, true],
    [{ kind: "copied", text: "word ".repeat(900), entryId: "a", reason: "insertFailed" }, true],
  ];
  for (const [state, touch] of states) {
    await set(page, state);
    await page.waitForTimeout(1500);
    const [w, h] = await pill();
    const now = await mock();
    expect(now.size[0], state.kind).toBeGreaterThanOrEqual(w! + 12);
    expect(now.size[1], state.kind).toBeGreaterThanOrEqual(h! + 12);
    expect(now.size[0]).toBeLessThanOrEqual(560);
    expect(now.size[1]).toBeLessThanOrEqual(360);
    expect(now.touch, state.kind).toBe(touch);
  }
});

test("listening runs smoothly and never lays the page out", async ({ page }) => {
  await open(page, "/bar.html");
  await page.evaluate(() => window.__utteredMock!.startSession("hold"));
  await page.waitForTimeout(900);
  const client = await page.context().newCDPSession(page);
  await client.send("Performance.enable");
  const read = async () => Object.fromEntries((await client.send("Performance.getMetrics")).metrics.map((m) => [m.name, m.value]));
  const before = await read();
  const frames = await page.evaluate(
    () =>
      new Promise<number>((done) => {
        let n = 0;
        const end = performance.now() + 2000;
        const tick = (t: number) => (t < end ? (n++, requestAnimationFrame(tick)) : done(n));
        requestAnimationFrame(tick);
      }),
  );
  const after = await read();
  const busy = ((after.ScriptDuration! - before.ScriptDuration!) * 1000) / frames;
  test.info().annotations.push({ type: "measured", description: `${(frames / 2).toFixed(0)} fps, ${busy.toFixed(2)} ms script per frame, ${after.LayoutCount! - before.LayoutCount!} layouts in 2 s` });
  expect(after.LayoutCount! - before.LayoutCount!).toBeLessThanOrEqual(2);
  expect(busy).toBeLessThan(4);
});

test("with reduced motion there is no moving canvas, and words say the state", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await open(page, "/bar.html");
  await page.evaluate(() => window.__utteredMock!.startSession("hold"));
  await expect(page.getByText("Listening").first()).toBeVisible();
  await expect(page.locator("canvas")).toHaveCount(0);
});
