// A pretend backend, so the whole interface runs in a plain browser.
//
//   ?mock=empty,slow            one or more behaviours, listed in FLAGS below
//   ?platform=windows           or linux, macos
//
// The bar preview frame shares this object with the main page.
import type { Api } from "./api";
import { codeToPart, joinParts, parts } from "./keys";
import { addressProblem, hostOf } from "./address";
import { mockClean } from "./mockClean";
import { MEETING_FLAGS, MockMeetings } from "./mockMeeting";
import {
  AWKWARD,
  UTTERANCES,
  emptyStats,
  mockDictionary,
  mockHistory,
  mockModels,
  mockNotes,
  mockSettings,
  mockSnippets,
  mockStats,
  random,
  recommendedModel,
} from "./mockData";
import type {
  AppError,
  Category,
  CopiedReason,
  DeepPartial,
  DictionaryEntry,
  EventName,
  Events,
  HistoryEntry,
  Level,
  MeetingPart,
  Microphone,
  Mode,
  ModelInfo,
  Note,
  NoticeAction,
  NoticeCode,
  Permissions,
  Platform,
  SessionState,
  Settings,
  ShortcutSlot,
  Snippet,
  Stats,
  Tone,
  Written,
} from "./types";

const FLAGS = [
  // Data
  "empty", // nothing recorded yet
  "big", // 10,000 history entries
  "awkward", // long words, HTML, other scripts
  "slow", // every answer takes over a second
  "fail", // lists cannot be read
  "failSave", // changes are refused
  // First run
  "onboarding", // a new install
  "downloading", // the speech model is on its way
  "downloadFails", // and stops half way
  "noFn", // the Fn key never arrives
  "update", // a newer version exists
  "wayland",
  // How a dictation ends
  "nothingHeard",
  "tooShort",
  "micMissing",
  "micBlocked",
  "micLost",
  "micSilent",
  "modelMissing",
  "modelFailed",
  "accessibility",
  "polishFailed",
  "polishNotSetUp",
  "micFallback",
  "noSelection",
  "busy",
  "internal",
  "polish", // AI polish is on
  "noTextField",
  "insertFailed",
  "passwordField",
  "elevatedWindow",
  "focusChanged",
  "selectionChanged",
  "noPasteTool",
  "nearLimit", // listening starts at 19 minutes
  "slowMic", // the microphone takes 2.5 s to open, as a Bluetooth headset does
  "noMics",
  ...MEETING_FLAGS,
] as const;
type Flag = (typeof FLAGS)[number];

const NOTICES: Record<NoticeCode, { message: string; action?: NoticeAction }> = {
  nothingHeard: { message: "Nothing was heard. Check the microphone and try again.", action: "openSettings" },
  tooShort: { message: "Hold the keys down while you speak." },
  micMissing: { message: "No microphone found. Plug one in or pick another.", action: "openSettings" },
  micBlocked: { message: "Windows is blocking the microphone. Allow it in privacy settings.", action: "openPermissions" },
  micLost: { message: "The microphone was unplugged. What you said so far is in your history." },
  micSilent: { message: "Desk Microphone is silent. It may be muted.", action: "openSettings" },
  modelMissing: { message: "Uttered needs a speech model before it can listen.", action: "openModels" },
  modelFailed: { message: "The speech model stopped. Your recording is saved.", action: "retry" },
  accessibility: { message: "Uttered needs accessibility access to type for you.", action: "openPermissions" },
  polishFailed: { message: "AI polish did not answer, so you got the plain version.", action: "openPolish" },
  polishNotSetUp: { message: "Commands need an AI provider. Set one up first.", action: "openPolish" },
  micFallback: { message: "Your chosen microphone is missing. The default one was used.", action: "openSettings" },
  noSelection: { message: "Select some text first, then say what to change." },
  busy: { message: "Still writing the last two. Wait a moment." },
  internal: { message: "Something went wrong. Your recording is saved.", action: "retry" },
};

const COPIED: CopiedReason[] = ["noTextField", "insertFailed", "passwordField", "elevatedWindow", "focusChanged", "selectionChanged", "micLost", "noPasteTool"];
const BEFORE_LISTENING: NoticeCode[] = ["micMissing", "micBlocked", "modelMissing", "accessibility", "polishNotSetUp"];
const AFTER_INSERTING: NoticeCode[] = ["polishFailed", "micFallback"];

const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));
const fail = (code: string, message: string): AppError => ({ code, message });
const copy = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

function merge<T>(base: T, patch: DeepPartial<T>): T {
  if (patch === null || typeof patch !== "object" || Array.isArray(patch) || base === null || typeof base !== "object") return patch as T;
  const out = { ...base } as Record<string, unknown>;
  for (const [key, value] of Object.entries(patch as object)) {
    if (value !== undefined) out[key] = merge(out[key], value as never);
  }
  return out as T;
}

