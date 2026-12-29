# Third-party notices

Uttered's own code is MIT licensed. It is built on other people's work, which keeps its
own licence.

## Speech models

Models are not part of the installer. Uttered downloads the one you pick.

| Model | By | Licence |
|---|---|---|
| Parakeet TDT 0.6b (v2, v3) and other Parakeet models | NVIDIA | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Credit: "NVIDIA Parakeet", converted to ONNX and quantised for sherpa-onnx |
| Canary 180M Flash | NVIDIA | CC BY 4.0, same conversion |
| Whisper | OpenAI | MIT |
| Moonshine (English models) | Useful Sensors | MIT |

## Included in the app

| Part | Licence |
|---|---|
| [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) and the libraries built into it | Apache 2.0 |
| [ONNX Runtime](https://github.com/microsoft/onnxruntime) | MIT |
| [Silero VAD](https://github.com/snakers4/silero-vad) voice detection model | MIT |
| [Tauri](https://tauri.app) | MIT or Apache 2.0 |
| React | MIT |
| SQLite | Public domain |
| English word list, derived from SCOWL | SCOWL notice, in full in `crates/text/data/README.txt` |
| Newsreader font | SIL Open Font License 1.1, see `public/fonts/OFL-Newsreader.txt` |
| IBM Plex Mono font | SIL Open Font License 1.1, see `public/fonts/OFL-IBMPlexMono.txt` |

The Rust and JavaScript packages used to build the app are listed in `Cargo.toml` and
`package.json`, each under its own permissive licence.
