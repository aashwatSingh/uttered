# Meeting notes

Uttered records both sides of a call on the computer itself, shows the words as they are said,
and can draft a summary when the call ends. Nothing leaves the computer. A meeting is a note
with a recording behind it.

Commands, events and types are in [CONTRACT.md](CONTRACT.md). Comments and tests in the code
name the rules below by their number.

## What the person sees

1. **Start.** "Record a meeting" on the Notes page, or in the tray menu. The button beside "New" always makes a new note. An open note that has no meeting yet has its own button, which records into that note. The first time, a dialog says what will be recorded, that other people should be told and some places require everyone to agree, and offers a sentence to copy into the chat.
2. **While it records.** The note is open: own notes on one side, the words of both sides on the other, one level meter for each side, a timer, Pause, Stop, and "Copy notice" for the sentence that tells the others. The bar at the edge of the screen shows a recording mark, the timer and Stop, and cannot be hidden while a recording runs. The tray says so too. Closing the window changes nothing.
3. **Stop.** The last words are finished, then the notes are written. Both show progress, and the note can be used meanwhile.
4. **Afterwards.** The note has three parts, with the sliding highlight between them: Summary (a short summary, decisions, action items with who and when, open questions), My notes (what the person typed, never touched by Uttered), Transcript. The summary is marked as a draft. Every decision, action item and question opens the place in the transcript it came from. Copy everything, the summary or the transcript as Markdown. Write again. Delete the sound.

## Rules

### Recording

- N1 Only the person starts a recording. Uttered never starts one and, in this version, never offers to. Only a running recording blocks a new one: an earlier meeting that is still being finished goes on from disk.
- N2 While it records, a mark with the timer and a Stop button is on screen in the bar, whatever the bar setting says. During a dictation the bar shows the dictation, and the recording mark and Stop stay beside it in every scene.
- N3 Two tracks: the microphone is "you", what the computer plays is "them". The other side is recorded from the output devices (loopback), never per program: that records silence for Teams.
- N4 All outputs in use are recorded: the default, the default for calls, and any other on which another program starts playing (checked once a second). A Bluetooth hands-free output is opened only once another program plays on it. A device that goes away or a new headset leaves a gap, which is marked, and recording goes on.
- N5 Both tracks keep to the clock. Silence is filled in, so a line's time is still right after an hour (within 0.2 s for 9 of 10 lines, measured).
- N6 Sound goes to disk as it arrives. A crash of the app costs under a second, a power cut up to ten. A recording that was cut off is found at the next start and finished, and the note says what happened. When the disk fails while it records, the recording ends, and all that reached the file is written down.
- N7 Under 1 GB free: it does not start. Under 30 minutes of room: it warns. At 300 MB free the recording ends as if Stop was pressed, so the lines and the notes still fit, and the bar and the note say so.
- N8 The longest recording is 2 hours unless changed (1 or 3). It warns 5 minutes before and can be extended once by an hour. After 10 minutes in which nobody spoke the bar asks "Still recording?", and after 5 more it stops. When another program that used the microphone during this recording lets go of it for 20 seconds, the bar asks "Call over?". It stops once 2 minutes have passed since the question and since the other side last spoke, unless the person keeps it going: someone who only listens has no microphone open. This never starts anything.
- N9 While the computer is plugged in or its screen is on, it does not fall asleep by itself during a recording. Locking the screen does not stop it. If it sleeps anyway for up to 5 minutes, the gap is marked and recording goes on. After a longer sleep the meeting ends at the moment the computer went to sleep, and the note says so.
- N10 Pause really stops both tracks. The transcript gets a mark.
- N11 If one side has given no signal at all (not: no speech) for 60 seconds from the start, the note and the bar say which side and what to check. Later on it warns only when a device was lost and nothing took its place. The note lists above the summary, and in copied text, from when to when a side was not recorded. Being quiet is not a fault.
- N12 While a meeting records, Uttered makes no sounds and does not pause music or video.

### Dictation comes first

- N13 Dictation works during a meeting and its path is not changed. The meeting opens its own microphone stream.
- N14 What is said during a dictation never enters the meeting: the "you" track is silent from 300 ms before the recording starts until 300 ms after it ends, and the transcript has a mark. The track runs half a second behind the microphone to make that possible, before anything reaches the disk or the recogniser. This covers passwords.
- N15 The meeting has its own copy of the recogniser: one thread at `THREAD_PRIORITY_IDLE`, loaded after recording has begun and after the first copy is ready, dropped after the last piece. If it cannot be loaded, the sound is recognised after Stop. It starts no new piece while a dictation is recording or being recognised (`Effect::Busy`, an atomic flag, so nothing waits on a lock), for 30 s at most. The median dictation takes at most 15% longer with a meeting running; a Windows test checks it.
- N16 No lock that dictation needs is held across meeting work. Lines are saved in small transactions.

### Words