/** Syllables, vowels and breaths, so the bar has something to draw. */
export function speech(): (t: number) => Level {
  const rand = random(3);
  const beats: { at: number; len: number; loud: number; bright: number }[] = [];
  let at = 0.15;
  while (at < 90) {
    const phrase = 4 + Math.floor(rand() * 9);
    for (let i = 0; i < phrase; i++) {
      const len = 0.09 + rand() * 0.16;
      const hiss = rand() < 0.22;
      beats.push({ at, len, loud: hiss ? 0.25 + rand() * 0.2 : 0.45 + rand() * 0.5, bright: hiss ? 0.9 : 0.12 + rand() * 0.35 });
      at += len * (0.85 + rand() * 0.5);
    }
    at += 0.25 + rand() * 0.6;
  }
  return (t) => {
    const time = t % 88;
    const bands = new Array<number>(16).fill(0);
    let rms = 0.012;
    for (const b of beats) {
      if (b.at > time + 0.05) break;
      const x = (time - b.at) / b.len;
      if (x < -0.2 || x > 1.6) continue;
      const shape = x < 0.25 ? Math.max(0, (x + 0.2) / 0.45) : Math.max(0, 1 - (x - 0.25) / 1.35);
      const level = b.loud * shape;
      rms = Math.max(rms, level);
      for (let i = 0; i < 16; i++) {
        const near = Math.exp(-(((i / 15 - b.bright) / 0.2) ** 2)) + 0.45 * Math.exp(-(((i / 15 - b.bright - 0.3) / 0.12) ** 2));
        bands[i] = Math.min(1, Math.max(bands[i]!, level * near * (0.85 + 0.3 * Math.sin(i * 7 + b.at * 40))));
      }
    }
    return { rms: Math.min(1, rms), bands };
  };
}

export class MockApi implements Api {
  readonly backend = "mock" as const;
  readonly flags: Set<Flag>;
  readonly platform: Platform;
  /** The bar preview frame reads this to size itself like the real window. */
  onBarSize: ((width: number, height: number) => void) | null = null;
  barInteractive = true;
  barSizes: [number, number][] = [];
  opened: string[] = [];
  copied: string[] = [];

  private listeners = new Map<string, Set<(payload: never) => void>>();
  private settings: Settings;
  private permissions: Permissions;
  private models: ModelInfo[];
  private received = new Map<string, number>();
  private downloads = new Map<string, ReturnType<typeof setInterval>>();
  private history: HistoryEntry[];
  private dictionary: DictionaryEntry[];
  private snippets: Snippet[];
  private notes: Note[];
  private stats: Stats;
  private session: SessionState = { kind: "idle" };
  private run = 0;
  private armedAt = 0;
  private levels: ReturnType<typeof setInterval> | undefined;
  private spoken = 0;
  private capturing = false;
  private held = new Set<string>();
  private captured = new Set<string>();
  private nextId = 1000;
  readonly meetings: MockMeetings;

