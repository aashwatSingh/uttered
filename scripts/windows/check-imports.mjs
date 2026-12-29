// Fails if a program or DLL needs a runtime that a clean Windows 10 machine does not
// have and that is not shipped next to it.
//   node check-imports.mjs <file or folder> [...]
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { basename, join } from "node:path";

// Visual C++, OpenMP, GCC and debug runtimes, and our speech libraries (Windows has its
// own older onnxruntime.dll, which must never be picked up). The runtimes are often present on build machines
// and missing on new ones. The Universal CRT (ucrtbase, api-ms-win-crt-*) ships with
// Windows 10 and is fine.
const NOT_ON_CLEAN_WINDOWS =
  /^(vcruntime\d.*|msvcp\d.*|msvcr\d.*|concrt\d.*|vcomp\d.*|vccorlib\d.*|libomp.*|libiomp.*|libgcc.*|libstdc\+\+.*|libwinpthread.*|ucrtbased|onnxruntime.*|sherpa.*|cargs)\.dll$/i;

function imports(path) {
  const b = readFileSync(path);
  if (b.length < 64 || b.toString("latin1", 0, 2) !== "MZ") throw new Error(`${path} is not a Windows binary`);
  const pe = b.readUInt32LE(0x3c);
  const sections = b.readUInt16LE(pe + 6);
  const optionalSize = b.readUInt16LE(pe + 20);
  const optional = pe + 24;
  const is64 = b.readUInt16LE(optional) === 0x20b;
  const directories = optional + (is64 ? 112 : 96);
  const table = [];
  for (let i = 0; i < sections; i++) {
    const s = optional + optionalSize + i * 40;
    table.push({ size: Math.max(b.readUInt32LE(s + 8), b.readUInt32LE(s + 16)), address: b.readUInt32LE(s + 12), offset: b.readUInt32LE(s + 20) });
  }
  const at = (rva) => {
    const s = table.find((x) => rva >= x.address && rva < x.address + x.size);
    if (!s) throw new Error(`${path}: address ${rva} is outside every section`);
    return rva - s.address + s.offset;
  };
  const name = (rva) => b.toString("latin1", at(rva), b.indexOf(0, at(rva)));
  const names = [];
  // Directory 1 is the import table, 13 the delay-load table.
  for (const [index, size, nameField] of [[1, 20, 12], [13, 32, 4]]) {
    const rva = b.readUInt32LE(directories + index * 8);
    if (!rva) continue;
    for (let p = at(rva); b.readUInt32LE(p + nameField) !== 0; p += size) names.push(name(b.readUInt32LE(p + nameField)));
  }
  return names;
}

const files = [];
const walk = (path) => {
  if (statSync(path).isDirectory()) for (const f of readdirSync(path)) walk(join(path, f));
  else if (/\.(exe|dll)$/i.test(path) && !/^unins|webview2.*setup/i.test(basename(path))) files.push(path);
};
process.argv.slice(2).forEach(walk);
if (files.length === 0) {
  console.log("::error title=imports::no program or DLL found to check");
  process.exit(1);
}
const shipped = new Set(files.map((f) => basename(f).toLowerCase()));
const bad = [];
for (const file of files) {
  const list = imports(file);
  console.log(`${basename(file)}: ${list.join(" ")}`);
  for (const dll of list) {
    if (shipped.has(dll.toLowerCase())) continue;
    if (NOT_ON_CLEAN_WINDOWS.test(dll)) bad.push(`${basename(file)} needs ${dll}`);
    // Anything else has to be part of Windows. "api-ms-" names are not files.
    else if (process.platform === "win32" && !/^(api|ext)-ms-/i.test(dll) && !existsSync(join(process.env.SystemRoot, "System32", dll))) {
      bad.push(`${basename(file)} needs ${dll}, which is not part of Windows`);
    }
  }
}
if (bad.length) {
  console.log(`::error title=missing runtime on a clean Windows::${bad.join("%0A")}`);
  process.exit(1);
}
const all = [...new Set(files.flatMap(imports).map((d) => d.toLowerCase()))].sort();
console.log(`::notice title=imports::${files.length} files checked, only Windows' own DLLs or shipped ones: ${all.join(" ")}`);
