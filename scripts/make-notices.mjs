// Writes target/notices/THIRD-PARTY-LICENSES.txt, which the installers put next to the
// app: our licence, the models, the native libraries, the word list, the fonts, and
// every Rust crate and npm package that ends up in the program.
//   node scripts/make-notices.mjs [rust target triple]
// Run it after `npm ci`. It fails if something it should list cannot be found.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
process.chdir(root);
const triple = process.argv[2] || (process.platform === "win32" ? "x86_64-pc-windows-msvc" : "x86_64-unknown-linux-gnu");
const read = (path) => readFileSync(path, "utf8").replace(/\r\n/g, "\n").trim();
const LICENCE_FILE = /^(licen[cs]e|copying|notice|unlicense|copyright)([-._].*)?$/i;

// Each distinct licence text is printed once, under the names of everything that uses it.
const texts = new Map();
const packages = [];
function add(name, licence, folder) {
  packages.push(`${name}  (${licence})`);
  for (const file of readdirSync(folder).filter((f) => LICENCE_FILE.test(f)).sort()) {
    const path = join(folder, file);
    if (!statSync(path).isFile()) continue;
    const text = read(path);
    if (!texts.has(text)) texts.set(text, []);
    texts.get(text).push(name);
  }
}

// Rust: what the app links against on this target. Build tools and tests are left out.
// The writer of meeting notes is a program of its own, with its own list.
const found = new Map();
for (const [name, manifest] of [["uttered", "Cargo.toml"], ["uttered-writer", "crates/writer/Cargo.toml"]]) {
  const meta = JSON.parse(
    execFileSync("cargo", ["metadata", "--format-version", "1", "--filter-platform", triple, "--manifest-path", manifest], { maxBuffer: 256 * 1024 * 1024 }),
  );
  const byId = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const app = meta.packages.find((p) => p.name === name && p.source === null);
  const seen = new Set();
  const queue = [app.id];
  while (queue.length) {
    const id = queue.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const dep of nodes.get(id).deps) {
      if (dep.dep_kinds.some((k) => k.kind === null)) queue.push(dep.pkg);
    }
  }
  for (const id of seen) if (byId.get(id).source !== null) found.set(`${byId.get(id).name} ${byId.get(id).version}`, byId.get(id));
}
const crates = [...found.values()];
crates.sort((a, b) => a.name.localeCompare(b.name));
for (const p of crates) add(`${p.name} ${p.version}`, p.license ?? "see its licence file", dirname(p.manifest_path));
const rust = packages.splice(0);

// npm: the packages the pages are built from, and theirs.
const npm = new Set();
function walk(name, from) {
  let dir = from;
  while (!existsSync(join(dir, "node_modules", name, "package.json"))) {
    if (dir === dirname(dir)) throw new Error(`npm package ${name} is not installed`);
    dir = dirname(dir);
  }
  const folder = join(dir, "node_modules", name);
  if (npm.has(folder)) return;
  npm.add(folder);
  const json = JSON.parse(read(join(folder, "package.json")));
  add(`${json.name} ${json.version}`, json.license ?? "see its licence file", folder);
  for (const dep of Object.keys(json.dependencies ?? {})) walk(dep, folder);
}
for (const name of Object.keys(JSON.parse(read("package.json")).dependencies)) walk(name, root);
const js = packages.splice(0).sort();

const MIT = (who) => `Copyright (c) ${who}

Permission is hereby granted, free of charge, to any person obtaining a copy of this
software and associated documentation files (the "Software"), to deal in the Software
without restriction, including without limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR
PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE
FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.`;

