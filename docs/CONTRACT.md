# Contract between the parts

All JSON is camelCase. Rust types use `#[serde(rename_all = "camelCase")]`. Times are Unix milliseconds. Ids are strings.
TypeScript mirror: `src/lib/types.ts`. Rust mirror: `src-tauri/src/model.rs`.

## Session states (event `session`)

```ts
type Mode = "hold" | "handsFree" | "command";
type SessionState =
  | { kind: "idle" }
  | { kind: "arming"; mode: Mode }                       // mic opening
  | { kind: "listening"; mode: Mode; startedAt: number; warnLimit: boolean }
  | { kind: "transcribing"; mode: Mode }
  | { kind: "polishing"; mode: Mode }
  | { kind: "inserted"; words: number; entryId: string } // shown ~1.2 s, then idle
  | { kind: "copied"; text: string; entryId: string; reason: CopiedReason } // stays until dismissed or 8 s
  | { kind: "cancelled"; canUndo: boolean }              // shown ~4 s with Undo
  | { kind: "notice"; code: NoticeCode; message: string; action?: "openSettings" | "openPolish" | "openModels" | "openPermissions" | "retry"; entryId?: string };
type CopiedReason = "noTextField" | "insertFailed" | "passwordField" | "elevatedWindow" | "focusChanged" | "selectionChanged" | "micLost" | "noPasteTool";
type NoticeCode = "nothingHeard" | "tooShort" | "micMissing" | "micBlocked" | "micLost" | "micSilent" | "modelMissing" | "modelFailed" | "accessibility" | "polishFailed" | "polishNotSetUp" | "micFallback" | "noSelection" | "busy" | "internal";
```

For `passwordField` the `text` is empty and `entryId` is empty: nothing about that session is stored or shown.
`polishFailed` and `micFallback` are side notices: the text is still inserted, and the notice follows `inserted`.

Rules: exactly one session at a time. Every path returns to `idle`. A press while `transcribing` queues a new session rather than being dropped.

## Other events

| Event | Payload |
|---|---|
| `level` | `{ rms: number, bands: number[] }`: 0..1, 16 bands, about 30 per second, only while listening |
| `partial` | `{ text: string }`: optional live preview |
| `modelProgress` | `{ id, receivedBytes, totalBytes, phase: "downloading" \| "verifying" \| "unpacking" \| "done" \| "failed" \| "cancelled", error?: string }` |
| `historyChanged`, `dictionaryChanged`, `snippetsChanged`, `notesChanged` | `null` |
| `settingsChanged` | `Settings` |
| `updateAvailable` | `UpdateInfo` |
| `accountChanged` | `Account` |
| `permissionsChanged` | `Permissions` |
| `navigate` | `{ page: string }`: tray and bar ask the main window to open a page |

## Types

