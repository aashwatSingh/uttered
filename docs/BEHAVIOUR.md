# Uttered: how it must behave

Each line is one testable statement. **[0.1]** is required for the first release. **[later]** is wanted afterwards. Numbers are Uttered's own targets; where they differ from other products that is deliberate. Background: [how the category works](research/how-the-category-works.md). Edge cases: [research/edge-cases.md](research/edge-cases.md). Types and shortcut defaults: [CONTRACT.md](CONTRACT.md).

Words used here: **tap** = key released less than 300 ms after it went down. **Session** = one dictation or command from key press until the state is `idle` again.

## 1. Starting and stopping

- S1 [0.1] Holding the hold shortcut starts a session; releasing it stops recording and inserts the text.
- S2 [0.1] On key down the state becomes `arming` within 16 ms and the bar is visible within 50 ms. It becomes `listening` only when audio frames are arriving.
- S3 [0.1] The start sound (if on) plays when `listening` begins, not on key down. It is not picked up as speech.
- S4 [0.1] Audio from up to 300 ms before `listening` is kept when the microphone is already open (pre-roll). The first word is never clipped by Uttered.
- S5 [0.1] Recording continues for 150 ms after release so the last syllable is not cut.
- S6 [0.1] A tap with no second press inserts nothing. 400 ms after release it ends as `notice tooShort`, which says to hold the key while speaking. Letting go after holding, but before the microphone is open, gives the same code with a message that it was still starting.
- S7 [0.1] A second press within 400 ms of a tap's release starts hands-free (when `doubleTapHandsFree` is on). A third quick press cancels silently. With the setting off, two taps are two short presses.
- S8 [0.1] The hands-free shortcut starts hands-free; releasing keys does nothing; pressing it again, pressing the hold shortcut, or clicking Stop on the bar finishes.
- S9 [0.1] Pressing hands-free (or command) keys while a hold session started by a prefix of those keys is under 1 s old changes the mode of that session. It does not start a second one or cancel. (Windows/Linux: `Ctrl+Meta` then `Space` or `Alt`; macOS: `Fn` then `Space` or `Ctrl`.)
- S10 [0.1] A stop press within 500 ms of a hands-free start cancels, so an accidental double press inserts nothing.
- S11 [0.1] While a hold session is under 1 s old, pressing an unrelated key cancels it quietly and the keystroke reaches the app, so `Ctrl+Meta+Left` and similar still work. After 1 s, and always in hands-free, other typing does not cancel. Volume and mute keys never cancel.
- S12 [0.1] Escape, or the bar's Cancel button, during `arming`, `listening`, `transcribing` or `polishing` cancels: nothing is inserted, state is `cancelled`.
- S13 [0.1] Escape is captured only during a session. At all other times it reaches apps untouched.
- S14 [0.1] `cancelled` offers Undo for 4 s. Undo transcribes the saved audio of exactly that session and inserts it where the cursor is now.
- S15 [0.1] A cancelled recording of 500 ms or longer is kept in history as `cancelled` with audio (subject to history settings). Shorter ones are discarded and `canUndo` is false.
- S16 [0.1] Hands-free and hold sessions both stop at 20 minutes. At 19 minutes `warnLimit` is true. At 20 the audio is transcribed and inserted, never thrown away.
- S17 [0.1] A press while `transcribing`, `polishing` or inserting starts recording a new session at once; results are inserted in the order spoken. At most one is queued; a further press gives `notice busy`.
- S18 [0.1] Sleep, screen lock or user switch during `listening` ends the recording, saves it, and inserts nothing; the text is available in history.
- S19 [0.1] A key-up lost by the OS cannot leave the session stuck: if the hold keys are physically up (checked at least once per second, where the OS allows) the session finishes.
- S20 [0.1] Audio is written to disk while recording. If Uttered crashes or is killed, the next start recovers the recording into history with a Retry action.
- S21 [0.1] Key auto-repeat on a held shortcut has no effect.
- S22 [later] A mouse button can be bound to hold or hands-free.

## 2. The floating bar

