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
  | { kind: "notice"; code: NoticeCode; message: string; action?: "openSettings" | "openPolish" | "openModels" | "openPermissions" | "openMeetings" | "retry"; entryId?: string };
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
| `historyChanged`, `dictionaryChanged`, `snippetsChanged`, `notesChanged`, `meetingsChanged` | `null` |
| `meeting` | `MeetingState`: on every change, and once a second while recording |
| `meetingLevel` | `{ you: number, them: number }`: 0..1, 10 per second, only while recording |
| `meetingLines` | `{ noteId: string, after: number }`: every line after this number may be new, changed or gone |
| `settingsChanged` | `Settings` |
| `updateAvailable` | `UpdateInfo` |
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
  quietInCalls: boolean;      // default true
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
  meetings: { told: boolean; keepAudioDays: 0 | 7 | 30; maxHours: 1 | 2 | 3; writer: string };   // told: the person has read that the others must be told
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
// Meetings. The rules are in MEETINGS.md. A meeting belongs to the note with the same id.
type Side = "you" | "them";
type MeetingEnd = "stopped" | "limit" | "quiet" | "callOver" | "asleep" | "diskFull" | "cutOff";
type MeetingWarning = "youSilent" | "themSilent" | "youLost" | "themLost" | "diskLow" | "nobodyTalking" | "callOver" | "nearLimit" | "behind";
type MeetingState =
  | { kind: "idle" }
  | { kind: "starting"; noteId: string }
  | { kind: "recording"; noteId: string; startedAt: number; recordedMs: number; paused: boolean; dictating: boolean; talking: { you: boolean; them: boolean }; warning: MeetingWarning | null; endsAt: number | null }   // recordedMs: without the pauses; endsAt: when it will stop by itself, if that is near
  | { kind: "finishing"; noteId: string; done: number; ended: MeetingEnd | null };   // the last words, done from 0 to 1