  constructor(search: string) {
    const query = new URLSearchParams(search);
    const asked = (query.get("mock") ?? "").split(",").filter(Boolean);
    this.flags = new Set(asked.filter((f): f is Flag => (FLAGS as readonly string[]).includes(f)));
    const unknown = asked.filter((f) => !(FLAGS as readonly string[]).includes(f));
    if (unknown.length) console.warn(`Unknown mock behaviour: ${unknown.join(", ")}. Known: ${FLAGS.join(", ")}`);
    const platform = query.get("platform");
    this.platform = platform === "macos" || platform === "linux" ? platform : "windows";

    const now = Date.now();
    const fresh = this.has("onboarding");
    const empty = fresh || this.has("empty");
    const ready = !fresh && !this.has("modelMissing") && !this.has("downloading");
    this.settings = mockSettings(this.platform);
    this.settings.onboarded = !fresh;
    if (fresh) this.settings.language = "auto";
    if (this.has("polish")) this.settings.polish.enabled = true;
    if (empty) this.settings.appOverrides = [];
    const theme = query.get("theme");
    if (theme === "light" || theme === "dark") this.settings.theme = theme;
    this.permissions = {
      microphone: this.has("micBlocked") ? "denied" : fresh ? "unknown" : "granted",
      accessibility: this.platform === "macos" ? (fresh || this.has("accessibility") ? "denied" : "granted") : "notNeeded",
      platform: this.platform,
      displayServer: this.platform === "linux" ? (this.has("wayland") ? "wayland" : "x11") : null,
    };
    this.models = mockModels(ready);
    if (this.has("onlyWhisper")) {
      this.models = this.models.map((m) => ({ ...m, active: m.id === "whisper-base-en", state: m.id === "whisper-base-en" ? "ready" : "absent" }));
      this.settings.modelId = "whisper-base-en";
    }
    this.history = empty ? [] : mockHistory(now, this.has("big") ? 10_000 : 140);
    if (this.has("awkward")) {
      this.history.unshift(
        ...AWKWARD.map((line, i) => ({ ...copy(mockHistory(now, 1)[0]!), ...line, id: `awkward${i}`, edits: [], createdAt: now - (i + 1) * 1000 })),
      );
    }
    this.stats = empty ? emptyStats(now) : mockStats(now);
    this.dictionary = empty ? [] : mockDictionary(now);
    this.snippets = empty ? [] : mockSnippets(now);
    this.notes = empty ? [] : mockNotes(now);
    if (this.has("told")) this.settings.meetings.told = true;
    this.meetings = new MockMeetings(
      {
        has: (flag) => this.has(flag as Flag),
        emit: (event, payload) => this.emit(event, payload),
        settings: () => this.settings.meetings,
        modelReady: () => this.models.some((m) => m.id.startsWith("parakeet") && m.state === "ready"),
        addNote: (id, title, body, updatedAt) => {
          this.notes = [{ id, title, body, updatedAt, pinned: false }, ...this.notes];
          this.emit("notesChanged", null);
        },
        noteText: (id) => this.notes.find((n) => n.id === id) ?? null,
        removeNote: (id) => {
          this.notes = this.notes.filter((n) => n.id !== id);
          this.emit("notesChanged", null);
        },
        copy: (text) => this.copyText(text),
      },
      now,
      empty,
    );
    this.meetings.rate = Number(query.get("rate")) || 1;

    if (this.has("downloading")) setTimeout(() => void this.downloadModel("parakeet-v2"), 50);
    if (this.has("update")) setTimeout(() => this.emit("updateAvailable", this.updateInfo()), 300);
    if (typeof window !== "undefined") this.listenForKeys();
  }

  has(flag: Flag): boolean {
    return this.flags.has(flag);
  }

  // Events

  on<E extends EventName>(event: E, fn: (payload: Events[E]) => void): () => void {
    const set = this.listeners.get(event) ?? new Set();
    this.listeners.set(event, set);
    set.add(fn as never);
    return () => void set.delete(fn as never);
  }

  emit<E extends EventName>(event: E, payload: Events[E]): void {
    for (const fn of [...(this.listeners.get(event) ?? [])]) (fn as (p: Events[E]) => void)(payload);
  }

  private async answer<T>(value: () => T, ms = 25): Promise<T> {
    await wait(this.has("slow") ? 1400 : ms);
    return copy(value());
  }

  private async read<T>(value: () => T, what: string): Promise<T> {
    if (this.has("fail")) {
      await wait(this.has("slow") ? 1400 : 25);
      throw fail("storage", `Could not read ${what}. The data file may be in use by another program.`);
    }
    return this.answer(value);
  }

  private async write<T>(change: () => T): Promise<T> {
    await wait(this.has("slow") ? 1400 : 40);
    if (this.has("failSave")) throw fail("storage", "Could not save. The disk may be full.");
    const result = change();
    return result === undefined ? result : copy(result);
  }

  // Settings

  getSettings = () => this.answer(() => this.settings, 10);

  updateSettings = (patch: DeepPartial<Settings>) =>
    this.write(() => {
      const before = this.settings.polish;
      this.settings = merge(this.settings, patch);
      const after = this.settings.polish;
      // As the backend does: a key stays with its host, and polish starts again from off.
      if (after.provider !== before.provider || hostOf(after.baseUrl) !== hostOf(before.baseUrl)) {
        after.enabled = false;
        after.hasKey = false;
      }
      if (after.provider === "custom" && addressProblem(after.baseUrl)) after.enabled = false;
      if (patch.meetings?.keepAudioDays !== undefined) this.meetings.keepSound(patch.meetings.keepAudioDays);
      this.emit("settingsChanged", copy(this.settings));
      if (patch.modelId) this.models = this.models.map((m) => ({ ...m, active: m.id === patch.modelId }));
      return this.settings;
    });

  setPolishKey = (key: string | null) =>
    this.write(() => {
      this.settings.polish.hasKey = Boolean(key);
      this.emit("settingsChanged", copy(this.settings));
      return this.settings;
    });

  testPolish = async () => {
    await wait(900);
    const { provider, hasKey, model } = this.settings.polish;
    if (this.has("polishFailed")) return { ok: false, ms: 900, message: "No answer from the server. Check the address and that it is running." };
    if (provider !== "ollama" && !hasKey) return { ok: false, ms: 210, message: "The provider refused the request. Add an API key first." };
    return { ok: true, ms: 640, message: `${model || "The model"} answered.` };
  };