const catalogue = read("crates/engine/src/catalogue.rs");
const credits = [...catalogue.matchAll(/credit: "([^"]+)"/g)].map((m) => m[1]);
if (!credits.length) throw new Error("no model credits found in the engine catalogue");
const writers = [...read("crates/engine/src/writers.rs").matchAll(/credit: "([^"]+)"/g)].map((m) => m[1]);
if (!writers.length) throw new Error("no credits found for the writing models");
const llama = found.get([...found.keys()].find((k) => k.startsWith("llama-cpp-sys-2 ")));
const llamaLicence = read(join(dirname(llama.manifest_path), "llama.cpp", "LICENSE"));
// One of its files has another owner, who is named only at its top.
const sgemm = read(join(dirname(llama.manifest_path), "llama.cpp", "ggml", "src", "ggml-cpu", "llamafile", "sgemm.cpp"));
const mozilla = /^(?:\/\/.*\r?\n)+/.exec(sgemm)[0].replace(/^\/\/ ?/gm, "").trim();
if (!/Mozilla Foundation[^]*SOFTWARE\.$/.test(mozilla)) throw new Error("sgemm.cpp: its notice is not where it was");
const words = read("crates/text/data/README.txt");
if (!words.includes("SCOWL notice")) throw new Error("the SCOWL notice is missing");

const section = (title, body) => `\n${"=".repeat(78)}\n${title}\n${"=".repeat(78)}\n\n${body}\n`;
const out = [
  "Uttered: licences and notices",
  section("Uttered", read("LICENSE")),
  section(
    "Speech models (downloaded by the app, not part of the installer)",
    `${credits.join("\n")}\n\nCC BY 4.0: https://creativecommons.org/licenses/by/4.0/legalcode\nThe models are converted to ONNX and quantised.`,
  ),
  section(
    "Writing models for meeting notes (downloaded by the app, not part of the installer)",
    `${writers.join("\n")}\n\nApache License 2.0: https://www.apache.org/licenses/LICENSE-2.0`,
  ),
  section("Overview", read("docs/THIRD-PARTY.md")),
  section(
    "Native libraries built into the program",
    [
      "sherpa-onnx, kaldi-native-fbank, kaldi-decoder, kaldifst, OpenFst and ssentencepiece",
      "are under the Apache License 2.0, whose text is below with the Rust crate sherpa-onnx-sys.",
      "",
      `ONNX Runtime (MIT)\n\n${MIT("Microsoft Corporation")}`,
      "",
      `Silero VAD (MIT)\n\n${MIT("2020-present Silero Team")}`,
      "",
      `utf8proc (MIT)\n\n${MIT("2014-2021 Steven G. Johnson, Jiahao Chen, Tony Kelman, Jonas Fackler and other contributors")}`,
      "",
      "KISS FFT (BSD 3-Clause)\n\nCopyright (c) 2003-2010 Mark Borgerding. All rights reserved.",
      "Redistribution and use in source and binary forms, with or without modification, are",
      "permitted provided that the following conditions are met: redistributions of source code",
      "must retain the above copyright notice, this list of conditions and the following",
      "disclaimer; redistributions in binary form must reproduce the above copyright notice, this",
      "list of conditions and the following disclaimer in the documentation and/or other",
      "materials provided with the distribution; neither the author nor the names of any",
      "contributors may be used to endorse or promote products derived from this software without",
      "specific prior written permission.",
      'THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS',
      "OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF",
      "MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE",
      "COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,",
      "EXEMPLARY, OR CONSEQUENTIAL DAMAGES HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY ARISING",
      "IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.",
    ].join("\n"),
  ),
  section("llama.cpp and ggml, in uttered-writer", llamaLicence),
  section("tinyBLAS by Mozilla, in llama.cpp", mozilla),
  section("Common English word list", words),
  section("Newsreader font", read("public/fonts/OFL-Newsreader.txt")),
  section("IBM Plex Mono font", read("public/fonts/OFL-IBMPlexMono.txt")),
  section("Rust crates", rust.join("\n")),
  section("npm packages", js.join("\n")),
  "\nLicence texts from those crates and packages follow.\n",
  ...[...texts].map(([text, users]) => section(users.join(", "), text)),
].join("\n");

mkdirSync("target/notices", { recursive: true });
writeFileSync("target/notices/THIRD-PARTY-LICENSES.txt", out);
console.log(`${rust.length} crates, ${js.length} npm packages, ${texts.size} licence texts, ${(out.length / 1024).toFixed(0)} KB`);