```ts
interface Settings {
  shortcuts: { hold: string; handsFree: string; command: string; pasteLast: string; cancel: string };
  doubleTapHandsFree: boolean;      // double tap of the hold key starts hands-free
  microphoneId: string | null;      // null = system default
  modelId: string;                  // active speech model
  language: string;                 // "auto" or BCP-47
  bar: { visible: "always" | "whileDictating"; position: "bottom" | "top" };
  sounds: boolean; soundVolume: number;           // 0..1
  pauseMedia: boolean;
  launchAtLogin: boolean; showInDock: boolean;
  theme: "system" | "light" | "dark";
  cleanup: { level: "none" | "light" | "medium" | "high"; removeFillers: boolean; backtrack: boolean; lists: boolean; spokenPunctuation: boolean; numbers: boolean; pressEnterCommand: boolean };
  polish: { enabled: boolean; provider: "ollama" | "openai" | "anthropic" | "custom"; baseUrl: string; model: string; hasKey: boolean; timeoutMs: number };
  styles: { personal: Tone; work: Tone; email: Tone; other: Tone };
  appOverrides: { app: string; category: Category }[];
  history: { keep: "forever" | "30d" | "24h" | "never"; keepAudio: boolean };
  restoreClipboard: boolean;
  keepMicReady: boolean;            // default false. Holds the mic open for pre-roll; never on Bluetooth
  checkForUpdates: boolean;         // default true. One request a day to the GitHub releases API
  onboarded: boolean;
}
type Tone = "formal" | "casual" | "veryCasual";
type Category = "personal" | "work" | "email" | "code" | "other";

interface HistoryEntry { id: string; createdAt: number; raw: string; text: string; app: string | null; category: Category; mode: Mode; durationMs: number; words: number; modelId: string; polished: boolean; status: "ok" | "failed" | "cancelled"; error: string | null; hasAudio: boolean; edits: Edit[] }
interface Edit { kind: "filler" | "backtrack" | "punctuation" | "dictionary" | "snippet" | "list" | "number" | "style" | "polish"; from: string; to: string; at?: number }   // at: where `from` starts in raw, as a JavaScript string index; missing on polish and old entries
interface Stats { totalWords: number; wordsToday: number; averageWpm: number; dayStreak: number; minutesSaved: number; perDay: { day: string; words: number }[] } // last 84 days
interface DictionaryEntry { id: string; word: string; soundsLike: string[]; starred: boolean; source: "manual" | "learned"; createdAt: number }
interface Snippet { id: string; trigger: string; expansion: string; createdAt: number }
interface Note { id: string; title: string; body: string; updatedAt: number; pinned: boolean }
interface ModelInfo { id: string; name: string; description: string; languages: string[]; downloadBytes: number; diskBytes: number; speed: 1|2|3|4|5; accuracy: 1|2|3|4|5; recommended: boolean; state: "absent" | "downloading" | "ready" | "broken"; active: boolean }
interface Microphone { id: string; name: string; isDefault: boolean; bluetooth: boolean }
interface Permissions { microphone: "granted" | "denied" | "unknown"; accessibility: "granted" | "denied" | "notNeeded"; platform: "macos" | "windows" | "linux"; displayServer: "x11" | "wayland" | null }
interface UpdateInfo { current: string; latest: string | null; newer: boolean; url: string }   // url = release page
type Provider = "github" | "google";
type Account =
  | { state: "unavailable" }                                     // built without a sign-in service
  | { state: "signedOut" }
  | { state: "inBrowser"; provider: Provider }                   // waiting for the person's browser
  | { state: "codeSent"; provider: Provider; email: string; resendAt: number; expiresAt: number; triesLeft: number }
  | { state: "signedIn"; provider: Provider; email: string; name: string; since: number };
interface AppError { code: string; message: string }   // every command rejects with this
```

## Commands

| Command | Arguments | Returns |
|---|---|---|
| `get_settings` | | `Settings` |
| `update_settings` | `{ patch: DeepPartial<Settings> }` | `Settings` |
| `set_polish_key` | `{ key: string \| null }` | `Settings` (key goes in the OS keychain, never in the file) |
| `test_polish` | | `{ ok: boolean, ms: number, message: string }` |
| `validate_shortcut` | `{ shortcut: string, slot: string }` | `{ ok: boolean, message: string \| null }` |
| `start_shortcut_capture`, `stop_shortcut_capture` | | emits `shortcutCaptured` `{ shortcut }`; global shortcuts are off meanwhile |
| `list_microphones` | | `Microphone[]` |
| `start_mic_test`, `stop_mic_test` | | emits `level` |
| `get_permissions` | | `Permissions` |
| `request_permission` | `{ which: "microphone" \| "accessibility" }` | `Permissions` |
| `list_models`, `download_model`, `cancel_download`, `delete_model`, `activate_model` | `{ id }` except list | `ModelInfo[]` |
| `get_session` | | `SessionState` |
| `start_session` | `{ mode: Mode }` | |
| `finish_session`, `cancel_session`, `undo_cancel`, `dismiss_notice` | | |
| `list_history` | `{ query: string, before: number \| null, limit: number }` | `{ entries: HistoryEntry[], more: boolean }` |
| `delete_history` | `{ ids: string[] }` | |
| `clear_history` | | |
| `retry_history` | `{ id }` | `HistoryEntry` |
| `copy_text` | `{ text }` | |
| `paste_last` | | |
| `get_stats` | | `Stats` |
| `list_dictionary`, `save_dictionary_entry`, `delete_dictionary_entry` | | `DictionaryEntry[]` |
| `list_snippets`, `save_snippet`, `delete_snippet` | | `Snippet[]` |
| `list_notes`, `save_note`, `delete_note` | | `Note[]` |
| `import_words` | `{ text: string }` one per line or CSV | `{ added: number, skipped: number }` |
| `export_data` | | path of a JSON file, or null if cancelled |
| `preview_cleanup` | `{ raw: string, category: Category, tone?: Tone }` | `{ text: string, edits: Edit[] }` |
| `app_info` | | `{ version, platform, dataDir, logPath }` |
| `check_for_updates` | | `UpdateInfo`; never downloads or installs anything |
| `get_account` | | `Account` |
| `start_sign_in` | `{ provider: Provider }` | `Account`; opens the system browser |
| `verify_code` | `{ code: string }` | `Account`, or rejects with `wrongCode`, `codeExpired`, `tooManyTries` or `offline` |
| `resend_code`, `cancel_sign_in`, `sign_out`, `delete_account` | | `Account` |
| `set_bar_size` | `{ width: number, height: number }` | bar window only; logical pixels, clamped to 80..560 by 24..360, anchor edge stays put |
| `set_bar_interactive` | `{ interactive: boolean }` | bar window only; false lets clicks through |
| `open_external` | `{ url }` only https on an allow list | |