  validateShortcut = async (shortcut: string, slot: ShortcutSlot) => {
    await wait(30);
    const keys = parts(shortcut);
    const bare = keys.filter((k) => !["Fn", "Ctrl", "Alt", "Shift", "Meta"].includes(k.replace(/(Left|Right)$/, "")));
    if (!keys.length) return { ok: false, message: "Press at least one key." };
    if (keys.length === 1 && bare.length === 1 && !/^F\d+$|^Escape$/.test(bare[0]!)) {
      return { ok: false, message: "A single letter would stop you typing it. Add Ctrl, Alt or another modifier." };
    }
    if (["Ctrl+C", "Ctrl+V", "Ctrl+X", "Ctrl+Z", "Meta+C", "Meta+V"].includes(shortcut)) {
      return { ok: false, message: "Other apps need that one for copy, paste or undo." };
    }
    const names: Record<ShortcutSlot, string> = {
      hold: "hold to talk",
      handsFree: "hands-free",
      command: "command",
      pasteLast: "paste last",
      cancel: "cancel",
    };
    for (const [other, value] of Object.entries(this.settings.shortcuts)) {
      if (other !== slot && value === shortcut) return { ok: false, message: `Already used for ${names[other as ShortcutSlot]}.` };
    }
    return { ok: true, message: null };
  };

  startShortcutCapture = async () => {
    this.capturing = true;
    this.held.clear();
    this.captured.clear();
  };

  stopShortcutCapture = async () => {
    this.capturing = false;
  };

  // Microphone and permissions

  listMicrophones = () =>
    this.read<Microphone[]>(
      () =>
        this.has("noMics") || this.has("micMissing")
          ? []
          : [
              { id: "mic-desk", name: "Desk Microphone (USB Audio)", isDefault: true, bluetooth: false },
              { id: "mic-array", name: "Microphone Array (Realtek Audio)", isDefault: false, bluetooth: false },
              { id: "mic-buds", name: "Headset (Wireless Earbuds)", isDefault: false, bluetooth: true },
            ],
      "the list of microphones",
    );

  startMicTest = async () => {
    if (this.has("noMics") || this.has("micMissing")) throw fail("micMissing", "No microphone found. Plug one in and try again.");
    if (this.has("micBlocked")) throw fail("micBlocked", "Windows is blocking the microphone. Allow it in privacy settings.");
    this.startLevels();
  };

  stopMicTest = async () => {
    if (this.session.kind !== "listening") this.stopLevels();
  };

  getPermissions = () => this.answer(() => this.permissions, 10);

  requestPermission = async (which: "microphone" | "accessibility") => {
    await wait(700);
    if (which === "microphone" && !this.has("micBlocked")) this.permissions.microphone = "granted";
    if (which === "accessibility" && !this.has("accessibility")) this.permissions.accessibility = "granted";
    this.emit("permissionsChanged", copy(this.permissions));
    return copy(this.permissions);
  };

  /** For tests: the person changed something in system settings. */
  grant(which: "microphone" | "accessibility", value: "granted" | "denied") {
    this.permissions[which] = value;
    if (which === "microphone" && value === "granted") this.flags.delete("micBlocked");
    this.emit("permissionsChanged", copy(this.permissions));
  }

  // Models

  listModels = () =>
    this.read(() => {
      const { language } = this.settings;
      const pick = recommendedModel(language === "auto" ? (typeof navigator === "undefined" ? "en" : navigator.language) : language);
      this.models = this.models.map((m) => ({ ...m, recommended: m.id === pick }));
      return this.models;
    }, "the speech models");

  downloadModel = async (id: string) => {
    const model = this.models.find((m) => m.id === id);
    if (!model) throw fail("notFound", "That model is not in the list any more.");
    if (this.downloads.has(id)) return copy(this.models);
    model.state = "downloading";
    const total = model.downloadBytes;
    const step = total / (this.has("slow") ? 160 : 60);
    const stop = (state: ModelInfo["state"]) => {
      clearInterval(this.downloads.get(id));
      this.downloads.delete(id);
      this.models = this.models.map((m) => (m.id === id ? { ...m, state } : m));
    };
    this.emit("modelProgress", { id, receivedBytes: this.received.get(id) ?? 0, totalBytes: total, phase: "downloading" });
    this.downloads.set(
      id,
      setInterval(() => {
        const receivedBytes = Math.min(total, (this.received.get(id) ?? 0) + step);
        this.received.set(id, receivedBytes);
        if (this.has("downloadFails") && receivedBytes > total * 0.4) {
          stop("absent");
          this.emit("modelProgress", { id, receivedBytes, totalBytes: total, phase: "failed", error: "The connection dropped. What arrived so far is kept." });
          return;
        }
        if (receivedBytes < total) {
          this.emit("modelProgress", { id, receivedBytes, totalBytes: total, phase: "downloading" });
          return;
        }
        clearInterval(this.downloads.get(id));
        this.emit("modelProgress", { id, receivedBytes, totalBytes: total, phase: "verifying" });
        setTimeout(() => this.emit("modelProgress", { id, receivedBytes, totalBytes: total, phase: "unpacking" }), 500);
        setTimeout(() => {
          stop("ready");
          this.received.delete(id);
          if (!this.models.some((m) => m.active)) {
            this.models = this.models.map((m) => ({ ...m, active: m.id === id }));
            this.settings.modelId = id;
          }
          this.flags.delete("modelMissing");
          this.emit("modelProgress", { id, receivedBytes, totalBytes: total, phase: "done" });
        }, 1100);
      }, 120),
    );
    return copy(this.models);
  };

