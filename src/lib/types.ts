// Mirror of docs/CONTRACT.md. The Rust side lives in src-tauri/src/model.rs.

export type Mode = "hold" | "handsFree" | "command";

export type NoticeCode =
  | "nothingHeard"
  | "tooShort"
  | "micMissing"
  | "micBlocked"
  | "micLost"
  | "micSilent"
  | "modelMissing"
  | "modelFailed"
  | "accessibility"
  | "polishFailed"
  | "polishNotSetUp"
  | "micFallback"
  | "noSelection"
  | "busy"
  | "internal";

export type NoticeAction = "openSettings" | "openPolish" | "openModels" | "openPermissions" | "retry";

export type CopiedReason =
  | "noTextField"
  | "insertFailed"
  | "passwordField"
  | "elevatedWindow"
  | "focusChanged"
  | "selectionChanged"
  | "micLost"
  | "noPasteTool";

export type SessionState =
  | { kind: "idle" }
  | { kind: "arming"; mode: Mode }
  | { kind: "listening"; mode: Mode; startedAt: number; warnLimit: boolean }
  | { kind: "transcribing"; mode: Mode }
  | { kind: "polishing"; mode: Mode }
  | { kind: "inserted"; words: number; entryId: string }
  | { kind: "copied"; text: string; entryId: string; reason: CopiedReason }
  | { kind: "cancelled"; canUndo: boolean }
  | { kind: "notice"; code: NoticeCode; message: string; action?: NoticeAction | null; entryId?: string | null };

export type SessionKind = SessionState["kind"];

export interface Level {
  rms: number;
  bands: number[];
}

export interface ModelProgress {
  id: string;
  receivedBytes: number;
  totalBytes: number;
  phase: "downloading" | "verifying" | "unpacking" | "done" | "failed" | "cancelled";
  error?: string | null;
}

export type Tone = "formal" | "casual" | "veryCasual";
export type Category = "personal" | "work" | "email" | "code" | "other";
export type ToneCategory = Exclude<Category, "code">;
export type CleanupLevel = "none" | "light" | "medium" | "high";
export type PolishProvider = "ollama" | "openai" | "anthropic" | "custom";
export type ShortcutSlot = "hold" | "handsFree" | "command" | "pasteLast" | "cancel";
export type HistoryKeep = "forever" | "30d" | "24h" | "never";
export type Theme = "system" | "light" | "dark";

export interface Settings {
  shortcuts: Record<ShortcutSlot, string>;
  doubleTapHandsFree: boolean;
  microphoneId: string | null;
  modelId: string;
  language: string;
  bar: { visible: "always" | "whileDictating"; position: "bottom" | "top" };
  sounds: boolean;
  soundVolume: number;
  pauseMedia: boolean;
  quietInCalls: boolean;
  launchAtLogin: boolean;
  showInDock: boolean;
  theme: Theme;
  cleanup: {
    level: CleanupLevel;
    removeFillers: boolean;
    backtrack: boolean;
    lists: boolean;
    spokenPunctuation: boolean;
    numbers: boolean;
    pressEnterCommand: boolean;
  };
  polish: {
    enabled: boolean;
    provider: PolishProvider;
    baseUrl: string;
    model: string;
    hasKey: boolean;
    timeoutMs: number;
  };
  styles: Record<ToneCategory, Tone>;
  appOverrides: AppOverride[];
  history: { keep: HistoryKeep; keepAudio: boolean };
  restoreClipboard: boolean;
  keepMicReady: boolean;
  checkForUpdates: boolean;
  onboarded: boolean;
}

export interface AppOverride {
  app: string;
  category: Category;
}

export type EditKind =
  | "filler"
  | "backtrack"
  | "punctuation"
  | "dictionary"
  | "snippet"
  | "list"
  | "number"
  | "style"
  | "polish";

export interface Edit {
  kind: EditKind;
  from: string;
  to: string;
  /** Where `from` starts in the raw text. Missing on polish and old entries. */
  at?: number;
}

export interface HistoryEntry {
  id: string;
  createdAt: number;
  raw: string;
  text: string;
  app: string | null;
  category: Category;
  mode: Mode;
  durationMs: number;
  words: number;
  modelId: string;
  polished: boolean;
  status: "ok" | "failed" | "cancelled";
  error: string | null;
  hasAudio: boolean;
  edits: Edit[];
}

export interface Stats {
  totalWords: number;
  wordsToday: number;
  averageWpm: number;
  dayStreak: number;
  minutesSaved: number;
  perDay: { day: string; words: number }[];
}

export interface DictionaryEntry {
  id: string;
  word: string;
  soundsLike: string[];
  starred: boolean;
  source: "manual" | "learned";
  createdAt: number;
}

export interface Snippet {
  id: string;
  trigger: string;
  expansion: string;
  createdAt: number;
}

export interface Note {
  id: string;
  title: string;
  body: string;
  updatedAt: number;
  pinned: boolean;
}

export type Score = 1 | 2 | 3 | 4 | 5;

export interface ModelInfo {
  id: string;
  name: string;
  description: string;
  languages: string[];
  downloadBytes: number;
  diskBytes: number;
  speed: Score;
  accuracy: Score;
  recommended: boolean;
  state: "absent" | "downloading" | "ready" | "broken";
  active: boolean;
}

export interface Microphone {
  id: string;
  name: string;
  isDefault: boolean;
  bluetooth: boolean;
}

export type Platform = "macos" | "windows" | "linux";

export interface Permissions {
  microphone: "granted" | "denied" | "unknown";
  accessibility: "granted" | "denied" | "notNeeded";
  platform: Platform;
  displayServer: "x11" | "wayland" | null;
}

export interface UpdateInfo {
  current: string;
  latest: string | null;
  newer: boolean;
  url: string;
}

export interface AppInfo {
  version: string;
  platform: Platform;
  dataDir: string;
  logPath: string;
}

export interface AppError {
  code: string;
  message: string;
}

export interface HistoryPage {
  entries: HistoryEntry[];
  more: boolean;
}

export interface PolishTest {
  ok: boolean;
  ms: number;
  message: string;
}

export interface CleanupPreview {
  text: string;
  edits: Edit[];
}

export type DeepPartial<T> = T extends (infer U)[]
  ? U[]
  : T extends object
    ? { [K in keyof T]?: DeepPartial<T[K]> }
    : T;

export interface Events {
  session: SessionState;
  level: Level;
  partial: { text: string };
  modelProgress: ModelProgress;
  historyChanged: null;
  dictionaryChanged: null;
  snippetsChanged: null;
  notesChanged: null;
  settingsChanged: Settings;
  permissionsChanged: Permissions;
  updateAvailable: UpdateInfo;
  navigate: { page: string };
  shortcutCaptured: { shortcut: string };
}

export type EventName = keyof Events;
