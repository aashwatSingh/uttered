# Third-party notices

Uttered's own code is MIT licensed. It is built on other people's work, which keeps its
own licence.

## Speech models

Models are not part of the installer. Uttered downloads the one you pick.

| In Settings | Model | By | Licence |
|---|---|---|---|
| Parakeet English | Parakeet TDT 0.6b v2 | NVIDIA | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Parakeet Multilingual | Parakeet Ultra, based on Parakeet TDT 0.6b v3 | Moondream, on NVIDIA's model | CC BY 4.0 |
| Parakeet Small | [Parakeet TDT-CTC 110m](https://huggingface.co/nvidia/parakeet-tdt_ctc-110m), its transducer part | NVIDIA | CC BY 4.0 |
| Whisper Turbo | Whisper large-v3-turbo | OpenAI | MIT |
| Whisper Base | Whisper base.en | OpenAI | MIT |

All were converted to ONNX and quantised by the sherpa-onnx project.

## Summary model

Downloaded only if you ask for summaries of meetings.

| Model | By | Licence |
|---|---|---|
| [Gemma 4 E4B](https://huggingface.co/google/gemma-4-E4B-it-qat-q4_0-gguf), quantised by its maker | Google DeepMind | Apache 2.0 |

## Included in the app

| Part | Licence |
|---|---|
| [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) and the libraries built into it | Apache 2.0 |
| [ONNX Runtime](https://github.com/microsoft/onnxruntime) | MIT |
| [llama.cpp and ggml](https://github.com/ggml-org/llama.cpp), in `uttered-writer` | MIT |
| [Silero VAD](https://github.com/snakers4/silero-vad) voice detection model | MIT |
| [Tauri](https://tauri.app) | MIT or Apache 2.0 |
| React | MIT |
| SQLite | Public domain |
| Common English word list, derived from [SCOWL](http://wordlist.aspell.net/) | SCOWL notice, in full in `crates/text/data/README.txt` |
| Newsreader font | SIL Open Font License 1.1, see `public/fonts/OFL-Newsreader.txt` |
| IBM Plex Mono font | SIL Open Font License 1.1, see `public/fonts/OFL-IBMPlexMono.txt` |

The installed app has all the licence texts, including those of every Rust crate and npm
package in it, in `THIRD-PARTY-LICENSES.txt` next to the program. Where a package brings no
licence file, the standard text of its licence is there with its authors' names.
`scripts/make-notices.mjs` makes that file.

## Used in tests only

Words from four minutes of meeting ES2004b of the [AMI Meeting Corpus](https://groups.inf.ed.ac.uk/ami/corpus/) by the University of Edinburgh and the AMI consortium, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), as recognised by our speech model and with an echo added by calculation. In `crates/engine/tests/data/echo.tsv`. Not part of the app.
