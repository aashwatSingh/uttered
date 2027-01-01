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

export type NoticeAction = "openSettings" | "openPolish" | "openModels" | "openPermissions" | "openMeetings" | "retry";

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
  meetings: MeetingSettings;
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

// Meetings. See docs/MEETINGS.md.

export type Side = "you" | "them";

export type MeetingWarning =
  | "youSilent"
  | "themSilent"
  | "youLost"
  | "themLost"
  | "diskLow"
  | "nobodyTalking"
  | "callOver"
  | "nearLimit"
  | "behind";

/** Why a recording ended. */
export type MeetingEnd = "stopped" | "limit" | "quiet" | "callOver" | "asleep" | "diskFull" | "cutOff";

export type MeetingState =
  | { kind: "idle" }
  | { kind: "starting"; noteId: string }
  | {
      kind: "recording";
      noteId: string;
      startedAt: number;
      /** How much is recorded, without the pauses. */
      recordedMs: number;
      paused: boolean;
      dictating: boolean;
      talking: Record<Side, boolean>;
      warning: MeetingWarning | null;
      /** When it will stop by itself, if that is near. */
      endsAt: number | null;
    }
  /** The last words. `done` goes from 0 to 1. */
  | { kind: "finishing"; noteId: string; done: number; ended: MeetingEnd | null };

export type Recording = Extract<MeetingState, { kind: "recording" }>;

export type MeetingStatus = "recording" | "transcribing" | "waiting" | "writing" | "ready" | "failed";

export interface Meeting {
  noteId: string;
  startedAt: number;
  durationMs: number;
  status: MeetingStatus;
  progress: number | null;
  error: string | null;
  hasAudio: boolean;
  written: Written | null;
  writtenBy: string | null;
  /** The person changed the summary. */
  edited: boolean;
  /** Null while it is being recorded. */
  ended: MeetingEnd | null;
  /** The microphone hears the loudspeakers, so what they said is heard twice. */
  speakers: boolean;
  /** `unwritten`: it was recorded, and its sound went before it was written down. */
  missing: { side: Side; fromMs: number; toMs: number; unwritten: boolean }[];
  /** Writing down stopped here because something failed. Null once it is complete, and while it goes on. */
  unwrittenFromMs: number | null;
  /** When the sound is deleted by itself. Null without sound. */
  audioUntil: number | null;
  /** The title its note was given. With another one, the note stays when the meeting is deleted. */
  autoTitle: string;
}

export interface Written {
  summary: string[];
  decisions: WrittenItem[];
  actions: WrittenItem[];
  questions: WrittenItem[];
}

export interface WrittenItem {
  text: string;
  owner: string | null;
  due: string | null;
  /** The numbers of the lines it came from. */
  from: number[];
}

/** What a mark in the transcript stands for. */
export type MarkKind = "paused" | "dictated" | "asleep" | "device";

export interface Line {
  /** From 1 upwards, in the order they arrived. Show them by `startMs`. */
  n: number;
  side: Side | "mark";
  startMs: number;
  endMs: number;
  /** For a mark: a MarkKind. */
  text: string;
  /** The other side, heard a second time through the loudspeakers. Left out unless asked for. */
  echo: boolean;
}

export interface MeetingSettings {
  /** The person has read that the others must be told. */
  told: boolean;
  keepAudioDays: 0 | 7 | 30;
  maxHours: 1 | 2 | 3;
  /** The id of a writing model, or "auto". */
  writer: string;
}

/** A model that writes the summary. */
export interface Writer {
  id: string;
  name: string;
  description: string;
  downloadBytes: number;
  diskBytes: number;
  state: ModelInfo["state"];
  recommended: boolean;
}

export type MeetingPart = "all" | "summary" | "transcript";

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
  meeting: MeetingState;
  /** 0 to 1 for each side, ten times a second while a meeting is recorded. */
  meetingLevel: Record<Side, number>;
  /** Everything after this line is new, changed or gone. */
  meetingLines: { noteId: string; after: number };
  meetingsChanged: null;
}

export type EventName = keyof Events;
