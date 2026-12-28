# Uttered

Hold a key, talk, let go. Clean text appears where your cursor is, in any app. Speech
recognition runs on your own computer.

Uttered is for Windows 10 and 11 (64-bit). Mac: not yet.

Uttered is an independent project, inspired by dictation apps such as Wispr Flow. It is
not affiliated with or endorsed by them.

## Download

| System | File | Get it |
|---|---|---|
| Windows 10 or 11, 64-bit | `Uttered_..._x64-setup.exe` | [Latest release](https://github.com/aashwatSingh/uttered/releases/latest) |
| Linux | AppImage, deb or rpm, when a release has them | Same page. Not tested on real desktops |

The installer is for your own user account and needs no administrator rights.

**Windows SmartScreen.** The installer is not signed, because a signing certificate costs
money and this is a free project. Windows may therefore say "Windows protected your PC".
That message means Windows does not know the publisher. It does not mean that something
harmful was found. To go on, click **More info**, then **Run anyway**. If you want to check
the file first, see [installing](docs/INSTALL.md).

## First run

1. Uttered asks to hear your microphone and shows that it can.
2. It downloads a speech model (several hundred megabytes, once).
3. You try the shortcut in a practice box.

After that it waits in the system tray, next to the clock.

## Shortcuts

| Do this | To |
|---|---|
| Hold `Ctrl` + `Windows`, talk, let go | Dictate |
| Double tap `Ctrl` + `Windows`, or press `Ctrl` + `Windows` + `Space` | Talk hands-free. Press `Ctrl` + `Windows` again to finish |
| Hold `Ctrl` + `Alt` + `Windows` | Command: speak an instruction about the selected text (needs AI polish set up) |
| `Alt` + `Shift` + `V` | Paste the last dictation again |
| `Esc` while dictating | Cancel |

You can change them in Settings.

## What stays on your computer

Your voice does. Audio is turned into text on your machine and is never sent anywhere.
History, dictionary, snippets and notes are stored on your computer, and you can turn
history off or delete it.

Uttered uses the network for:

- downloading speech models from GitHub;
- one request a day to GitHub to see whether there is a new version. You can turn this off;
- AI polish and command mode, only if you set them up. They send the transcript, the
  selected text, the kind of app and your dictionary words to the service you chose. With a
  local Ollama, that also stays on your computer.

There are no accounts and no telemetry.

## Languages

The default model, Parakeet, understands 25 European languages, including English,
Spanish, French, German, Italian, Portuguese, Dutch, Polish and Ukrainian. Settings lists
other models and their languages. Clean-up rules such as removing "um" are written for
English; other languages are left as recognised.

## Limits

- A dictation can be up to 20 minutes long.
- It does not type into password fields.
- A normal app cannot type into an app that runs as administrator. The text is offered to
  copy instead.
- Speed depends on your processor.
- There is no automatic update. Download the new installer and run it over the old one.

## Uninstall

Windows Settings, Apps, Installed apps, Uttered, Uninstall. Your history, settings and
models are kept unless you tick the box to delete them.

## Building from source

See [building](docs/BUILDING.md).

## Licence

The code is under the [MIT licence](LICENSE). Speech models, libraries and fonts have
their own licences, listed in [third-party notices](docs/THIRD-PARTY.md).
