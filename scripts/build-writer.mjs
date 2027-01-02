// Builds the program that writes meeting notes and puts it where the installer looks for it.
//   node scripts/build-writer.mjs
// Needs cmake and libclang. Only the installer needs the result: without it the app works,
// and the page of a meeting behaves as if no writing model were there.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

process.chdir(join(dirname(fileURLToPath(import.meta.url)), ".."));
const host = /^host: (.+)$/m.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))[1];
const exe = host.includes("windows") ? ".exe" : "";
const env = {
  ...process.env,
  // The library is built for AVX2 and the program asks the processor before it uses it. Rust
  // itself is not told, or it would leave that question out.
  ...(host.startsWith("x86_64") && Object.fromEntries(["AVX", "AVX2", "FMA", "F16C", "BMI2", "SSE42"].map((f) => [`GGML_${f}`, "ON"]))),
  // The C runtime inside the program, as in the app itself (.cargo/config.toml). The second
  // one is for CMake, which otherwise adds the shared runtime after the first has said static.
  LLAMA_STATIC_CRT: "1",
  CMAKE_MSVC_RUNTIME_LIBRARY: "MultiThreaded",
};
// Built beside its own crate, not under target/: the build cache of the workflows clears out of
// target/ whatever the workspace does not use, and that is all of llama.cpp.
execFileSync("cargo", ["build", "--release", "--locked", "--manifest-path", "crates/writer/Cargo.toml", "--target-dir", "crates/writer/target"], { stdio: "inherit", env });
const built = `crates/writer/target/release/uttered-writer${exe}`;
mkdirSync("target/writer/release", { recursive: true });
// Where a development build of the app looks for it.
copyFileSync(built, `target/writer/release/uttered-writer${exe}`);
// For the installer: Tauri wants the target in the name of the file and takes it off again.
const out = `target/writer/uttered-writer-${host}${exe}`;
copyFileSync(built, out);
console.log(`${out}, ${(statSync(out).size / 1e6).toFixed(1)} MB`);