interface Meeting { noteId: string; startedAt: number; durationMs: number; status: "recording" | "transcribing" | "waiting" | "writing" | "ready" | "failed"; progress: number | null; error: string | null; hasAudio: boolean; written: Written | null; writtenBy: string | null; edited: boolean; ended: MeetingEnd | null; speakers: boolean; missing: { side: Side; fromMs: number; toMs: number; unwritten: boolean }[]; unwrittenFromMs: number | null; audioUntil: number | null; autoTitle: string }   // unwritten: recorded, but not written down; unwrittenFromMs: where writing down stopped because it failed; audioUntil: when the sound is deleted by itself, or up to a day later; autoTitle: with another title, the note stays when its meeting is discarded
interface Written { summary: string[]; decisions: WrittenItem[]; actions: WrittenItem[]; questions: WrittenItem[] }
interface WrittenItem { text: string; owner: string | null; due: string | null; from: number[] }   // from: the numbers of the lines it came from
interface Writer { id: string; name: string; description: string; downloadBytes: number; diskBytes: number; state: "absent" | "downloading" | "ready" | "broken"; recommended: boolean }   // a model that writes summaries
interface Line { n: number; side: Side | "mark"; startMs: number; endMs: number; text: string; echo: boolean }   // n from 1, in the order of arrival: show by startMs. The text of a mark is "paused", "dictated", "asleep" or "device"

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
| `end_shortcut_check` | | cancels and tidies up, but only while Uttered itself is in front |
| `list_history` | `{ query: string, before: number \| null, limit: number }` | `{ entries: HistoryEntry[], more: boolean }` |
| `delete_history` | `{ ids: string[] }` | |
| `clear_history` | | |
| `retry_history` | `{ id }` | `HistoryEntry` |
| `copy_text` | `{ text }` | |
| `paste_last` | | |
| `get_stats` | | `Stats` |
| `list_dictionary`, `save_dictionary_entry`, `delete_dictionary_entry` | | `DictionaryEntry[]` |
| `list_snippets`, `save_snippet`, `delete_snippet` | | `Snippet[]` |
| `list_notes`, `save_note`, `delete_note` | | `Note[]`; deleting a note stops and deletes its meeting |
| `get_meeting_state` | | `MeetingState` |
| `start_meeting` | `{ noteId: string \| null }` | the id of the note, a new one for null. Returns once both sides record, or rejects with `meetingBusy`, `meetingNoModel`, `meetingNoSpace`, `meetingNoSound`, `micMissing`, `micBlocked`, `disk` or `cancelled` |
| `pause_meeting`, `resume_meeting`, `stop_meeting` | | never wait |
| `extend_meeting` | | one more hour, once |
| `keep_recording` | | the answer to `nobodyTalking` and `callOver` |
| `discard_meeting` | `{ noteId }` | stops if needed and deletes lines and sound; the note stays if anything was typed in it |
| `list_meetings` | | `Meeting[]` without `written` |
| `get_meeting` | `{ noteId }` | `Meeting \| null` |
| `get_meeting_lines` | `{ noteId, after: number }` | `Line[]`; 0 means all |
| `delete_meeting_lines` | `{ noteId, from: number, to: number \| null }` | `Meeting`. With null: line `from`, every line that starts at the same time or later, and the sound from there |
| `write_meeting` | `{ noteId }` | writes the summary, now or when its turn comes, and finishes a recognition that failed first. Rejects with `meetingNoWriter`, `meetingBusy` or `meetingNoModel` |
| `cancel_writing` | `{ noteId }` | an earlier summary stays |
| `list_writers`, `download_writer`, `cancel_writer`, `delete_writer` | `{ id }` except list | `Writer[]`, empty if this computer cannot write summaries. Progress comes as `modelProgress`, and `settingsChanged` once the list is up to date |
| `save_written` | `{ noteId, written: Written }` | `Meeting`, with `edited` true |
| `delete_meeting_audio` | `{ noteId }` | `Meeting` |
| `copy_meeting` | `{ noteId, what: "all" \| "summary" \| "transcript" }` | puts Markdown on the clipboard |
| `import_words` | `{ text: string }` one per line or CSV | `{ added: number, skipped: number }` |
| `export_data` | | path of a JSON file, or null if cancelled |
| `preview_cleanup` | `{ raw: string, category: Category, tone?: Tone }` | `{ text: string, edits: Edit[] }` |
| `app_info` | | `{ version, platform, dataDir, logPath }` |
| `check_for_updates` | | `UpdateInfo`; never downloads or installs anything |
| `set_bar_size` | `{ width: number, height: number }` | bar window only; logical pixels, clamped to 80..560 by 24..360, anchor edge stays put |
| `set_bar_interactive` | `{ interactive: boolean }` | bar window only; false lets clicks through |
| `open_external` | `{ url }` only https on an allow list | |

Save commands take the whole object, named after its kind: `{ entry }`, `{ snippet }`, `{ note }`. An empty `id` means create. Delete commands take `{ id }`.

`navigate` is lost if the main window's page has not loaded yet, so a newly created window is opened at `index.html#/<page>` instead, for example `#/settings/models`.
`navigate` to `notes/record` opens the words about telling the others. It never starts a recording by itself.
While a meeting is recorded the bar window is shown whatever `bar.visible` says, takes clicks all the time and is no larger than what it draws. It never takes the keyboard.
The bar must receive pointer hover while it is not focused, or the resting pill cannot open.

## Shortcut strings

Parts joined by `+`, order fixed: `Fn`, `Ctrl`, `Alt`, `Shift`, `Meta`, then at most one key (`Space`, `A`, `F5`, `Escape`, ...). Sided modifiers are allowed: `AltRight`. Modifier-only shortcuts are valid.
Defaults: macOS hold `Fn`, hands-free `Fn+Space`, command `Fn+Ctrl`, paste last `Ctrl+Meta+V`. Windows and Linux hold `Ctrl+Meta`, hands-free `Ctrl+Meta+Space`, command `Ctrl+Alt+Meta`, paste last `Alt+Shift+V`. Cancel is `Escape` and is only listened to during a session.

## Command line

`uttered --self-test` opens no window. It loads the native speech library, opens a database in a temporary folder, runs one clean-up, prints one line per check and exits 0, or 1 if any check failed. Installer builds run it.
`UTTERED_FAKE_AUDIO=/path.wav` replaces the microphone. Debug builds and `--self-test` only.
`UTTERED_FAKE_MEETING=/folder` replaces both sides of a meeting by `you.wav` and `them.wav` in that folder. `UTTERED_FAKE_MEETING_SPEED=4` plays them four times faster. Debug and test builds only.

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
