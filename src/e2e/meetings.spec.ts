import { expect, test, type Page } from "@playwright/test";
import { accessible, noSideways, open } from "./help";

const LIVE = "/?mock=meeting,told#/notes/live";
const scroller = (page: Page) => page.locator(".words-scroll");
const fromEnd = (page: Page) => scroller(page).evaluate((el) => Math.round(el.scrollHeight - el.clientHeight - el.scrollTop));
const say = (page: Page, text: string) => page.evaluate((t) => window.__utteredMock!.meetings.arrive("them", t), text);

test("a meeting from start to end: tell, record, type, stop, read, copy", async ({ page }) => {
  const app = await open(page, "/?rate=15#/notes");
  await page.getByRole("button", { name: "Record a meeting", exact: true }).click();
  await expect(page.getByRole("dialog")).toContainText("Tell the others first");
  await page.getByRole("button", { name: "Start recording" }).click();
  await expect(page.getByRole("button", { name: "Stop" })).toBeVisible();
  const mine = page.getByRole("textbox", { name: "My notes" });
  await mine.click();
  await page.keyboard.type("small tent");
  await expect(page.locator(".word-line").nth(3)).toBeVisible();
  // Its words arrive in the other column, and the cursor stays in this one.
  await expect(mine).toBeFocused();
  await page.keyboard.type(" is enough");
  await expect(page.locator(".word-line").nth(11)).toBeVisible();
  await page.getByRole("button", { name: "Stop" }).click();
  await expect(page.getByRole("tab", { name: "Summary" })).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".summary")).toContainText("The open day is on Saturday the sixteenth.");
  await page.getByRole("button", { name: "Copy everything" }).click();
  const copied = await page.evaluate(() => window.__utteredMock!.copied.at(-1)!);
  for (const part of ["## Decisions", "## My notes\n\nsmall tent is enough", "## Transcript", "0:01 Them: Hi, can you hear me all right?"]) expect(copied).toContain(part);
  await page.getByRole("tab", { name: "My notes" }).click();
  await expect(mine).toHaveValue("small tent is enough");
  app.quiet();
});

test("the words follow the newest line, stay put while you read back, and offer the way down", async ({ page }) => {
  await open(page, LIVE);
  const down = page.getByRole("button", { name: "Newest words" });
  await expect.poll(() => fromEnd(page)).toBeLessThan(3);
  await say(page, "a line that was just said");
  await expect(page.getByText("a line that was just said")).toBeInViewport();
  await expect.poll(() => fromEnd(page)).toBeLessThan(3);
  await expect(down).toBeHidden();

  await scroller(page).hover();
  await page.mouse.wheel(0, -500);
  await expect(down).toBeVisible();
  await page.waitForTimeout(400);
  const before = await scroller(page).evaluate((el) => el.scrollTop);
  for (const n of [1, 2, 3]) await say(page, `while you read ${n}`);
  await page.waitForTimeout(500);
  expect(Math.abs((await scroller(page).evaluate((el) => el.scrollTop)) - before)).toBeLessThan(2);
  await down.click();
  await expect(page.getByText("while you read 3")).toBeInViewport();
  await expect(down).toBeHidden();
  await say(page, "and it follows again");
  await expect(page.getByText("and it follows again")).toBeInViewport();
});

test("the meters show both sides, and the microphone is back after a dictation", async ({ page }) => {
  await open(page, LIVE);
  const drawn = (i: number) =>
    page.locator(".meter").nth(i).locator("canvas").evaluate((el: HTMLCanvasElement) => el.getContext("2d")!.getImageData(0, 0, el.width, el.height).data.some((v) => v > 0));
  for (const i of [0, 1]) await expect.poll(() => drawn(i)).toBe(true);
  await page.evaluate(() => window.__utteredMock!.startSession("handsFree"));
  await expect(page.locator(".meters")).toContainText("dictating");
  await page.evaluate(() => window.__utteredMock!.cancelSession());
  await expect(page.locator(".meters")).not.toContainText("dictating");
  await expect.poll(() => drawn(0)).toBe(true);
  await expect(page.getByText("You dictated something here. It is not part of the meeting.")).toBeVisible();
});

