/**
 * The demo's engine: Uttered's Rust clean-up (`crates/text`) as WebAssembly, and the browser's own
 * speech recognition. The wasm is built by `node demo/build.mjs` (`--wasm` for that part alone).
 */
import wasmUrl from "./pkg/uttered_engine.wasm?url";
import { instantiate, type Wasm } from "./wasm";

export { listen, speechSupported, type Heard } from "./speech";

export type Tone = "formal" | "casual" | "veryCasual";

export interface Options {
  tone: Tone;
  removeFillers: boolean;
  backtrack: boolean;
  lists: boolean;
  numbers: boolean;
  spokenPunctuation: boolean;
  dictionary: { write: string; hears: string[] }[];
  snippets: { say: string; write: string }[];
}

export interface Edit {
  /** What the Rust engine did: filler, backtrack, punctuation, dictionary, snippet, list, number or style. */
  kind: string;
  /** What was said. Empty when something was only added. */
  from: string;
  /** What was written. Empty when something was only removed. */
  to: string;
  /** Where `from` starts in the raw text, as a JavaScript string index. Edits are in order and never overlap. */
  at: number;
}

export interface Cleaned {
  text: string;
  edits: Edit[];
  /** How long the clean-up took, in milliseconds. */
  ms: number;
}

/** The dictionary word and the snippet are there so that the examples can use them. */
export const DEFAULTS: Options = {
  tone: "formal",
  removeFillers: true,
  backtrack: true,
  lists: true,
  numbers: true,
  spokenPunctuation: true,
  dictionary: [{ write: "Siobhan", hears: ["shivawn", "shavonne", "chevonne"] }],
  snippets: [{ say: "my calendar link", write: "https://cal.example.com/sam" }],
};

export { EXAMPLES } from "./examples";

let wasm: Wasm | undefined;
let loading: Promise<void> | undefined;

export function loadEngine(): Promise<void> {
  loading ??= (async () => {
    try {
      const response = await fetch(wasmUrl);
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      wasm = await instantiate(await response.arrayBuffer());
      // The first call is slow, because the browser compiles the code then. Here nobody waits for it.
      clean("a");
    } catch (cause) {
      loading = undefined; // The next call tries again.
      throw new Error("The clean-up engine could not be loaded. Reload the page to try again.", { cause });
    }
  })();
  return loading;
}

export function clean(raw: string, options: Partial<Options> = {}): Cleaned {
  if (!wasm) throw new Error("The clean-up engine is not loaded yet.");
  const o = { ...DEFAULTS, ...options };
  const request = {
    raw,
    options: {
      cleanup: {
        removeFillers: o.removeFillers,
        backtrack: o.backtrack,
        lists: o.lists,
        numbers: o.numbers,
        spokenPunctuation: o.spokenPunctuation,
      },
      tone: o.tone,
      dictionary: o.dictionary.map((d) => ({ word: d.write, soundsLike: d.hears })),
      snippets: o.snippets.map((s) => ({ trigger: s.say, expansion: s.write })),
    },
  };
  const start = performance.now();
  const { text, edits } = wasm.clean(request);
  return { text, edits, ms: performance.now() - start };
}
