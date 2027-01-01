// End-to-end test on Windows: a real Uttered, real key presses, real target windows.
//   node scripts/e2e/run.mjs --helper <Helper.exe> --out <dir> [--app <uttered.exe>]
// Without --app it only checks the harness itself (keys, clipboard, reading text back,
// screenshots), so problems with the runner are not mistaken for problems with the app.
//
// What the app must provide (build feature `e2e`):
//   - UTTERED_FAKE_AUDIO=<wav> replaces the microphone, and the file is read again at
//     the start of every session.
//   - Injected key events (SendInput) are treated like real ones.
// Everything else goes through the normal Tauri commands, called over the WebView2
// debugging port.
import { AsyncLocalStorage } from "node:async_hooks";
import { execFile, spawn } from "node:child_process";
import { createServer } from "node:http";
import { createInterface } from "node:readline";
import { promisify } from "node:util";
import { appendFileSync, copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { freemem, tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const args = Object.fromEntries(
  process.argv.slice(2).join(" ").split("--").filter(Boolean).map((part) => {
    const [key, ...rest] = part.trim().split(" ");
    return [key, rest.join(" ")];
  }),
);
const out = resolve(args.out || "e2e-results");
mkdirSync(out, { recursive: true });
const HOLD = ["Ctrl", "Meta"];
const PORT = 9229;
const SETUP_STEP = "uttered.setup"; // as in src/onboarding/steps.ts
const sleep = async (ms) => {
  await new Promise((done) => setTimeout(done, ms));
  alive();
};

// A check that runs out of time is abandoned: whatever it still tries to do must fail,
// or it would go on pressing keys underneath the next check.
const running = new AsyncLocalStorage();
function alive() {
  if (running.getStore()?.dead) throw new Error("abandoned after its time limit");
}

// --- helper process ---------------------------------------------------------
let helper;
let waiting = new Map();
let nextId = 0;
function startHelper() {
  const child = spawn(resolve(args.helper), [], { stdio: ["pipe", "pipe", "inherit"] });
  const mine = new Map();
  createInterface({ input: child.stdout }).on("line", (line) => {
    const reply = JSON.parse(line);
    const pending = mine.get(reply.id);
    if (!pending) return;
    mine.delete(reply.id);
    reply.ok ? pending.resolve(reply.value) : pending.reject(new Error(reply.error));
  });
  child.on("exit", (code) => {
    for (const p of mine.values()) p.reject(new Error(`helper exited with ${code}`));
  });
  child.stdin.on("error", () => {});
  [helper, waiting] = [child, mine];
}
startHelper();
function win(cmd, extra = {}, limit = 45_000) {
  const id = ++nextId;
  return new Promise((resolveReply, reject) => {
    alive();
    const pending = waiting;
    const timer = setTimeout(() => reject(new Error(`helper did not answer ${cmd}`)), limit);
    pending.set(id, {
      resolve: (v) => (clearTimeout(timer), resolveReply(v)),
      reject: (e) => (clearTimeout(timer), reject(e)),
    });
    helper.stdin.write(`${JSON.stringify({ id, cmd, ...extra })}\n`);
  });
}
const releaseKeys = () => win("up", { keys: ["Space", "Meta", "Alt", "Ctrl", "Shift"] }, 5000).catch(() => {});

// --- results ----------------------------------------------------------------
const results = [];
const timings = [];
let appLog = "";
const LOST_KEY = /a key-up was missed/;
function check(condition, message) {
  if (!condition) throw new Error(message);
}
const escape = (s) => s.replace(/%/g, "%25").replace(/\r/g, "%0D").replace(/\n/g, "%0A");
const line = (r) => `${r.status === "pass" ? "pass" : "FAIL"}  ${r.name}  ${r.detail}  [${Math.round(r.ms / 1000)} s]`;
function report() {
  const failed = results.filter((r) => r.status === "fail");
  const sorted = [...timings].sort((a, b) => a - b);
  const timing = sorted.length ? `release to text, ms: median ${sorted[Math.floor(sorted.length / 2)]}, all ${timings.join(" ")}` : "no timings";
  return [`${results.length - failed.length} passed, ${failed.length} failed. ${timing}`, ...results.map(line)].join("\n");
}
function save(now) {
  writeFileSync(join(out, "results.txt"), `${report()}\n${now ? `running: ${now}\n` : ""}`);
  writeFileSync(join(out, "results.json"), JSON.stringify({ results, timings }, null, 2));
  writeFileSync(join(out, "app.log"), appLog.slice(-400_000));
}

// A runner that dies takes its logs with it, so in CI the text results are also pushed
// to the ci-results-live branch as they happen.
const liveToken = process.env.E2E_PUBLISH_TOKEN;
async function publish(now) {
  save(now);
  if (!liveToken || !args.app) return;
  const dir = join(out, "..", "live");
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  for (const file of ["results.txt", "app.log"]) copyFileSync(join(out, file), join(dir, file));
  const remote = `https://x-access-token:${liveToken}@github.com/${process.env.GITHUB_REPOSITORY}.git`;
  const git = (...a) =>
    new Promise((done) => execFile("git", ["-C", dir, "-c", "user.name=ci", "-c", "user.email=ci@users.noreply.github.com", ...a], { timeout: 20_000 }, done));
  await git("init", "-q", "-b", "live");
  await git("add", "-A");
  await git("commit", "-qm", `run ${process.env.GITHUB_RUN_ID} ${process.env.GITHUB_SHA?.slice(0, 7)}: ${now ?? "done"}`);
  await git("push", "-qf", remote, "live:ci-results-live");
}

let current = "";
async function test(name, body, { lostKeysExpected = false, limit = 60 } = {}) {
  const started = Date.now();
  const logged = appLog.length;
  current = name;
  await publish(name);
  const context = { dead: false };
  let timer;
  let result;
  try {
    const detail = await Promise.race([
      running.run(context, async () => {
        const value = await body();
        await sleep(100);
        return value;
      }),
      new Promise((_, reject) => {
        timer = setTimeout(() => {
          context.dead = true;
          reject(new Error(`no result after ${limit} s`));
        }, limit * 1000);
      }),
    ]);
    check(lostKeysExpected || !LOST_KEY.test(appLog.slice(logged)), 'the app log says "a key-up was missed"');
    result = { name, status: "pass", detail: detail || "" };
  } catch (error) {
    result = { name, status: "fail", detail: String(error.message || error) };
  }
  clearTimeout(timer);
  result.ms = Date.now() - started;
  results.push(result);
  // The helper may be stuck inside a call to a window that no longer answers.
  if (context.dead) {
    helper.kill();
    startHelper();
  }
  await releaseKeys();
  if (result.status === "fail") {
    await win("screenshot", { path: join(out, `fail-${name.replace(/\W+/g, "-")}.png`) }, 10_000).catch(() => {});
  }
  console.log(line(result));
  console.log(`::${result.status === "pass" ? "notice" : "error"} title=e2e check::${escape(`${line(result)}, ${Math.round(freemem() / 1e6)} MB free`)}`);
  await publish();
}

const words = (s) => s.toLowerCase().replace(/[^a-z0-9 ]+/g, " ").split(/\s+/).filter(Boolean);
// Word edit distance as a share of the expected length.
function errorRate(expected, actual) {
  const a = words(expected);
  const b = words(actual);
  let row = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) {
      next[j] = Math.min(row[j] + 1, next[j - 1] + 1, row[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
    }
    row = next;
  }
  return row[b.length] / a.length;
}
const onceOnly = (expected, actual) => {
  check(errorRate(expected, actual) <= 0.34, `expected about "${expected}" exactly once, got "${actual}"`);
};

async function waitFor(what, read, ok, timeout = 30_000) {
  const end = Date.now() + timeout;
  let value;
  while (Date.now() < end) {
    value = await read();
    if (ok(value)) return value;
    await sleep(100);
  }
  throw new Error(`timed out waiting for ${what}; last value: ${JSON.stringify(value)}`);
}

// --- harness self check -----------------------------------------------------
async function selfCheck() {
  await test("harness: type into a field", async () => {
    await win("focus", { target: "plain" });
    await win("type", { text: "hello from the driver" });
    await waitFor("typed text", () => win("get", { target: "plain" }), (t) => t === "hello from the driver", 5000);
  });
  await test("harness: paste with Ctrl+V", async () => {
    await win("set", { target: "multiline", text: "" });
    await win("focus", { target: "multiline" });
    await win("setClipboard", { text: "pasted text" });
    await win("down", { keys: ["Ctrl", "V"] });
    await win("up", { keys: ["V", "Ctrl"] });
    await waitFor("pasted text", () => win("get", { target: "multiline" }), (t) => t === "pasted text", 5000);
  });
  await test("harness: password and read-only fields", async () => {
    await win("focus", { target: "password" });
    await win("type", { text: "secret" });
    await sleep(300);
    check((await win("get", { target: "password" })) === "secret", "password field did not take keys");
    await win("focus", { target: "readonly" });
    await win("type", { text: "x" });
    await sleep(300);
    check((await win("get", { target: "readonly" })) === "This cannot be edited.", "read-only field changed");
  });
  await test("harness: Notepad", async () => {
    await win("openNotepad");
    await win("focus", { target: "notepad" });
    await win("type", { text: "notepad works" });
    await waitFor("Notepad text", () => win("get", { target: "notepad" }), (t) => t === "notepad works", 5000);
  });
  await test("harness: Ctrl+Meta without an app leaves focus alone", async () => {
    await win("focus", { target: "plain" });
    await win("down", { keys: HOLD });
    await sleep(800);
    await win("up", { keys: [...HOLD].reverse() });
    await sleep(800);
    const front = await win("foreground");
    check(front.title === "Uttered test fields", `foreground is now ${JSON.stringify(front)}`);
  });
  await test("harness: speech synthesis", async () => {
    const seconds = await win("speak", { path: join(out, "voice-check.wav"), text: "The quick brown fox." });
    check(seconds > 0.5, `only ${seconds} s of audio`);
    return `${seconds.toFixed(1)} s`;
  });
  await test("harness: screenshot", () => win("screenshot", { path: join(out, "harness.png") }));
}

// --- the app ----------------------------------------------------------------
const PHRASE_A = "The meeting starts at noon on Friday.";
const PHRASE_B = "Please bring the green folder with you.";
// The two sides of a meeting.
const MEETING_YOU = "We agreed to paint the front office on Tuesday morning.";
const MEETING_THEM = "The supplier will send twelve new chairs early next week.";
// With E2E_WRITER the summary model is downloaded too, 5 GB, and a longer meeting is written up.
// It needs uttered-writer.exe beside the app.
const WRITER = Boolean(process.env.E2E_WRITER);
const LONG_YOU =
  "Let us talk about the office move. We decided to paint the front office on Tuesday morning. " +
  "I will call the painters today and confirm the time with them. We also agreed to keep the old carpet until next year. " +
  "Has anyone checked whether the new desks will fit through the side door?";
const LONG_THEM =
  "That works for us. The supplier will send twelve new chairs early next week. " +
  "Sarah will check the delivery when it arrives and tell you on Friday. " +
  "We decided not to buy new lamps this year because of the budget.";

async function appTests() {
  const { chromium } = await import("playwright");
  const wav = { a: join(out, "a.wav"), b: join(out, "b.wav"), live: join(out, "fake.wav") };
  const seconds = { a: await win("speak", { path: wav.a, text: PHRASE_A }), b: await win("speak", { path: wav.b, text: PHRASE_B }) };
  const use = (which) => copyFileSync(wav[which], wav.live);
  use("a");
  const sides = join(out, "meeting");
  mkdirSync(sides, { recursive: true });
  const meetingSeconds = Math.max(
    await win("speak", { path: join(sides, "you.wav"), text: MEETING_YOU }),
    await win("speak", { path: join(sides, "them.wav"), text: MEETING_THEM }),
  );

  const env = {
    ...process.env,
    UTTERED_FAKE_AUDIO: wav.live,
    UTTERED_FAKE_MEETING: sides,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
    RUST_BACKTRACE: "1",
  };
  delete env.E2E_PUBLISH_TOKEN;
  let app;
  let browser;
  let main;
  let bar;
  const pages = () => browser.contexts().flatMap((c) => c.pages());
  const invoke = async (command, payload) => {
    alive();
    return main.evaluate(([c, p]) => window.__TAURI_INTERNALS__.invoke(c, p), [command, payload]);
  };
  stopApp = () => app?.kill();

  async function launch() {
    app = spawn(resolve(args.app), [], { env, stdio: ["ignore", "pipe", "pipe"] });
    app.stdout.on("data", (d) => (appLog += d));
    app.stderr.on("data", (d) => (appLog += d));
    browser = await waitFor(
      "the debugging port",
      () => chromium.connectOverCDP(`http://127.0.0.1:${PORT}`).catch(() => null),
      Boolean,
      60_000,
    );
    main = await waitFor("the main window", async () => pages().find((p) => !p.url().includes("bar")), Boolean);
    bar = await waitFor("the bar page", async () => pages().find((p) => p.url().includes("bar")), Boolean);
    await waitFor("app_info", () => invoke("app_info").catch(() => null), Boolean);
  }
  async function quit() {
    await browser?.close().catch(() => {});
    if (app && app.exitCode === null) {
      const gone = new Promise((done) => app.once("exit", done));
      app.kill();
      await Promise.race([gone, new Promise((done) => setTimeout(done, 10_000))]);
    }
    await sleep(2000);
  }
  const appWindows = () => win("windows", { pid: app.pid });
  const barWindow = async () => (await appWindows()).find((w) => w.title === "Uttered bar");

  // What a person would see of the bar right now.
  async function barShows(state) {
    const w = await barWindow();
    check(w, `${state}: the app has no bar window`);
    check(w.visible, `${state}: the bar window is not visible`);
    check(w.x >= 0 && w.y >= 0 && w.x + w.w <= w.screenWidth, `${state}: the bar is off screen ${JSON.stringify(w)}`);
    check(w.y + w.h <= w.workBottom, `${state}: the bar reaches under the taskbar ${JSON.stringify(w)}`);
    check(!w.focused, `${state}: the bar has the focus`);
    check(w.noActivate, `${state}: the bar can be activated`);
    const dark = await win("paint", { x: w.x, y: w.y, w: w.w, h: w.h, path: join(out, `bar-${state}.png`) });
    check(dark >= 2000, `${state}: the bar is not painted, ${dark} pill pixels in ${w.w}x${w.h}`);
    return `${state} ${w.w}x${w.h}, ${dark} pill pixels`;
  }
  async function barRests() {
    const w = await waitFor(
      "the bar to rest",
      barWindow,
      (b) => !b || !b.visible || b.h <= 60 * (b.screenHeight > 1500 ? 2 : 1),
      15_000,
    );
    return w?.visible ? `resting ${w.w}x${w.h}` : "gone";
  }
  async function clickBar(selector) {
    const target = bar.locator(selector).first();
    await target.waitFor({ state: "visible", timeout: 5000 });
    await sleep(600); // the pill is still growing
    const box = await target.boundingBox();
    const ratio = await bar.evaluate(() => window.devicePixelRatio);
    const w = await barWindow();
    check(box && w, `cannot find ${selector} on screen`);
    await win("click", { x: w.x + (box.x + box.width / 2) * ratio, y: w.y + (box.y + box.height / 2) * ratio });
  }
  const chord = async (keys, ms = 60) => {
    await win("down", { keys });
    await sleep(ms);
    await win("up", { keys: [...keys].reverse() });
  };
  const session = () => invoke("get_session");

  try {
    await test("app: starts and answers commands", async () => {
      await launch();
      const info = await invoke("app_info");
      return `${info.version} on ${info.platform}, data in ${info.dataDir}`;
    }, { limit: 90 });
    if (!main) return;

    await test("app: speech model installed", async () => {
      let models = await invoke("list_models");
      const model = models.find((m) => m.active) ?? models.find((m) => m.recommended) ?? models[0];
      check(model, "no models listed");
      const started = Date.now();
      if (model.state !== "ready") {
        await invoke("download_model", { id: model.id });
        models = await waitFor(
          "model download",
          () => invoke("list_models"),
          (list) => ["ready", "broken"].includes(list.find((m) => m.id === model.id).state),
          20 * 60_000,
        );
        check(models.find((m) => m.id === model.id).state === "ready", "model is broken after download");
      }
      await invoke("activate_model", { id: model.id });
      await invoke("update_settings", { patch: { onboarded: true, checkForUpdates: false } });
      return `${model.id}, ${Math.round((Date.now() - started) / 1000)} s`;
    }, { limit: 300 });

    const idle = () => waitFor("idle", () => invoke("get_session"), (s) => ["idle", "notice", "copied", "cancelled"].includes(s.kind), 60_000);

    // Holds the shortcut for the length of the audio and returns when it was released.
    async function hold(which, during) {
      use(which);
      await win("down", { keys: HOLD });
      await sleep(Math.round(seconds[which] * 500));
      if (during) await during();
      await sleep(Math.round(seconds[which] * 500) + 300);
      const released = Date.now();
      await win("up", { keys: [...HOLD].reverse() });
      return released;
    }
    const settled = async (target) => {
      let last = null;
      let since = Date.now();
      return waitFor(
        `text in ${target}`,
        () => win("get", { target }),
        (t) => {
          if (t !== last) [last, since] = [t, Date.now()];
          return t !== "" && Date.now() - since > 2000;
        },
      );
    };
    const prepare = async (target, text = "") => {
      await idle().catch(() => {});
      await invoke("dismiss_notice").catch(() => {});
      await win("set", { target, text });
      await win("focus", { target });
      await sleep(300);
    };

    // Everything else here dictates into other programs. In its own window Uttered has to
    // hear the keys too: that is where people check, change and first try the shortcut.
    const heading = (text) => main.getByRole("heading", { name: text }).waitFor({ timeout: 15_000 });
    const setupAt = async (step) => {
      await invoke("update_settings", { patch: { onboarded: step === null } });
      await main.evaluate(([key, at]) => (at === null ? localStorage.removeItem(key) : localStorage.setItem(key, at)), [SETUP_STEP, step]);
      await main.reload();
      await waitFor("the page", () => invoke("app_info").catch(() => null), Boolean);
      await win("focusExact", { title: "Uttered" });
      await main.locator(".setup-head, nav").first().click({ position: { x: 5, y: 5 } }).catch(() => {});
      await sleep(1500);
      const front = await win("foreground");
      check(front.title === "Uttered", `Uttered is not in front: ${JSON.stringify(front)}`);
    };

    await test("setup: the shortcut check hears the keys", async () => {
      await setupAt("shortcut");
      await heading("Pick the keys to hold");
      await win("watchStart");
      await win("down", { keys: HOLD });
      await sleep(500);
      await win("up", { keys: [...HOLD].reverse() });
      await heading("That works").finally(() => win("screenshot", { path: join(out, "setup-shortcut.png") }));
      const seen = await win("watchStop");
      check(!seen.some((w) => /StartMenu|SearchHost/i.test(w.process)), "the Start menu opened");
    });

    // The page cancels what its own check starts. It once cancelled every dictation elsewhere too.
    await test("setup: dictation into another program works while the check is open", async () => {
      await prepare("plain");
      await hold("a");
      const text = await settled("plain");
      onceOnly(PHRASE_A, text);
      await win("focusExact", { title: "Uttered" });
      return `"${text}"`;
    });

    await test("setup: a new shortcut can be recorded", async () => {
      await main.getByRole("button", { name: /^Choose/ }).click();
      await sleep(500);
      await win("down", { keys: ["Ctrl", "Alt"] });
      await sleep(200);
      await win("up", { keys: ["Alt", "Ctrl"] });
      const changed = await waitFor("the new shortcut", () => invoke("get_settings"), (v) => v.shortcuts.hold !== "Ctrl+Meta", 8_000);
      await invoke("update_settings", { patch: { shortcuts: { hold: "Ctrl+Meta" } } });
      check(changed.shortcuts.hold === "Ctrl+Alt", `recorded ${changed.shortcuts.hold}`);
    });

    await test("setup: dictating into Uttered itself", async () => {
      await setupAt("try");
      const box = main.getByLabel("Try dictating here");
      await box.click();
      use("a");
      await win("down", { keys: HOLD });
      await sleep(Math.round(seconds.a * 1000) + 300);
      await win("up", { keys: [...HOLD].reverse() });
      await heading("Just like that").finally(() => win("screenshot", { path: join(out, "setup-try.png") }));
      const text = await box.inputValue();
      onceOnly(PHRASE_A, text);
      return JSON.stringify(text);
    });
    await setupAt(null).catch(() => {});

    await test("dictation into a text field, once, clipboard restored, focus kept", async () => {
      await prepare("plain");
      await win("setClipboard", { text: "clipboard sentinel" });
      await win("watchStart");
      const released = await hold("a", () => win("screenshot", { path: join(out, "bar-listening.png") }));
      const text = await settled("plain");
      const seen = await win("watchStop");
      onceOnly(PHRASE_A, text);
      const first = (await win("changes", { target: "plain" }))[0];
      timings.push(first - released);
      check((await win("getClipboard")) === "clipboard sentinel", `clipboard is "${await win("getClipboard")}"`);
      const taken = seen.filter((w) => /uttered|msedgewebview2/i.test(w.process));
      check(taken.length === 0, `the app took focus: ${JSON.stringify(taken)}`);
      const menu = seen.filter((w) => /StartMenu|SearchHost|SearchApp/i.test(w.process));
      check(menu.length === 0, "the Start menu opened");
      return `"${text}", ${first - released} ms from release`;
    });

    for (let i = 2; i <= 5; i++) {
      await test(`timing run ${i}`, async () => {
        await prepare("plain");
        const released = await hold("a");
        onceOnly(PHRASE_A, await settled("plain"));
        const ms = (await win("changes", { target: "plain" }))[0] - released;
        timings.push(ms);
        return `${ms} ms`;
      });
    }

    await test("dictation into Notepad", async () => {
      await win("openNotepad");
      await prepare("notepad");
      await hold("a");
      const text = await settled("notepad");
      onceOnly(PHRASE_A, text);
    });

    await test("password field stays untouched", async () => {
      await prepare("password");
      await win("watchStart");
      await hold("a");
      await sleep(6000);
      const seen = await win("watchStop");
      check((await win("get", { target: "password" })) === "", "text reached the password field");
      check(!seen.some((w) => /StartMenu|SearchHost/i.test(w.process)), "the Start menu opened");
      return JSON.stringify(await invoke("get_session"));
    });

    await test("read-only field stays untouched", async () => {
      await idle();
      await win("focus", { target: "readonly" });
      await hold("a");
      await sleep(6000);
      check((await win("get", { target: "readonly" })) === "This cannot be edited.", "read-only field changed");
    });

    await test("multi-line field keeps what was there", async () => {
      await prepare("multiline", "First line.\r\n");
      await hold("a");
      const text = await waitFor("new text", () => win("get", { target: "multiline" }), (t) => t.length > 13);
      check(text.startsWith("First line.\r\n"), `existing text changed: ${JSON.stringify(text)}`);
      onceOnly(PHRASE_A, text.slice(13));
    });

    await test("Escape cancels", async () => {
      await prepare("plain");
      use("a");
      await win("down", { keys: HOLD });
      await sleep(1500);
      await win("down", { keys: ["Escape"] });
      await win("up", { keys: ["Escape"] });
      await sleep(500);
      await win("up", { keys: [...HOLD].reverse() });
      await sleep(6000);
      check((await win("get", { target: "plain" })) === "", "text was inserted after Escape");
    });

    await test("double tap goes hands-free", async () => {
      await prepare("plain");
      use("a");
      for (let i = 0; i < 2; i++) {
        await win("down", { keys: HOLD });
        await sleep(80);
        await win("up", { keys: [...HOLD].reverse() });
        await sleep(100);
      }
      await sleep(700);
      const state = await invoke("get_session");
      check(state.kind === "listening" && state.mode === "handsFree", `state is ${JSON.stringify(state)}`);
      await win("screenshot", { path: join(out, "bar-handsfree.png") });
      await sleep(seconds.a * 1000);
      await win("down", { keys: HOLD });
      await sleep(60);
      await win("up", { keys: [...HOLD].reverse() });
      onceOnly(PHRASE_A, await settled("plain"));
    });

    await test("a second dictation started before the first text arrives", async () => {
      const first = "Yesterday we walked along the river and counted seven boats near the old stone bridge. After lunch the weather changed and we went home early.";
      const second = "Tomorrow morning I will send you the final report, together with the budget for next year and a short list of open questions.";
      const file = { first: join(out, "long-first.wav"), second: join(out, "long-second.wav") };
      const length = { first: await win("speak", { path: file.first, text: first }), second: await win("speak", { path: file.second, text: second }) };
      await prepare("multiline");
      const logged = appLog.length;
      copyFileSync(file.first, wav.live);
      await win("down", { keys: HOLD });
      await sleep(length.first * 1000 + 300);
      await win("up", { keys: [...HOLD].reverse() });
      await sleep(90); // the text is out about 180 ms after release
      copyFileSync(file.second, wav.live);
      const pressed = Date.now();
      await win("down", { keys: HOLD });
      await sleep(length.second * 1000 + 300);
      await win("up", { keys: [...HOLD].reverse() });
      const arrived = (await win("changes", { target: "multiline" }))[0];
      check(!arrived || arrived > pressed, `the first text arrived ${pressed - arrived} ms before the second press, so nothing overlapped`);
      const all = words(`${first} ${second}`);
      const missing = (text) => {
        const got = words(text);
        let at = 0;
        return all.filter((word) => {
          const found = got.indexOf(word, at);
          if (found >= 0) at = found + 1;
          return found < 0;
        });
      };
      let text = "";
      await waitFor("every word of both", async () => (text = await win("get", { target: "multiline" })), (t) => missing(t).length === 0, 40_000).catch(() => {});
      check(missing(text).length === 0, `missing or out of order: ${missing(text).join(" ")}. Got "${text}"`);
      onceOnly(`${first} ${second}`, text);
      const heard = [...appLog.slice(logged).matchAll(/transcribed (\d+) ms of sound/g)].map((m) => Number(m[1]));
      check(heard.length === 2, `expected two transcriptions, the log shows ${heard.length}`);
      check(heard[1] >= length.second * 1000 - 100, `the second recording was cut short: ${heard[1]} of ${Math.round(length.second * 1000)} ms`);
      return `recorded ${heard.join(" and ")} ms`;
    }, { limit: 90 });

    // --- the bar --------------------------------------------------------------
    await win("backdrop", { on: true }).catch(() => {});

    await test("bar is seen while listening and transcribing, and rests after", async () => {
      await prepare("plain");
      copyFileSync(join(out, "long-first.wav"), wav.live);
      const down = Date.now();
      await win("down", { keys: HOLD });
      // Usually 20 ms. Once in 345 dictations the session thread stood still for 2.4 s, most
      // likely because the disk took that long to take a line of the log. Neither the log nor
      // the windows can hold it up any more; the app log says so when either is slow.
      await waitFor("listening within 2 s", session, (x) => x.kind === "listening", 2000);
      const took = Date.now() - down;
      await sleep(1500); // the pill grows
      const listening = await barShows("listening");
      await sleep(Math.max(0, 8500 - (Date.now() - down)));
      await win("up", { keys: [...HOLD].reverse() });
      const transcribing = await barShows("transcribing");
      await settled("plain");
      await sleep(2000);
      return `listening after ${took} ms; ${listening}; ${transcribing}; ${await barRests()}`;
    }, { limit: 90 });

    await test("hands-free: bar seen, Stop on the bar finishes, focus stays", async () => {
      await prepare("plain");
      use("a");
      await chord([...HOLD, "Space"]);
      await waitFor("hands-free", session, (x) => x.kind === "listening" && x.mode === "handsFree", 5000);
      await sleep(seconds.a * 1000 + 500);
      const shown = await barShows("handsfree");
      await win("watchStart");
      await clickBar('[aria-label="Finish and write it"]');
      const seen = await win("watchStop");
      onceOnly(PHRASE_A, await settled("plain"));
      const taken = seen.filter((w) => /uttered|msedgewebview2/i.test(w.process));
      check(taken.length === 0, `the bar took focus: ${JSON.stringify(taken)}`);
      return `${shown}; ${await barRests()}`;
    });

    await test("hands-free stops with its shortcut", async () => {
      await prepare("plain");
      use("a");
      await chord([...HOLD, "Space"]);
      await sleep(seconds.a * 1000 + 800);
      await chord([...HOLD, "Space"]);
      onceOnly(PHRASE_A, await settled("plain"));
    });
    await win("backdrop", { on: false }).catch(() => {});

    await test("paste last", async () => {
      await prepare("plain");
      await win("setClipboard", { text: "clipboard sentinel" });
      await chord(["Alt", "Shift", "V"]);
      onceOnly(PHRASE_A, await settled("plain"));
      check((await win("getClipboard")) === "clipboard sentinel", "paste last did not restore the clipboard");
    });

    await test("Undo after Escape brings the words back", async () => {
      await prepare("plain");
      use("a");
      await win("down", { keys: HOLD });
      await sleep(seconds.a * 1000 + 300);
      await chord(["Escape"]);
      await win("up", { keys: [...HOLD].reverse() });
      const state = await waitFor("cancelled", session, (x) => x.kind === "cancelled", 3000);
      check(state.canUndo, "cancelled without Undo");
      check((await win("get", { target: "plain" })) === "", "text was inserted after Escape");
      await clickBar('button.act:has-text("Undo")');
      onceOnly(PHRASE_A, await settled("plain"));
    });

    await test("clipboard holding an image survives", async () => {
      await prepare("plain");
      await win("setImage");
      await hold("a");
      onceOnly(PHRASE_A, await settled("plain"));
      await sleep(1500);
      check(await win("checkImage"), "the picture on the clipboard is gone or changed");
    });

    await test("Windows Terminal gets the words and no line break", async () => {
      const received = join(out, "terminal.txt");
      const reader = join(out, "terminal-reader.cjs");
      writeFileSync(received, "");
      // Records every byte typed or pasted into the terminal, so a stray Enter shows.
      // The runner's own agent lives in a Windows Terminal window too, so ours is found by
      // its title, and nothing like Ctrl+C is ever typed: in the agent's window that ends
      // the whole job without a trace.
      const pidFile = join(out, "terminal.pid");
      rmSync(pidFile, { force: true });
      writeFileSync(
        reader,
        `const fs = require("fs");
process.stdin.setRawMode(true);
process.stdin.on("data", (d) => fs.appendFileSync(process.argv[2], d));
fs.writeFileSync(process.argv[3], String(process.pid));
console.log("waiting for text");`,
      );
      await idle().catch(() => {});
      const title = "uttered-terminal";
      spawn("wt.exe", ["-w", "new", "--title", title, "--suppressApplicationTitle", process.execPath, reader, received, pidFile], { stdio: "ignore" }).on("error", () => {});
      try {
        await waitFor("the reader in the terminal", async () => existsSync(pidFile), Boolean, 20_000);
        await win("focusTitle", { prefix: title });
        await sleep(1500);
        await hold("a");
        await sleep(4000);
        const raw = readFileSync(received, "utf8").replace(/\x1b\[20[01]~/g, "");
        onceOnly(PHRASE_A, raw);
        check(!/[\r\n]/.test(raw), `a line break reached the terminal: ${JSON.stringify(raw)}`);
      } finally {
        if (existsSync(pidFile)) spawn("taskkill", ["/pid", readFileSync(pidFile, "utf8"), "/f"], { stdio: "ignore" });
      }
    });

    await test("Edge password box, right after Edge starts: nothing typed, stored, shown or sent", async () => {
      let requests = 0;
      const server = createServer((request, response) => {
        requests++;
        request.resume().on("end", () => {
          response.setHeader("content-type", "application/json");
          response.end(JSON.stringify({ choices: [{ message: { content: PHRASE_A } }] }));
        });
      });
      await new Promise((done) => server.listen(0, "127.0.0.1", done));
      const before = (await invoke("get_settings")).polish;
      try {
        const baseUrl = `http://127.0.0.1:${server.address().port}/v1`;
        // Two steps: the app switches polish off whenever the provider or address changes.
        await invoke("update_settings", { patch: { polish: { provider: "custom", baseUrl, model: "test" } } });
        const set = await invoke("update_settings", { patch: { polish: { enabled: true } } });
        check(set.polish.enabled, `polish did not switch on: ${JSON.stringify(set.polish)}`);
        // First prove that polish really calls this server, or silence below means nothing.
        await prepare("plain");
        await hold("a");
        await settled("plain");
        check(requests > 0, "polish never called the local server, so this check cannot tell anything");
        await idle();
        const sent = requests;
        const newest = async () => (await invoke("list_history", { query: "", before: null, limit: 1 })).entries[0]?.id;
        const stored = await newest();
        const page = join(out, "password.html");
        writeFileSync(page, `<!doctype html><title>pwbox 0</title><input type=password autofocus oninput="document.title='pwbox '+this.value.length">`);
        await win("setClipboard", { text: "clipboard sentinel" });
        const edge = [process.env["ProgramFiles(x86)"], process.env.ProgramFiles]
          .map((base) => join(base ?? "", "Microsoft", "Edge", "Application", "msedge.exe"))
          .find(existsSync);
        check(edge, "Edge is not installed");
        use("a");
        // Not under `out`: that is published, and a browser profile does not belong there.
        const profile = join(process.env.RUNNER_TEMP ?? tmpdir(), "uttered-e2e-edge");
        const browserProcess = spawn(edge, [`--user-data-dir=${profile}`, "--no-first-run", "--no-default-browser-check", `--app=${pathToFileURL(page)}`], { stdio: "ignore" });
        try {
          await win("focusTitle", { prefix: "pwbox" });
          await hold("a");
          await sleep(5000);
          const state = await session();
          await win("screenshot", { path: join(out, "edge-password.png") });
          check((await win("title", { prefix: "pwbox" })).startsWith("pwbox 0"), `text reached the password box: ${await win("title", { prefix: "pwbox" })}`);
          check(requests === sent, "something was sent to the polish server");
          check(!state.text && !state.entryId, `text was shown: ${JSON.stringify(state)}`);
          check((await newest()) === stored, "the session was written to history");
          check((await win("getClipboard")) === "clipboard sentinel", `clipboard is "${await win("getClipboard")}"`);
          return JSON.stringify(state);
        } finally {
          spawn("taskkill", ["/pid", String(browserProcess.pid), "/t", "/f"], { stdio: "ignore" });
        }
      } finally {
        server.close();
        await invoke("update_settings", { patch: { polish: { provider: before.provider, baseUrl: before.baseUrl, model: before.model } } });
        await invoke("update_settings", { patch: { polish: { enabled: before.enabled } } });
      }
    }, { limit: 90 });

    await test('classic console running python: a dictated "new line" runs nothing', async () => {
      const lines = join(out, "console.txt");
      const reader = join(out, "console-reader.py");
      writeFileSync(lines, "");
      writeFileSync(
        reader,
        `import ctypes, sys
ctypes.windll.kernel32.SetConsoleTitleW("uttered-console")
while True:
    line = input("> ")
    with open(sys.argv[1], "a", encoding="utf-8") as out:
        out.write("[" + line + "]\\n")
`,
      );
      const spoken = join(out, "newline.wav");
      const length = await win("speak", { path: spoken, text: "First the apples, new line, then the oranges." });
      await idle().catch(() => {});
      // Started the way a double click would, so it gets a window of its own.
      const consolePid = await win("launch", { file: "conhost.exe", arguments: `python.exe "${reader}" "${lines}"` });
      try {
        await win("focusTitle", { prefix: "uttered-console" });
        await sleep(1500);
        // It has to be the classic console, or this checks Windows Terminal a second time.
        const front = await win("foreground");
        check(front.className === "ConsoleWindowClass", `not a classic console: ${JSON.stringify(front)}`);
        copyFileSync(spoken, wav.live);
        await win("down", { keys: HOLD });
        await sleep(length * 1000 + 300);
        await win("up", { keys: [...HOLD].reverse() });
        await sleep(5000);
        const ran = readFileSync(lines, "utf8");
        check(ran === "", `a line ran by itself: ${JSON.stringify(ran)}`);
        // Now press Enter ourselves, to see that the words did arrive.
        await win("focusTitle", { prefix: "uttered-console" });
        await chord(["Enter"]);
        const got = await waitFor("the line", async () => readFileSync(lines, "utf8"), (t) => t !== "", 5000);
        check(/apples/i.test(got) && /oranges/i.test(got), `the words did not arrive: ${JSON.stringify(got)}`);
        return got.trim();
      } finally {
        spawn("taskkill", ["/pid", String(consolePid), "/t", "/f"], { stdio: "ignore" });
      }
    });

    await test(
      "a meeting is recorded and written down, and dictation still works during it",
      async () => {
        await idle().catch(() => {});
        const id = await invoke("start_meeting", { noteId: null });
        const state = await invoke("get_meeting_state");
        check(state.kind === "recording", `after Start the meeting is ${state.kind}`);
        await sleep(meetingSeconds * 1000 + 2000);
        await prepare("plain");
        await hold("a");
        onceOnly(PHRASE_A, await settled("plain"));
        await sleep(1500);
        await invoke("stop_meeting");
        const meeting = await waitFor(
          "the meeting to be written down",
          () => invoke("get_meeting", { noteId: id }),
          (m) => m && ["ready", "failed"].includes(m.status),
          60_000,
        );
        check(meeting.status === "ready", `the meeting is ${meeting.status}: ${meeting.error}`);
        const lines = await invoke("get_meeting_lines", { noteId: id, after: 0 });
        const said = (side) => lines.filter((l) => l.side === side && !l.echo).map((l) => l.text).join(" ");
        for (const [side, expected] of [["you", MEETING_YOU], ["them", MEETING_THEM]]) {
          const rate = errorRate(expected, said(side));
          check(rate <= 0.3, `"${side}" heard as ${JSON.stringify(said(side))}`);
        }
        check(lines.some((l) => l.side === "mark" && l.text === "dictated"), "the dictation is not marked in the transcript");
        const { dataDir } = await invoke("app_info");
        const folder = join(dataDir, "meetings", id);
        const left = existsSync(folder) ? readdirSync(folder).filter((f) => f.endsWith(".wav")) : [];
        check(!meeting.hasAudio && left.length === 0, `the sound is still there: ${left.join(", ")}`);
        await invoke("copy_meeting", { noteId: id, what: "transcript" });
        const copied = await win("getClipboard");
        check(/chairs/i.test(copied) && /office/i.test(copied), `copied: ${JSON.stringify(copied.slice(0, 200))}`);
        await main.reload();
        await waitFor("the page", () => invoke("app_info").catch(() => null), Boolean);
        await main.evaluate(() => (location.hash = "#/notes"));
        await sleep(1500);
        await main.screenshot({ path: join(out, "meeting.png") });
        return `${Math.round(meeting.durationMs / 1000)} s, ${lines.length} lines`;
      },
      { limit: 120 },
    );

    async function writerTest() {
      const processes = async () => (await promisify(execFile)("tasklist", ["/FI", "IMAGENAME eq uttered-writer.exe"])).stdout;
      await test(
        "the summary model downloads and writes up a meeting, and dictation still works meanwhile",
        async () => {
          await idle().catch(() => {});
          const [model] = await invoke("list_writers");
          check(model, "this computer is offered no summary model");
          const downloading = Date.now();
          await invoke("download_writer", { id: model.id });
          const [got] = await waitFor(
            "the summary model",
            () => invoke("list_writers"),
            ([w]) => ["ready", "broken"].includes(w.state),
            15 * 60_000,
          );
          check(got.state === "ready", "the model is broken after download");
          const downloaded = Math.round((Date.now() - downloading) / 1000);

          const seconds_ = Math.max(
            await win("speak", { path: join(sides, "you.wav"), text: LONG_YOU }),
            await win("speak", { path: join(sides, "them.wav"), text: LONG_THEM }),
          );
          const noteId = await invoke("start_meeting", { noteId: null });
          await sleep(seconds_ * 1000 + 3000);
          await invoke("stop_meeting");
          const meeting = () => invoke("get_meeting", { noteId });
          const began = await waitFor("the writing to begin", meeting, (m) => ["writing", "ready", "failed"].includes(m.status), 120_000);
          const writing = Date.now();
          check(began.status === "writing", `the meeting went straight to ${began.status}: ${began.error}`);
          await sleep(20_000);
          check((await processes()).includes("uttered-writer"), "no writer is running while it writes");
          await prepare("plain");
          const released = await hold("a");
          onceOnly(PHRASE_A, await settled("plain"));
          const typed = Date.now() - released - 2000; // settled() waits that long to be sure
          const done = await waitFor("the summary", meeting, (m) => ["ready", "failed"].includes(m.status), 12 * 60_000);
          check(done.status === "ready", `writing ${done.status}: ${done.error}`);
          const wrote = Math.round((Date.now() - writing) / 1000);
          const notes = done.written;
          const points = notes ? [...notes.summary, ...[...notes.decisions, ...notes.actions, ...notes.questions].map((i) => i.text)] : [];
          writeFileSync(join(out, "meeting-summary.json"), JSON.stringify(notes, null, 2));
          check(points.length > 0, "the summary is empty");
          await main.reload();
          await waitFor("the page", () => invoke("app_info").catch(() => null), Boolean);
          await main.evaluate(() => (location.hash = "#/notes"));
          await sleep(1500);
          // The newest note is open already.
          await main.getByRole("tab", { name: "Summary" }).or(main.getByRole("button", { name: "Summary" })).first().click().catch(() => {});
          await sleep(1000);
          await main.screenshot({ path: join(out, "meeting-summary.png") });

          // Writing again and stopping it: the program goes, the summary that was there stays.
          await invoke("write_meeting", { noteId });
          await waitFor("writing again", meeting, (m) => m.status === "writing", 60_000);
          await sleep(10_000);
          await invoke("cancel_writing", { noteId });
          const after = await waitFor("the writing to stop", meeting, (m) => m.status === "ready", 60_000);
          check(JSON.stringify(after.written) === JSON.stringify(notes), "the earlier summary is gone or changed");
          await waitFor("the writer to end", processes, (list) => !list.includes("uttered-writer"), 30_000);
          return `download ${downloaded} s, written in ${wrote} s (${points.length} points), dictation meanwhile typed within ${typed} ms of release`;
        },
        { limit: 35 * 60 },
      );
    }
    if (WRITER) await writerTest();

    await test("a second launch only opens the window", async () => {
      const own = async () => (await appWindows()).find((w) => w.title === "Uttered");
      const window = await own();
      check(window, "no main window");
      await win("close", { hwnd: window.hwnd });
      await waitFor("the window to hide", own, (w) => w && !w.visible, 10_000);
      const before = (await invoke("list_history", { query: "", before: null, limit: 500 })).entries.length;
      const second = spawn(resolve(args.app), [], { env, stdio: "ignore" });
      const code = await Promise.race([new Promise((done) => second.once("exit", done)), sleep(15_000).then(() => "running")]);
      if (code === "running") second.kill();
      check(code !== "running", "the second copy kept running");
      await waitFor("the window to show", own, (w) => w?.visible, 10_000);
      check((await session()).kind === "idle", "the second launch started a session");
      const after = (await invoke("list_history", { query: "", before: null, limit: 500 })).entries.length;
      check(after === before, "history changed");
    });

    await test(
      "killed mid-dictation, the recording is in history after a restart",
      async () => {
        await idle().catch(() => {});
        await invoke("update_settings", { patch: { history: { keep: "forever", keepAudio: true } } });
        await win("focus", { target: "plain" });
        use("a");
        await win("down", { keys: HOLD });
        await sleep(seconds.a * 1000 + 1000);
        const killedAt = Date.now();
        await quit();
        await win("up", { keys: [...HOLD].reverse() });
        await launch();
        const list = await waitFor(
          "the recovered entry",
          () => invoke("list_history", { query: "", before: null, limit: 5 }),
          (l) => l.entries.some((e) => e.status === "failed" && e.createdAt > killedAt - 30_000),
          30_000,
        );
        const entry = list.entries.find((e) => e.status === "failed" && e.createdAt > killedAt - 30_000);
        check(entry.hasAudio, "the entry has no audio");
        const retried = await invoke("retry_history", { id: entry.id });
        onceOnly(PHRASE_A, retried.text);
        return `${entry.durationMs} ms kept`;
      },
      { lostKeysExpected: true, limit: 90 },
    );

    await test("screenshots of every page, light and dark", async () => {
      // Loaded again so that the page starts from the settings as they are now.
      await main.reload();
      const names = ["home", "insights", "dictionary", "snippets", "styles", "notes", "settings"];
      for (const theme of ["light", "dark"]) {
        await invoke("update_settings", { patch: { theme } });
        await main.waitForFunction((t) => document.documentElement.dataset.theme === t, theme, { timeout: 5000 });
        for (const name of names) {
          await main.evaluate((n) => (location.hash = `#/${n}`), name);
          await main.locator(`nav a[aria-current="page"][href="#/${name}"]`).waitFor({ state: "attached", timeout: 5000 });
          await sleep(700);
          await main.screenshot({ path: join(out, `page-${theme}-${name}.png`) });
        }
      }
      await invoke("update_settings", { patch: { theme: "system" } });
      return `${names.length} pages in two themes`;
    }, { limit: 90 });
  } finally {
    await Promise.race([quit().catch(() => {}), new Promise((done) => setTimeout(done, 20_000))]);
  }
}

// --- the installed copy -----------------------------------------------------
// The program people get has no fake microphone and no debugging port, so these checks
// use only what a person has: the keyboard, the windows and the log file. The runner has
// no speech model and usually no microphone, so a press must end in a message.
async function installedTests() {
  const data = join(process.env.LOCALAPPDATA, "app.uttered.desktop");
  mkdirSync(data, { recursive: true });
  writeFileSync(join(data, "settings.json"), JSON.stringify({ onboarded: true, checkForUpdates: false }));
  const log = () => (existsSync(join(data, "uttered.log")) ? readFileSync(join(data, "uttered.log"), "utf8") : "");
  const app = spawn(resolve(args.app), [], { stdio: "ignore" });
  stopApp = () => app.kill();
  const appWindows = () => win("windows", { pid: app.pid });
  const own = async () => (await appWindows()).find((w) => w.title === "Uttered");
  const bar = async () => (await appWindows()).find((w) => w.title === "Uttered bar");
  async function barPainted(name, atLeast) {
    const w = await waitFor("the bar window", bar, (b) => b?.visible, 10_000);
    check(w.x >= 0 && w.x + w.w <= w.screenWidth && w.y + w.h <= w.workBottom, `bar off screen or under the taskbar: ${JSON.stringify(w)}`);
    check(!w.focused && w.noActivate, `the bar has or can take the focus: ${JSON.stringify(w)}`);
    const dark = await win("paint", { x: w.x, y: w.y, w: w.w, h: w.h, path: join(out, `bar-${name}.png`) });
    check(dark >= atLeast, `the bar is not painted: ${dark} pill pixels in ${w.w}x${w.h}`);
    return `${w.w}x${w.h}, ${dark} pill pixels`;
  }
  try {
    await test("installed: starts and shows its window", async () => {
      await waitFor("the main window", own, (w) => w?.visible, 60_000);
      check(app.exitCode === null, `the app exited with ${app.exitCode}`);
    }, { limit: 90 });
    await win("backdrop", { on: true }).catch(() => {});
    await test("installed: the bar rests where it can be seen", async () => {
      await win("focus", { target: "plain" });
      await sleep(2000);
      return barPainted("resting", 100);
    });
    await test("installed: the shortcut answers, and nothing else is touched", async () => {
      await win("set", { target: "plain", text: "" });
      await win("focus", { target: "plain" });
      await win("setClipboard", { text: "clipboard sentinel" });
      const logged = log().length;
      await win("watchStart");
      await win("down", { keys: HOLD });
      await sleep(1500);
      await win("up", { keys: [...HOLD].reverse() });
      await sleep(1000);
      const shown = await barPainted("message", 2000);
      const seen = await win("watchStop");
      check((await win("get", { target: "plain" })) === "", "something was typed");
      check((await win("getClipboard")) === "clipboard sentinel", "the clipboard changed");
      check(!seen.some((w) => /uttered|msedgewebview2|StartMenu|SearchHost/i.test(w.process)), `focus moved: ${JSON.stringify(seen)}`);
      appLog = log();
      return `${shown}; log: ${log().slice(logged).trim().split("\n").slice(0, 4).join(" | ")}`;
    });
    await win("backdrop", { on: false }).catch(() => {});
    await test("installed: a second launch only opens the window", async () => {
      await win("close", { hwnd: (await own()).hwnd });
      await waitFor("the window to hide", own, (w) => w && !w.visible, 10_000);
      const second = spawn(resolve(args.app), [], { stdio: "ignore" });
      const code = await Promise.race([new Promise((done) => second.once("exit", done)), sleep(15_000).then(() => "running")]);
      if (code === "running") second.kill();
      check(code !== "running", "the second copy kept running");
      await waitFor("the window to show", own, (w) => w?.visible, 10_000);
    });
    await test("installed: still running, nothing crashed", async () => {
      appLog = log();
      check(app.exitCode === null, `the app exited with ${app.exitCode}`);
      check(!/panicked/.test(appLog), "the log shows a crash");
    });
  } finally {
    app.kill();
  }
}

// Whatever happens, the driver ends and says what it was doing.
const DRIVER_MINUTES = WRITER ? 45 : 12;
let stopApp = () => {};
const watchdog = setTimeout(async () => {
  results.push({ name: "driver", status: "fail", detail: `still running after ${DRIVER_MINUTES} min, in "${current}"`, ms: 0 });
  console.log(`::error title=end to end::${escape(report())}`);
  setTimeout(() => process.exit(1), 30_000);
  await releaseKeys();
  stopApp();
  await publish().catch(() => {});
  process.exit(1);
}, DRIVER_MINUTES * 60_000);

try {
  if (args.installed !== undefined) await installedTests();
  else if (args.app) await appTests();
  else await selfCheck();
} catch (error) {
  results.push({ name: "driver", status: "fail", detail: String(error.stack || error), ms: 0 });
}
clearTimeout(watchdog);
await releaseKeys();
helper.stdin.end();

const failed = results.filter((r) => r.status === "fail");
await publish();
console.log(`::${failed.length ? "error" : "notice"} title=end to end::${escape(report())}`);
if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `\`\`\`\n${report()}\n\`\`\`\n`);
process.exit(failed.length ? 1 : 0);