- F1 [0.1] The bar never takes keyboard focus or activates Uttered, on click or on show. The target app's cursor stays where it was.
- F2 [0.1] It floats above normal and full-screen windows, on the screen that has the focused window (or the pointer if unknown), and follows when screens change.
- F3 [0.1] Bottom centre by default, 12 px above the Dock or taskbar; `position: top` moves it below the menu bar.
- F4 [0.1] With `visible: whileDictating` it is hidden when idle. With `always` it rests as a small pill; clicking it starts hands-free.
- F5 [0.1] `listening` shows a live waveform driven by `level` (about 30 updates per second) that visibly moves within 100 ms of speech and rests flat in silence. Hands-free also shows Stop and Cancel.
- F6 [0.1] `transcribing` and `polishing` show progress within 50 ms of release and keep Cancel.
- F7 [0.1] `inserted` shows for 1.2 s. `copied` stays 8 s or until dismissed, with the text, a Copy button and why. `cancelled` shows 4 s with Undo.
- F8 [0.1] Only one message shows at a time; a new session replaces any old message, except what was said at the start and what could not be saved: those wait until they have been seen.
- F9 [0.1] Transparent parts of the bar window pass clicks through to the app underneath.
- F10 [0.1] Reduced-motion and high-contrast settings are honoured; state is never shown by colour alone.
- F11 [later] The bar can be dragged and remembers its place per screen.
- F12 [0.1] When `arming` lasts more than 400 ms, the bar says Starting beside a turning ring, with no line and no clock, and screen readers hear it. When `listening` begins, the word goes and the live line (and the hands-free clock) are there within 150 ms. A microphone that opens sooner shows none of this. The pill keeps its size. With reduced motion the ring stands still.

## 3. Inserting text

- I1 [0.1] Text goes into the control that has focus when insertion happens. If the focused app changed since recording started, it goes to the current one, and history records the app the text landed in (style still follows Y1).
- I2 [0.1] Insertion is by clipboard paste. Multi-line and non-Latin text arrive exactly, on every keyboard layout (QWERTY, Dvorak, AZERTY, Cyrillic): the paste chord is sent so that the app receives Paste.
- I3 [0.1] Modifiers still physically held from the shortcut are released, or waited for (up to 1 s), before the paste chord is sent.
- I4 [0.1] With `restoreClipboard` on, the previous clipboard (text, and image and rich text where the OS allows) is put back no sooner than 500 ms after the paste chord, so slow apps paste the dictation and not the old clipboard. Remote desktop and virtual machine windows get 2 s.
- I5 [0.1] If anything else writes to the clipboard after Uttered did, Uttered does not overwrite it when restoring.
- I6 [0.1] A second dictation before restore happens keeps the user's original clipboard, not the first transcript.
- I7 [0.1] The transient paste is marked so clipboard history and cloud sync skip it (Windows and macOS conventions).
- I8 [0.1] No focused text field, or the OS says it cannot be written to: nothing is sent to the app; state is `copied` with `noTextField`, and the transcript stays on the clipboard. If field detection is impossible on a platform, Uttered pastes and keeps Paste last available.
- I9 [0.1] Password fields and macOS secure input: Uttered does not read the field, does not paste, and shows `copied`/`insertFailed` naming the reason.
  - A session is secret if a password field had the keyboard at any moment from the start of the recording to its end. Uttered asks at the start, about once a second while recording, and at the end, whichever way it ends: keys let go, Escape, a lost microphone, a locked screen or the time limit. Asking never delays a key press or release.
  - A secret session is never polished, saved, shown, copied or recovered after a crash, and its sound is deleted. If the file cannot be deleted, Uttered tries again for a few seconds and at the next start, and a note beside it keeps it out of history until no part of it is left.
  - A password field that gets the keyboard only after the recording ended does not make the words secret. It stops the paste: the text is kept in history and offered to copy, with the reason `focusChanged`.
  - If no app answered during the recording, or a program that runs as administrator was in front (Windows lets nobody look into those), the text is not sent to AI polish. Otherwise it is treated like any other text. If the first answer comes at insertion and names a password field, the session is secret.
