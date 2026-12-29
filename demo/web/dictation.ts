// Everything that happens between "start talking" and "the text is in the window".
// Speech, an example and a typed sentence all take the same way through here.

import { plural } from "../../src/lib/format";
import type { SessionState } from "../../src/lib/types";
import { ripple } from "../../src/lib/water";
import { clean, DEFAULTS, EXAMPLES, listen, loadEngine, speechSupported, type Cleaned, type Heard, type Options } from "./engine";
import { fit, follow } from "./place";

export type AppId = "chat" | "email" | "notes";
export const APP_NAMES: Record<AppId, string> = { chat: "Chat", email: "Email", notes: "Notes" };
export type Example = (typeof EXAMPLES)[number];

export interface Last {
  raw: string;
  cleaned: Cleaned;
  app: AppId;
  /** What went into the window, where, and what it replaced. */
  at: number;
  put: string;
  replaced: string;
  /** Still there, untouched, so it can be undone or written again. */
  placed: boolean;
}

export interface View {
  engine: "loading" | "ready" | "failed";
  engineError: string;
  session: SessionState;
  /** What has been heard so far. */
  words: string;
  app: AppId;
  texts: Record<AppId, string>;
  carets: Record<AppId, [number, number]>;
  sent: string[];
  last: Last | null;
  options: Options;
  /** The sentence that is being played, when it does not come from the microphone. */
  playing: string | null;
  /** Why talking does not work here. The examples and the typing field do. */
  trouble: string | null;
  /** For screen readers. */
  say: string;
}

const TOO_SHORT_MS = 300;
const WRITE_MS = 420;
const ASK_MS = 45_000;
const STAY_MS = { inserted: 7000, cancelled: 5000, notice: 7000 };
const START_NOTES = "Call the printer about the labels.\n";

type Live = { stop(): void; cancel(): void };
const calm = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;
const allOf = <T,>(value: T): Record<AppId, T> => ({ chat: value, email: value, notes: value });

/** A word or snippet that is still being typed is not a rule yet. */
const usable = (o: Options): Options => ({
  ...o,
  dictionary: o.dictionary.filter((w) => w.write.trim()),
  snippets: o.snippets.filter((s) => s.say.trim() && s.write.trim()),
});

export class Dictation {
  view: View = {
    engine: "loading",
    engineError: "",
    session: { kind: "idle" },
    words: "",
    app: "chat",
    texts: { ...allOf(""), notes: START_NOTES },
    carets: { ...allOf<[number, number]>([0, 0]), notes: [START_NOTES.length, START_NOTES.length] },
    sent: [],
    last: null,
    options: DEFAULTS,
    playing: null,
    trouble: speechSupported() ? null : "This browser cannot turn speech into text.",
    say: "",
  };
  private readers = new Set<() => void>();
  private meters = new Set<(value: number) => void>();
  /** Goes up with every session, so that nothing late from an old one is believed. */
  private turn = 0;
  private live: Live | null = null;
  private startedAt = 0;
  private wroteAt = 0;
  private timers: ReturnType<typeof setTimeout>[] = [];
  private leaving: ReturnType<typeof setTimeout> | undefined;
  private kept = false;
  private permission: PermissionState | "unknown" = "unknown";
  /** Let go while the browser was still asking for the microphone. */
  private asking = false;

  subscribe = (fn: () => void) => {
    this.readers.add(fn);
    return () => void this.readers.delete(fn);
  };
  read = () => this.view;
  onLevel = (fn: (value: number) => void) => {
    this.meters.add(fn);
    return () => void this.meters.delete(fn);
  };
  private set(part: Partial<View>) {
    this.view = { ...this.view, ...part };
    this.readers.forEach((fn) => fn());
  }

  async load() {
    this.set({ engine: "loading", engineError: "" });
    try {
      await loadEngine();
      this.set({ engine: "ready" });
    } catch (error) {
      this.set({ engine: "failed", engineError: error instanceof Error ? error.message : "The clean-up engine could not be loaded." });
    }
  }

