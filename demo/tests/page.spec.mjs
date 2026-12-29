// The page in a real browser: node --test demo/tests/page.spec.mjs   (after node demo/build.mjs)
// The built site is served from a folder, as on GitHub Pages. Speech recognition is a fake, put in before
// the page loads: these tests show what the page does with speech, not that any browser recognises it.
// DEMO_SHOTS=<folder> also saves pictures.
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { extname, join, normalize } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const { chromium } = require("playwright");
const { AxeBuilder } = require("@axe-core/playwright");
const dist = fileURLToPath(new URL("../dist", import.meta.url));
const shots = process.env.DEMO_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".svg": "image/svg+xml", ".woff2": "font/woff2" };

let server, browser, base;
before(async () => {
  assert.ok(existsSync(join(dist, "index.html")), "Build it first: node demo/build.mjs");
  server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
    const file = path.startsWith("/uttered/") && join(dist, normalize(path.slice(8)).replace(/\/$/, "/index.html"));
    if (!file || !file.startsWith(dist) || !existsSync(file)) return void res.writeHead(404).end();
    res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" }).end(readFileSync(file));
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  base = `http://127.0.0.1:${server.address().port}/uttered/`;
  browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"] });
});
after(async () => {
  await browser?.close();
  server?.close();
});

/** Stands in for the browser's recogniser. A test speaks with `say(page, words)`. */
function fakeSpeech({ mode }) {
  const w = window;
  w.__speech = { started: 0, stopped: 0, aborted: 0, live: [] };
  delete w.SpeechRecognition;
  delete w.webkitSpeechRecognition;
  if (mode === "unsupported") {
    Object.defineProperty(w, "SpeechRecognition", { value: undefined });
    Object.defineProperty(w, "webkitSpeechRecognition", { value: undefined });
    return;
  }
  w.webkitSpeechRecognition = class {
    start() {
      w.__speech.started++;
      setTimeout(() => {
        if (mode === "denied" || mode === "noMic") {
          this.onerror?.({ error: mode === "denied" ? "not-allowed" : "audio-capture" });
          return this.onend?.();
        }
        if (mode === "asking" || this.over) return;
        w.__speech.live.push(this);
        this.onstart?.();
      }, 10);
    }
    hear(text, isFinal) {
      this.text = text;
      this.onresult?.({ results: [Object.assign([{ transcript: text }], { isFinal })] });
    }
    end() {
      w.__speech.live = w.__speech.live.filter((r) => r !== this);
      this.onend?.();
    }
    stop() {
      w.__speech.stopped++;
      setTimeout(() => {
        if (this.text) this.hear(this.text, true);
        this.end();
      }, 30);
    }
    abort() {
      w.__speech.aborted++;
      this.over = true;
      this.end();
    }
  };
}
const say = (page, words) => page.evaluate((text) => window.__speech.live.at(-1).hear(text, false), words);
const live = (page) => page.evaluate(() => window.__speech.live.length);

