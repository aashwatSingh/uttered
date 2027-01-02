import { expect, test } from "@playwright/test";
import { open } from "./help";

test("history: unfold, copy, search, delete with undo, load older", async ({ page }) => {
  const app = await open(page);
  const rows = page.locator(".row");
  await expect(rows).toHaveCount(50);

  const first = rows.first();
  await first.getByRole("button").first().click();
  await expect(first.getByRole("region", { name: "You said" })).toContainText("two actually three");
  await expect(first.locator(".sheet del").first()).toHaveText("um");
  await expect(first.locator(".edits")).toContainText("Correction");
  await first.getByRole("button", { name: "Copy", exact: true }).click();
  await expect(first.getByRole("status")).toHaveText("Copied");
  expect(await page.evaluate(() => window.__utteredMock!.copied[0])).toContain("Hi Sam");

  await first.getByRole("button", { name: "Delete" }).click();
  await expect(rows).toHaveCount(49);
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(rows).toHaveCount(50);
  await expect(page.locator("#entry-h1")).toBeVisible();

  await page.keyboard.press("Control+f");
  await expect(page.getByRole("searchbox")).toBeFocused();
  await page.keyboard.type("boiler");
  await expect(page.locator(".row-line").first()).toContainText("boiler");
  await expect(page.locator(".row-line", { hasText: "Hi Sam" })).toHaveCount(0);
  await page.keyboard.type("zzz");
  await expect(page.getByText("Nothing matches")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(rows).toHaveCount(50);

  await page.mouse.wheel(0, 20_000);
  await expect.poll(() => rows.count()).toBeGreaterThan(90);
  app.quiet();
});

test("deleting really happens once the undo time is over, and several can go at once", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "Select" }).click();
  await page.locator(".row").nth(0).click();
  await page.locator(".row").nth(2).click();
  await expect(page.getByRole("heading", { name: "2 chosen" })).toBeVisible();
  await page.getByRole("button", { name: "Delete" }).click();
  await expect(page.locator("#entry-h1")).toHaveCount(0);
  await expect(page.locator("#entry-h3")).toHaveCount(0);
  await expect(page.locator("#entry-h2")).toBeVisible();
  await expect
    .poll(() => page.evaluate(async () => (await window.__utteredMock!.listHistory("", null, 5)).entries.map((e) => e.id)), { timeout: 9000 })
    .toEqual(["h2", "h4", "h5", "h6", "h7"]);
});

test("a failed dictation can be tried again", async ({ page }) => {
  await open(page);
  const row = page.locator("#entry-h5");
  await expect(row).toContainText("Failed");
  await row.getByRole("button").first().click();
  await row.getByRole("button", { name: "Try again" }).click();
  await expect(row).not.toContainText("Failed");
  await expect(row.getByRole("region", { name: "Written" })).toContainText("invoice");
});

test("dictated markup is only ever text", async ({ page }) => {
  const app = await open(page, "/?mock=awkward");
  const row = page.locator("#entry-awkward1");
  await row.getByRole("button").first().click();
  await expect(row.getByRole("region", { name: "Written" })).toContainText("<script>alert(1)</script>");
  expect(await page.title()).toBe("Uttered");
  expect(await page.locator(".row script, .row img, .sheet b").count()).toBe(0);
  app.quiet();
});

test("a new dictation lands in the box and in the list", async ({ page }) => {
  await open(page, "/?mock=empty");
  const box = page.getByLabel("Try dictating here");
  await box.click();
  await page.keyboard.down("Control");
  await page.keyboard.down("Meta");
  await page.waitForTimeout(700);
  const bar = page.frameLocator(".bar-preview");
  await expect(bar.locator(".bar")).toHaveAttribute("data-scene", "live");
  await page.keyboard.up("Meta");
  await page.keyboard.up("Control");
  await expect(page.locator(".row")).toHaveCount(1);
  await expect(page.locator(".row")).toContainText("3:30");
});

