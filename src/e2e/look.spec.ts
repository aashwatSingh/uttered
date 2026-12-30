import { expect, test } from "@playwright/test";
import { accessible, noSideways, open } from "./help";

const PAGES = ["home", "insights", "dictionary", "snippets", "styles", "notes", "settings"];

for (const theme of ["light", "dark"] as const) {
  test.describe(theme, () => {
    test.use({ colorScheme: theme });

    for (const name of PAGES) {
      test(`${name} is accessible`, async ({ page }) => {
        const app = await open(page, `/?mock=update,polish#/${name}`);
        await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
        if (name === "home") await page.locator(".row-head").first().click();
        await accessible(page, name);
        app.quiet();
      });
    }

    test("first run, empty pages and dialogs are accessible", async ({ page }) => {
      await open(page, "/?mock=onboarding");
      await accessible(page, "welcome");
      await page.getByRole("button", { name: "Set it up" }).click();
      await page.getByRole("button", { name: "Use the microphone" }).click();
      await expect(page.getByRole("heading", { name: "It hears you" })).toBeVisible();
      await accessible(page, "microphone");
      await page.getByRole("button", { name: "Continue" }).click();
      await page.getByRole("button", { name: "Later" }).click();
      await accessible(page, "shortcut");
      await page.goto("/?mock=empty,micBlocked,modelMissing#/home");
      await expect(page.locator(".notice")).toHaveCount(2);
      await accessible(page, "empty home");
      await page.goto("/?mock=empty,micBlocked,modelMissing#/settings/microphone");
      await page.reload();
      await accessible(page, "blocked microphone");
      await page.getByRole("button", { name: "Clear", exact: true }).click();
      await accessible(page, "dialog");
    });

    test("every bar state is accessible", async ({ page }) => {
      await open(page, "/bar.html");
      const states = [
        { kind: "arming", mode: "handsFree" }, // long enough for the bar to say Starting
        { kind: "listening", mode: "handsFree", startedAt: Date.now(), warnLimit: false },
        { kind: "transcribing", mode: "hold" },
        { kind: "inserted", words: 4, entryId: "a" },
        { kind: "copied", text: "word ".repeat(200), entryId: "a", reason: "noTextField" },
        { kind: "cancelled", canUndo: true },
        { kind: "notice", code: "micBlocked", message: "Windows is blocking the microphone.", action: "openPermissions" },
      ] as const;
      await page.mouse.move(280, 700);
      await accessible(page, "idle", ["page-has-heading-one"]);
      for (const state of states) {
        await page.evaluate((s) => window.__utteredMock!.setSession(s), state);
        await page.waitForTimeout(1500);
        await accessible(page, state.kind, ["page-has-heading-one"]);
      }
    });
  });
}

// The smallest window, the same at 150% and 200% text zoom, and a large one.
for (const [width, height] of [[760, 560], [506, 373], [380, 280], [1600, 1000]] as const) {
  test(`nothing sticks out at ${width} by ${height}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    for (const name of PAGES) {
      await page.goto(`/?mock=awkward,update,modelMissing#/${name}`);
      await page.reload();
      await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
      await page.waitForTimeout(150);
      if (name === "home") await page.locator(".row-head").first().click();
      await noSideways(page);
    }
    await page.goto("/?mock=onboarding");
    await page.reload();
    await noSideways(page);
  });
}

test("the bar of pages blurs what scrolls under it, and not the moving water alone", async ({ page }) => {
  await open(page, "/?mock#/settings");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  const blur = () => page.locator(".nav nav").evaluate((el) => getComputedStyle(el).backdropFilter);
  expect(await blur()).toBe("none");
  await page.evaluate(() => window.scrollTo(0, 60));
  await expect.poll(blur).toBe("blur(16px)");
  await page.evaluate(() => window.scrollTo(0, 0));
  await expect.poll(blur).toBe("none");
});

