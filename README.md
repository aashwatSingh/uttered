<h1 align="center">Uttered</h1>

<p align="center">Hold a key, talk, let go: clean text appears where your cursor is, in any app.</p>

<p align="center">
  <a href="https://github.com/aashwatSingh/uttered/releases/latest/download/Uttered-Setup.exe">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="docs/images/download-windows-dark.svg">
      <img src="docs/images/download-windows.svg" width="380" height="72" alt="Download for Windows">
    </picture>
  </a>
</p>

<p align="center">About 16 MB &middot; Windows 10 and 11, 64-bit &middot; free, no account, no administrator needed</p>

<p align="center"><a href="https://aashwatsingh.github.io/uttered/">Try it in your browser first</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/home-dark.jpg">
    <img src="docs/images/home.jpg" width="760" alt="Uttered's home page: a greeting and the history of what you dictated">
  </picture>
</p>

## After you click

1. **Open `Uttered-Setup.exe`** from your downloads.
2. **If Windows says "Windows protected your PC"**, click **More info**, then **Run anyway**.
   The installer is not signed, because a signing certificate costs money and this is a
   free project. The message means Windows does not know the publisher, not that it found
   something harmful. [You can check the file first.](docs/INSTALL.md#check-the-download)

   <img src="docs/images/smartscreen.svg" width="600" alt="Drawing: first click More info, then Run anyway">
3. **Choose a folder** (the one offered is fine), click **Install**, then **Finish**.
4. **Uttered opens and greets you.** It checks your microphone, downloads a speech model
   (about 500 MB, once), and lets you try your first sentence.

After that it waits in the system tray, next to the clock. Speech recognition runs on your
own computer.

Mac: not yet. Linux packages, when a release has them, are on the
[releases page](https://github.com/aashwatSingh/uttered/releases/latest) and have not been
tried on real desktops.

## Shortcuts

| Do this | To |
|---|---|
| Hold `Ctrl` + `Windows`, talk, let go | Dictate |
| Double tap `Ctrl` + `Windows`, or press `Ctrl` + `Windows` + `Space` | Talk hands-free. Press `Ctrl` + `Windows` again to finish |
| Hold `Ctrl` + `Alt` + `Windows` | Speak an instruction about the selected text (needs AI polish set up) |
| `Alt` + `Shift` + `V` | Paste the last dictation again |
| `Esc` while dictating | Cancel |

You can change them in Settings.

## Meetings

Open **Notes** and click **Record a meeting**. Uttered records your microphone and what your
computer plays, and writes down both sides as you go. Tell the others first: some places
require that everyone agrees. If you like, it also drafts a summary with decisions and tasks,
after a one-time download of 5.2 GB and on a computer with 8 GB of memory or more. The sound
and the words stay on your computer, and the sound is deleted once the words are saved, unless
you choose to keep it.

![The bar that shows while you talk](docs/images/bar.jpg)

## Privacy

Your audio is turned into text on your machine and is never sent anywhere. There are no
accounts and no telemetry. History, dictionary, snippets and notes stay on your computer,
and you can turn history off or delete it.

Uttered uses the network to download speech models from GitHub, to download the summary model
from Hugging Face if you ask for it, to ask GitHub once a day
whether there is a new version (you can turn this off), and, only if you set them up, for
AI polish and command mode. Those send the transcript, the selected text, the kind of app
and your dictionary words to the service you chose. With a model that
runs in Ollama on your computer, that also stays there; Ollama's cloud models send it on.

## Languages and speech models

| Model | Languages | Download |
|---|---|---|
| Parakeet English (NVIDIA Parakeet v2) | English | about 480 MB |
| Parakeet Multilingual (Parakeet Ultra) | 25 European languages, detected as you speak | about 490 MB |
| Parakeet Small | English, for older computers | about 110 MB |
| Whisper Turbo | many more, including Chinese, Japanese, Hindi and Arabic. Slow without a fast computer | about 560 MB |
| Whisper Base | English, for computers that cannot run the others | about 210 MB |

Uttered suggests one from your language; you can change it in Settings. Clean-up rules
such as removing "um" are written for English.

## Good to know

- A dictation can be up to 20 minutes long.
- It does not type into password fields, or into apps that run as administrator. There the
  text is offered to copy.
- Speed depends on your processor.
- To update, download again and run it over the old one.
- To remove it: Windows Settings, Apps, Installed apps, Uttered, Uninstall.

## Find your way around

| Folder | What is in it |
|---|---|
| [`docs/`](docs) | [Installing](docs/INSTALL.md), [building](docs/BUILDING.md), [what it should do](docs/BEHAVIOUR.md), [meetings](docs/MEETINGS.md), [licences](docs/THIRD-PARTY.md) |
| [`src/`](src) | The windows you see (React and TypeScript) |
| [`src-tauri/`](src-tauri) | The Windows app around them (Rust, Tauri) |
| [`crates/`](crates) | Speech recognition and text clean-up |
| [`scripts/`](scripts) | The installer and the tests that run on Windows |
| [`public/`](public) | Fonts and the app's mark |

## About

Uttered is an independent project, inspired by dictation apps such as Wispr Flow. It is
not affiliated with or endorsed by them. The code is under the [MIT licence](LICENSE).
Speech models, libraries and fonts have their own licences, listed in
[third-party notices](docs/THIRD-PARTY.md).