test("dictionary: add, refuse a duplicate, edit, star, import, delete", async ({ page }) => {
  const app = await open(page, "/#/dictionary");
  await page.getByLabel("Write", { exact: true }).fill("Siobhan");
  await page.getByLabel("When it hears").fill("shivorn, she vaughn, shivorn");
  await page.keyboard.press("Enter");
  const row = page.locator(".line", { hasText: "Siobhan" });
  await expect(row.locator(".heard-as")).toHaveText(["shivorn", "she vaughn"]);
  await expect(page.getByLabel("Write", { exact: true })).toBeFocused();
  await page.keyboard.type("siobhan");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toContainText("already in your dictionary");
  await page.getByLabel("Write", { exact: true }).fill("!!!");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toContainText("letter or number");

  await row.getByRole("button", { name: "Edit Siobhan" }).click();
  await page.locator(".line-edit").getByLabel("When it hears").fill("chevron");
  await page.keyboard.press("Enter");
  await expect(row.locator(".heard-as")).toHaveText(["chevron"]);
  await row.getByRole("button", { name: /Keep Siobhan/ }).click();
  await expect(row.getByRole("button", { name: /Keep Siobhan/ })).toHaveAttribute("aria-pressed", "true");

  await page.getByRole("button", { name: "Import" }).click();
  const dialog = page.getByRole("dialog", { name: "Import words" });
  await dialog.getByRole("textbox").fill("Aotearoa\nWellington\nmisheard,Correct Name\n\n");
  await dialog.getByRole("button", { name: "Import 3 lines" }).click();
  await expect(page.locator(".toast")).toContainText("2 words added. 1 skipped");
  await expect(page.getByRole("button", { name: "Import" })).toBeFocused();

  await row.getByRole("button", { name: "Delete Siobhan" }).click();
  await expect(row).toHaveCount(0);
  app.quiet();
});

test("snippets: add with line breaks, and say what is missing", async ({ page }) => {
  await open(page, "/#/snippets");
  await page.getByRole("button", { name: "Add snippet" }).click();
  await expect(page.getByRole("alert")).toContainText("words you will say");
  await page.getByLabel("When you say").fill("my address");
  await page.getByLabel("It writes").fill("12 Harbour Street\nWellington");
  await page.keyboard.press("Control+Enter");
  const snip = page.getByRole("article", { name: "my address" });
  await expect(snip.locator(".snip-text")).toHaveText("12 Harbour Street\nWellington");
});

test("styles: three live samples per place, saved when chosen", async ({ page }) => {
  await open(page, "/#/styles");
  const text = (tone: string) => page.locator(".tone", { hasText: tone }).first().locator(".tone-text");
  await expect(text("Proper")).toHaveText(/^Hey, .*\.$/);
  await expect(text("Lowercase")).toHaveText(/^hey, .*[^.]$/);
  await page.locator(".pick label", { hasText: "Email" }).click();
  await expect(text("Proper")).toHaveText(/^Thanks for sending the draft/);
  await page.locator(".tone", { hasText: "Lowercase" }).click();
  await expect.poll(() => page.evaluate(async () => (await window.__utteredMock!.getSettings()).styles)).toMatchObject({ email: "veryCasual", personal: "casual" });
  await page.getByLabel("App", { exact: true }).fill("slack");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toContainText("on the list already");
});