- I10 [0.1] Terminals get the right chord (`Ctrl+Shift+V` in Linux terminals, `Cmd+V` on macOS, `Ctrl+V` in Windows Terminal) and never receive a trailing newline unless "press enter" was said. In a terminal, newlines added by clean-up (lists, paragraphs) are replaced by spaces, so no line runs by itself.
- I11 [0.1] Pasting into an elevated window on Windows from a normal Uttered fails: show `copied`/`insertFailed` with the advice to run Uttered as administrator.
- I12 [0.1] Paste last shortcut and tray item insert the last successful transcript again. It works after restart if history is kept. It waits for the shortcut keys to be released.
- I13 [0.1] When the text before the cursor is readable: add one space if it ends in a letter, digit or closing punctuation; add none at the start of a line or after an opening bracket or quote; lowercase the first letter when it continues a sentence (not for "I", acronyms or dictionary names); drop the final period when text follows mid-sentence.
- I14 [0.1] When it is not readable: capitalise normally and append one space, so that dictations in a row don't run together. Not in code and terminal apps, not after a newline or an opening bracket, and not in scripts written without spaces.
- I15 [0.1] A single-word or short fragment gets no added period ("yes", "npm install").
- I16 [0.1] A failed paste never loses text: it is in history and on the clipboard or behind a Copy button.
- I17 [0.1] Every inserted text can be removed with one Undo in the target app where the app supports it (one paste, not many).
- I18 [0.1] Linux Wayland: if no working paste tool exists, say which to install and use `copied`. Never claim `inserted`.
- I19 [later] A typing (keystroke) method for apps that refuse paste, chosen per app.

## 4. Clean-up

Level `none` inserts the recogniser's words with no rule changes (dictionary and snippets still apply). `light` adds fillers, self-corrections, spoken punctuation, lists and numbers. `medium` and `high` may rephrase only when AI polish is on; without it they behave as `light`.

- C1 [0.1] Removes "um", "uh", "er", "erm", "hmm" as fillers, fixing commas and capitals left behind. Never removes "like", "you know" or "actually" when they carry meaning.
- C2 [0.1] Collapses stutters ("the the", "I I think") but keeps legitimate doubles ("that that", "had had", "very very").
- C3 [0.1] Self-correction: "at 2, actually 3" gives "at 3". "Scratch that" removes the sentence or clause just before it. "I mean" and "no wait" replace the matching phrase. "I actually liked it" is unchanged. When unsure, keep the words.
- C4 [0.1] Spoken punctuation: period, full stop, comma, question mark, exclamation mark/point, colon, semicolon, dash, open/close quote, open/close parenthesis, new line, new paragraph. "The trial period ended" and "remove the comma" stay words.
- C5 [0.1] Lists: "first ... second ... third" or "one ... two ..." with at least two items becomes a numbered list without the spoken markers. "One or two of them" does not.
- C6 [0.1] Numbers: digits for 10 and above, times ("three thirty pm" to "3:30 pm"), dates, money, percentages, decimals. Words stay for small counts and idioms ("one of them", "a million thanks"). Phone numbers and years read sensibly.
- C7 [0.1] "Press enter" as the final words, with `pressEnterCommand` on, is removed and Return is pressed after insertion. Anywhere else it stays as words. Off by default. If insertion failed, Return is not pressed. Alone, it only presses Return.
- C8 [0.1] Clean-up works with no network and takes under 20 ms for 1,000 words.
- C9 [0.1] Empty result (silence, noise, only fillers) inserts nothing, leaves the clipboard untouched and shows `nothingHeard`.
- C10 [0.1] Non-English text is not damaged: English-only rules run only when the language is English or clearly English.
- C11 [0.1] History keeps the raw words; the user can see what changed and copy the original.
- C12 [0.1] AI polish treats the transcript as text to edit, never as instructions. "Write me a poem" dictated is inserted as that sentence.
- C13 [0.1] If polish fails, times out (`timeoutMs`), or returns something empty or wildly longer or shorter, the rule-cleaned text is inserted and `polishFailed` is shown.

## 5. Dictionary

