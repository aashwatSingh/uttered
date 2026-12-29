/** The plain C ABI of `demo/engine`: JSON in, JSON out, through the module's own memory. */
import type { Edit } from "./index";

interface Exports {
  memory: WebAssembly.Memory;
  alloc(len: number): number;
  dealloc(ptr: number, len: number): void;
  /** Takes over the input buffer. The result is `ptr << 32 | len`; 0 means the request was bad. */
  clean(ptr: number, len: number): bigint;
}

export interface Wasm {
  clean(request: unknown): { text: string; edits: Edit[] };
}

/** Half a surrogate pair becomes U+FFFD, which Rust can read. The length stays the same. */
const wellFormed = (_key: string, value: unknown) =>
  typeof value === "string" ? value.replace(/\p{Surrogate}/gu, "\uFFFD") : value;

export async function instantiate(bytes: BufferSource): Promise<Wasm> {
  const module = await WebAssembly.compile(bytes);
  const start = () => new WebAssembly.Instance(module).exports as unknown as Exports;
  let exports = start();
  return {
    clean(request) {
      const input = new TextEncoder().encode(JSON.stringify(request, wellFormed));
      try {
        const ptr = exports.alloc(input.length);
        new Uint8Array(exports.memory.buffer, ptr, input.length).set(input);
        const result = exports.clean(ptr, input.length);
        const at = Number(result >> 32n);
        const len = Number(result & 0xffffffffn);
        if (!len) throw new Error("bad request");
        const json = new TextDecoder().decode(new Uint8Array(exports.memory.buffer, at, len));
        exports.dealloc(at, len);
        return JSON.parse(json) as { text: string; edits: Edit[] };
      } catch (cause) {
        // A trap (a Rust panic) leaves the instance in an unknown state: start a fresh one.
        exports = start();
        throw new Error("The clean-up engine could not process that text.", { cause });
      }
    },
  };
}
