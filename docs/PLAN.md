# Uttered: build plan

Uttered is a desktop dictation app. Hold a key, talk, let go, and clean text appears where the cursor is, in any app. Speech recognition runs on the user's own computer.

It covers the same job as Wispr Flow with its own name, look, wording and code. Nothing (art, sounds, copy, code) is taken from that product.

## Scope of 0.1.0: Windows first

- **Windows 10 and 11, x64** is the release. It blocks on everything below.
- **Linux** is the test bed the team develops on. It must keep building and passing tests. Installers for it are a bonus, never a reason to delay.
- **macOS** is paused. Keep code that already exists behind `cfg`, don't write more, don't test it, don't build installers for it. No design choice may make it impossible later.

A Windows release needs proof from Windows itself: an end-to-end job on a GitHub Windows runner that installs the app, presses the real shortcut, feeds recorded speech, and checks the text that lands in another program.

## Targets

| What | Target |
|---|---|
| Key released to text inserted, 10 s utterance, no AI polish | under 700 ms on a recent laptop |
| Bar visible after key press | under 50 ms |
| First word never clipped | pre-roll buffer of 300 ms or a mic already open |
| Longest dictation | 20 minutes, with a warning at 19 |
| Lost dictations | none: audio is on disk until its text is saved |
| Installer without models | under 60 MB |

## Stack

| Layer | Choice | Why |
|---|---|---|
| Shell | Tauri 2 (latest stable 2.x, not the 3.0 alpha) | One Rust codebase for macOS, Windows and Linux, and a small download |
| Speech | `sherpa-onnx` official crate, Parakeet TDT 0.6b v3 int8 by default | Fast on CPU, 25 languages, punctuation built in, models hosted on GitHub releases |
| Clean-up | Own rule engine in Rust, optional AI polish through any OpenAI-compatible or Anthropic endpoint, or local Ollama | Works offline and predictably, better if the user adds a model |
| UI | React, TypeScript, Vite | Runs in a plain browser with a mock backend, so it can be tested there |
| Store | SQLite (`rusqlite`, bundled) | History, dictionary, snippets, notes |

## Who owns what

One owner per folder. Nobody edits another owner's folder; ask the lead instead.

| Role | Folder | Delivers |
|---|---|---|
| Lead | `docs/PLAN.md`, `docs/CONTRACT.md`, root files | Contract, integration, final review |
| Research | `docs/research/`, `docs/BEHAVIOUR.md` | How the category works, exact behaviours, edge cases |
| Engine | `crates/engine` | Microphone, resampling, VAD, recognition, model downloads, benchmarks |
| Text | `crates/text` | Clean-up rules, dictionary, snippets, styles, spoken commands |
| Shell | `src-tauri` | Shortcuts, insertion, session state machine, tray, windows, storage, AI polish |
| Interface | `src`, `index.html`, `bar.html`, `public` | Dashboard, floating bar, onboarding, settings |
| Release | `.github`, `scripts`, `README.md`, icons | CI, installers for three systems, docs |
| Stress | `tests`, bug reports | Fault injection, fuzzing, long runs, UI tests |
| Review | none | Independent review of correctness, security and privacy |

## Waves

1. Research, Engine, Text, Shell and Interface start together against `docs/CONTRACT.md`.
2. Lead integrates. Release adds packaging.
3. Stress and Review attack the integrated app. Owners fix what they find.
4. Repeat 3 until a pass finds nothing serious. Then tag a release.