test("on a narrow window the pages fold into a menu that works by keyboard", async ({ page }) => {
  await page.setViewportSize({ width: 500, height: 560 });
  await open(page);
  const menu = page.getByRole("button", { name: "Home" });
  await menu.focus();
  await page.keyboard.press("Enter");
  await expect(menu).toHaveAttribute("aria-expanded", "true");
  await page.keyboard.press("Escape");
  await expect(menu).toBeFocused();
  await expect(page.getByRole("link", { name: "Styles" })).toBeHidden();
  await page.keyboard.press("Enter");
  await page.getByRole("link", { name: "Styles" }).click();
  await expect(page.getByRole("heading", { name: "Styles" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Notes" })).toBeHidden();
});

test("the bar of pages steps aside while you read down and comes back going up, or for the keyboard", async ({ page }) => {
  await open(page);
  const nav = page.locator(".nav nav");
  await expect(page.locator(".row").first()).toBeVisible();
  await page.mouse.move(500, 400);
  await page.mouse.wheel(0, 900);
  await expect(nav).toHaveCSS("opacity", "0");
  await page.mouse.wheel(0, -120);
  await expect(nav).toHaveCSS("opacity", "1");
  await page.mouse.wheel(0, 900);
  await expect(nav).toHaveCSS("opacity", "0");
  await page.getByRole("link", { name: "Insights" }).focus();
  await expect(nav).toHaveCSS("opacity", "1");
});

test("a page opens without moving anything once it is up", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { shift: number };
    w.shift = 0;
    new PerformanceObserver((list) => {
      for (const e of list.getEntries() as unknown as { value: number; hadRecentInput: boolean }[]) if (!e.hadRecentInput) w.shift += e.value;
    }).observe({ type: "layout-shift", buffered: true });
  });
  for (const name of PAGES) {
    await page.goto(`/?mock=slow#/${name}`);
    await page.reload();
    await page.waitForTimeout(2400);
    expect(await page.evaluate(() => (window as unknown as { shift: number }).shift), name).toBeLessThan(0.06);
  }
});

test("no waiting message for something that takes under 200 ms", async ({ page }) => {
  await open(page, "/?mock=empty");
  await expect(page.locator(".first")).toBeVisible();
  const flashed = await page.evaluate(
    () =>
      new Promise<boolean>((done) => {
        let seen = false;
        const watch = new MutationObserver(() => (seen ||= Boolean(document.querySelector("[data-shown].ghost-row"))));
        watch.observe(document.body, { subtree: true, childList: true, attributes: true });
        location.hash = "#/dictionary";
        setTimeout(() => done(seen), 700);
      }),
  );
  expect(flashed).toBe(false);
});

test("the water rests when it should", async ({ page }) => {
  await open(page);
  const why = () => page.evaluate(() => window.__water?.why);
  // This browser paints in software, which is itself a reason to rest.
  await expect.poll(why).toBe("slow graphics");
  await page.goto("/?water=move");
  await page.mouse.move(200, 200);
  await expect.poll(why).toBe("moving");
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect.poll(why).toBe("reduced motion");
  const before = await page.evaluate(() => window.__water!.frames);
  await page.waitForTimeout(500);
  expect(await page.evaluate(() => window.__water!.frames)).toBeLessThanOrEqual(before + 1);
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await expect.poll(why).toBe("not in front");
  await page.mouse.click(5, 400);
  await expect.poll(why).toBe("moving");
});

test("text and controls survive Windows high contrast", async ({ page }) => {
  await page.emulateMedia({ forcedColors: "active" });
  const app = await open(page, "/#/settings");
  const on = page.getByRole("switch", { name: "Double tap for hands-free" });
  const paint = () => on.evaluate((el) => getComputedStyle(el).backgroundColor);
  const before = await paint();
  await on.click();
  await expect.poll(paint).not.toBe(before);
  app.quiet();
});

