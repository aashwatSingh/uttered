import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";
import type { MockApi } from "../lib/mock";

declare global {
  interface Window {
    __utteredMock?: MockApi;
  }
}

/** Opens the app and fails the test on any error in the page. */
export async function open(page: Page, path = "/") {
  const problems: string[] = [];
  page.on("pageerror", (e) => problems.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") problems.push(m.text());
  });
  await page.goto(path);
  return { quiet: () => expect(problems).toEqual([]) };
}

export async function accessible(page: Page, what: string, without: string[] = []) {
  // Let entrances finish: half-faded text has half the contrast.
  await page.waitForTimeout(700);
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"]).disableRules(without).analyze();
  expect(
    violations.map((v) => `${what}: ${v.id} (${v.impact}) ${v.nodes.slice(0, 3).map((n) => n.target.join(" ")).join(" | ")}`),
  ).toEqual([]);
}

/** Nothing may stick out sideways. */
export async function noSideways(page: Page) {
  const over = await page.evaluate(() => {
    const width = document.documentElement.clientWidth;
    if (document.documentElement.scrollWidth <= width) return [];
    return [...document.querySelectorAll("body *")].filter((el) => el.getBoundingClientRect().right > width + 1).slice(0, 5).map((el) => el.outerHTML.slice(0, 120));
  });
  expect(over).toEqual([]);
}
