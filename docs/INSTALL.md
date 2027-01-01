# Installing Uttered on Windows

Needs Windows 10 or 11, 64-bit, a microphone, and about 1.5 GB of free disk for the program
and a speech model (each model is a download of 110 to 560 MB). Summaries of meetings are
optional and need 5.2 GB more.

## Install

1. Download [Uttered-Setup.exe](https://github.com/aashwatSingh/uttered/releases/latest/download/Uttered-Setup.exe),
   which is always the newest release.
2. Run it. If Windows says "Windows protected your PC", click **More info**, then
   **Run anyway**.
3. Choose the folder. The one offered is in your user profile. Setup shows the space it
   needs and tells you if it cannot write to a folder you pick.
4. Click **Install**, then **Finish** with "Start Uttered" ticked.

Setup installs for your user only, needs no administrator and no account, and adds a Start
menu entry. Speech models and your history are kept in your user profile, not in the folder
you chose.

If your computer has no Microsoft WebView2 (some Windows 10 machines), the installer
fetches it from Microsoft, which needs a connection.

## Check the download

In PowerShell, in the folder with the file:

```powershell
Get-FileHash .\Uttered-Setup.exe -Algorithm SHA256
```

Compare the result with
[Uttered-Setup.exe.sha256](https://github.com/aashwatSingh/uttered/releases/latest/download/Uttered-Setup.exe.sha256).
If you have the GitHub command line tool, you can also check that the file was built by this
repository:

```powershell
gh attestation verify .\Uttered-Setup.exe --repo aashwatSingh/uttered
```

## Microphone

If Uttered hears nothing, open Windows Settings, Privacy & security, Microphone, and turn
on both "Microphone access" and "Let desktop apps access your microphone".

## Update

Download the newer installer and run it. A running copy is closed first. Settings, history
and models stay, and Setup offers the folder you chose before. If you choose another one,
the old copy is removed.

## Uninstall

Windows Settings, Apps, Installed apps, Uttered, Uninstall. Only the files Setup installed
are removed; anything else in that folder stays. To remove your history, settings and
models too, tick the box in the uninstaller.

## Linux

If a release has Linux packages, they have not been tried on real desktops. On Wayland,
pasting into other apps depends on a helper tool; Uttered says which one if it is missing.