  cancelDownload = async (id: string) => {
    const model = this.models.find((m) => m.id === id);
    if (model && this.downloads.has(id)) {
      clearInterval(this.downloads.get(id));
      this.downloads.delete(id);
      model.state = "absent";
      this.emit("modelProgress", { id, receivedBytes: this.received.get(id) ?? 0, totalBytes: model.downloadBytes, phase: "cancelled" });
    }
    return copy(this.models);
  };

  deleteModel = (id: string) =>
    this.write(() => {
      this.models = this.models.map((m) => (m.id === id ? { ...m, state: "absent" as const, active: false } : m));
      this.received.delete(id);
      return this.models;
    });

  activateModel = (id: string) =>
    this.write(() => {
      this.models = this.models.map((m) => ({ ...m, active: m.id === id }));
      this.settings.modelId = id;
      this.emit("settingsChanged", copy(this.settings));
      return this.models;
    });

  // The session

  getSession = async () => copy(this.session);

  setSession(state: SessionState) {
    this.session = state;
    this.emit("session", copy(state));
    this.meetings.onSession(state);
  }

  private notice(code: NoticeCode, message = NOTICES[code].message) {
    this.setSession({ kind: "notice", code, ...NOTICES[code], message, entryId: "h5" });
    this.idleAfter(6000);
  }

  private idleAfter(ms: number) {
    const run = this.run;
    setTimeout(() => {
      if (run === this.run) this.setSession({ kind: "idle" });
    }, ms);
  }

  startSession = async (mode: Mode) => {
    if (this.session.kind === "listening" || this.session.kind === "arming") return;
    const run = ++this.run;
    const early = BEFORE_LISTENING.find((code) => this.has(code));
    if (early) return this.notice(early);
    this.armedAt = Date.now();
    this.setSession({ kind: "arming", mode });
    await wait(this.has("slowMic") ? 2500 : 130);
    const now = this.session as SessionState;
    if (run !== this.run || now.kind !== "arming") return;
    const minutes = this.has("nearLimit") ? 19 : 0;
    this.setSession({ kind: "listening", mode: now.mode, startedAt: Date.now() - minutes * 60_000, warnLimit: minutes > 0 });
    this.startLevels();
  };

  /** For tests: change how long hands-free has been running. */
  warnLimit() {
    if (this.session.kind === "listening") this.setSession({ ...this.session, startedAt: Date.now() - 19 * 60_000, warnLimit: true });
  }

  finishSession = async () => {
    if (this.session.kind !== "listening" && this.session.kind !== "arming") return;
    const run = ++this.run;
    const { mode, kind } = this.session;
    const startedAt = this.session.kind === "listening" ? this.session.startedAt : this.armedAt;
    this.stopLevels();
    const tapped = mode === "hold" && Date.now() - startedAt < 300;
    if (tapped || this.has("tooShort")) return this.notice("tooShort");
    if (kind === "arming") return this.notice("tooShort", "The microphone was still starting, so nothing was recorded. Speak once the bar shows it is listening.");
    this.setSession({ kind: "transcribing", mode });
    await wait(520);
    if (run !== this.run) return;
    const late = (["nothingHeard", "micLost", "micSilent", "modelFailed", "noSelection", "busy", "internal"] as const).find((code) => this.has(code));
    if (late && late !== "micLost") return this.notice(late);

    const raw = UTTERANCES[this.spoken++ % UTTERANCES.length]!;
    const { text, edits } = this.clean(raw, "other");
    if (this.settings.polish.enabled || mode === "command") {
      this.setSession({ kind: "polishing", mode });
      await wait(900);
      if (run !== this.run) return;
    }
    const entry: HistoryEntry = {
      id: `h${this.nextId++}`,
      createdAt: Date.now(),
      raw,
      text,
      app: "Uttered",
      category: "other",
      mode,
      durationMs: Math.max(800, Date.now() - startedAt),
      words: text.split(/\s+/).length,
      modelId: this.settings.modelId,
      polished: this.settings.polish.enabled,
      status: "ok",
      error: null,
      hasAudio: this.settings.history.keepAudio,
      edits,
    };
    const reason = COPIED.find((r) => this.has(r));
    if (reason === "passwordField") {
      this.setSession({ kind: "copied", text: "", entryId: "", reason });
      return this.idleAfter(8000);
    }
    this.history.unshift(entry);
    this.stats.wordsToday += entry.words;
    this.stats.totalWords += entry.words;
    this.stats.perDay[this.stats.perDay.length - 1]!.words += entry.words;
    this.emit("historyChanged", null);
    if (reason || !typeInto(text)) {
      this.setSession({ kind: "copied", text, entryId: entry.id, reason: reason ?? "noTextField" });
      return this.idleAfter(8000);
    }
    this.setSession({ kind: "inserted", words: entry.words, entryId: entry.id });
    const side = AFTER_INSERTING.find((code) => this.has(code));
    if (!side) return this.idleAfter(1200);
    await wait(1200);
    if (run === this.run) this.notice(side);
  };