  /** Only reads whether the page may use the microphone. Never asks for it. */
  async watchPermission() {
    try {
      const status = await navigator.permissions.query({ name: "microphone" as PermissionName });
      const read = () => {
        this.permission = status.state;
        if (status.state !== "granted") return;
        if (this.asking) this.allowed();
        else this.hearing();
      };
      read();
      status.addEventListener("change", read);
    } catch {
      // Some browsers do not tell. Then the first sound tells.
    }
  }

  /** Listening without a key held down: the next press ends it. */
  get free() {
    const { session, playing } = this.view;
    return !playing && (session.kind === "arming" || session.kind === "listening") && session.mode === "handsFree";
  }
  get busy() {
    const { kind } = this.view.session;
    return this.asking || kind === "arming" || kind === "listening" || kind === "transcribing";
  }

  // Talking

  start(mode: "hold" | "handsFree") {
    if (this.view.engine !== "ready") return this.notice(this.view.engine === "failed" ? this.view.engineError : "One moment, still loading.");
    if (!speechSupported()) return this.notice("This browser cannot listen. Pick an example, or type.");
    this.settle();
    const turn = ++this.turn;
    this.asking = false;
    this.startedAt = performance.now();
    this.show({ kind: "arming", mode }, { words: "", say: "" });
    // Known to be allowed: the bar need not wait for the first sound.
    if (this.permission === "granted") this.later(220, () => this.hearing());
    const live = listen((h) => this.turn === turn && this.heard(h));
    if (this.turn === turn && this.view.session.kind === "arming") this.live = live;
    else live.cancel();
  }

  /** The key or button came up, or the page can no longer tell. */
  release() {
    const { kind } = this.view.session;
    if (!this.live || (kind !== "arming" && kind !== "listening")) return;
    if (kind === "arming" && this.permission !== "granted") {
      // The browser is asking. Stopping now would take its question away.
      this.asking = true;
      this.clear();
      this.show({ kind: "notice", code: "micBlocked", message: "Allow the microphone, then hold and talk." });
      this.later(ASK_MS, () => this.dismiss());
      return;
    }
    if (performance.now() - this.startedAt < TOO_SHORT_MS && !this.view.words) {
      this.drop();
      return this.notice("Keep holding while you talk, then let go.");
    }
    this.finish();
  }

  /** Stop listening and write it. */
  finish() {
    const { session } = this.view;
    if (this.view.playing) return this.write(this.view.playing);
    if (!this.live || (session.kind !== "arming" && session.kind !== "listening")) return;
    this.clear();
    this.writing();
    this.live.stop();
  }

  cancel() {
    if (!this.busy) return;
    if (this.asking) return this.dismiss();
    this.drop();
    this.show({ kind: "cancelled", canUndo: Boolean(this.view.words.trim()) }, { say: "Cancelled. Nothing was written." });
  }

  /** After a cancel: write it after all. */
  uncancel() {
    if (this.view.session.kind !== "cancelled") return;
    this.write(this.view.words);
  }

  dismiss() {
    this.drop();
    this.show({ kind: "idle" }, { words: "", say: "" });
  }

  private heard(h: Heard) {
    if (h.kind === "level") {
      if (this.asking) return this.allowed();
      this.hearing();
      this.meters.forEach((fn) => fn(h.value));
      return;
    }
    if (h.kind === "partial") {
      if (this.asking) return this.allowed();
      this.hearing();
      return this.set({ words: h.text });
    }
    this.live = null;
    if (h.kind !== "error") {
      this.permission = "granted";
      this.set({ words: h.text });
      return this.asking ? this.dismiss() : this.write(h.text);
    }
    const asked = this.asking;
    this.drop();
    if (h.reason === "nothing") return asked ? this.dismiss() : this.notice("Nothing was heard. Talk while you hold.");
    this.set({ trouble: h.message });
    this.notice(h.message);
  }