/** Opens the page, runs the test, and fails it on any console error or request to somewhere else. */
async function visit(options, run) {
  const { mode = "works", granted = true, quiet = false, ...context } = options;
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, ...context });
  if (granted && mode !== "denied") await ctx.grantPermissions(["microphone"], { origin: new URL(base).origin });
  await ctx.addInitScript(fakeSpeech, { mode });
  // Remembers every state of the bar, also the ones that pass quickly.
  await ctx.addInitScript(() => {
    window.__seen = [];
    new MutationObserver(() => {
      const kind = document.querySelector(".bar")?.dataset.kind;
      if (kind && window.__seen.at(-1) !== kind) window.__seen.push(kind);
    }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-kind"] });
  });
  const page = await ctx.newPage();
  const bad = [];
  page.on("console", (m) => ["error", "warning"].includes(m.type()) && !/GPU stall|swiftshader|WebGL/i.test(m.text()) && bad.push(`console: ${m.text()}`));
  page.on("pageerror", (e) => bad.push(`error: ${e.message}`));
  page.on("request", (r) => !r.url().startsWith(base) && bad.push(`outside: ${r.url()}`));
  page.on("response", (r) => r.status() >= 400 && bad.push(`${r.status()}: ${r.url()}`));
  try {
    await page.goto(base);
    await page.locator(".examples button:enabled").first().waitFor();
    await run(page, ctx);
    if (!quiet) assert.deepEqual(bad, []);
  } finally {
    await ctx.close();
  }
}
const scene = (page, kind) => page.locator(`.bar[data-kind="${kind}"]`).waitFor({ timeout: 6000 });
const box = (page, app) => page.locator(`textarea[data-app="${app}"]`);
const shot = (page, name, full = false) => (shots ? page.waitForTimeout(700).then(() => page.screenshot({ path: join(shots, `${name}.png`), fullPage: full })) : undefined);
const seen = (page) => page.evaluate(() => window.__seen);
const started = (page) => page.evaluate(() => window.__speech.started);
const wide = (page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
/** Holds with the function given, says the words, and lets go. */
async function dictate(page, words, down = () => page.keyboard.down("Space"), up = () => page.keyboard.up("Space")) {
  await down();
  await scene(page, "listening");
  await say(page, words);
  await page.waitForTimeout(350);
  await up();
  await scene(page, "inserted");
}
const EXPECTED = {
  Fillers: ["chat", "So I think we should ship it on Friday."],
  "Changing your mind": ["chat", "Let's meet on Wednesday at 3."],
  "A list": ["notes", "We need to:\n1. Fix the login\n2. Update the docs\n3. Email the team"],
  "Numbers and dates": ["notes", "The launch is on March 3rd at 9:30 am and tickets are $25."],
  "Spoken punctuation": ["email", "Hi Priya,\n\nThanks for the notes.\n\nBest,\nSam"],
  "Snippets and your words": ["email", "Siobhan can book a time at https://cal.example.com/sam"],
};

test("the page loads from a subfolder, with nothing from outside and no microphone use", () =>
  visit({}, async (page) => {
    assert.equal(await page.locator("h1").innerText(), "Hold, talk, let go.");
    assert.equal(await page.evaluate(() => window.__speech.started), 0);
    assert.match(await page.locator(".try").innerText(), /some browsers send the audio to their maker/);
    await page.evaluate(() => document.fonts.ready);
    assert.ok(await page.evaluate(() => document.fonts.check("17px Newsreader")));
    const links = await page.locator("a").evaluateAll((all) => [...new Set(all.map((a) => a.href))]);
    assert.deepEqual(links.sort(), ["https://github.com/aashwatSingh/uttered", "https://github.com/aashwatSingh/uttered/releases/latest/download/Uttered-Setup.exe"]);
  }));


test("hold Space: live words, then clean text at the cursor of the chosen window", () =>
  visit({}, async (page) => {
    const email = box(page, "email");
    await email.fill("Hello  there");
    await email.evaluate((el) => el.setSelectionRange(6, 6));
    await page.waitForTimeout(50);
    await page.locator("h1").click();
    await page.evaluate(() => document.activeElement.blur());
    await page.keyboard.down("Space");
    await scene(page, "listening");
    await say(page, "um my old");
    await page.locator(".live-words[data-on]", { hasText: "um my old" }).waitFor();
    // A held key repeats. That must not start again or scroll the page.
    for (let i = 0; i < 5; i++) await page.keyboard.down("Space");
    assert.equal(await started(page), 1);
    assert.equal(await page.evaluate(() => scrollY), 0);
    await say(page, "um my old friend");
    await page.waitForTimeout(300);
    await page.keyboard.up("Space");
    await scene(page, "inserted");
    assert.match(await email.inputValue(), /^Hello [Mm]y old friend\.? there$/);
    assert.equal(await box(page, "chat").inputValue(), "");
    assert.equal(await page.locator(".result .said del").innerText(), "um");
    assert.match(await page.locator(".result .edits").innerText(), /Filler/);
    assert.match(await page.locator("p.sr[role=status]").innerText(), /^Written in Email/);
    assert.deepEqual((await seen(page)).slice(-4), ["arming", "listening", "transcribing", "inserted"]);
    assert.equal(await live(page), 0);
    await scene(page, "idle").catch(() => page.locator('.bar[data-kind="idle"]').waitFor({ timeout: 5000 }));
  }));

test("hold the button with the mouse", () =>
  visit({}, async (page) => {
    const button = page.locator("[data-talk]");
    await button.hover();
    await dictate(page, "see you at two actually three", () => page.mouse.down(), () => page.mouse.up());
    assert.match(await box(page, "chat").inputValue(), /^See you at 3\.?$/);
    assert.equal(await live(page), 0);
    assert.equal(await button.innerText(), "Hold to talk");
    // The button has the focus now. Space talks, once, and does not press it as well.
    await dictate(page, "bring the map");
    await page.waitForTimeout(300);
    assert.equal(await started(page), 2);
    assert.equal(await live(page), 0);
  }));

test("hold the button with a finger: no menu, and a pointer taken away ends it", () =>
  visit({ viewport: { width: 360, height: 740 }, isMobile: true, hasTouch: true }, async (page, ctx) => {
    const at = await page.locator("[data-talk]").evaluate((el) => {
      const r = el.getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    });
    const cdp = await ctx.newCDPSession(page);
    const touch = (type, points = []) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints: points });
    await dictate(page, "um hello from a phone", () => touch("touchStart", [at]), () => touch("touchEnd"));
    assert.match(await box(page, "chat").inputValue(), /^Hello from a phone\.?$/);
    assert.equal(await page.locator("[data-talk]").evaluate((el) => el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }))), false);
    await touch("touchStart", [at]);
    await scene(page, "listening");
    await say(page, "second one");
    await page.waitForTimeout(350);
    await touch("touchCancel");
    await scene(page, "inserted");
    assert.equal(await live(page), 0);
    // Sliding away and letting go throws it away.
    await touch("touchStart", [at]);
    await scene(page, "listening");
    await say(page, "third one");
    await touch("touchMove", [{ x: at.x, y: at.y - 200 }]);
    await page.locator("[data-talk]", { hasText: "Let go to cancel" }).waitFor();
    await touch("touchEnd");
    await scene(page, "cancelled");
    assert.doesNotMatch(await box(page, "chat").inputValue(), /third/);
    assert.equal(await live(page), 0);
  }));

