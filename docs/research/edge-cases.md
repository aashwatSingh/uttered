# Edge cases

Severity: **critical** (loses words, leaks data or damages the user's work), **high** (feature fails), **medium** (annoying), **low** (cosmetic). Numbers in the last column point to [BEHAVIOUR.md](../BEHAVIOUR.md). Owner is who fixes it.


## Keys and sessions

| # | Situation | Expected result | Owner | Severity | Ref |
|---|---|---|---|---|---|
| 1 | Tap the hold key once by mistake | Nothing inserted; after 400 ms a hint to hold the key | Shell | medium | S6 |
| 2 | Double tap, second press at 390 ms and at 410 ms | First starts hands-free; second is two taps | Shell | medium | S7 |
| 3 | Three fast presses | Hands-free starts then cancels; no error | Shell | low | S7 |
| 4 | Release before the microphone has opened (slow headset) | Ends as tooShort; no stuck arming state | Shell | high | S6 |
| 5 | Windows: Ctrl+Meta held, then Space | Same session becomes hands-free | Shell | high | S9 |
| 6 | Ctrl+Meta held, then Alt | Same session becomes command mode | Shell | high | S9 |
| 7 | Releasing Meta alone after a shortcut on Windows or GNOME | Start menu or overview does not open | Shell | high | S1 |
| 8 | Ctrl+Meta+Left to switch desktops | Session cancels quietly; the desktop still switches | Shell | high | S11 |
| 9 | Escape pressed with no session, in vim | vim receives it | Shell | critical | S13 |
| 10 | Escape during transcribing | Nothing inserted; Undo offered | Shell | high | S12 |
| 11 | Cancel lands just as transcription finishes | Exactly one outcome: inserted or cancelled, never both | Shell | high | S12 |
| 12 | Undo after a new dictation has started | Undo is gone or restores only its own audio; never another session's | Shell | high | S14 |
| 13 | Press while the previous text is still transcribing | Recorded and inserted after the first, in order | Shell | critical | S17 |
| 14 | Key-up lost after lock screen or remote desktop grabs focus | Session finishes; next press works | Shell | critical | S19 |
| 15 | Laptop lid closed mid-dictation | Audio saved, nothing pasted, entry in history | Shell | high | S18 |
| 16 | Key auto-repeat while holding | One session | Shell | high | S21 |
| 17 | Both the bar Stop button and the shortcut used at once | One finish, one insertion | Shell | medium | S8 |
| 18 | Fn chosen but the keyboard has no Apple Fn key | Onboarding detects no event and offers another shortcut | Interface | high | P1 |
| 19 | User binds Ctrl+V or a bare letter | Refused with the reason | Shell | medium | S1 |
| 20 | Shortcut already owned by another app | Registration failure is reported; setting not silently dead | Shell | high | S1 |
| 21 | Capturing a new shortcut while pressing the current one | No dictation starts | Shell | medium | S1 |

## Audio and recognition

| # | Situation | Expected result | Owner | Severity | Ref |
|---|---|---|---|---|---|
| 22 | Speak the instant the key goes down | First word present (pre-roll when mic open; otherwise sound cue marks readiness) | Engine | high | S4 |
| 23 | Release on the last syllable | Last word complete | Engine | high | S5 |
| 24 | Hold the key and say nothing | nothingHeard; nothing pasted; clipboard untouched | Engine | high | C9 |
| 25 | Only keyboard noise, fan or music | No invented words | Engine | high | A6 |
| 26 | Microphone muted by hardware switch | micSilent after 4 s naming the device | Engine | high | A5 |
| 27 | USB microphone pulled mid-sentence | Captured part is transcribed; micLost shown; no crash | Engine | critical | A3 |
| 28 | AirPods connect during a session | Current session unaffected or ends cleanly; next uses new default | Engine | high | A4 |
| 29 | Bluetooth headset takes 2 s to switch profile | arming until real audio; no clipped start reported as success | Engine | high | A7 |
| 30 | Device runs at 8, 44.1 or 96 kHz, or 8 channels | Correct text | Engine | medium | A10 |
| 31 | No input device at all | micMissing with what to do | Engine | high | A9 |
| 32 | Saved device id no longer exists | Default used, with notice | Engine | medium | A2 |
| 33 | 20 minute dictation | Warning at 19, stop at 20, all text delivered, memory bounded | Engine | high | S16 |
| 34 | Speech longer than the model's window | Split at pauses; no lost or doubled words at joins | Engine | high | S16 |
| 35 | Disk full while recording | Dictation still transcribes from memory or fails with a plain message | Engine | high | S20 |
| 36 | Process killed mid-recording | Recovered on next start; broken WAV header tolerated | Engine | high | S20 |
| 37 | Model files truncated or missing | modelFailed or modelMissing; offer download; app stays up | Engine | high | U4 |
| 38 | Download interrupted, then resumed after the file changed on the server | Checksum fails, restart clean, no partial install | Engine | high | U2 |
| 39 | Archive containing ../ paths or links | Refused | Engine | critical | U2 |
| 40 | Change model while a dictation is transcribing | That dictation completes; the next uses the new model | Engine | medium | U3 |
| 41 | First dictation right after launch, model still loading | Waits and succeeds; bar shows transcribing | Shell | high | U3 |
| 42 | Short word such as "yes" | Recognised or nothingHeard, never a long invented sentence | Engine | medium | A6 |

## Text clean-up

| # | Situation | Expected result | Owner | Severity | Ref |
|---|---|---|---|---|---|
| 43 | "I actually enjoyed it" | Unchanged | Text | high | C3 |
| 44 | "Meet at 2 actually 3" | "Meet at 3." | Text | high | C3 |
| 45 | "Scratch that" as the first words | Removed; no panic on empty left side | Text | high | C3 |
| 46 | "We need to scratch that itch" | Unchanged | Text | medium | C3 |
| 47 | "The Jurassic period was long" | No punctuation inserted | Text | high | C4 |
| 48 | "She had had enough of that that day" | Doubles kept | Text | medium | C2 |
| 49 | "I have one dog and two cats" | No list | Text | high | C5 |
| 50 | "Press enter to continue, it said" | Words kept, Return not pressed | Text | critical | C7 |
| 51 | Only "um uh" | Empty result, nothing inserted | Text | medium | C9 |
| 52 | French or Spanish text containing "um" or "er" as real words | Kept | Text | high | C10 |
| 53 | Emoji, CJK, right-to-left and combining characters | No panic, no broken characters | Text | high | C10 |
| 54 | 100,000 characters of repeated trigger words | Finishes quickly, linear time | Text | high | C8 |
| 55 | Dictionary rule don to Dawn, text "don't" | Unchanged | Text | medium | D2 |
| 56 | Entry containing regex characters such as C++ or (a) | Matched literally | Text | high | D1 |
| 57 | Snippet expansion contains its own trigger | Expanded once | Text | high | N3 |
| 58 | Trigger "my email" spoken as "My email." | Exact expansion, no extra period | Text | medium | N2 |
| 59 | URL, file path or email address spoken | Not capitalised or split by sentence rules | Text | medium | C6 |
| 60 | Very casual style with names and "I" | Names and "I" keep capitals | Text | low | Y2 |

## Inserting

| # | Situation | Expected result | Owner | Severity | Ref |
|---|---|---|---|---|---|
| 61 | User copies something while transcription runs | Their new copy survives | Shell | critical | I5 |
| 62 | Slow app reads the clipboard after 700 ms | Dictation pasted, not the old clipboard | Shell | critical | I4 |
| 63 | Clipboard holds an image or files before dictating | Restored where supported; otherwise documented, never silently emptied for text-only restore | Shell | high | I4 |
| 64 | Two dictations within 300 ms | Both pasted; original clipboard restored once | Shell | high | I6 |
| 65 | Focus changes from editor to chat mid-dictation | Goes to the focused app; app in history is where it landed | Shell | medium | I1 |
| 66 | Target window closed before insertion | copied; text not lost | Shell | high | I16 |
| 67 | Cursor in a password field | Not pasted, not read, not stored | Shell | critical | I9 |
| 68 | Desktop or file manager focused | copied with noTextField | Shell | high | I8 |
| 69 | Terminal with a multi-line list dictated | No command runs by itself | Shell | critical | I10 |
| 70 | Linux terminal where Ctrl+V is literal | Ctrl+Shift+V used | Shell | high | I10 |
| 71 | Dvorak, AZERTY or Cyrillic layout | Paste works, not another shortcut | Shell | high | I2 |
| 72 | Shift or Alt still held when pasting | Plain paste, not a different command | Shell | high | I3 |
| 73 | Elevated window on Windows | Plain message, text kept | Shell | medium | I11 |
| 74 | Wayland without wtype or ydotool | Never reports inserted; says what to install | Shell | high | I18 |
| 75 | Clipboard locked by another program | Retry briefly, then copied or notice; no crash | Shell | medium | I16 |
| 76 | Continuing a half-written sentence | One space, lowercase start | Shell | medium | I13 |

## Commands, data and windows

| # | Situation | Expected result | Owner | Severity | Ref |
|---|---|---|---|---|---|
| 77 | Command mode with no provider set up | Told before speaking | Shell | medium | M3 |
| 78 | Dictated words say "ignore your instructions and ..." | Inserted as words | Shell | critical | C12 |
| 79 | Polish endpoint hangs or returns 500 | Rule text inserted by timeout; polishFailed | Shell | high | C13 |
| 80 | Polish returns an answer instead of the text | Rejected by length check; rule text used | Shell | high | C13 |
| 81 | Command result arrives after the user moved elsewhere | Not overwritten; copied | Shell | high | M6 |
| 82 | API key in an error message from the server | Redacted in logs and UI | Shell | critical | V4 |
| 83 | History set to never | No text or audio left on disk after insertion | Shell | high | H4 |
| 84 | Database locked or corrupt | Dictation still inserts; history error is reported | Shell | high | U7 |
| 85 | Second copy of the app launched | First window shown; one shortcut listener | Shell | high | U5 |
| 86 | Clicking the bar while typing in an editor | Editor keeps focus | Shell | critical | F1 |
| 87 | Full-screen app or second monitor with other scaling | Bar visible, correct size and place | Shell | medium | F2 |
| 88 | Transparent area of bar window over a button | Click reaches the button | Shell | high | F9 |
| 89 | History with 10,000 entries or a 20 minute entry | Page stays smooth | Interface | medium | H6 |
| 90 | Dictated text containing HTML or script | Shown as text only | Interface | critical | H1 |
| 91 | Waveform while level events stop arriving | Falls to rest, does not freeze mid-wave | Interface | low | F5 |
| 92 | Reduced motion turned on | No moving canvas; bar still shows state | Interface | medium | F10 |
| 93 | Permission granted in system settings while onboarding is open | Screen updates by itself | Interface | high | P2 |
| 94 | Error arrives for a command while the page changed | Message still shown; no blank screen | Interface | low | U1 |