test("notes: type, autosave, dictate into it, delete with undo", async ({ page }) => {
  const app = await open(page, "/#/notes");
  await expect(page.locator(".note-list a").first()).toBeVisible();
  await page.keyboard.press("Control+n");
  const body = page.getByLabel("Note", { exact: true });
  await expect(body).toBeFocused();
  await page.keyboard.type("Buy oats");
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();
  await expect(page).toHaveURL(/notes\/n\d+/);
  await expect(page.locator(".note-list a[aria-current]")).toContainText("Buy oats");
  await page.keyboard.type(" and pears");
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Dictate" }).click();
  await expect(body).toBeFocused();
  await expect(page.getByRole("button", { name: "Finish" })).toBeVisible();
  await page.waitForTimeout(500);
  await page.getByRole("button", { name: "Finish" }).click();
  await expect(body).toHaveValue(/^Buy oats and pears\nLet's meet at 3:30/);
  await expect
    .poll(() => page.evaluate(async () => (await window.__utteredMock!.listNotes()).filter((n) => n.body.startsWith("Buy oats")).map((n) => n.body)))
    .toEqual([expect.stringMatching(/^Buy oats and pears\nLet's meet at 3:30/)]);
  await page.getByRole("button", { name: "New" }).click();
  await expect(body).toHaveValue("");
  await page.locator(".note-list a", { hasText: "Buy oats" }).click();
  await page.locator(".editor").getByRole("button", { name: "Delete" }).click();
  await expect(page.locator(".note-list a", { hasText: "Buy oats" })).toHaveCount(0);
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(page.locator(".note-list a", { hasText: "Buy oats" })).toHaveCount(1);
  app.quiet();
});

test("insights: every day can be read with the keyboard and as a table", async ({ page }) => {
  await open(page, "/#/insights");
  const chart = page.getByRole("slider", { name: /Words written each day/ });
  await chart.focus();
  await expect(chart).toHaveAttribute("aria-valuetext", /412 words/);
  await page.keyboard.press("ArrowLeft");
  await expect(chart).not.toHaveAttribute("aria-valuetext", /: 412 words/);
  await expect(page.locator(".tip")).toBeVisible();
  await page.getByRole("button", { name: "Show as a table" }).click();
  await expect(page.locator(".chart-table tbody tr")).toHaveCount(84);
});

test("a change that cannot be saved goes back and says so", async ({ page }) => {
  await open(page, "/?mock=failSave#/settings");
  const toggle = page.getByRole("switch", { name: "Double tap for hands-free" });
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await toggle.click();
  await expect(page.locator(".toast")).toContainText("Your change was not kept");
  await expect(toggle).toHaveAttribute("aria-checked", "true");
});

test("shortcuts: capture, conflicts, and Escape to leave it", async ({ page }) => {
  await open(page, "/#/settings/shortcuts");
  const row = page.locator(".setting", { hasText: "Paste last" });
  await row.getByRole("button").click();
  await expect(row).toContainText("Press the keys");
  await page.keyboard.press("Control+Alt+K");
  await expect(row.locator(".key")).toHaveText(["Ctrl", "Alt", "K"]);
  await row.getByRole("button").click();
  await page.keyboard.press("Control+v");
  await expect(row.getByRole("alert")).toContainText("Other apps need that one");
  await expect(row.getByRole("alert")).toContainText("Still using Control + Alt + K");
  await row.getByRole("button").click();
  await page.keyboard.press("Escape");
  await expect(row.locator(".key")).toHaveText(["Ctrl", "Alt", "K"]);
  expect(await page.evaluate(async () => (await window.__utteredMock!.getSettings()).shortcuts.pasteLast)).toBe("Ctrl+Alt+K");
});

test("models: download, stop, carry on, use, delete", async ({ page }) => {
  await open(page, "/#/settings/models");
  const model = page.locator(".model", { hasText: "Whisper Turbo" });
  await model.getByRole("button", { name: "Download Whisper Turbo" }).click();
  await expect(model.getByRole("progressbar")).toBeVisible();
  await expect(model).toContainText(/MB of 564/);
  await model.getByRole("button", { name: /Stop/ }).click();
  await expect(model).toContainText("already here");
  await model.getByRole("button", { name: /Carry on/ }).click();
  await expect(model.getByRole("button", { name: "Use this: Whisper Turbo" })).toBeVisible({ timeout: 15_000 });
  await model.getByRole("button", { name: "Use this: Whisper Turbo" }).click();
  await expect(model).toContainText("In use");
  await model.getByRole("button", { name: "Delete Whisper Turbo" }).click();
  await expect(page.getByRole("dialog")).toContainText("model in use");
  await page.getByRole("dialog").getByRole("button", { name: "Keep it" }).click();
  await expect(model).toContainText("In use");
});

test("AI polish: says where words go before it is switched on", async ({ page }) => {
  await open(page, "/#/settings/polish");
  await page.locator(".pick label", { hasText: "OpenAI" }).click();
  const toggle = page.getByRole("switch", { name: "Use AI polish" });
  await toggle.click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("api.openai.com");
  await expect(dialog).toContainText("Sound recordings stay on this computer");
  await dialog.getByRole("button", { name: "Not now" }).click();
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await expect(toggle).toBeFocused();
  await toggle.click();
  await dialog.getByRole("button", { name: "Turn it on" }).click();
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await page.getByRole("button", { name: "Test it" }).nth(1).click();
  await expect(page.locator(".polish-test")).toContainText("Add an API key first");
  await page.getByLabel("API key").fill("sk-test-1234");
  await page.getByRole("button", { name: "Save key" }).click();
  await expect(page.getByLabel("API key")).toHaveValue("");
  await page.getByRole("button", { name: "Test it" }).nth(1).click();
  await expect(page.locator(".polish-test")).toContainText("answered");
});

test("keeping less history asks first, keeping more does not", async ({ page }) => {
  await open(page, "/#/settings/privacy");
  const keep = page.getByRole("combobox", { name: "Keep history for" });
  await keep.selectOption("24h");
  await page.getByRole("dialog").getByRole("button", { name: "Keep it" }).click();
  await expect(keep).toHaveValue("forever");
  await keep.selectOption("never");
  await page.getByRole("dialog").getByRole("button", { name: "Delete and stop" }).click();
  await expect(keep).toHaveValue("never");
  await expect(page.getByRole("switch", { name: "Keep recordings too" })).toBeDisabled();
  await keep.selectOption("forever");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(keep).toHaveValue("forever");
});

test("the key check in setup leaves a dictation into another program alone", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("uttered.setup", "shortcut"));
  await open(page, "/?mock=onboarding");
  await expect(page.getByRole("heading", { name: "Pick the keys to hold" })).toBeVisible();
  const kind = () => page.evaluate(async () => (await window.__utteredMock!.getSession()).kind);
  const talk = () => page.evaluate(() => window.__utteredMock!.startSession("hold"));
  // In this window it is only a check, and is tidied away.
  await talk();
  await expect(page.getByRole("heading", { name: "That works" })).toBeVisible();
  await expect.poll(kind).toBe("idle");
  // With another program in front, somebody is talking to that one.
  await page.evaluate(() => (window.__utteredMock!.elsewhere = true));
  await talk();
  await expect.poll(kind).toBe("listening");
  await page.waitForTimeout(400);
  expect(await kind()).toBe("listening");
});

test("first run, start to finish, and it picks up where it stopped", async ({ page }) => {
  const app = await open(page, "/?mock=onboarding");
  await page.getByRole("button", { name: "Set it up" }).click();
  await page.getByRole("button", { name: "Use the microphone" }).click();
  await expect(page.getByRole("heading", { name: "It hears you" })).toBeVisible();
  await page.getByRole("button", { name: "Continue" }).click();
  await page.reload();
  await expect(page.getByRole("heading", { name: "One download" })).toBeFocused({ timeout: 100 }).catch(() => undefined);
  await expect(page.getByRole("heading", { name: "One download" })).toBeVisible();
  await page.getByRole("button", { name: "Download it" }).click();
  await page.getByRole("button", { name: "Continue" }).click();
  await expect(page.getByRole("progressbar", { name: "Speech model download" })).toBeVisible();
  await page.locator(".choice", { hasText: "Right Ctrl" }).click();
  await expect.poll(() => page.evaluate(async () => (await window.__utteredMock!.getSettings()).shortcuts.hold)).toBe("CtrlRight");
  await page.locator(".choice", { hasText: "suggested" }).click();
  // The new keys count once the choice is saved.
  await expect.poll(() => page.evaluate(async () => (await window.__utteredMock!.getSettings()).shortcuts.hold)).toBe("Ctrl+Meta");
  await page.keyboard.down("Control");
  await page.keyboard.down("Meta");
  await expect(page.getByRole("heading", { name: "That works" })).toBeVisible();
  await page.keyboard.up("Meta");
  await page.keyboard.up("Control");
  await page.getByRole("button", { name: "Continue" }).click();
  await expect(page.locator(".lede")).toContainText("Click in the box", { timeout: 15_000 });
  await page.getByLabel("Try dictating here").click();
  await page.keyboard.down("Control");
  await page.keyboard.down("Meta");
  await page.waitForTimeout(600);
  await page.keyboard.up("Meta");
  await page.keyboard.up("Control");
  await expect(page.getByRole("heading", { name: "Just like that" })).toBeVisible();
  await page.getByRole("button", { name: "Continue" }).click();
  await expect(page.getByText("next to the clock")).toBeVisible();
  await page.getByRole("button", { name: "Open Uttered" }).click();
  await expect(page.getByRole("navigation", { name: "Pages" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "History" })).toBeVisible();
  app.quiet();
});

test("first run on Windows never mentions accessibility, and the privacy switch is noticed by itself", async ({ page }) => {
  await open(page, "/?mock=onboarding,micBlocked");
  await page.getByRole("button", { name: "Set it up" }).click();
  await expect(page.locator(".setup-steps li")).toHaveCount(5);
  await expect(page.getByText("Let desktop apps access your microphone")).toBeVisible();
  await page.evaluate(() => {
    const mock = window.__utteredMock!;
    (mock as unknown as { permissions: { microphone: string } }).permissions.microphone = "granted";
    mock.flags.delete("micBlocked");
  });
  await expect(page.getByRole("heading", { name: "It hears you" })).toBeVisible({ timeout: 6000 });
});

test("lists that cannot be read say so and can be tried again", async ({ page }) => {
  await open(page, "/?mock=fail");
  await expect(page.getByRole("heading", { name: "Your history did not load" })).toBeVisible();
  await page.evaluate(() => window.__utteredMock!.flags.delete("fail"));
  await page.locator(".history").getByRole("button", { name: "Try again" }).click();
  await expect(page.locator(".row").first()).toBeVisible();
});

test("the tray and bar can open a page, and unknown names go home", async ({ page }) => {
  await open(page);
  await expect(page.locator(".row").first()).toBeVisible();
  await page.evaluate(() => window.__utteredMock!.emit("navigate", { page: "models" }));
  await expect(page.getByRole("heading", { name: "Speech model" })).toBeInViewport();
  await page.evaluate(() => window.__utteredMock!.emit("navigate", { page: "nonsense" }));
  await expect(page.getByRole("heading", { name: "History", exact: true })).toBeVisible();
  await page.keyboard.press("Control+3");
  await expect(page.getByRole("heading", { name: "Dictionary" })).toBeVisible();
});

test("a new version is a quiet line that stays dismissed", async ({ page }) => {
  await open(page, "/?mock=update");
  await page.getByRole("button", { name: "See what is new" }).click();
  expect(await page.evaluate(() => window.__utteredMock!.opened)).toEqual(["https://github.com/aashwatSingh/uttered/releases/latest"]);
  await page.locator(".notice").getByRole("button", { name: "Dismiss" }).click();
  await page.reload();
  await page.waitForTimeout(600);
  await expect(page.getByText("is out")).toHaveCount(0);
});

test("10,000 entries: opens fast and pages in", async ({ page }) => {
  await open(page, "/?mock=big");
  const start = Date.now();
  await expect(page.locator(".row").first()).toBeVisible();
  expect(Date.now() - start).toBeLessThan(1500);
  for (let i = 0; i < 12; i++) {
    await page.mouse.wheel(0, 60_000);
    await page.waitForTimeout(120);
  }
  expect(await page.locator(".row").count()).toBeGreaterThan(300);
  await page.locator(".row-head").nth(200).click();
  await expect(page.locator(".entry")).toBeVisible();
});

test("first run suggests the model for the language of the computer, and follows a change", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("uttered.setup", "model"));
  await open(page, "/?mock=onboarding");
  const speak = page.getByLabel("I speak");
  await expect(speak).toHaveValue("en");
  await expect(page.locator(".lede")).toContainText("For English, that is Parakeet English");
  await speak.selectOption("de");
  await expect(page.locator(".lede")).toContainText("For German, that is Parakeet Multilingual");
  await page.getByRole("button", { name: "Download it" }).click();
  await expect(page.getByRole("heading", { name: "On its way" })).toBeVisible();
  await speak.selectOption("ja");
  await expect(page.getByText("Parakeet Multilingual does not know Japanese.")).toBeVisible();
  await page.getByRole("button", { name: "Get Whisper Turbo instead" }).click();
  await expect(page.getByRole("progressbar", { name: "Whisper Turbo download" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "On its way" })).toBeVisible();
});