test("Esc cancels, a key still held does not start again, and the cancel can be undone", () =>
  visit({}, async (page) => {
    await page.keyboard.down("Space");
    await scene(page, "listening");
    await say(page, "do not write this");
    await page.keyboard.press("Escape");
    await scene(page, "cancelled");
    assert.equal(await live(page), 0);
    await page.keyboard.down("Space");
    await page.keyboard.up("Space");
    await page.waitForTimeout(200);
    assert.equal(await started(page), 1);
    assert.equal(await box(page, "chat").inputValue(), "");
    await page.locator(".bar .act", { hasText: "Undo" }).click();
    await scene(page, "inserted");
    assert.match(await box(page, "chat").inputValue(), /^Do not write this\.?$/);
  }));

test("undo from the bar, from the result, and with Ctrl+Z", () =>
  visit({}, async (page) => {
    const chat = box(page, "chat");
    await chat.fill("Yes");
    await page.evaluate(() => document.activeElement.blur());
    for (const undo of [() => page.locator(".bar .act").click(), () => page.locator(".result-tools .btn", { hasText: "Undo" }).click(), async () => (await chat.focus(), page.keyboard.press("Control+z"))]) {
      await dictate(page, "that works");
      assert.match(await chat.inputValue(), /^Yes that works|^Yes That works/);
      await undo();
      assert.equal(await chat.inputValue(), "Yes");
      await page.evaluate(() => document.activeElement.blur());
    }
  }));

