import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { clean, DEFAULTS, EXAMPLES, listen, loadEngine, speechSupported, type Heard, type Options, type Tone } from "../web/engine";
import { instantiate } from "../web/engine/wasm";

const root = fileURLToPath(new URL("../..", import.meta.url));
const wasmFile = new URL("../web/engine/pkg/uttered_engine.wasm", import.meta.url);
/** No dictionary or snippets, as in the native example. */
const BARE: Partial<Options> = { dictionary: [], snippets: [] };

beforeAll(async () => {
  expect(() => clean("too early")).toThrow("not loaded");
  vi.stubGlobal("fetch", async () => ({ ok: false, status: 404 }));
  await expect(loadEngine()).rejects.toThrow("could not be loaded");
  vi.stubGlobal("fetch", async () => new Response(readFileSync(wasmFile)));
  await loadEngine();
  vi.unstubAllGlobals();
});

const native = (raw: string, flags: string[] = []) => {
  const out = execFileSync("cargo", ["run", "-q", "-p", "uttered-text", "--example", "clean", "--", "--all", "--edits", ...flags], {
    cwd: root,
    input: raw,
    encoding: "utf8",
  });
  const lines = out.replace(/\n$/, "").split("\n");
  const first = lines.findIndex((l) => /^ {4}\w+ @\d+: /.test(l));
  const cut = first < 0 ? lines.length : first;
  return {
    text: lines.slice(0, cut).join("\n"),
    edits: lines.slice(cut).map((l) => /^ {4}(\w+) @(\d+)/.exec(l)!.slice(1).join("@").toLowerCase()),
  };
};

const PARITY: [string, Tone?][] = [
  ["um so I think we should uh ship it on friday"],
  ["Um, so I think we should, uh, ship it on Friday."],
  ["um I I think we should, you know, ship it on friday"],
  ["let's meet at 2 actually 3"],
  ["Let's meet at 2:00, actually 3:00."],
  ["send it to Tom no wait send it to Anna"],
  ["let's have lunch on tuesday scratch that let's do thursday"],
  ["we need to number one fix the login number two update the docs number three email the team"],
  ["my goals are first ship the demo second write the docs third get some sleep"],
  ["shopping list bullet eggs bullet milk bullet bread"],
  ["the launch is on march third at nine thirty am and tickets are twenty five dollars"],
  ["The meeting is on March 3rd at 9:30 a.m. and it costs $25."],
  ["revenue grew twelve percent to three point five million dollars"],
  ["we sold one hundred and fifty tickets"],
  ["call me on the fifth of may at quarter past four"],
  ["hi priya comma new paragraph thanks for the notes period new paragraph best comma new line sam"],
  ["Hi Priya, new paragraph. The draft is ready."],
  ["the draft is ready exclamation mark can you check it question mark"],
  ["email me at sam dot lee at example dot com"],
  ["can you send me the file"],
  ["what time is it"],
  ["sounds good.", "casual"],
  ["Sounds good, see you Friday.", "veryCasual"],
  ["I'll be there in five minutes", "veryCasual"],
  ["thank you so much", "casual"],
  ["scratch that"],
  ["um uh"],
  ["she said open quote we are done close quote and left"],
  ["naïve café owners in Zürich love crème brûlée 😀"],
  ["uh こんにちは 世界 um"],
  ["مرحبا بالعالم"],
  ["İstanbul'da hava çok güzel"],
];