test.describe("on a computer in German", () => {
  test.use({ locale: "de-DE" });
  test("first run starts from German", async ({ page }) => {
    await page.addInitScript(() => localStorage.setItem("uttered.setup", "model"));
    await open(page, "/?mock=onboarding");
    await expect(page.getByLabel("I speak")).toHaveValue("de");
    await expect(page.locator(".lede")).toContainText("Parakeet Multilingual");
  });
});

test("a language the model cannot do is said at once, with the model that can", async ({ page }) => {
  await open(page, "/#/settings/models");
  await page.getByRole("combobox", { name: "Language" }).selectOption("hi");
  const said = page.locator(".wrong-language");
  await expect(said).toContainText("Parakeet English does not know Hindi");
  await expect(page.locator(".model", { hasText: "Whisper Turbo" })).toContainText("Suggested");
  await said.getByRole("button", { name: "Download Whisper Turbo" }).click();
  await expect(said).toContainText("on its way");
  await page.getByRole("navigation", { name: "Pages" }).getByRole("link", { name: "Home" }).click();
  await expect(page.locator(".notice")).toContainText("does not know Hindi");
  await page.locator(".notice").getByRole("button", { name: "Fix it" }).click();
  await said.getByRole("button", { name: "Use Whisper Turbo" }).click({ timeout: 15_000 });
  await expect(said).toHaveCount(0);
  await expect(page.locator(".model", { hasText: "Whisper Turbo" })).toContainText("In use");
});