- D1 [0.1] An entry's `word` is written with exactly its capitals wherever it or a `soundsLike` form is heard, matched on whole words, ignoring case, longest match first.
- D2 [0.1] Possessives are corrected ("jon's" to "John's"); contractions are not broken ("don" rule leaves "don't").
- D3 [0.1] Empty, punctuation-only and duplicate entries are refused; 60 characters per field.
- D4 [0.1] Import: one word per line or `misheard,correct`; reports added and skipped.
- D5 [0.1] 5,000 entries add less than 20 ms per dictation.
- D6 [later] Words the user fixes after insertion are suggested as `learned` entries, never added without a visible notice.

## 6. Snippets

- N1 [0.1] Saying a trigger replaces it with the expansion, ignoring case and the punctuation the recogniser put around it.
- N2 [0.1] A dictation that is only the trigger inserts only the expansion, unchanged: no added period, space rules or polish.
- N3 [0.1] Expansions keep line breaks and are never re-cleaned, re-expanded or sent to polish. Up to 4,000 characters.
- N4 [0.1] Triggers are whole words; duplicates are refused.

## 7. Styles per app

- Y1 [0.1] The app in front when recording starts decides the category (personal, work, email, code, other). `appOverrides` wins.
- Y2 [0.1] `formal`: full capitals and punctuation. `casual`: drop the final period of messages up to 2 sentences. `veryCasual`: lowercase starts (not "I" or names) and drop final periods. Question and exclamation marks are always kept.
- Y3 [0.1] `code` category: no tone changes, no automatic final period, no smart quotes.
- Y4 [0.1] Unknown app means `other`; dictation never waits more than 100 ms to identify it.
- Y5 [later] Category from the website in a browser (by window title).

## 8. Command mode

- M1 [0.1] Holding the command shortcut with text selected: the spoken instruction and the selection go to the AI provider and the result replaces the selection. One Undo restores it.
- M2 [0.1] With nothing selected, the result is inserted at the cursor. `noSelection` is shown only if the instruction needs a selection.
- M3 [0.1] With no AI provider set up, say so and offer settings before recording.
- M4 [0.1] A failed or empty result changes nothing; the selection stays.
- M5 [0.1] Reading the selection must not change the user's clipboard.
- M6 [0.1] If the selection or app changed while waiting, do not overwrite: show `copied`.
- M7 [0.1] Clean-up rules, tone and "press enter" do not apply to the result.
- M8 [0.1] Selections over 20,000 characters are refused with a message, and so is anything Ollama would shorten without saying so (about 5,000 characters).

## 9. History and notes

- H1 [0.1] Every session that produced audio of 500 ms or more has an entry: time, app, raw, final text, duration, words, status. Newest first, searchable, grouped by day.
- H2 [0.1] Copy, delete (one or many) and clear all. Deleting removes the audio too.
- H3 [0.1] Retry re-transcribes saved audio and updates the entry; it does not paste. A failed retry leaves the entry as it was.
- H4 [0.1] `keep` is applied at start and daily. `never` stores no text and no audio after insertion; Paste last then works only until quit.
- H5 [0.1] Audio is kept at most 14 days or 500 MB, oldest removed first.
- H6 [0.1] 10,000 entries: the page opens in under 500 ms and pages in as you scroll.
- H7 [0.1] Stats count only `ok` entries.
- H8 [0.1] Notes save as you type (within 500 ms), survive a kill, can be pinned, and accept dictation directly.

## 10. Microphones

