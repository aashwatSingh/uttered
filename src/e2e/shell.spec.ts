import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { open } from "./help";

// The real app serves these pages under a strict content policy with a frozen Object.prototype.
const config = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8")) as { app: { security: { csp: Record<string, string> } } };
const policy = Object.entries(config.app.security.csp)
  // The browser preview shows the bar in a frame. The real app never does.
  .filter(([name]) => name !== "frame-src" && name !== "frame-ancestors")
  .map(([name, value]) => `${name} ${value}`)
  .join("; ");

test.beforeEach(async ({ page }) => {
  await page.route(/\/(index\.html|bar\.html)?(\?.*)?$/, async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, headers: { ...response.headers(), "content-security-policy": policy } });
  });
  await page.addInitScript(() => Object.freeze(Object.prototype));
});

test("every page works under the content policy of the real app", async ({ page }) => {
  const app = await open(page);
  expect(policy).toContain("script-src 'self'");
  for (const name of ["Insights", "Dictionary", "Snippets", "Styles", "Notes", "Settings", "Home"]) {
    await page.getByRole("navigation", { name: "Pages" }).getByRole("link", { name, exact: true }).click();
    await expect(page.locator("#main").getByRole("heading", { level: 1 })).toBeVisible();
  }
  await page.locator(".row-head").first().click();
  await expect(page.locator(".entry")).toBeVisible();
  expect(await page.evaluate(() => window.__water?.why)).toBeDefined();
  app.quiet();
});

test("so does the bar", async ({ page }) => {
  const bar = await open(page, "/bar.html");
  await page.evaluate(() => window.__utteredMock!.startSession("handsFree"));
  await expect(page.getByText("0:01")).toBeVisible();
  const clipped = await page.locator(".bar-pill").evaluate((el) => getComputedStyle(el).clipPath);
  expect(clipped).toMatch(/^inset\(/);
  await page.getByRole("button", { name: "Finish and write it" }).click();
  await expect(page.locator(".card")).toBeVisible();
  bar.quiet();
});

test("the policy in these tests is really in force", async ({ page }) => {
  await page.goto("/bar.html");
  const color = await page.evaluate(() => {
    const box = document.createElement("div");
    box.innerHTML = '<p style="color: rgb(255, 0, 0)">x</p>';
    document.body.append(box);
    return getComputedStyle(box.firstElementChild!).color;
  });
  expect(color).not.toBe("rgb(255, 0, 0)");
  expect(await page.evaluate(() => Object.isFrozen(Object.prototype))).toBe(true);
});
