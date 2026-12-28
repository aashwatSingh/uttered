# How voice dictation apps of this kind work

Research notes, read in December 2026. The reference product is Wispr Flow. Everything here is our own summary of public pages. Claims are marked by who says them: **maker** (Wispr or its supplier), **open source** (project pages), **third party** (reviews, guides, inference). Pages change; recheck before relying on a number.

## 1. The pipeline

1. A global shortcut (hold, or toggle for hands-free) starts microphone capture ([maker](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)).
2. The app gathers context: which app or site is in front and some nearby text ([maker](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)).
3. Audio and context go to Wispr's servers. The desktop app keeps working offline only to the extent of saving audio for a later retry ([maker](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)). A [third-party guide](https://www.getvoibe.com/resources/how-to-build-open-source-wispr-flow-alternative/) states there is no offline mode.
4. Speech recognition, then a language model that formats the transcript ([maker's inference supplier](https://www.baseten.co/resources/customers/wispr-flow/)).
5. The text is pasted through the clipboard into the focused field, and the old clipboard is put back ([maker](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)).
6. Audio and both raw and formatted text are kept in history for retry and undo ([maker](https://docs.wisprflow.ai/articles/5373093536-how-do-i-use-smart-formatting-and-backtrack)).

Uttered keeps this shape but does steps 3 and 4 on the user's computer.

## 2. Latency budget

| Figure | Source |
|---|---|
| Text on screen within 700 ms of the user stopping | [maker](https://wisprflow.ai/post/technical-challenges), [maker](https://wisprflow.ai/canto-1-results) (includes recognition, formatting, OS and network) |
| Split: speech model under 200 ms, language model under 200 ms, network under 200 ms | [maker](https://wisprflow.ai/post/technical-challenges) (stated as the goal) |
| 700 ms is measured at p99; the language model produces 100+ tokens in under 250 ms | [supplier](https://www.baseten.co/resources/customers/wispr-flow/) |
| They track the share of dictations taking over 1 s | [maker](https://wisprflow.ai/canto-1-results) |

For us: no network leg, but CPU inference. Load the model once and keep it warm, do voice activity detection and, for long speech, recognise finished segments while the user is still talking. Measure the slow cases, not the median.

## 3. Models

- Cleanup models: fine-tuned Llama, served with TensorRT-LLM on AWS through Baseten ([supplier](https://www.baseten.co/resources/customers/wispr-flow/), an older case study; it may not describe today's setup).
- Speech: until September 2026 several recognisers ran per dictation and the best result was used; an in-house model, Canto, replaced them, cutting slow desktop dictations by 54% ([maker](https://wisprflow.ai/canto-1-results)).
- Canto starts from a large pretrained speech and text model, then gets supervised fine-tuning and reinforcement learning (GRPO) on real dictations from users who opted in ([maker](https://wisprflow.ai/canto)).
- The maker reports the lowest word error rate on its own real-dictation test set, and that 1 to 2 word clips are the hardest for every model tested ([maker](https://wisprflow.ai/canto)). These are self-reported.
- Which speech models ran before Canto is not stated in the pages read. Claims that it used OpenAI Whisper are third-party guesses.
- Open source alternative: [Handy](https://github.com/cjpais/Handy) (MIT, Rust and Tauri) runs Whisper or Parakeet V3 locally with Silero voice activity detection, and recommends Parakeet for machines without a strong GPU.

## 4. Context

All from the [maker's context page](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness):

- App category (AI, email, work messaging, personal messaging, document, other) picks the writing style; in browsers the site decides.
- Text around the cursor drives capitalisation, spacing and final punctuation. Placeholder text is ignored.
- Names on screen help spelling. Screenshots are a separate option, off by default.
- Password, sensitive and number-only fields are excluded, with a noted gap for some custom password fields on macOS.

## 5. Clean-up

Maker, from [formatting and backtrack](https://docs.wisprflow.ai/articles/5373093536-how-do-i-use-smart-formatting-and-backtrack): fillers, punctuation, paragraphs at topic changes, lists from number or sequence words, spoken punctuation and line breaks, and removal of abandoned attempts when a correction is clear. Dictation into AI apps and coding terminals gets unformatted text. If formatting fails, the unformatted transcript is pasted.

Four cleanup levels (none, light, medium, high) exist ([maker](https://docs.wisprflow.ai/articles/4283510616-auto-cleanup-control-how-much-flow-edits-your-dictation-beta), [third-party detail](https://github.com/vkorost/wispr-flow-field-guide/blob/main/book/chapters/07-cleanup-engine.md), which also says "press enter" at the end sends Return and is confirmed on first use). Over-eager cleanup that changed words was a real source of complaints ([Digital Trends](https://www.digitaltrends.com/computing/wispr-flow-asked-its-haters-what-was-wrong-and-more-than-700-people-answered/)). Lesson: conservative defaults, raw text always recoverable.

## 6. Personalisation

- Dictionary of words and misspelling-to-correct pairs; up to 200 of each are sent with a dictation; whole-word matching that leaves contractions alone ([maker](https://docs.wisprflow.ai/articles/4052411709-teach-flow-your-words-with-the-dictionary)).
- Snippets: spoken trigger to fixed text, expansion up to 4,000 characters ([maker](https://docs.wisprflow.ai/articles/9639977157-view-shared-dictionary-words-and-snippets-in-the-admin-portal), [maker](https://docs.wisprflow.ai/articles/5784437944-create-and-use-snippets)).
- Learning from edits: the maker watches corrections, keeps the ones that look like recognition errors (using alignment confidence and the edit's shape) and trains on them ([maker](https://wisprflow.ai/canto)).
- Context bias has a cost: a model taught to trust supplied words also adopts wrong, similar-sounding ones ([maker](https://wisprflow.ai/canto)). Lesson for dictionary matching: do not fuzzy-replace aggressively.
- Command mode is a separate shortcut, off by default and paid; it edits the selection or writes new text, and can send questions to a search service ([maker](https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode)).

## 7. What breaks in practice

| Problem | Source |
|---|---|
| Release under 0.5 s cancels; releasing before the mic opens also cancels; a second press in that window means hands-free | [maker](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts) |
| 19 minute warning, 20 minute stop with transcription; "no audio" notice after 6 s | [maker](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free), [maker](https://docs.wisprflow.ai/articles/3566082841-fix-missing-first-words-in-transcriptions) |
| Bluetooth headsets start slowly and lose first words; built-in or wired mics recommended | [maker](https://docs.wisprflow.ai/articles/3566082841-fix-missing-first-words-in-transcriptions), [Handy](https://github.com/cjpais/Handy) (recording also lowers playback quality) |
| Clipboard restore races: slow apps need seconds; not every format can be restored | [maker](https://docs.wisprflow.ai/articles/1621472516-flow-fails-to-detect-text-fields-or-inserts-incorrectly-on-non-qwerty-keyboard-layouts) |
| Elevated Windows apps reject paste; some terminals need another paste chord; no focused field | [maker](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation) |
| Linux Wayland has no single way to type into apps; needs wtype, dotool or ydotool depending on compositor | [Handy](https://github.com/cjpais/Handy) |
| Direct typing drops characters or breaks on non-US layouts; wl-copy can race and paste the old clipboard | Handy issues [429](https://github.com/cjpais/handy/issues/429), [439](https://github.com/cjpais/handy/issues/439), [502](https://github.com/cjpais/handy/issues/502), [2521](https://github.com/cjpais/handy/issues/2521) |
| The Fn key is only visible from Apple keyboards | [Handy](https://github.com/cjpais/Handy) |
| On macOS, a rebuilt app with a new signature loses its microphone and accessibility grants | [third party](https://www.getvoibe.com/resources/how-to-build-open-source-wispr-flow-alternative/) |
| A floating bar fixed in one place covers buttons; users asked to move it | [Digital Trends](https://www.digitaltrends.com/computing/wispr-flow-asked-its-haters-what-was-wrong-and-more-than-700-people-answered/) |

## 8. Not confirmed

- The desktop client's internal stack (framework, key hooks, audio library). Nothing read states it.
- Current cleanup model and hosting.
- Exact rules for deciding what counts as a self-correction; the maker only says the whole dictation is used as context.