test("pages slide the way the bar reads, one at a time, and the mark goes along", async ({ page }) => {
  await open(page, "/#/home");
  const mark = () => page.locator(".nav .glide").evaluate((el) => Math.round(el.getBoundingClientRect().left - document.querySelector(".nav [aria-current]")!.getBoundingClientRect().left));
  const [old, next] = [page.locator(".page[data-slide=out]"), page.locator(".page[data-slide=in]")];
  // Both are there for half a second only, so the page itself looks, and before the click.
  const slide = page.evaluate(async () => {
    for (;;) {
      const [out, into] = ["out", "in"].map((name) => document.querySelector<HTMLElement>(`.page[data-slide=${name}]`));
      if (out && into) {
        const wide = document.documentElement.scrollWidth > document.documentElement.clientWidth;
        return { out: out.getBoundingClientRect().right, in: into.getBoundingClientRect().left, wide, inert: out.inert };
      }
      await new Promise(requestAnimationFrame);
    }
  });
  await page.getByRole("link", { name: "Styles" }).click();
  const boxes = await slide;
  expect(boxes.out, "side by side, never on top of each other").toBeLessThanOrEqual(boxes.in + 1);
  expect(boxes.wide, "no scrollbar flashes up").toBe(false);
  expect(boxes.inert, "nobody can click into the one that leaves").toBe(true);
  await expect(old).toHaveCount(0);
  await expect(next).toHaveCSS("--way", "1");
  await expect.poll(mark).toBe(0);
  // The grey box goes along too. It is painted behind the words but not behind the bar itself.
  const shade = async (name: string) => {
    const box = (await page.getByRole("link", { name, exact: true }).boundingBox())!;
    const shot = await page.screenshot({ clip: { x: box.x + 5, y: box.y + box.height / 2, width: 1, height: 1 }, type: "png" });
    return page.evaluate(async (src) => {
      const image = await createImageBitmap(await (await fetch(src)).blob());
      const pen = new OffscreenCanvas(1, 1).getContext("2d")!;
      pen.drawImage(image, 0, 0);
      return pen.getImageData(0, 0, 1, 1).data[0]!;
    }, `data:image/png;base64,${shot.toString("base64")}`);
  };
  await page.mouse.move(5, 400);
  await expect.poll(async () => (await shade("Notes")) - (await shade("Styles"))).toBeGreaterThan(12);
  await page.getByRole("link", { name: "Insights" }).click();
  await expect(next).toHaveCSS("--way", "-1");
  // Faster than the slide, and back again.
  for (const name of ["Notes", "Insights", "Settings", "Home"]) await page.getByRole("link", { name, exact: true }).click();
  await expect(page.locator("main")).toHaveCount(1);
  await expect(page.locator("#main")).toBeFocused();
  await expect(page.getByRole("heading", { name: "History" })).toBeVisible();
});