test("the switch fades light to dark in 0.2 seconds, and the choice stays", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "light" });
  const app = await open(page);
  const toggle = page.getByRole("switch", { name: "Dark mode" });
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  // Hold the real animation still and step through it, so that a slow computer cannot skip the middle.
  const fade = await page.evaluate(
    () =>
      new Promise<{ ms: number; easing: number[]; others: number[] }>((done) => {
        const root = document.documentElement;
        // The browser may write a colour as oklab (0 to 1), lab (0 to 100) or rgb (0 to 255).
        const light = () => {
          const [, kind = "", first = "1"] = /^(\w+)\(([\d.]+)/.exec(getComputedStyle(root).getPropertyValue("--bg")) ?? [];
          return Number(first) / (kind.startsWith("ok") ? 1 : kind.startsWith("rgb") ? 255 : 100);
        };
        window.addEventListener(
          "uttered:shade",
          () => {
            const all = root.getAnimations() as CSSTransition[];
            const page = all.find((t) => t.transitionProperty === "--bg")!;
            const length = (t: Animation) => Number(t.effect!.getTiming().duration);
            page.pause();
            const easing = [0, 50, 100, 150, 199].map((at) => {
              page.currentTime = at;
              return light();
            });
            page.finish();
            easing.push(light());
            done({ ms: length(page), easing, others: [...new Set(all.map(length))] });
          },
          { once: true },
        );
        document.querySelector<HTMLElement>(".theme-switch")!.click();
      }),
  );
  expect(fade.ms).toBe(200);
  expect(fade.others, "every colour takes the same time").toEqual([200]);
  expect(fade.easing[0]).toBeGreaterThan(0.98);
  expect(fade.easing[2], "grey half way").toBeGreaterThan(0.4);
  expect(fade.easing[2]).toBeLessThan(0.75);
  expect(fade.easing.at(-1)).toBeLessThan(0.15);
  expect(fade.easing).toEqual([...fade.easing].sort((x, y) => y - x));
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await expect(page.locator("html")).not.toHaveAttribute("data-fading");
  expect((await page.evaluate(() => window.__utteredMock!.getSettings())).theme).toBe("dark");
  await toggle.press("Space");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  app.quiet();
});

test("the background is black, white and grey only, in both themes", async ({ page }) => {
  await open(page, "/?water=move");
  for (const theme of ["light", "dark"]) {
    await page.waitForTimeout(400);
    const { colour, dark, bright } = await page.evaluate(async () => {
      await new Promise(requestAnimationFrame);
      const water = document.querySelector<HTMLCanvasElement>("canvas.water")!;
      const copy = document.createElement("canvas");
      [copy.width, copy.height] = [800, 500];
      const pen = copy.getContext("2d")!;
      // The picture can only be read in the frame that drew it.
      await new Promise<void>((done) => {
        const draw = WebGLRenderingContext.prototype.drawArrays;
        WebGLRenderingContext.prototype.drawArrays = function (...args) {
          draw.apply(this, args);
          pen.drawImage(water, 0, 0, 800, 500);
          WebGLRenderingContext.prototype.drawArrays = draw;
          done();
        };
        window.dispatchEvent(new Event("uttered:shade"));
      });
      const px = pen.getImageData(0, 0, 800, 500).data;
      let [colour, dark, bright] = [0, 255, 0];
      for (let i = 0; i < px.length; i += 4) {
        colour = Math.max(colour, Math.max(px[i]!, px[i + 1]!, px[i + 2]!) - Math.min(px[i]!, px[i + 1]!, px[i + 2]!));
        dark = Math.min(dark, px[i]!);
        bright = Math.max(bright, px[i]!);
      }
      return { colour, dark, bright };
    });
    expect(colour, `${theme} has no colour`).toBeLessThanOrEqual(2);
    expect(bright - dark, `${theme} shines`).toBeGreaterThan(50);
    if (theme === "light") await page.getByRole("switch", { name: "Dark mode" }).click();
  }
});

test("without a graphics card the still water is painted again once the page has slid in", async ({ page }) => {
  await page.goto("/?mock=onboarding");
  await expect.poll(() => page.evaluate(() => window.__water?.why)).toBe("slow graphics");
  await page.waitForTimeout(1800);
  const frames = () => page.evaluate(() => window.__water!.frames);
  const before = await frames();
  await page.getByRole("button", { name: "Set it up" }).click();
  await expect.poll(frames).toBeGreaterThan(before);
  // And then it really rests.
  await page.waitForTimeout(1500);
  const settled = await frames();
  await page.waitForTimeout(800);
  expect(await frames()).toBe(settled);
});

test("still water is painted again when something on the page moves, also with animations off", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/?mock=onboarding");
  await expect.poll(() => page.evaluate(() => window.__water?.why)).toBe("reduced motion");
  await page.waitForTimeout(1200);
  const frames = () => page.evaluate(() => window.__water!.frames);
  const before = await frames();
  await page.evaluate(() => (document.querySelector<HTMLElement>(".lede")!.style.paddingBottom = "44px"));
  await expect.poll(frames).toBeGreaterThan(before);
  await page.waitForTimeout(700);
  const settled = await frames();
  await page.waitForTimeout(700);
  expect(await frames()).toBe(settled);
});
