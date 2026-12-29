import type {
  AppError,
  AppInfo,
  Category,
  CleanupPreview,
  DeepPartial,
  DictionaryEntry,
  EventName,
  Events,
  HistoryEntry,
  HistoryPage,
  Microphone,
  Mode,
  ModelInfo,
  Note,
  Permissions,
  PolishTest,
  SessionState,
  Settings,
  ShortcutSlot,
  Snippet,
  Stats,
  Tone,
  UpdateInfo,
} from "./types";
import { MockApi } from "./mock";
import { tauriApi } from "./tauri";

export interface Api {
  readonly backend: "tauri" | "mock";
  on<E extends EventName>(event: E, fn: (payload: Events[E]) => void): () => void;

  getSettings(): Promise<Settings>;
  updateSettings(patch: DeepPartial<Settings>): Promise<Settings>;
  setPolishKey(key: string | null): Promise<Settings>;
  testPolish(): Promise<PolishTest>;
  validateShortcut(shortcut: string, slot: ShortcutSlot): Promise<{ ok: boolean; message: string | null }>;
  startShortcutCapture(): Promise<void>;
  stopShortcutCapture(): Promise<void>;

  listMicrophones(): Promise<Microphone[]>;
  startMicTest(): Promise<void>;
  stopMicTest(): Promise<void>;
  getPermissions(): Promise<Permissions>;
  requestPermission(which: "microphone" | "accessibility"): Promise<Permissions>;

  listModels(): Promise<ModelInfo[]>;
  downloadModel(id: string): Promise<ModelInfo[]>;
  cancelDownload(id: string): Promise<ModelInfo[]>;
  deleteModel(id: string): Promise<ModelInfo[]>;
  activateModel(id: string): Promise<ModelInfo[]>;

  getSession(): Promise<SessionState>;
  startSession(mode: Mode): Promise<void>;
  finishSession(): Promise<void>;
  cancelSession(): Promise<void>;
  /** Ends the session that a press on the shortcut page started. Leaves one alone that is meant for another program. */
  endShortcutCheck(): Promise<void>;
  undoCancel(): Promise<void>;
  dismissNotice(): Promise<void>;

  listHistory(query: string, before: number | null, limit: number): Promise<HistoryPage>;
  deleteHistory(ids: string[]): Promise<void>;
  clearHistory(): Promise<void>;
  retryHistory(id: string): Promise<HistoryEntry>;
  copyText(text: string): Promise<void>;
  pasteLast(): Promise<void>;
  getStats(): Promise<Stats>;

  listDictionary(): Promise<DictionaryEntry[]>;
  saveDictionaryEntry(entry: DictionaryEntry): Promise<DictionaryEntry[]>;
  deleteDictionaryEntry(id: string): Promise<DictionaryEntry[]>;
  importWords(text: string): Promise<{ added: number; skipped: number }>;

  listSnippets(): Promise<Snippet[]>;
  saveSnippet(snippet: Snippet): Promise<Snippet[]>;
  deleteSnippet(id: string): Promise<Snippet[]>;

  listNotes(): Promise<Note[]>;
  saveNote(note: Note): Promise<Note[]>;
  deleteNote(id: string): Promise<Note[]>;

  exportData(): Promise<string | null>;
  previewCleanup(raw: string, category: Category, tone?: Tone): Promise<CleanupPreview>;
  appInfo(): Promise<AppInfo>;
  checkForUpdates(): Promise<UpdateInfo>;
  openExternal(url: string): Promise<void>;

  /** From the bar: bring the main window forward on a page. */
  openPage(page: string): Promise<void>;
  setBarSize(width: number, height: number): Promise<void>;
  setBarInteractive(interactive: boolean): Promise<void>;
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
    __utteredMock?: MockApi;
  }
}

function pick(): Api {
  if (typeof window === "undefined") return new MockApi("");
  if (window.__TAURI_INTERNALS__) return tauriApi;
  // The browser preview shows the bar in a frame. Both share one pretend backend.
  try {
    const shared = window.parent !== window ? window.parent.__utteredMock : undefined;
    if (shared) return shared;
  } catch {
    // A frame on another origin. Use our own.
  }
  window.__utteredMock = new MockApi(window.location.search);
  return window.__utteredMock;
}

export const api: Api = pick();

/** Turns anything a command can reject with into words for a person. */
export function errorMessage(error: unknown): string {
  if (typeof error === "string" && error.trim()) return error;
  if (error && typeof error === "object" && "message" in error) {
    const message = String((error as AppError).message ?? "").trim();
    if (message) return message;
  }
  return "Something went wrong. Try again.";
}