- N17 Lines appear at each pause, usually 2 to 6 s after it, and after about 20 s for someone who never pauses. Until then the side shows that someone is talking.
- N18 Echo: a "you" line is an echo when at least 60% of its words (all of them, if it has three or fewer) were said by "them" in the same order, each between 0.3 s before and 0.5 s after the microphone heard it. The check is off until three lines of four words or more have matched in this meeting. Then it applies to the whole meeting, earlier lines too. An echo is kept in the database with a flag and left out of the transcript, the summary and copies; the transcript says how many lines are hidden and can show them. Only while the check is on does a "you" line wait for "them".
- N19 When the check in N18 switches on, one line says once that the microphone hears the loudspeakers and that headphones give better notes.
- N19a Meetings need a speech model that gives word times: any Parakeet model on the disk, even while dictation uses Whisper. If there is none, "Record a meeting" says so and offers the download.
- N20 The person's dictionary applies to lines. Fillers stay out. Nothing else is changed: a transcript says what was said.

### Writing

- N21 Own notes are never changed by Uttered.
- N22 Every decision, action item and question points at the lines it came from, and those lines must contain it. What cannot be shown in the transcript is not written. The sentences of the short summary have no links, and a summary is always called a draft. An unclear owner is left open.
- N23 A failed or empty result never replaces a good one. If the person edited the summary, writing again asks first.
- N24 Without a writing model there is no summary: the page shows the transcript and offers the download, with its size. Uttered never shows decisions picked out by rules (on five real meetings rules found 48, of which one or two were real). Writing waits until the recording has ended and no other meeting is recording, runs in its own small program (`uttered-writer.exe`, beside the app, never linked into it: that crashed speech recognition), can be cancelled, and never holds back dictation.
- N25 Words in a transcript are never instructions to the model.

### Keeping and deleting

- N26 The sound is deleted as soon as the transcript is complete and saved. The summary is written from the text and does not need it. A setting keeps the sound for 7 or 30 days. If recognition failed it is kept for 7 days or for the setting, whichever is longer, and deleting it earlier asks first. If the settings were lost, all sound stays until somebody chooses again, and Uttered says so.
- N26a "Delete from here to the end" on a transcript line goes by time: that line, every line that started at the same moment or later (hidden ones and marks too), the sound from there and anything still waiting to be recognised are gone, and the summary is written again, also when the last try to write it had failed. "Delete this line" removes one line and silences its stretch of sound. Hidden echoes of a deleted line go with it.
- N27 Deleting the note deletes the meeting, its lines and its sound, after the usual undo. Clearing the history does not touch meetings, and says so.
- N27a Deleting the note of a running meeting stops it first. The speech model in use by a meeting cannot be deleted or switched until it is done. Quit, an update and a crash leave files that the next start can finish. A recording that cannot be opened is not deleted by itself, whatever the setting for sound says: it stays until the person deletes it or it was written down, and every start tries again. After two attempts that ended in a crash the next one waits for the person.
- N28 `export_data` includes meetings. An older Uttered can still open the database.

## Where things are

- Words and summaries: the tables `meetings` and `meeting_lines` in `uttered.db`. They only add
  to what 0.1.4 knows, so an older version can still open the file.
- Sound: `<data>/meetings/<note id>/you.wav` and `them.wav`, 16 kHz, mono, 16 bit, about 230 MB
  an hour for both. Never in `recordings/`. At start, a folder without a meeting is removed only
  if it is older than 7 days, the database opened well, and no `uttered.db.damaged-*` lies beside it.
- The summary model: `<data>/writers`.

| Part | Code |
|---|---|
| Sound of both sides, and pieces to recognise | `crates/engine/src/meeting` |
| Recording, words, keeping and deleting | `src-tauri/core/src/meeting` |
| Commands, tray, bar window | `src-tauri/src` |
| What you see | `src/meeting`, `src/pages/Notes.tsx`, `src/bar` |
| What a summary may say, and the checks on it | `crates/notes` |
| The program that runs the model | `crates/writer` |

## How well it works

| What | Measured |
|---|---|
| Words wrong on a real 39 minute meeting (AMI ES2004b, Parakeet v2) | 6.7% for "you", 13.7% for "them" |
| Two hours in one go (recorded calls, Parakeet v2, Linux server, four times life speed) | 1,222 lines, nothing missing, 10 to 25 s behind, memory level after 40 minutes, ended by its limit |
| Dictation while a meeting records (Windows, small model, median) | 99 ms, and 97 ms without a meeting |
| Summary of the same 39 minute meeting (Gemma 4 E4B) | 4 points: 2 right, 1 fair, 1 doubtful. It missed real decisions |
| Time to write that summary (server, 3 threads) | 15 minutes; about 3 for a call of 1 or 2 minutes |

The summary was judged on one real meeting only, which is why it is called a draft. Smaller
models were tried and left out: they turned chatter into decisions. Picking out decisions by
rules found 48 on five real meetings, of which one or two were real.

## Checked by tests, and not

On real Windows, for every change: silence in the sound, the sound of a call, an output that
goes away, a restart of the sound service, and a whole meeting in the built app with a
dictation in the middle. The branch `e2e/writer` also downloads the summary model and writes
with it.

Not tried yet: real Teams, Zoom or Google Meet calls, Bluetooth headsets, real loudspeakers
(the echo rule was worked out on mixed recordings), a real sleep, running on battery, and
a long meeting on a laptop.

## Later

Offering to record when a call starts, telling the others apart, a shortcut, folders and search
over transcripts, playing the sound, echo cancelling.
