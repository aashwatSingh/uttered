import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import type { Api } from "./api";

const call = <T>(command: string, args?: Record<string, unknown>) => invoke<T>(command, args);

export const tauriApi: Api = {
  backend: "tauri",

  on(event, fn) {
    let stopped = false;
    let stop: (() => void) | undefined;
    listen(event, (message) => fn(message.payload as never))
      .then((unlisten) => {
        if (stopped) unlisten();
        else stop = unlisten;
      })
      .catch((error) => console.error(`Could not listen for ${event}`, error));
    return () => {
      stopped = true;
      stop?.();
    };
  },

  getSettings: () => call("get_settings"),
  updateSettings: (patch) => call("update_settings", { patch }),
  setPolishKey: (key) => call("set_polish_key", { key }),
  testPolish: () => call("test_polish"),
  validateShortcut: (shortcut, slot) => call("validate_shortcut", { shortcut, slot }),
  startShortcutCapture: () => call("start_shortcut_capture"),
  stopShortcutCapture: () => call("stop_shortcut_capture"),

  listMicrophones: () => call("list_microphones"),
  startMicTest: () => call("start_mic_test"),
  stopMicTest: () => call("stop_mic_test"),
  getPermissions: () => call("get_permissions"),
  requestPermission: (which) => call("request_permission", { which }),

  listModels: () => call("list_models"),
  downloadModel: (id) => call("download_model", { id }),
  cancelDownload: (id) => call("cancel_download", { id }),
  deleteModel: (id) => call("delete_model", { id }),
  activateModel: (id) => call("activate_model", { id }),

  getSession: () => call("get_session"),
  startSession: (mode) => call("start_session", { mode }),
  finishSession: () => call("finish_session"),
  cancelSession: () => call("cancel_session"),
  endShortcutCheck: () => call("end_shortcut_check"),
  undoCancel: () => call("undo_cancel"),
  dismissNotice: () => call("dismiss_notice"),

  listHistory: (query, before, limit) => call("list_history", { query, before, limit }),
  deleteHistory: (ids) => call("delete_history", { ids }),
  clearHistory: () => call("clear_history"),
  retryHistory: (id) => call("retry_history", { id }),
  copyText: (text) => call("copy_text", { text }),
  pasteLast: () => call("paste_last"),
  getStats: () => call("get_stats"),

  listDictionary: () => call("list_dictionary"),
  saveDictionaryEntry: (entry) => call("save_dictionary_entry", { entry }),
  deleteDictionaryEntry: (id) => call("delete_dictionary_entry", { id }),
  importWords: (text) => call("import_words", { text }),

  listSnippets: () => call("list_snippets"),
  saveSnippet: (snippet) => call("save_snippet", { snippet }),
  deleteSnippet: (id) => call("delete_snippet", { id }),

  listNotes: () => call("list_notes"),
  saveNote: (note) => call("save_note", { note }),
  deleteNote: (id) => call("delete_note", { id }),

  exportData: () => call("export_data"),
  previewCleanup: (raw, category, tone) => call("preview_cleanup", { raw, category, tone: tone ?? null }),
  appInfo: () => call("app_info"),
  checkForUpdates: () => call("check_for_updates"),
  openExternal: (url) => call("open_external", { url }),

  // The shell hears this too, and shows the main window.
  openPage: (page) => emitTo("main", "navigate", { page }),
  setBarSize: (width, height) => call("set_bar_size", { width, height }),
  setBarInteractive: (interactive) => call("set_bar_interactive", { interactive }),
};
