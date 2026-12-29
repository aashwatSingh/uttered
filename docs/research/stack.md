# Speech stack: choices and measurements

What the engine (`crates/engine`) is built on, why, and what Release must know. Figures marked **ours** were measured for Uttered. All others come from the publisher and are named as such.

## Library

`sherpa-onnx-sys` 2.0.4: the raw bindings of the official sherpa-onnx project, with ONNX Runtime inside. It does the job, so no other library was needed. We call it through a small layer of our own rather than the `sherpa-onnx` crate, because the library is C++ and may throw while it decodes. An exception that reaches Rust ends the process. `native/guard.cc` catches it and hands back an error.

Some kinds of damage in a model file make the library call `_Exit`, which nothing can catch. Three guards: every file is checked against a pinned SHA-256 when it is installed, sizes are checked at every load, and a mark lies on disk while a model is being opened. If the app dies during that, the next start checks every file in full first and reports the model as broken.

## Windows x64: linking

One static library, no DLLs beside `uttered.exe`. The build and the engine's unit tests pass on a GitHub Windows runner (commit a568f8f).

| Question | Answer |
|---|---|
| Archive | `sherpa-onnx-v2.0.4-win-x64-static-MT-Release-lib.tar.bz2`, 130 MB, 1.1 GB unpacked |
| SHA-256 | `e20324f24f74efd6977b7b17bd21f0304e019c49f57f03fc81b40302c29a2be3` |
| How the build finds it | `SHERPA_ONNX_ARCHIVE_DIR` names the folder that holds the archive. Without it the build script downloads the file itself and checks no hash |
| `onnxruntime.dll` in System32 | Windows ships its own. It cannot be loaded by mistake, because ONNX Runtime is part of `uttered.exe` and nothing imports a DLL of that name |
| Visual C++ runtime | Every object in the archive is marked `RuntimeLibrary=MT_StaticRelease`. The app is built with `-C target-feature=+crt-static` (`.cargo/config.toml`), so the C++ runtime is inside as well and nothing has to be installed. Without that flag the linker refuses the mix |
| System libraries | `dxgi`, `d3d12`, `setupapi`, `dbghelp`, `advapi32`, `pathcch`: named inside the archive, all part of Windows 10 and 11 |

Rejected: `sherpa-onnx-c-api.dll` (6 MB) with `onnxruntime.dll` (18 MB). If a scanner or installer loses our copy, Windows silently loads its own.

The Linux archive, for the test bed: `sherpa-onnx-v2.0.4-linux-x64-static-lib.tar.bz2`, SHA-256 `26b2dcc7d07885bf3d0662c656bd6f8bdd24f83dad024fead68b1571aba052ed`.

**File names.** The library takes UTF-8 paths and opens them with the wide Windows calls. One exception, found in its source: the word list for hint words is opened by a helper library that may not. Hint words are off, so no path takes that route today.

**Processor.** No AVX2 is needed. The speech detector, which runs on the same ONNX Runtime, was run on emulated processors from 2006 to 2010 (Conroe, Nehalem and Westmere, none of which has AVX) and gave the same results. The Parakeet encoders use unsigned 8-bit weights, which avoids the loss of accuracy that signed ones have on AVX2 without VNNI. A full model on an old processor is still to be run.

## Models

### Accuracy, ours

160 sentences from 16 speakers (the TIMIT sample that comes with NLTK) and 8 clips from LibriVox and LibriSpeech: 1,568 words of real recorded speech. Whisper's English text normaliser on both sides. Lower is better.

| Model | Words wrong | Licence |
|---|---|---|
| **Parakeet TDT 0.6b v2** (`parakeet-v2`) | **3.0%** | CC BY 4.0, NVIDIA |
| Parakeet Unified 0.6b | 2.8% | NVIDIA Open Model Licence |
| **Parakeet TDT-CTC 110m** (`parakeet-small`) | **4.2%** | CC BY 4.0, NVIDIA (see note) |
| **Parakeet Ultra 0.6b** (`parakeet-ultra`) | **4.3%** | CC BY 4.0, Moondream and NVIDIA |
| Parakeet TDT 0.6b v3 | 4.7% | CC BY 4.0, NVIDIA |
| Canary 180m flash | 4.9% | not checked, not offered |
| Moonshine base | 6.4% | MIT |