test("2,000 lines stay smooth while more arrive", async ({ page }) => {
  await open(page, "/?mock=longMeeting,told#/notes/live");
  await expect(page.locator(".word-line")).toHaveCount(2000);
  await expect.poll(() => fromEnd(page)).toBeLessThan(3);
  const client = await page.context().newCDPSession(page);
  await client.send("Performance.enable");
  const read = async () => Object.fromEntries((await client.send("Performance.getMetrics")).metrics.map((m) => [m.name, m.value]));
  const before = await read();
  await page.evaluate(async () => {
    for (let i = 0; i < 20; i++) {
      window.__utteredMock!.meetings.arrive("them", `one more line ${i}`);
      await new Promise((r) => setTimeout(r, 100));
    }
  });
  const after = await read();
  const ms = ((after.TaskDuration! - before.TaskDuration!) * 1000) / 20;
  const layout = ((after.LayoutDuration! - before.LayoutDuration!) * 1000) / 20;
  test.info().annotations.push({ type: "measured", description: `${ms.toFixed(1)} ms of work for each line that arrives, ${layout.toFixed(1)} ms of it layout` });
  expect(layout).toBeLessThan(12);
  await expect(page.getByText("one more line 19")).toBeInViewport();

  const jump = await scroller(page).evaluate(async (el) => {
    let worst = 0;
    let last = performance.now();
    for (let i = 0; i < 40; i++) {
      el.scrollTop -= 1500;
      await new Promise(requestAnimationFrame);
      const now = performance.now();
      worst = Math.max(worst, now - last);
      last = now;
    }
    return worst;
  });
  test.info().annotations.push({ type: "measured", description: `${jump.toFixed(0)} ms for the slowest frame while scrolling` });
  expect(jump).toBeLessThan(250);
});

test("a line of the summary opens the place it came from, with the keyboard alone", async ({ page }) => {
  await open(page, "/#/notes/m1");
  const line = page.getByRole("button", { name: /^Take the small tent/ });
  await expect(line).toContainText("Said at 8:57");
  await line.focus();
  await page.keyboard.press("Enter");
  await expect(page.locator(".word-line.said .word-at")).toHaveText(["8:57", "9:41", "10:42"]);
  await expect(page.locator(".word-line.said").first()).toBeInViewport();
  await expect(page.locator('[data-n="16"]')).toBeFocused();
  // One stop for Tab, and the arrows go from line to line.
  await page.keyboard.press("ArrowDown");
  await expect(page.locator('[data-n="17"]')).toBeFocused();
  await expect(page.locator('.word-at[tabindex="0"]')).toHaveCount(1);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("button", { name: "Delete from here to the end" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("button", { name: "Delete from here to the end" })).toHaveCount(0);
  await page.getByRole("tab", { name: "Transcript" }).focus();
  await page.keyboard.press("ArrowLeft");
  await expect(page.getByRole("tab", { name: "My notes" })).toBeFocused();
  await expect(page.getByRole("textbox", { name: "My notes" })).toBeVisible();
  await page.keyboard.press("ArrowLeft");
  await expect(page.locator(".summary")).toBeVisible();
});

test("without a writing model there is the transcript, and the model with its size", async ({ page }) => {
  await open(page, "/?mock=noWriter&rate=6#/notes/m1");
  await expect(page.getByRole("tab", { name: "Transcript" })).toHaveAttribute("aria-selected", "true");
  const offer = page.locator(".pane-words .offer");
  await expect(offer.getByRole("button")).toHaveText(/Download, 1\.1\sGB/);
  await offer.getByRole("button").click();
  await expect(offer.getByRole("progressbar")).toBeVisible();
  // Asked for here, so it is used here as soon as it is there.
  await page.getByRole("button", { name: "Show" }).click({ timeout: 15_000 });
  await expect(page.locator(".summary")).toContainText("Decisions");
});

test("echoes are left out, counted, and shown when asked for", async ({ page }) => {
  await open(page, "/?mock=meetingStates#/notes/m2");
  await page.getByRole("tab", { name: "Transcript" }).click();
  const rows = page.locator(".word-line");
  await expect(rows).toHaveCount(54);
  await expect(page.locator(".echo-note")).toContainText("10 lines hidden, heard from the loudspeakers.");
  await page.getByRole("button", { name: "Show them" }).click();
  await expect(rows).toHaveCount(64);
  await expect(page.locator(".facts-line")).toContainText("The other side was not recorded from 3:10 to 6:52.");
});

for (const theme of ["light", "dark"] as const) {
  test.describe(theme, () => {
    test.use({ colorScheme: theme });

    test("every part of a meeting is accessible", async ({ page }) => {
      const app = await open(page, "/?mock=meeting,told,warn.nobodyTalking#/notes/live");
      await expect(page.locator(".word-line").first()).toBeAttached();
      // Time stands still, so that nobody starts or stops talking while the page is read. A word that is half faded in has half the contrast.
      await page.evaluate(() => void (window.__utteredMock!.meetings.rate = 0));
      await accessible(page, "recording");
      await page.goto("/?mock=meetingStates#/notes/m2");
      await accessible(page, "summary");
      await page.getByRole("button", { name: "Change: Book the small tent" }).click();
      await accessible(page, "changing a line");
      await page.getByRole("button", { name: /^The open day is on/ }).click();
      await page.locator(".word-at").nth(4).click();
      await accessible(page, "transcript");
      await page.getByRole("button", { name: "Delete from here to the end" }).click();
      await accessible(page, "question");
      await page.goto("/?mock=meetingStates&a=unfinished#/notes/m6");
      await expect(page.locator(".pane-words .offer")).toContainText("The rest of the transcript is missing.");
      await accessible(page, "unfinished transcript");
      await page.goto("/?mock=noWriter#/settings/meetings");
      await accessible(page, "settings");
      await page.goto("/#/notes");
      await page.getByRole("button", { name: "Record a meeting", exact: true }).click();
      await accessible(page, "before the first recording");
      app.quiet();
    });

    test("so is the bar", async ({ page }) => {
      await page.setViewportSize({ width: 560, height: 340 });
      const bar = await open(page, "/bar.html?mock=meeting,told");
      for (const warning of [null, "nobodyTalking", "themSilent", "nearLimit"] as const) {
        await page.evaluate((w) => window.__utteredMock!.meetings.warn(w), warning);
        await expect(page.getByRole("button", { name: "Stop recording the meeting" })).toBeVisible();
        await accessible(page, `bar, ${warning}`, ["page-has-heading-one"]);
      }
      bar.quiet();
    });
  });
}

for (const [width, height] of [[1080, 740], [720, 520], [360, 640]] as const) {
  test(`nothing of a meeting sticks out at ${width} by ${height}, and Stop is on screen`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await open(page, "/?mock=meeting,told,warn.nobodyTalking,echo#/notes/live");
    await expect(page.getByRole("button", { name: "Stop" })).toBeInViewport({ ratio: 1 });
    await expect(page.getByRole("textbox", { name: "My notes" })).toBeInViewport();
    await noSideways(page);
    for (const hash of ["notes/m1", "notes/m3", "notes/m6", "notes/m7", "settings/meetings"]) {
      await page.goto(`/?mock=meetingStates&a=${hash}#/${hash}`);
      await page.waitForTimeout(400);
      await noSideways(page);
      if (hash === "notes/m1") {
        await page.getByRole("tab", { name: "Transcript" }).click();
        await page.locator(".word-at").first().click();
        await noSideways(page);
      }
    }
  });
}