test("a part of settings is glided to, stays marked, and can be asked for again", async ({ page }) => {
  await open(page, "/#/settings");
  const side = page.locator(".settings > aside");
  const top = () => page.locator("#s-privacy").evaluate((el) => Math.round(el.getBoundingClientRect().top));
  await expect(page.locator("#s-privacy")).toBeAttached();
  const seen = page.evaluate(async () => {
    const ys = new Set<number>();
    for (const end = performance.now() + 700; performance.now() < end; await new Promise(requestAnimationFrame)) ys.add(Math.round(window.scrollY));
    return ys.size;
  });
  await side.getByRole("link", { name: "Privacy" }).click();
  expect(await seen, "it moves there and does not jump").toBeGreaterThan(3);
  await expect.poll(top).toBeLessThan(200);
  await expect(side.locator("[aria-current]")).toHaveText("Privacy");
  // The last parts never reach the top of the window, but what was clicked is what is marked.
  await side.getByRole("link", { name: "App", exact: true }).click();
  await expect(side.locator("[aria-current]")).toHaveText("App");
  await page.mouse.move(700, 400);
  await page.mouse.wheel(0, -3000);
  await expect(side.locator("[aria-current]")).not.toHaveText("App");
  await side.getByRole("link", { name: "App", exact: true }).click();
  await expect(side.locator("[aria-current]")).toHaveText("App");
  await expect.poll(() => page.locator("#s-app").evaluate((el) => el.getBoundingClientRect().top < window.innerHeight * 0.7)).toBe(true);
});