  private hearing() {
    const { session } = this.view;
    if (session.kind !== "arming") return;
    ripple("said");
    this.show({ kind: "listening", mode: session.mode, startedAt: Date.now(), warnLimit: false }, { trouble: null, say: "Listening" });
  }

  private allowed() {
    this.permission = "granted";
    this.drop();
    this.set({ trouble: null });
    this.notice("Ready. Now hold and talk.");
  }

  /** Something else begins. Words already on their way are written first, not lost. */
  private settle() {
    const waiting = this.view.session.kind === "transcribing" ? this.view.words : "";
    this.drop();
    if (waiting.trim()) this.insert(waiting);
  }

  private drop() {
    this.turn++;
    this.asking = false;
    if (this.view.playing) this.set({ playing: null });
    this.clear();
    this.live?.cancel();
    this.live = null;
  }

  // Examples and typing

  /** Plays a sentence through the same bar and the same engine, without the microphone. */
  play(raw: string, app: AppId = this.view.app, tidyFirst = false) {
    const said = raw.trim();
    if (!said) return;
    if (this.view.engine !== "ready") return this.notice(this.view.engine === "failed" ? this.view.engineError : "One moment, still loading.");
    this.settle();
    this.select(app);
    if (tidyFirst) this.freshLine();
    this.show({ kind: "listening", mode: "handsFree", startedAt: Date.now(), warnLimit: false }, { playing: said, words: "", say: "" });
    ripple("said");
    if (calm()) {
      this.set({ words: said });
      return this.later(700, () => this.write(said));
    }
    const words = said.split(/(?<=\s)/u);
    const step = Math.max(12, Math.min(115, 2200 / words.length));
    words.forEach((_, i) => this.later(160 + i * step, () => this.set({ words: words.slice(0, i + 1).join("") })));
    const length = 160 + words.length * step;
    for (let t = 0; t < length; t += 50) {
      const syllable = Math.abs(Math.sin(t / 95)) * (0.55 + 0.35 * Math.sin(t / 310 + 1));
      this.later(t, () => this.meters.forEach((fn) => fn(Math.max(0, syllable))));
    }
    this.later(length + 220, () => this.write(said));
  }

  /** An example starts where a person would: a new line, or a new message. */
  private freshLine() {
    const { app, texts, carets } = this.view;
    if (app === "chat") return this.send();
    const [from] = carets[app];
    const before = texts[app].slice(0, from);
    if (!before || before.endsWith("\n")) return;
    const text = `${texts[app].trimEnd()}${app === "email" ? "\n\n" : "\n"}`;
    this.edit(app, text, [text.length, text.length]);
  }

  // Writing

  private writing() {
    this.wroteAt = performance.now();
    this.show({ kind: "transcribing", mode: "handsFree" }, { say: "" });
  }

  private write(raw: string) {
    this.clear();
    this.live = null;
    this.set({ words: raw });
    if (this.view.session.kind !== "transcribing") this.writing();
    this.later(Math.max(0, WRITE_MS - (performance.now() - this.wroteAt)), () => this.insert(raw));
  }

  private insert(raw: string) {
    const { app, texts, carets, options } = this.view;
    let cleaned: Cleaned;
    try {
      cleaned = clean(raw, usable(options));
    } catch (error) {
      return this.notice(error instanceof Error ? error.message : "That could not be written.");
    }
    if (!cleaned.text.trim()) return this.notice("That was only filler, so nothing was written.");
    const [from, to] = carets[app];
    const old = texts[app];
    const put = fit(old.slice(0, from), cleaned.text, old.slice(to));
    const end = from + put.length;
    ripple("written");
    this.show(
      { kind: "inserted", words: cleaned.text.trim().split(/\s+/u).length, entryId: "" },
      {
        texts: { ...texts, [app]: old.slice(0, from) + put + old.slice(to) },
        carets: { ...carets, [app]: [end, end] },
        last: { raw, cleaned, app, at: from, put, replaced: old.slice(from, to), placed: true },
        words: "",
        playing: null,
        say: `Written in ${APP_NAMES[app]}: ${cleaned.text}`,
      },
    );
  }