test("losing the window or the tab while holding ends it and writes what was heard", () =>
  visit({}, async (page) => {
    await page.keyboard.down("Space");
    await scene(page, "listening");
    await say(page, "first part");
    await page.waitForTimeout(350);
    await page.evaluate(() => window.dispatchEvent(new Event("blur")));
    await scene(page, "inserted");
    assert.equal(await live(page), 0);
    await page.keyboard.up("Space");
    // The next hold is a normal one.
    await dictate(page, "second part");
    const button = page.locator("[data-talk]");
    await button.hover();
    await page.mouse.down();
    await scene(page, "listening");
    await say(page, "third part");
    await page.waitForTimeout(350);
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { value: true, configurable: true });
      Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
      delete document.hidden;
      delete document.visibilityState;
    });
    await scene(page, "inserted");
    assert.equal(await live(page), 0);
    assert.equal(await button.innerText(), "Hold to talk");
    await page.mouse.up();
    await page.waitForTimeout(200);
    assert.match(await box(page, "chat").inputValue(), /first part.*second part.*third part/i);
  }));

test("Space keeps its other jobs", () =>
  visit({}, async (page) => {
    // In a text field it types.
    const type = page.getByLabel("Or type what you would say");
    await type.focus();
    await page.keyboard.type("a b");
    assert.equal(await type.inputValue(), "a b");
    const chat = box(page, "chat");
    await chat.focus();
    await page.keyboard.type("a b ");
    assert.equal(await chat.inputValue(), "a b ");
    assert.equal(await started(page), 0);
    // Held in a window's own box it talks, and leaves no spaces behind.
    await dictate(page, "see you", async () => {
      await page.keyboard.down("Space");
      await page.waitForTimeout(120);
      await page.keyboard.down("Space");
    });
    assert.match(await chat.inputValue(), /^a b [Ss]ee you\.?$/);
    assert.equal(await started(page), 1);
    // On a control reached with Tab it presses that control.
    await page.locator("[data-talk]").focus();
    await page.keyboard.press("Tab");
    await page.keyboard.press("Space");
    await scene(page, "listening");
    await scene(page, "inserted");
    assert.equal(await started(page), 1);
    // Holding it on the talk button is the same as holding it anywhere.
    await page.locator("[data-talk]").focus();
    await dictate(page, "from the button");
    assert.equal(await started(page), 2);
  }));

test("a short press explains itself, and Enter works without holding", () =>
  visit({}, async (page) => {
    await page.keyboard.press("Space");
    await page.locator(".bar", { hasText: "Keep holding while you talk" }).waitFor();
    assert.equal(await live(page), 0);
    await page.locator("[data-talk]").focus();
    await page.keyboard.press("Enter");
    await scene(page, "listening");
    await say(page, "no hands");
    await page.locator("[data-talk]", { hasText: "Stop and write it" }).waitFor();
    await page.keyboard.press("Enter");
    await scene(page, "inserted");
    assert.match(await box(page, "chat").inputValue(), /^No hands\.?$/);
  }));

test("saying nothing is explained", () =>
  visit({}, async (page) => {
    await page.keyboard.down("Space");
    await scene(page, "listening");
    await page.waitForTimeout(350);
    await page.keyboard.up("Space");
    await page.locator(".bar", { hasText: "Nothing was heard" }).waitFor();
    assert.equal(await box(page, "chat").inputValue(), "");
  }));