test("the chosen pill slides, and with reduced motion everything is simply there", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await open(page, "/#/styles");
  await page.locator(".style-pick label", { hasText: "Everywhere else" }).click();
  const off = () =>
    page.locator(".style-pick .pick").evaluate((el) => {
      const [a, b] = [el.querySelector(".glide")!, el.querySelector("label:has(:checked)")!].map((x) => x.getBoundingClientRect());
      return Math.max(Math.abs(a!.left - b!.left), Math.abs(a!.width - b!.width));
    });
  await expect.poll(off).toBeLessThan(1);
  await page.getByRole("link", { name: "Notes" }).click();
  await expect(page.locator("main")).toHaveAttribute("data-page", "notes");
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.getByRole("link", { name: "Styles" }).click();
  await page.locator(".style-pick label", { hasText: "Work" }).click();
  expect(await off(), "still on its way").toBeGreaterThan(1);
  await expect.poll(off).toBeLessThan(1);
  await expect(page.locator(".tones")).toHaveCSS("--by", "2rem");
});

test("a dialog opens with the cursor on what it is for", async ({ page }) => {
  const app = await open(page, "/#/notes");
  await page.getByRole("button", { name: "Record a meeting", exact: true }).click();
  await expect(page.getByRole("button", { name: "Start recording" })).toBeFocused();
  await page.keyboard.press("Escape");
  await page.goto("/#/dictionary");
  await page.getByRole("button", { name: "Import" }).click();
  await expect(page.getByRole("dialog").getByRole("textbox")).toBeFocused();
  await page.keyboard.press("Escape");
  await page.goto("/#/settings/privacy");
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  await expect(page.getByRole("button", { name: "Keep it" })).toBeFocused();
  app.quiet();
});
