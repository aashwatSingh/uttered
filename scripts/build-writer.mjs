// Builds the program that writes meeting notes and puts it where the installer looks for it.
//   node scripts/build-writer.mjs
// Needs cmake and libclang. Only the installer needs the result: without it the app works,
// and the page of a meeting behaves as if no writing model were there.
import { execFileSync } from "node:child_process";
import { copyFileSync, statSync } from "node:fs";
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
execFileSync("cargo", ["build", "--release", "--locked", "--manifest-path", "crates/writer/Cargo.toml", "--target-dir", "target/writer"], { stdio: "inherit", env });
// Tauri wants the target in the name of the file and takes it off again in the installer.
const built = `target/writer/release/uttered-writer${exe}`;
const out = `target/writer/uttered-writer-${host}${exe}`;
copyFileSync(built, out);
console.log(`${out}, ${(statSync(out).size / 1e6).toFixed(1)} MB`);