  cancelSession = async () => {
    if (!["listening", "arming", "transcribing", "polishing"].includes(this.session.kind)) return;
    ++this.run;
    this.stopLevels();
    this.setSession({ kind: "cancelled", canUndo: this.session.kind !== "arming" });
    this.idleAfter(4000);
  };

  undoCancel = async () => {
    if (this.session.kind !== "cancelled") return;
    this.setSession({ kind: "listening", mode: "hold", startedAt: Date.now() - 4000, warnLimit: false });
    await this.finishSession();
  };

  /** For tests: another program is in front. */
  elsewhere = false;

  endShortcutCheck = async () => {
    if (this.elsewhere) return;
    await this.cancelSession();
    await this.dismissNotice();
  };

  dismissNotice = async () => {
    ++this.run;
    this.setSession({ kind: "idle" });
  };

  private startLevels() {
    this.stopLevels();
    const voice = speech();
    const start = Date.now();
    const quiet = this.has("micSilent") || this.has("nothingHeard");
    this.levels = setInterval(() => {
      const level = quiet ? { rms: 0, bands: new Array<number>(16).fill(0) } : voice((Date.now() - start) / 1000);
      this.emit("level", level);
    }, 33);
  }

  private stopLevels() {
    clearInterval(this.levels);
    this.levels = undefined;
  }

  // History

  listHistory = (query: string, before: number | null, limit: number) =>
    this.read(() => {
      const q = query.trim().toLowerCase();
      const found = this.history.filter(
        (e) => (before === null || e.createdAt < before) && (!q || `${e.text} ${e.raw} ${e.app ?? ""}`.toLowerCase().includes(q)),
      );
      return { entries: found.slice(0, limit), more: found.length > limit };
    }, "your history");

  deleteHistory = (ids: string[]) =>
    this.write(() => {
      this.history = this.history.filter((e) => !ids.includes(e.id));
      this.emit("historyChanged", null);
    });

  clearHistory = () =>
    this.write(() => {
      this.history = [];
      this.emit("historyChanged", null);
    });

  retryHistory = async (id: string) => {
    await wait(1200);
    const entry = this.history.find((e) => e.id === id);
    if (!entry) throw fail("notFound", "That entry is gone.");
    if (this.has("modelFailed")) throw fail("modelFailed", "The speech model stopped again. Try another model in Settings.");
    const raw = entry.raw || "the invoice for march is attached um the total is forty two dollars";
    const { text, edits } = this.clean(raw, entry.category);
    Object.assign(entry, { raw, text, edits, status: "ok", error: null, words: text.split(/\s+/).length });
    this.emit("historyChanged", null);
    return copy(entry);
  };

  copyText = async (text: string) => {
    if (this.has("failSave")) throw fail("clipboard", "Could not copy. Another program is using the clipboard.");
    this.copied.push(text);
    try {
      await navigator.clipboard?.writeText(text);
    } catch {
      // The browser wants a click first. The preview does not need a real copy.
    }
  };

  pasteLast = async () => {
    const last = this.history.find((e) => e.status === "ok");
    if (last) typeInto(last.text);
  };

  getStats = () => this.read(() => this.stats, "your numbers");

  // Words, snippets and notes

  listDictionary = () => this.read(() => this.dictionary, "your dictionary");