describe("the wasm engine", () => {
  it.each(PARITY)("matches the native engine: %s", (raw, tone = "formal") => {
    const flags = tone === "casual" ? ["--casual"] : tone === "veryCasual" ? ["--very-casual"] : [];
    const want = native(raw, flags);
    const got = clean(raw, { ...BARE, tone });
    expect(got.text).toBe(want.text);
    expect(got.edits.map((e) => `${e.kind}@${e.at}`.toLowerCase())).toEqual(want.edits);
  });

  it("produces the example outputs", () => {
    const got = Object.fromEntries(EXAMPLES.map((e) => [e.id, clean(e.said).text]));
    expect(got).toEqual({
      fillers: "So I think we should ship it on Friday.",
      backtrack: "Let's meet on Wednesday at 3.",
      list: "We need to:\n1. Fix the login\n2. Update the docs\n3. Email the team",
      numbers: "The launch is on March 3rd at 9:30 am and tickets are $25.",
      punctuation: "Hi Priya,\n\nThanks for the notes.\n\nBest,\nSam",
      snippet: "Siobhan can book a time at https://cal.example.com/sam",
    });
    expect(new Set(EXAMPLES.map((e) => e.app)).size).toBe(3);
  });

  it("keeps browser-formatted input sensible", () => {
    const c = (raw: string) => clean(raw).text;
    expect(c("Um, so I think we should, uh, ship it on Friday.")).toBe("So I think we should ship it on Friday.");
    expect(c("Let's meet on Tuesday at 2, actually Wednesday at 3.")).toBe("Let's meet on Wednesday at 3.");
    expect(c("We need to number 1 fix the login number 2 update the docs number 3 email the team")).toBe(
      "We need to:\n1. Fix the login\n2. Update the docs\n3. Email the team",
    );
    expect(c("The launch is on March 3rd at 9:30 a.m. and tickets are $25.")).toBe("The launch is on March 3rd at 9:30 a.m. and tickets are $25.");
  });

  it("honours each switch", () => {
    expect(clean("um hello there friend", { removeFillers: false }).text).toMatch(/^Um/);
    expect(clean("let's meet at 2 actually 3", { backtrack: false }).text).toContain("actually");
    expect(clean("we need number one eggs number two milk", { lists: false }).text).not.toContain("\n");
    expect(clean("it costs twenty five dollars", { numbers: false }).text).toContain("twenty five");
    expect(clean("we are done period", { spokenPunctuation: false }).text).toContain("period");
    expect(clean("my calendar link", { snippets: [] }).text).not.toContain("http");
    expect(clean("my calendar link").text).toBe(DEFAULTS.snippets[0]!.write);
  });

  it("reports edits as string indices into the raw text", () => {
    const raw = "😀 um hello";
    for (const e of clean(raw).edits) expect(raw.slice(e.at, e.at + e.from.length)).toBe(e.from);
  });

  it("handles empty, odd and very long input", () => {
    for (const raw of ["", "   ", "\n\n"]) expect(clean(raw)).toMatchObject({ text: "", edits: [] });
    expect(clean("hi \ud800 there").text).toContain("\ufffd");
    expect(clean('quote " backslash \\ nul \u0000 done').text).toContain("\\");
    const long = "um we should ship it on friday period ".repeat(3000);
    const r = clean(long);
    expect(r.text.match(/We should ship it on Friday\./g)).toHaveLength(3000);
    console.log(`${long.length} characters cleaned in ${r.ms.toFixed(0)} ms`);
    expect(r.ms).toBeLessThan(5000);
    expect(clean("x".repeat(200_000)).text.length).toBeGreaterThan(199_000);
  });

  it("starts a fresh instance after a trap", async () => {
    const wasm = await instantiate(readFileSync(wasmFile));
    // Stands in for a panic: the call into the instance fails the way a trap does.
    const set = vi.spyOn(Uint8Array.prototype, "set").mockImplementationOnce(() => {
      throw new WebAssembly.RuntimeError("unreachable");
    });
    expect(() => wasm.clean({ raw: "hello", options: {} })).toThrow("could not process");
    set.mockRestore();
    expect(wasm.clean({ raw: "um hello", options: {} }).text).toBe("Hello");
    // A request the module refuses is the same kind of error.
    expect(() => wasm.clean({ raw: 1 })).toThrow("could not process");
    expect(wasm.clean({ raw: "um hello", options: {} }).text).toBe("Hello");
  });
});