test("the browser's own question for the microphone survives letting go", () =>
  visit({ mode: "asking", granted: false }, async (page, ctx) => {
    await page.keyboard.down("Space");
    await scene(page, "arming");
    await page.keyboard.up("Space");
    await page.locator(".bar", { hasText: "Allow the microphone, then hold and talk" }).waitFor();
    assert.equal(await page.evaluate(() => window.__speech.aborted), 0);
    await ctx.grantPermissions(["microphone"], { origin: new URL(base).origin });
    await page.locator(".bar", { hasText: "Ready. Now hold and talk" }).waitFor();
    assert.equal(await page.evaluate(() => window.__speech.aborted), 1);
  }));

for (const [mode, line] of [["denied", /microphone is blocked/i], ["noMic", /no microphone was found/i]])
  test(`${mode}: says so and points to the other ways in`, () =>
    visit({ mode }, async (page) => {
      const down = await page.locator("[data-talk]").boundingBox();
      await page.mouse.move(down.x + 30, down.y + 20);
      await page.mouse.down();
      await page.locator(".trouble-line").waitFor();
      await page.mouse.up();
      assert.match(await page.locator(".trouble-line").innerText(), line);
      if (mode === "denied") await shot(page, "denied");
      await page.getByLabel("Or type what you would say").fill("um it still works");
      await page.keyboard.press("Enter");
      await scene(page, "inserted");
      assert.match(await box(page, "chat").inputValue(), /^It still works\.?$/);
    }));

test("without speech recognition the examples and typing lead, through the same states", () =>
  visit({ mode: "unsupported" }, async (page) => {
    assert.equal(await page.locator("[data-talk]").count(), 0);
    assert.match(await page.locator(".try").innerText(), /cannot turn speech into text/);
    await shot(page, "unsupported");
    await page.keyboard.press("Space");
    await page.locator(".bar", { hasText: "This browser cannot listen" }).waitFor();
    await page.getByLabel("Or type what you would say").fill("um hello there");
    await page.getByRole("button", { name: "Say it" }).click();
    await scene(page, "inserted");
    assert.deepEqual((await seen(page)).slice(-3), ["listening", "transcribing", "inserted"]);
  }));

test("every example works with one click and no microphone", () =>
  visit({ granted: false }, async (page) => {
    await page.evaluate(() => {
      window.__asked = 0;
      const real = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
      navigator.mediaDevices.getUserMedia = (c) => (window.__asked++, real(c));
    });
    const titles = await page.locator(".examples button").allInnerTexts();
    assert.deepEqual(titles, Object.keys(EXPECTED));
    for (const title of titles) {
      const [app, text] = EXPECTED[title];
      await page.getByRole("button", { name: title, exact: true }).click();
      await scene(page, "listening");
      await scene(page, "inserted");
      assert.equal(await page.locator(".win[data-on] textarea").getAttribute("data-app"), app);
      assert.ok((await box(page, app).inputValue()).endsWith(text), `${title}: ${JSON.stringify(await box(page, app).inputValue())}`);
      assert.equal(await page.locator(".result .written p").innerText(), text);
      assert.ok(await page.locator(".result .edits li").count(), title);
    }
    assert.equal(await started(page), 0);
    assert.equal(await page.evaluate(() => window.__asked), 0);
  }));

