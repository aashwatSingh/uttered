Hold a key, talk, let go: clean text appears where your cursor is, in any app. For Windows 10 and 11 (64-bit).

**Download `Uttered-Setup.exe` below and open it.** You choose the folder. It needs no administrator and no account.

The installer is not signed, so Windows may say "Windows protected your PC". Click **More info**, then **Run anyway**. To check the file first, compare it with `Uttered-Setup.exe.sha256`. [How to install](https://github.com/aashwatSingh/uttered/blob/main/docs/INSTALL.md)

## New in 0.1.2

- While setup was open on the shortcut page, it cancelled everything you dictated into other programs. It no longer does.
- The bar says "Starting" while a slow microphone, such as a Bluetooth headset, wakes up. Talk once the pink line appears.
- A good speech model is no longer marked as broken when it could not be opened for a passing reason, such as low memory. One that was marked by mistake recovers by itself.
- A disk that stands still for a moment no longer holds up a dictation.

## Fixed in 0.1.1

- The shortcut now works while Uttered's own window is in front: in setup, when you record new keys, and when you dictate into your notes.

Already have Uttered? Open the new installer and choose **Install over it**. Your settings, history and speech model stay.

## What it does

- Turns speech into text on your own computer. It works offline once a speech model is downloaded.
- Tidies what you said: "um" and false starts go, "at two, actually three" becomes "at three", and lists and numbers are written properly. History shows what you said beside what was written.
- Hold to talk, or go hands-free.
- Your own dictionary, snippets, notes, and a writing style for each kind of app.
- Light and dark.
- Optional AI polish and spoken editing commands, with a provider you choose. Off until you set it up.

## Not tested yet

Every version is tested on real Windows with recorded speech, real key presses and real windows. These have not been tried:

- Real microphones, Bluetooth headsets included
- Remote Desktop, and several screens at different zoom levels
- Pausing music in real players while you dictate
- Real people's accents and rooms, beyond recorded samples

If something goes wrong, please [open an issue](https://github.com/aashwatSingh/uttered/issues). Say which app you were typing in. Please don't paste anything private.

## Good to know

- Clean-up rules are written for English. Other languages get simpler clean-up.
- It does not type into password fields, or into apps that run as administrator.
- Mac: not yet. Linux packages, when attached, are untested on real desktops.
