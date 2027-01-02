Hold a key, talk, let go: clean text appears where your cursor is, in any app. For Windows 10 and 11 (64-bit).

**Download `Uttered-Setup.exe` below and open it.** You choose the folder. It needs no administrator and no account.

The installer is not signed, so Windows may say "Windows protected your PC". Click **More info**, then **Run anyway**. To check the file first, compare it with `Uttered-Setup.exe.sha256`. [How to install](https://github.com/aashwatSingh/uttered/blob/main/docs/INSTALL.md)

## New in 0.2.1

Please update: this fixes a fault that could lose words.

- **No more missing words at the end of a dictation.** If you took a breath, went on talking for a while and then paused just before letting go of the keys, the words after the breath could be missing. Slower computers were hit sooner. This fault was in every earlier version.
- Words said on a bad line or far from the microphone right after a pause are no longer left out at the end.
- Rarely, in very long stretches of talk without a pause, a few words were dropped or a part of a word came twice where two pieces were joined.
- A recording no longer asks "Call over?" and stops because of a call that ended before it began.
- Summaries keep numbers such as 3.5 whole, and no longer accept a part of a number as the number that was said.

## New in 0.2.0

**Meeting notes.** Open **Notes** and click **Record a meeting**. Uttered records your microphone and what your computer plays, and writes down the words as **You** and **Them** while the call goes on. It all stays on your computer. **Tell the others before you record**: some places require that everyone agrees.

- **Summaries are optional, and drafts.** After a one-time 5.2 GB download, Uttered writes a short summary, decisions, tasks and open questions when the call ends. They can be wrong or miss things, so decisions, tasks and questions link to the words they came from.
- **Writing a summary takes a while**: several minutes even for a short call, and longer for a long one. It needs a computer with 8 GB of memory or more, and about 4 GB of it free while it writes, so close big programs first if you have 8 GB.
- The sound is deleted once the transcript is saved. You can choose to keep it for 7 or 30 days. If the transcript could not be finished, the sound is kept for at least 7 days so that you can try again.
- A recording stops after 2 hours, or 1 or 3 if you choose so. It also stops when nobody has spoken for 15 minutes, when the call seems to be over and you don't say otherwise, when the computer sleeps for more than 5 minutes, or when the disk is nearly full. The note says which.
- Dictation keeps working during a meeting, and what you dictate is left out of the transcript.
- Wear headphones if you can. The notes are better when your microphone does not hear the other people.

## New in 0.1.4

- Quiet during calls: while another app is using the microphone, Uttered makes no sounds, so the others don't hear them. You can turn this off under Settings, Bar and sounds. Remember that they can still hear your voice unless you are muted.

## New in 0.1.3

- A new look: what you said is gold, and what was written is silver.
- Pages slide when you switch between them, Settings glides to the part you click, and choices slide instead of jumping.
- Smoother: the background follows your mouse at the full speed of your screen and takes much less work to draw, so buttons and hover effects no longer stutter.

## New in 0.1.2

- The bar says "Starting" while a slow microphone, such as a Bluetooth headset, wakes up. Talk once the gold line appears.
- Setup no longer cancels what you dictate into other programs.
- A good speech model is no longer marked as broken when it could not be opened for a passing reason. One that was marked by mistake recovers by itself.

Already have Uttered? Open the new installer and choose **Install over it**. Your settings, history and speech model stay.

## What it does

- Turns speech into text on your own computer. It works offline once a speech model is downloaded.
- Tidies what you said: "um" and false starts go, "at two, actually three" becomes "at three", and lists and numbers are written properly. History shows what you said beside what was written.
- Hold to talk, or go hands-free.
- Your own dictionary, snippets, notes, and a writing style for each kind of app.
- Records meetings and writes down what was said, with an optional summary.
- Light and dark.
- Optional AI polish and spoken editing commands, with a provider you choose. Off until you set it up.

## Not tested yet

Every version is tested on real Windows with recorded speech, real key presses and real windows. These have not been tried:

- Real microphones, Bluetooth headsets included
- Meetings in real Teams, Zoom or Google Meet calls, with headsets or loudspeakers, and on battery
- Long meetings on a real laptop. Two hours in one go were tried with recorded calls, on a server
- Remote Desktop, and several screens at different zoom levels
- Pausing music in real players while you dictate
- Real people's accents and rooms, beyond recorded samples

If something goes wrong, please [open an issue](https://github.com/aashwatSingh/uttered/issues). Say which app you were typing in. Please don't paste anything private.

## Good to know

- Clean-up rules are written for English. Other languages get simpler clean-up.
- It does not type into password fields, or into apps that run as administrator.
- Mac: not yet. Linux packages, when attached, are untested on real desktops and cannot record meetings.