describe("listening", () => {
  class Fake {
    static all: Fake[] = [];
    static startThrows: Error | undefined;
    static get last() {
      return Fake.all[Fake.all.length - 1]!;
    }
    continuous = false;
    interimResults = false;
    lang = "";
    onstart: (() => void) | null = null;
    onresult: ((e: unknown) => void) | null = null;
    onerror: ((e: { error: string }) => void) | null = null;
    onend: (() => void) | null = null;
    stopped = 0;
    aborted = 0;
    constructor() {
      Fake.all.push(this);
    }
    start() {
      if (Fake.startThrows) throw Fake.startThrows;
    }
    stop() {
      this.stopped++;
    }
    abort() {
      this.aborted++;
    }
    say(...results: [string, boolean][]) {
      this.onresult?.({ results: results.map(([transcript, isFinal]) => ({ isFinal, 0: { transcript } })) });
    }
    end(error?: string) {
      if (error) this.onerror?.({ error });
      this.onend?.();
    }
  }

  let heard: Heard[];
  const on = (h: Heard) => heard.push(h);
  const results = () => heard.filter((h) => h.kind === "final" || h.kind === "error");
  let page: EventTarget & { visibilityState: string };
  let tracks: number;
  let contexts: number;

  beforeEach(() => {
    vi.useFakeTimers();
    Fake.all = [];
    Fake.startThrows = undefined;
    heard = [];
    tracks = contexts = 0;
    page = Object.assign(new EventTarget(), { visibilityState: "visible" });
    vi.stubGlobal("document", page);
    vi.stubGlobal("webkitSpeechRecognition", Fake);
    vi.stubGlobal("navigator", {
      userAgent: "Desktop",
      maxTouchPoints: 0,
      mediaDevices: {
        getUserMedia: async () => {
          tracks++;
          return { getTracks: () => [{ stop: () => tracks-- }] };
        },
      },
    });
    vi.stubGlobal(
      "AudioContext",
      class {
        constructor() {
          contexts++;
        }
        createAnalyser = () => ({ fftSize: 0, getFloatTimeDomainData: (a: Float32Array) => a.fill(0.1) });
        createMediaStreamSource = () => ({ connect: () => {} });
        resume = async () => {};
        close = async () => {
          contexts--;
        };
      },
    );
  });

  afterEach(() => {
    listen(() => {}).cancel(); // Ends whatever a test left open.
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("says whether speech is supported", async () => {
    expect(speechSupported()).toBe(true);
    vi.stubGlobal("webkitSpeechRecognition", undefined);
    expect(speechSupported()).toBe(false);
    const l = listen(on);
    l.stop();
    expect(heard).toEqual([]);
    await Promise.resolve();
    expect(results()).toMatchObject([{ kind: "error", reason: "unsupported" }]);
  });

  it("sends partials, then one final after stop, and lets go of the microphone", async () => {
    const l = listen(on);
    expect(Fake.last).toMatchObject({ continuous: true, interimResults: true, lang: "en-US" });
    Fake.last.onstart!();
    await vi.advanceTimersByTimeAsync(120);
    expect(heard.filter((h) => h.kind === "level")[0]).toEqual({ kind: "level", value: expect.closeTo(0.5, 5) });
    Fake.last.say(["hello", false]);
    Fake.last.say([" hello there", true], [" friend", false]);
    l.stop();
    l.stop();
    expect(tracks + contexts).toBe(0);
    expect(Fake.last.stopped).toBe(1);
    Fake.last.say([" hello there", true], [" my friend", true]);
    Fake.last.end();
    l.stop();
    Fake.last.end();
    expect(heard.filter((h) => h.kind === "partial").map((h) => "text" in h && h.text)).toEqual(["hello", "hello there friend", "hello there my friend"]);
    expect(results()).toEqual([{ kind: "final", text: "hello there my friend" }]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("restarts when recognition ends while still held, and keeps the text", () => {
    const l = listen(on);
    Fake.last.say(["one two", true]);
    Fake.last.end();
    expect(Fake.all).toHaveLength(2);
    Fake.last.say(["three", false]); // Never finalised: kept all the same.
    Fake.last.end();
    Fake.last.end("no-speech");
    expect(Fake.all).toHaveLength(4);
    expect(results()).toEqual([]);
    l.stop();
    Fake.last.end("aborted");
    expect(results()).toEqual([{ kind: "final", text: "one two three" }]);
  });

  it("reports silence and very short presses as nothing", () => {
    const l = listen(on);
    for (let i = 0; i < 8; i++) Fake.last.end("no-speech");
    expect(results()).toEqual([]);
    l.stop();
    Fake.last.end();
    listen(on).stop(); // Before onstart.
    Fake.last.end();
    expect(results()).toMatchObject([
      { kind: "error", reason: "nothing" },
      { kind: "error", reason: "nothing" },
    ]);
  });

  it("does not wait for ever for a browser that never ends, and ignores a late start", async () => {
    const l = listen(on);
    const r = Fake.last;
    const lateStart = r.onstart!;
    l.stop();
    lateStart();
    await vi.advanceTimersByTimeAsync(3000);
    expect(results()).toMatchObject([{ kind: "error", reason: "nothing" }]);
    expect(r.aborted).toBe(1);
    expect(tracks).toBe(0);
  });

  it("releases a microphone that is granted after stop", async () => {
    const l = listen(on);
    Fake.last.onstart!();
    l.stop();
    await vi.advanceTimersByTimeAsync(100);
    expect(tracks + contexts).toBe(0);
    l.cancel();
  });

  it("gives up when recognition ends at once, again and again", () => {
    listen(on);
    for (let i = 0; i < 20; i++) Fake.last.onend?.();
    expect(Fake.all).toHaveLength(5);
    expect(results()).toMatchObject([{ kind: "error", reason: "nothing" }]);
  });

  it.each([
    ["not-allowed", "denied"],
    ["service-not-allowed", "denied"],
    ["audio-capture", "noMic"],
    ["network", "network"],
    ["language-not-supported", "unsupported"],
  ])("maps %s to %s, once", (error, reason) => {
    const l = listen(on);
    Fake.last.end(error);
    l.stop();
    l.cancel();
    expect(results()).toMatchObject([{ kind: "error", reason }]);
    expect(Fake.all).toHaveLength(1);
  });

  it("keeps what was heard when an error cuts in", () => {
    listen(on);
    Fake.last.say(["half a sentence", true]);
    Fake.last.end("network");
    expect(results()).toEqual([{ kind: "final", text: "half a sentence" }]);
  });

  it("survives start throwing", () => {
    Fake.startThrows = Object.assign(new Error("no"), { name: "NotAllowedError" });
    listen(on).stop();
    expect(results()).toMatchObject([{ kind: "error", reason: "denied" }]);
  });

  it("says nothing after cancel, held or stopping", async () => {
    for (const stopFirst of [false, true]) {
      const l = listen(on);
      const r = Fake.last;
      r.onstart!();
      r.say(["secret", false]);
      heard = [];
      if (stopFirst) l.stop();
      const end = r.onend!;
      l.cancel();
      l.cancel();
      l.stop();
      end();
      await vi.advanceTimersByTimeAsync(5000);
      expect(heard).toEqual([]);
      expect(r.aborted).toBe(1);
      expect(tracks + contexts).toBe(0);
    }
  });

  it("finishes when the page is hidden", () => {
    listen(on);
    Fake.last.say(["before I left", false]);
    page.visibilityState = "hidden";
    page.dispatchEvent(new Event("visibilitychange"));
    expect(results()).toEqual([{ kind: "final", text: "before I left" }]);
    expect(Fake.last.aborted).toBe(1);
  });

  it("finishes the session before when a new one starts", () => {
    const first: Heard[] = [];
    const l = listen((h) => first.push(h));
    Fake.last.say(["first", true]);
    l.stop();
    const second = listen(on);
    expect(first.at(-1)).toEqual({ kind: "final", text: "first" });
    Fake.last.say(["second", true]);
    second.stop();
    Fake.last.end();
    expect(results()).toEqual([{ kind: "final", text: "second" }]);
  });

  it("does not repeat Android's growing results, and runs no meter there", () => {
    vi.stubGlobal("navigator", { userAgent: "Linux; Android 15; Mobile" });
    const l = listen(on);
    Fake.last.onstart!();
    Fake.last.say(["hello", true], ["hello there", true]);
    l.stop();
    Fake.last.end();
    expect(results()).toEqual([{ kind: "final", text: "hello there" }]);
    expect(contexts).toBe(0);
  });
});