test("tone, switches, word and snippet write the last sentence again at once", () =>
  visit({}, async (page) => {
    const written = page.locator(".result .written p");
    const chat = box(page, "chat");
    await page.getByRole("button", { name: "Fillers", exact: true }).click();
    await scene(page, "inserted");
    await page.getByRole("radio", { name: "Lowercase" }).check();
    assert.equal(await written.innerText(), "so I think we should ship it on Friday");
    assert.equal(await chat.inputValue(), "so I think we should ship it on Friday");
    await page.getByRole("switch", { name: "Leave out um and uh" }).click();
    assert.match(await written.innerText(), /um/);
    assert.match(await chat.inputValue(), /um/);
    // Once somebody has typed in it, the window is left alone.
    await chat.fill("my own words");
    await page.getByRole("switch", { name: "Leave out um and uh" }).click();
    assert.doesNotMatch(await written.innerText(), /um/);
    assert.equal(await chat.inputValue(), "my own words");
    await page.getByRole("radio", { name: "Proper" }).check();
    const [hears, write, , expansion] = await page.locator(".tune-words input").all();
    await page.getByRole("button", { name: "Snippets and your words" }).click();
    await scene(page, "inserted");
    await write.fill("Shavon");
    await expansion.fill("example.com/book");
    assert.match(await box(page, "email").inputValue(), /^Shavon can book a time at example\.com\/book/);
    await hears.fill("");
    assert.doesNotMatch(await box(page, "email").inputValue(), /Shavon /);
    for (const name of ["Follow corrections", "Make lists", "Write numbers as digits", "Spoken punctuation"]) {
      const example = { "Follow corrections": "Changing your mind", "Make lists": "A list", "Write numbers as digits": "Numbers and dates", "Spoken punctuation": "Spoken punctuation" }[name];
      await page.getByRole("button", { name: example, exact: true }).click();
      await page.waitForTimeout(100);
      await scene(page, "inserted");
      const was = await written.innerText();
      await page.getByRole("switch", { name }).click();
      assert.notEqual(await written.innerText(), was, name);
    }
  }));

test("light and dark: follows the system, fades, and is remembered", () =>
  visit({ colorScheme: "dark" }, async (page) => {
    const theme = () => page.evaluate(() => document.documentElement.dataset.theme);
    assert.equal(await theme(), "dark");
    const toggle = page.getByRole("switch", { name: "Dark mode" });
    assert.equal(await toggle.getAttribute("aria-checked"), "true");
    const time = await page.evaluate(() => {
      document.querySelector(".theme-switch").click();
      return [document.documentElement.hasAttribute("data-fading"), getComputedStyle(document.documentElement).transitionDuration];
    });
    assert.equal(time[0], true);
    assert.match(time[1], /^0\.2s/);
    assert.equal(await theme(), "light");
    await page.reload();
    assert.equal(await theme(), "light");
  }));

test("a full window scrolls to what was just written", () =>
  visit({ viewport: { width: 360, height: 740 } }, async (page) => {
    for (const app of ["notes", "chat"]) {
      await page.getByRole("radio", { name: app === "notes" ? "Notes" : "Chat" }).click();
      await box(page, app).fill("line\n".repeat(20));
      await dictate(page, "the very last line", async () => {
        await page.evaluate(() => document.activeElement.blur());
        await page.keyboard.down("Space");
      });
      const [mark, view, textarea, back] = await page.evaluate((a) => [`.win-${a} mark`, `.win-${a} .win-scroll`, `.win-${a} textarea`, `.win-${a} .pad-back`].map((q) => document.querySelector(q).getBoundingClientRect().toJSON()), app);
      assert.ok(mark.top >= view.top && mark.bottom <= view.bottom, `${app}: ${JSON.stringify({ mark, view })}`);
      assert.equal(textarea.height, back.height);
    }
  }));

test("no sideways scrolling from 320 to 1920 pixels, before and after writing", () =>
  visit({}, async (page) => {
    await page.getByLabel("Or type what you would say").fill(`${"a long sentence without any end ".repeat(12)}${"x".repeat(200)}`);
    await page.keyboard.press("Enter");
    await scene(page, "inserted");
    for (const width of [320, 360, 414, 600, 768, 821, 1024, 1280, 1920]) {
      await page.setViewportSize({ width, height: 740 });
      await page.waitForTimeout(80);
      assert.ok((await wide(page)) <= 0, `${width}: ${await wide(page)}`);
      assert.equal(await page.locator(".win:visible").count(), width <= 820 ? 1 : 3);
      const out = await page.evaluate(() => [...document.querySelectorAll("main *")].filter((el) => el.checkVisibility() && !el.matches(".sr, .pad *, textarea") && el.getBoundingClientRect().right > innerWidth + 1).map((el) => el.className || el.tagName));
      assert.deepEqual(out, [], String(width));
    }
  }));

