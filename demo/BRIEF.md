# Browser demo of Uttered

Goal: a visitor understands Uttered in ten seconds and tries it for real in a minute, with no install.
It is a static site (no server, relative URLs, works under a subpath such as /uttered/) built to `demo/dist`.

What works for real:
1. Hold Space (or press and hold the talk button), talk, let go: text lands in the chosen pretend app.
2. No microphone or browser support: pick an example, or type what you would say. Same engine, same path.
3. The tidying is Uttered's own Rust engine (`crates/text`) compiled to WebAssembly, never a copy or a fake.

Honest about: browser speech recognition is the browser's, not Uttered's. Some browsers send audio to their
maker. Say so next to the talk button before the first use, and do not touch the microphone until the person asks.
The Windows app recognises speech on the computer itself.

## Contract: `demo/web/engine/index.ts` (owned by agent Engine)

    export type Tone = "formal" | "casual" | "veryCasual";
    export interface Options { tone: Tone; removeFillers: boolean; backtrack: boolean; lists: boolean; numbers: boolean; spokenPunctuation: boolean;
      dictionary: { write: string; hears: string[] }[]; snippets: { say: string; write: string }[] }
    export interface Edit { kind: string; from: string; to: string; at: number }
    export interface Cleaned { text: string; edits: Edit[]; ms: number }
    export const DEFAULTS: Options;
    export function loadEngine(): Promise<void>;             // rejects with a plain message
    export function clean(raw: string, options?: Partial<Options>): Cleaned;   // after loadEngine
    export type Heard = { kind: "partial" | "final"; text: string } | { kind: "level"; value: number /* 0..1 */ } | { kind: "error"; reason: "denied" | "noMic" | "network" | "unsupported" | "nothing"; message: string };
    export function speechSupported(): boolean;
    export function listen(on: (h: Heard) => void): { stop(): void; cancel(): void };  // after stop: exactly one final or error; after cancel: nothing
    export const EXAMPLES: { id: string; title: string; said: string; app: "chat" | "email" | "notes" }[];  // 6, each shows a different feature

`at` and `kind` are whatever the Rust engine reports, documented in the file.

## Ownership
- Engine: `demo/engine/**`, `demo/web/engine/**`, `demo/build.mjs`, `demo/vite.config.ts`, `demo/tests/engine.*`
- Page: every other file in `demo/web/**`, `demo/tests/page.*`
- Neither edits `src`, `src-tauri`, `crates`, `.github`, root config, or this file. Reuse `src` by importing or by copying into demo/web.
- No git commits, pushes or branch changes: the lead does that. Do not start more agents.
- Copy: plain, short, sentence case, no em dashes. No names of other dictation products. No analytics, no outside requests, fonts from `public/fonts`.
- Use CARGO_TARGET_DIR=/home/user/target-demo. Keep single commands under about a minute. Stop only processes you started.