test("the two pills in the bar move as one, and the window fits them", async ({ page }) => {
  await page.setViewportSize({ width: 560, height: 340 });
  await open(page, "/bar.html?mock=meeting,told");
  await page.waitForTimeout(700);
  const gaps = await page.evaluate(async () => {
    const edges = (el: Element) => {
      const box = el.getBoundingClientRect();
      const side = parseFloat(/inset\(\S+ (\S+)px/.exec(getComputedStyle(el).clipPath)![1]!);
      return [box.left + side, box.right - side] as const;
    };
    const list: number[] = [];
    void window.__utteredMock!.startSession("handsFree");
    const end = performance.now() + 900;
    while (performance.now() < end) {
      await new Promise(requestAnimationFrame);
      if (document.querySelector<HTMLElement>(".bar")!.dataset.scene !== "live") continue;
      const [main, mark] = [...document.querySelectorAll(".bar-pill")].map(edges) as [readonly [number, number], readonly [number, number]];
      list.push(mark[0] - main[1]);
    }
    return list;
  });
  // From the first moment to the last: side by side, and never one over the other.
  expect(gaps.length).toBeGreaterThan(5);
  expect(Math.min(...gaps)).toBeGreaterThan(3);
  expect(gaps.at(-1)).toBeCloseTo(6, 0);
  await expect(page.getByRole("button", { name: "Finish and write it" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Stop recording the meeting" })).toBeVisible();
});

test("with reduced motion nothing of a recording moves", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await open(page, LIVE);
  await expect(page.locator(".meter-word").first()).toBeVisible();
  await page.waitForTimeout(600);
  expect(await page.evaluate(() => document.getAnimations().filter((a) => a.playState === "running").length)).toBe(0);
});

test("the key that opened the question about telling the others does not answer it too", async ({ page }) => {
  await open(page, "/#/notes");
  await page.getByRole("button", { name: "Record a meeting", exact: true }).focus();
  const question = page.getByRole("dialog");
  await page.keyboard.down("Enter");
  await expect(question).toContainText("Before you record");
  // Still down: the keyboard repeats it.
  for (let i = 0; i < 3; i++) await page.keyboard.down("Enter");
  await expect(question).toBeVisible();
  await page.keyboard.up("Enter");
  await page.keyboard.press("Enter");
  await expect(question).toBeHidden();
  await expect(page.getByRole("button", { name: "Stop", exact: true }).first()).toBeVisible();
});