  saveDictionaryEntry = (entry: DictionaryEntry) =>
    this.write(() => {
      const word = entry.word.trim();
      if (!word) throw fail("invalid", "Type a word first.");
      if (this.dictionary.some((d) => d.id !== entry.id && d.word.toLowerCase() === word.toLowerCase())) {
        throw fail("duplicate", `“${word}” is already in your dictionary.`);
      }
      this.dictionary = upsert(this.dictionary, { ...entry, word }, () => `d${this.nextId++}`);
      this.emit("dictionaryChanged", null);
      return this.dictionary;
    });

  deleteDictionaryEntry = (id: string) =>
    this.write(() => {
      this.dictionary = this.dictionary.filter((d) => d.id !== id);
      this.emit("dictionaryChanged", null);
      return this.dictionary;
    });

  importWords = (text: string) =>
    this.write(() => {
      let added = 0;
      let skipped = 0;
      for (const line of text.split(/\r?\n/)) {
        const cells = line.split(",").map((c) => c.trim()).filter(Boolean);
        const word = cells.pop();
        if (!word) continue;
        if (this.dictionary.some((d) => d.word.toLowerCase() === word.toLowerCase())) {
          skipped++;
          continue;
        }
        this.dictionary.unshift({ id: `d${this.nextId++}`, word, soundsLike: cells, starred: false, source: "manual", createdAt: Date.now() });
        added++;
      }
      this.emit("dictionaryChanged", null);
      return { added, skipped };
    });

  listSnippets = () => this.read(() => this.snippets, "your snippets");

  saveSnippet = (snippet: Snippet) =>
    this.write(() => {
      const trigger = snippet.trigger.trim();
      if (this.snippets.some((s) => s.id !== snippet.id && s.trigger.toLowerCase() === trigger.toLowerCase())) {
        throw fail("duplicate", `You already have a snippet for “${trigger}”.`);
      }
      this.snippets = upsert(this.snippets, { ...snippet, trigger }, () => `s${this.nextId++}`);
      this.emit("snippetsChanged", null);
      return this.snippets;
    });

  deleteSnippet = (id: string) =>
    this.write(() => {
      this.snippets = this.snippets.filter((s) => s.id !== id);
      this.emit("snippetsChanged", null);
      return this.snippets;
    });

  listNotes = () => this.read(() => this.notes, "your notes");

  saveNote = (note: Note) =>
    this.write(() => {
      this.notes = upsert(this.notes, { ...note, updatedAt: Date.now() }, () => `n${this.nextId++}`);
      this.emit("notesChanged", null);
      return this.notes;
    });

  deleteNote = (id: string) =>
    this.write(() => {
      this.notes = this.notes.filter((n) => n.id !== id);
      this.emit("notesChanged", null);
      this.meetings.forget(id);
      return this.notes;
    });

  // Meetings. The pretending is in mockMeeting.ts.

  getMeetingState = () => this.answer(this.meetings.current, 10);
  startMeeting = (noteId: string | null) => this.write(() => this.meetings.start(noteId));
  pauseMeeting = () => this.write(() => this.meetings.pause());
  resumeMeeting = () => this.write(() => this.meetings.resume());
  stopMeeting = () => this.write(() => this.meetings.stop());
  extendMeeting = () => this.write(() => this.meetings.keep());
  keepRecording = () => this.write(() => this.meetings.keep());
  discardMeeting = (noteId: string) => this.write(() => this.meetings.discard(noteId));
  listMeetings = () => this.read(() => this.meetings.list(), "your meetings");
  getMeeting = (noteId: string) => this.read(() => this.meetings.get(noteId), "this meeting");
  getMeetingLines = (noteId: string, after: number) => this.read(() => this.meetings.lines(noteId, after), "the transcript");
  deleteMeetingLines = (noteId: string, from: number, to: number | null) => this.write(() => this.meetings.deleteLines(noteId, from, to));
  writeMeeting = (noteId: string) => this.write(() => this.meetings.write(noteId));
  cancelWriting = (noteId: string) => this.write(() => this.meetings.cancelWriting(noteId));
  saveWritten = (noteId: string, written: Written) => this.write(() => this.meetings.saveWritten(noteId, written));
  deleteMeetingAudio = (noteId: string) => this.write(() => this.meetings.deleteAudio(noteId));
  copyMeeting = (noteId: string, what: MeetingPart) => this.meetings.copy(noteId, what);
  listWriters = () => this.read(this.meetings.listWriters, "the writing models");
  downloadWriter = (id: string) => this.write(() => this.meetings.downloadWriter(id));
  cancelWriter = (id: string) => this.write(() => this.meetings.cancelWriter(id));
  deleteWriter = (id: string) => this.write(() => this.meetings.deleteWriter(id));

  // Everything else

  exportData = async () => {
    await wait(300);
    if (this.has("failSave")) throw fail("storage", "Could not write the file. Pick another folder.");
    return this.platform === "windows" ? "C:\\Users\\you\\Documents\\uttered-export.json" : "/home/you/Documents/uttered-export.json";
  };