How sure is that? Drawing the sentences again at random 4,000 times, v2 beats Ultra in 98% and the small model in 98% of cases, and the small model always beats Moonshine. Ultra beats v3 in 83%, which is weak on its own, but the publisher's figures agree. Unified is no better than v2 as far as this test can tell.

Cutting recordings into pieces costs nothing: through the whole engine, v2 makes 3.1% errors on TIMIT and the small model 4.4%, against 3.1% and 4.5% for one call per sentence.

### Accuracy, the publisher's

FLEURS test set, 300 clips for each language, from the README files in the archives. Word error rate in percent.

| | English | German | French | Spanish |
|---|---|---|---|---|
| v2 | **6.5** | | | |
| Ultra | 8.5 | **5.2** | **7.5** | **3.8** |
| v3 | 11.2 | 6.8 | 8.7 | 4.6 |

### Which one to recommend

A function of the language, `ModelStore::recommended_id`:

- English: `parakeet-v2`. The fewest errors in both tests.
- The other 24 European languages, or not known: `parakeet-ultra`. The same size and structure as v3 with fewer errors in every language that was published.
- Any other language: `whisper-turbo`, the only one that knows them. It is slow without a fast computer.

`parakeet-small` is the choice for older computers.

### Licences

- Parakeet v2 and Ultra: CC BY 4.0 according to the README inside each archive, which is installed with the model. The licence asks for credit; `ModelStore::credits` returns the lines for the About page.
- Parakeet 110m: the archive has no licence file. NVIDIA's model page lists CC BY 4.0 as far as we know, but that page cannot be reached from the build box. **Look at `huggingface.co/nvidia/parakeet-tdt_ctc-110m` once before the release.**
- Whisper: MIT, OpenAI. Silero VAD, built into the app: MIT.

### Pinned files

The archives in the `asr-models` release of sherpa-onnx can be replaced at any time. All Parakeet 0.6b archives were on 25 December 2026. When that happens our hash no longer matches, and nobody can download the model until Uttered is updated.

**Advice for Release:** copy the archives of the catalogue unchanged into a release of our own repository, for instance `models-1`, and add that address as the second entry of `urls` in `crates/engine/src/catalogue.rs`. The licences allow it. GitHub takes files up to 2 GB.

Hashes and sizes of every archive and file are in `catalogue.rs`, taken from files that were downloaded and run.

## Speed

One processor thread, seconds of work for each second of speech, on the build box (Intel Xeon, Sapphire Rapids, 2.1 GHz). **Ours.**

| Model | Seconds |
|---|---|
| `parakeet-small` | 0.05 |
| `parakeet-ultra` | 0.16 |
| `parakeet-v2` | 0.17 |
| Whisper base.en | 0.20 |

To be measured again on a quiet box: time from key release to text, and loading time.

## Sound

- **Detector:** Silero VAD, built into the app (0.6 MB). It decides what reaches the recogniser. Hiss, mains hum, typing and a quiet room never do; speech with peaks down to -56 dB does.
- **Cutting:** the publisher measured 37 to 66% errors when three minutes go in as one clip, so recordings are cut at pauses into pieces of up to 20 seconds. The longer a piece, the shorter the pause that ends it. Each piece is decoded while the person goes on speaking.
- **Guessing the end:** every pause of 260 ms starts decoding as if the person were done. If they are, the text is ready when the key goes up.
- **Resampling:** our own windowed-sinc filter. Tones that would fold back into speech are at least 75 dB down, and the error up to 7 kHz is below -55 dB at every rate from 22 to 192 kHz.