test("a phone is told that Uttered is for Windows, and so is a Mac", async () => {
  for (const [userAgent, line] of [["Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605 Mobile Safari/604", /does not run on phones/], ["Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Chrome/140", /You are on a Mac. Uttered is for Windows/]])
    await visit({ userAgent }, async (page) => assert.match(await page.locator(".end").innerText(), line));
  await visit({ userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/140" }, async (page) => assert.equal(await page.locator(".end-here").count(), 0));
});

test("an engine that does not load says so and can be tried again", () =>
  visit({ quiet: true }, async (page) => {
    await page.route("**/*.wasm", (route) => route.abort());
    await page.reload();
    await page.locator(".trouble", { hasText: "could not be loaded" }).waitFor();
    assert.equal(await page.locator(".examples button:enabled").count(), 0);
    await page.keyboard.press("Space");
    assert.equal(await started(page), 0);
    await shot(page, "engine-failed");
    await page.unroute("**/*.wasm");
    await page.getByRole("button", { name: "Try again" }).click();
    await page.locator(".examples button:enabled").first().click();
    await scene(page, "inserted");
  }));

test("reduced motion: words instead of the moving line, everything else the same", () =>
  visit({ reducedMotion: "reduce" }, async (page) => {
    await page.getByRole("button", { name: "Fillers", exact: true }).click();
    await page.locator(".calm-label", { hasText: "Listening" }).waitFor();
    await scene(page, "inserted");
    assert.equal(await box(page, "chat").inputValue(), EXPECTED.Fillers[1]);
  }));

for (const colorScheme of ["light", "dark"])
  test(`accessibility rules hold in ${colorScheme}`, () =>
    visit({ colorScheme }, async (page) => {
      const check = async (when) => {
        await page.waitForTimeout(900);
        const { violations } = await new AxeBuilder({ page }).analyze();
        assert.deepEqual(violations.map((v) => `${when}: ${v.id}: ${v.nodes.map((n) => n.target).join(" ")}`), []);
      };
      await check("start");
      await page.getByRole("button", { name: "A list", exact: true }).click();
      await scene(page, "inserted");
      await check("written");
      // Every stop of the Tab key shows where it is.
      await page.evaluate(() => (document.activeElement.blur(), scrollTo(0, 0)));
      for (let i = 0; i < 40; i++) {
        await page.keyboard.press("Tab");
        const state = await page.evaluate(() => {
          const el = document.activeElement;
          if (!el || el === document.body) return "end";
          const ring = [el, el.closest(".win"), el.nextElementSibling].some((x) => x && getComputedStyle(x).outlineStyle !== "none" && parseFloat(getComputedStyle(x).outlineWidth) > 0);
          return ring ? "" : el.outerHTML.slice(0, 120);
        });
        if (state === "end") break;
        assert.equal(state, "");
      }
    }));

for (const theme of ["light", "dark"])
  for (const [name, view] of [["desktop", { viewport: { width: 1280, height: 800 } }], ["wide", { viewport: { width: 1920, height: 1080 } }], ["phone", { viewport: { width: 360, height: 740 }, isMobile: true, hasTouch: true, deviceScaleFactor: 2 }]])
    test(`pictures: ${name}, ${theme}`, { skip: !shots }, () =>
      visit({ colorScheme: theme, ...view }, async (page) => {
        await shot(page, `${name}-${theme}-1-start`);
        await page.locator(".examples button").nth(0).click();
        await scene(page, "listening");
        await page.waitForTimeout(500);
        await page.screenshot({ path: join(shots, `${name}-${theme}-2-listening.png`) });
        await scene(page, "inserted");
        await shot(page, `${name}-${theme}-4-done`);
        await page.locator(".examples button").nth(2).click();
        await scene(page, "inserted");
        await shot(page, `${name}-${theme}-5-list`);
        await shot(page, `${name}-${theme}-6-all`, true);
      }));