  private clean(raw: string, category: Category, tone?: Tone) {
    const { cleanup, styles } = this.settings;
    return mockClean(raw, {
      cleanup,
      category,
      tone: tone ?? (category === "code" ? "formal" : styles[category]),
      dictionary: this.dictionary,
      snippets: this.snippets,
    });
  }

  previewCleanup = (raw: string, category: Category, tone?: Tone) => this.answer(() => this.clean(raw, category, tone), 20);

  appInfo = async () => ({
    version: "0.1.0",
    platform: this.platform,
    dataDir: this.platform === "windows" ? "C:\\Users\\you\\AppData\\Roaming\\Uttered" : "/home/you/.local/share/uttered",
    logPath: this.platform === "windows" ? "C:\\Users\\you\\AppData\\Local\\Uttered\\logs\\uttered.log" : "/home/you/.local/state/uttered/uttered.log",
  });

  private updateInfo = () => ({
    current: "0.1.0",
    latest: this.has("update") ? "0.2.0" : "0.1.0",
    newer: this.has("update"),
    url: "https://github.com/aashwatSingh/uttered/releases/latest",
  });

  checkForUpdates = async () => {
    await wait(600);
    if (this.has("fail")) throw fail("network", "Could not reach GitHub. Check your connection.");
    return this.updateInfo();
  };

  openExternal = async (url: string) => {
    this.opened.push(url);
    console.info(`Would open ${url}`);
  };

  openPage = async (page: string) => this.emit("navigate", { page });

  setBarSize = async (width: number, height: number) => {
    this.barSizes.push([width, height]);
    this.onBarSize?.(Math.min(560, Math.max(80, width)), Math.min(360, Math.max(24, height)));
  };

  setBarInteractive = async (interactive: boolean) => {
    this.barInteractive = interactive;
  };

  /** Keys work while the page has focus: the real shortcuts, or F8 to hold and F9 for hands-free. */
  private listenForKeys() {
    const matches = (slot: ShortcutSlot) => {
      const want = parts(this.settings.shortcuts[slot]).sort().join("+");
      return want === [...this.held].sort().join("+");
    };
    window.addEventListener(
      "keydown",
      (ev) => {
        const part = codeToPart(ev.code);
        if (this.capturing) {
          ev.preventDefault();
          this.held.add(part);
          this.captured.add(part);
          return;
        }
        if (ev.repeat) return;
        this.held.add(part);
        const live = this.session.kind === "listening" || this.session.kind === "arming";
        if (matches("cancel") && ["listening", "arming", "transcribing", "polishing"].includes(this.session.kind)) {
          ev.stopPropagation();
          void this.cancelSession();
        } else if (part === "F9" || matches("handsFree")) {
          ev.preventDefault();
          if (live && this.session.kind === "listening" && this.session.mode === "handsFree") void this.finishSession();
          else if (this.session.kind === "listening" || this.session.kind === "arming") this.setSession({ ...this.session, mode: "handsFree" });
          else void this.startSession("handsFree");
        } else if (part === "F8" || matches("hold")) {
          void this.startSession("hold");
        }
      },
      true,
    );
    window.addEventListener(
      "keyup",
      (ev) => {
        const part = codeToPart(ev.code);
        const wasHold = part === "F8" || matches("hold");
        this.held.delete(part);
        if (this.capturing) {
          if (this.held.size === 0 && this.captured.size) {
            const shortcut = joinParts(this.captured);
            this.captured.clear();
            this.emit("shortcutCaptured", { shortcut });
          }
          return;
        }
        if (wasHold && (this.session.kind === "listening" || this.session.kind === "arming") && this.session.mode === "hold") void this.finishSession();
      },
      true,
    );
    window.addEventListener("blur", () => this.held.clear());
  }
}

function upsert<T extends { id: string }>(list: T[], item: T, newId: () => string): T[] {
  if (!item.id) return [{ ...item, id: newId() }, ...list];
  return list.some((x) => x.id === item.id) ? list.map((x) => (x.id === item.id ? item : x)) : [item, ...list];
}

/** Puts text where the cursor is, the way a paste would. */
function typeInto(text: string): boolean {
  if (typeof document === "undefined") return false;
  const field = document.activeElement;
  const editable = field instanceof HTMLTextAreaElement || (field instanceof HTMLInputElement && ["text", "search", "url", "email"].includes(field.type));
  if (!editable || field.readOnly || field.disabled) return false;
  if (!document.execCommand?.("insertText", false, text)) {
    field.setRangeText(text, field.selectionStart ?? field.value.length, field.selectionEnd ?? field.value.length, "end");
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }
  return true;
}