Save commands take the whole object, named after its kind: `{ entry }`, `{ snippet }`, `{ note }`. An empty `id` means create. Delete commands take `{ id }`.

`navigate` is lost if the main window's page has not loaded yet, so a newly created window is opened at `index.html#/<page>` instead, for example `#/settings/models`.
The bar must receive pointer hover while it is not focused, or the resting pill cannot open.

## Shortcut strings

Parts joined by `+`, order fixed: `Fn`, `Ctrl`, `Alt`, `Shift`, `Meta`, then at most one key (`Space`, `A`, `F5`, `Escape`, ...). Sided modifiers are allowed: `AltRight`. Modifier-only shortcuts are valid.
Defaults: macOS hold `Fn`, hands-free `Fn+Space`, command `Fn+Ctrl`, paste last `Ctrl+Meta+V`. Windows and Linux hold `Ctrl+Meta`, hands-free `Ctrl+Meta+Space`, command `Ctrl+Alt+Meta`, paste last `Alt+Shift+V`. Cancel is `Escape` and is only listened to during a session.

## Command line

`uttered --self-test` opens no window. It loads the native speech library, opens a database in a temporary folder, runs one clean-up, prints one line per check and exits 0, or 1 if any check failed. Installer builds run it.
`UTTERED_FAKE_AUDIO=/path.wav` replaces the microphone. Debug builds and `--self-test` only.

## Rust crates

```rust
// crates/text (no I/O, no async, no platform code)
pub fn clean(raw: &str, opts: &CleanOptions) -> CleanResult;   // never panics, always terminates in linear-ish time
pub struct CleanResult { pub text: String, pub edits: Vec<Edit>, pub press_enter: bool }
// CleanOptions: cleanup flags, tone, category, dictionary, snippets, language, terminal: bool
pub fn join(before: Option<&str>, text: &str, after: Option<&str>, opts: &CleanOptions) -> String; // spacing, capitals and final stop at the cursor (I13, I14). None = could not be read. Shell reads the surroundings and calls this last

// crates/engine
pub trait Recognizer: Send { fn transcribe(&mut self, pcm16k: &[f32], hints: &Hints) -> Result<Transcript, EngineError>; }
pub struct Recorder;      // open/start/stop, pre-roll, level callback, device-lost callback, spools to a WAV file
pub struct ModelStore;    // catalogue, resumable download, SHA-256 check, safe unpack, delete
pub fn load(model: &InstalledModel) -> Result<Box<dyn Recognizer>, EngineError>;
```

## Look

Derived from the owner's own projects Amended and Linecheck. Newsreader for text, Plex Mono for labels and numbers, black, white and true greys, ink buttons, pill controls, hairline rules.
Behind it, Linecheck's water in black and white: it follows the pointer, ripples on a click, and rests when nobody is looking or there is no graphics card.
A light and dark switch in the top bar. Every colour and the water fade together in 0.2 seconds.
Pink always means *what you said*. Blue always means *what was written*. Nothing else has a colour.