  undo() {
    const { last, texts, carets } = this.view;
    if (!last?.placed) return;
    this.drop();
    const { app, at, put, replaced } = last;
    const text = texts[app].slice(0, at) + replaced + texts[app].slice(at + put.length);
    const end = at + replaced.length;
    this.show(
      { kind: "idle" },
      { texts: { ...texts, [app]: text }, carets: { ...carets, [app]: [replaced ? at : end, end] }, last: { ...last, placed: false }, say: `Undone in ${APP_NAMES[app]}` },
    );
  }

  /** A changed setting writes the last sentence again at once, in the window too if it is still there. */
  tune(part: Partial<Options>) {
    const options = { ...this.view.options, ...part };
    this.set({ options });
    const { last, texts, carets, engine } = this.view;
    if (!last || engine !== "ready") return;
    let cleaned: Cleaned;
    try {
      cleaned = clean(last.raw, usable(options));
    } catch {
      return;
    }
    if (!last.placed) return this.set({ last: { ...last, cleaned } });
    const { app, at } = last;
    const before = texts[app].slice(0, at);
    const after = texts[app].slice(at + last.put.length);
    const put = cleaned.text ? fit(before, cleaned.text, after) : "";
    const end = at + put.length;
    this.set({
      texts: { ...texts, [app]: before + put + after },
      carets: { ...carets, [app]: [end, end] },
      last: { ...last, cleaned, put },
      say: cleaned.text === last.cleaned.text ? "" : `Written again: ${cleaned.text}`,
    });
  }

  // The windows

  select(app: AppId) {
    if (app !== this.view.app) this.set({ app });
  }
  caret(app: AppId, from: number, to: number) {
    const [a, b] = this.view.carets[app];
    if (a !== from || b !== to) this.set({ carets: { ...this.view.carets, [app]: [from, to] } });
  }
  edit(app: AppId, text: string, caret: [number, number]) {
    const { last, texts, carets } = this.view;
    let next = last;
    if (last?.placed && last.app === app) {
      const at = follow(texts[app], text, last.at, last.put.length);
      next = at === null ? { ...last, placed: false } : { ...last, at };
    }
    this.set({ texts: { ...texts, [app]: text }, carets: { ...carets, [app]: caret }, last: next });
  }
  send() {
    const text = this.view.texts.chat.trim();
    if (!text) return;
    this.edit("chat", "", [0, 0]);
    this.set({ sent: [...this.view.sent, text].slice(-20) });
  }
  clearWindows() {
    this.drop();
    this.show({ kind: "idle" }, { texts: allOf(""), carets: allOf<[number, number]>([0, 0]), sent: [], last: null, words: "", say: "The windows are empty" });
  }

  // The bar

  /** Somebody points at the message, or has the focus in it: do not take it away. */
  keep(on: boolean) {
    this.kept = on;
    if (!on) this.leave();
    else clearTimeout(this.leaving);
  }
  private notice(message: string) {
    this.drop();
    this.show({ kind: "notice", code: "internal", message }, { say: message, words: "" });
  }
  private show(session: SessionState, part: Partial<View> = {}) {
    this.set({ ...part, session });
    this.leave();
  }
  private leave() {
    clearTimeout(this.leaving);
    const { kind } = this.view.session;
    if (this.kept || this.asking || !(kind === "inserted" || kind === "cancelled" || kind === "notice")) return;
    this.leaving = setTimeout(() => this.set({ session: { kind: "idle" }, words: "" }), STAY_MS[kind]);
  }
  private later(ms: number, fn: () => void) {
    this.timers.push(setTimeout(fn, ms));
  }
  private clear() {
    this.timers.forEach(clearTimeout);
    this.timers = [];
  }
}

export const wordCount = (n: number) => plural(n, "word");
