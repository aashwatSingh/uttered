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
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { appendFileSync, copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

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
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

// --- helper process ---------------------------------------------------------
const helper = spawn(resolve(args.helper), [], { stdio: ["pipe", "pipe", "inherit"] });
const waiting = new Map();
let nextId = 0;
createInterface({ input: helper.stdout }).on("line", (line) => {
  const reply = JSON.parse(line);
  const pending = waiting.get(reply.id);
  if (!pending) return;
  waiting.delete(reply.id);
  reply.ok ? pending.resolve(reply.value) : pending.reject(new Error(reply.error));
});
helper.on("exit", (code) => {
  for (const p of waiting.values()) p.reject(new Error(`helper exited with ${code}`));
});
function win(cmd, extra = {}) {
  const id = ++nextId;
  return new Promise((resolveReply, reject) => {
    const timer = setTimeout(() => reject(new Error(`helper did not answer ${cmd}`)), 60_000);
    waiting.set(id, {
      resolve: (v) => (clearTimeout(timer), resolveReply(v)),
      reject: (e) => (clearTimeout(timer), reject(e)),
    });
    helper.stdin.write(`${JSON.stringify({ id, cmd, ...extra })}\n`);
  });
}

// --- results ----------------------------------------------------------------
const results = [];
const timings = [];
function check(condition, message) {
  if (!condition) throw new Error(message);
}
async function test(name, body) {
  const started = Date.now();
  try {
    const detail = await body();
    results.push({ name, status: "pass", detail: detail || "", ms: Date.now() - started });
  } catch (error) {
    results.push({ name, status: "fail", detail: String(error.message || error), ms: Date.now() - started });
    await win("screenshot", { path: join(out, `fail-${name.replace(/\W+/g, "-")}.png`) }).catch(() => {});
    await win("up", { keys: ["Space", "Meta", "Alt", "Ctrl", "Shift"] }).catch(() => {});
  }
  console.log(`${results.at(-1).status.toUpperCase()} ${name} ${results.at(-1).detail}`);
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

async function appTests() {
  const { chromium } = await import("playwright");
  const wav = { a: join(out, "a.wav"), b: join(out, "b.wav"), live: join(out, "fake.wav") };
  const seconds = { a: await win("speak", { path: wav.a, text: PHRASE_A }), b: await win("speak", { path: wav.b, text: PHRASE_B }) };
  const use = (which) => copyFileSync(wav[which], wav.live);
  use("a");

  const app = spawn(resolve(args.app), [], {
    env: {
      ...process.env,
      UTTERED_FAKE_AUDIO: wav.live,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
      RUST_BACKTRACE: "1",
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let appLog = "";
  app.stdout.on("data", (d) => (appLog += d));
  app.stderr.on("data", (d) => (appLog += d));

  let browser;
  let main;
  const pages = () => browser.contexts().flatMap((c) => c.pages());
  const invoke = (command, payload) =>
    main.evaluate(([c, p]) => window.__TAURI_INTERNALS__.invoke(c, p), [command, payload]);

  try {
    await test("app: starts and answers commands", async () => {
      browser = await waitFor(
        "the debugging port",
        () => chromium.connectOverCDP(`http://127.0.0.1:${PORT}`).catch(() => null),
        Boolean,
        60_000,
      );
      main = await waitFor("the main window", async () => pages().find((p) => !p.url().includes("bar")), Boolean);
      const info = await waitFor("app_info", () => invoke("app_info").catch(() => null), Boolean);
      return `${info.version} on ${info.platform}, data in ${info.dataDir}`;
    });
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
    });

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

    await test("two dictations in a row arrive in order", async () => {
      await prepare("multiline");
      await hold("a");
      await sleep(100);
      await hold("b");
      const text = await waitFor(
        "both phrases",
        () => win("get", { target: "multiline" }),
        (t) => /noon|friday/i.test(t) && /folder/i.test(t),
        60_000,
      );
      await sleep(2000);
      onceOnly(`${PHRASE_A} ${PHRASE_B}`, await win("get", { target: "multiline" }));
      check(text.search(/noon|friday/i) < text.search(/folder/i), `wrong order: ${text}`);
    });

    await test("screenshots of every page", async () => {
      await main.bringToFront();
      const nav = main.locator("nav a, nav button");
      const count = await nav.count();
      await main.screenshot({ path: join(out, "page-00.png") });
      const names = [];
      for (let i = 0; i < count; i++) {
        const item = nav.nth(i);
        const name = ((await item.innerText().catch(() => "")) || `item ${i}`).trim().split("\n")[0];
        await item.click({ timeout: 5000 });
        await sleep(500);
        const file = `page-${String(i + 1).padStart(2, "0")}-${name.toLowerCase().replace(/\W+/g, "-")}.png`;
        await main.screenshot({ path: join(out, file) });
        names.push(name);
      }
      return names.join(", ") || "no navigation found, first screen only";
    });
  } finally {
    await browser?.close().catch(() => {});
    app.kill();
    writeFileSync(join(out, "app.log"), appLog);
  }
}

try {
  if (args.app) await appTests();
  else await selfCheck();
} catch (error) {
  results.push({ name: "driver", status: "fail", detail: String(error.stack || error), ms: 0 });
}
helper.stdin.end();

const failed = results.filter((r) => r.status === "fail");
const sorted = [...timings].sort((a, b) => a - b);
const timing = sorted.length ? `release to text, ms: median ${sorted[Math.floor(sorted.length / 2)]}, all ${timings.join(" ")}` : "no timings";
const report = [
  `${results.length - failed.length} passed, ${failed.length} failed. ${timing}`,
  ...results.map((r) => `${r.status === "pass" ? "pass" : "FAIL"}  ${r.name}  ${r.detail}`),
].join("\n");
writeFileSync(join(out, "results.txt"), `${report}\n`);
writeFileSync(join(out, "results.json"), JSON.stringify({ results, timings }, null, 2));
const escape = (s) => s.replace(/%/g, "%25").replace(/\r/g, "%0D").replace(/\n/g, "%0A");
console.log(`::${failed.length ? "error" : "notice"} title=end to end::${escape(report)}`);
if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `\`\`\`\n${report}\n\`\`\`\n`);
process.exit(failed.length ? 1 : 0);