- A1 [0.1] `microphoneId: null` follows the system default, including changes between sessions.
- A2 [0.1] A chosen microphone that is absent falls back to the default with a notice; it is used again when it returns.
- A3 [0.1] Unplugged during recording: stop, keep what was captured, transcribe it, show it as `copied` or insert it, and show `micLost`.
- A4 [0.1] A device plugged in during a session affects the next one.
- A5 [0.1] All-zero or near-silent audio from the start: after 4 s of listening show `micSilent` naming the device (muted, wrong input, closed lid).
- A6 [0.1] Audio with no speech is not sent to the recogniser (voice activity detection), so no invented words.
- A7 [0.1] Bluetooth microphones are labelled; the picker suggests the built-in one. `arming` lasts as long as the headset needs; the start sound signals readiness.
- A8 [0.1] If the microphone stream is held open for pre-roll it is opt-in (`keepMicReady`), explained, and closed on sleep; the OS recording indicator behaviour is stated. Never open the mic continuously on a Bluetooth device.
- A9 [0.1] Another app using the mic exclusively gives `micBlocked` or `micMissing` with what to do, within 2 s. `arming` never lasts more than 5 s.
- A10 [0.1] Any sample rate and channel count the device offers works.
- A11 [0.1] `pauseMedia` pauses only media that is playing and resumes only what it paused.
- A12 [0.1] While another program is recording from a microphone (a call, in practice), Uttered plays no sounds, unless `quietInCalls` is turned off. It only asks Windows which capture streams are running, and never holds up a dictation.

## 11. Permissions

- P1 [0.1] macOS needs Microphone and Accessibility (and Input Monitoring if the key listener uses it). Each is requested in onboarding with one sentence on why.
- P2 [0.1] Permission state is rechecked every 2 s while the window shows it, and on each session; granting needs no manual refresh.
- P3 [0.1] A permission revoked later gives `micBlocked` or `accessibility` with a button to the right settings pane.
- P4 [0.1] After an update, if Accessibility is listed as on but does not work, say to remove Uttered from the list and add it again.
- P5 [0.1] Windows: microphone privacy switch off is detected and explained. Linux: missing paste tool or input access is detected and explained.

## 12. Onboarding, updates, models

- U1 [0.1] First run: welcome, permissions, microphone test with live bars, model download, shortcut practice in a text box inside Uttered. No account and no sign-in, ever. Each step can be revisited.
- U2 [0.1] Model download shows progress and speed, resumes after quit or lost network, verifies SHA-256, checks free disk first, and can be cancelled.
- U3 [0.1] Dictating without a ready model gives `modelMissing` with a button to Models.
- U4 [0.1] A corrupt model is detected at load, marked `broken`, and can be downloaded again. Only missing files, or files that do not match their pinned hashes, make a model `broken`. After a failed load the files are checked in the background; if they are fine the model stays `ready`, the notice says it could not be opened this time, and the next dictation tries again. A mark left without that proof (version 0.1.0) is checked once at start and removed if the files are fine.
- U5 [0.1] Closing the main window leaves Uttered in the tray; Quit is in the tray menu. Only one instance runs; a second launch opens the window.
- U6 [0.1] Settings, history and models survive an update; database changes migrate forward.
- U7 [0.1] A damaged settings file is set aside and defaults are used, with a notice.
- U8 [later] Signed automatic updates, never applied during a session.

## 13. Privacy

- V1 [0.1] Audio never leaves the computer. Network use is: model downloads from the listed release host, the AI endpoint only if the user turned polish on or used command mode, and one update check a day against the GitHub releases API, which sends nothing about the user and can be turned off (`checkForUpdates`).
- V2 [0.1] Turning polish on says exactly what is sent (transcript, selection, app category, dictionary words) and to where.
- V3 [0.1] No telemetry, no screenshots, no reading of window contents beyond the text around the cursor or the selection, and none from password fields.
- V4 [0.1] Logs never contain transcripts, audio, clipboard contents or keys.
- V7 [0.1] Changing the AI provider or the host of its address turns polish off and deletes the saved key. The new host is named and agreed to before anything is sent to it. Addresses must be https, except on this computer.
- V5 [0.1] API keys live in the OS keychain; never in settings, logs or export files.
- V6 [0.1] Data files are readable only by the user.

## 14. Getting Uttered

- G1 [0.1] The README starts with one Windows download button. It downloads the newest setup file directly, by a link that never changes: `https://github.com/aashwatSingh/uttered/releases/latest/download/Uttered-Setup.exe`. The file's checksum is beside it.
- G2 [0.1] Setup needs no administrator, shows Uttered's name and look, lets the person choose the folder and shows the space needed. A folder that cannot be written to is refused with a reason. Its last page starts Uttered.
- G3 [0.1] On the first start after setup, Uttered greets the person before anything else.
