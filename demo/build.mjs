// node demo/build.mjs          the wasm, then the site, into demo/dist
// node demo/build.mjs --wasm   the wasm alone (enough for the tests and the dev server)
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const demo = dirname(fileURLToPath(import.meta.url));
const root = dirname(demo);
const target = resolve(process.env.CARGO_TARGET_DIR ?? join(demo, "engine", "target"));
const run = (command, args) => execFileSync(command, args, { cwd: root, stdio: "inherit" });

// Not --locked: the lock file names the version of crates/text, which changes with every release.
run("cargo", [
  "build", "--release", "--target", "wasm32-unknown-unknown",
  "--manifest-path", join(demo, "engine", "Cargo.toml"), "--target-dir", target,
]);
const wasm = join(demo, "web", "engine", "pkg", "uttered_engine.wasm");
mkdirSync(dirname(wasm), { recursive: true });
copyFileSync(join(target, "wasm32-unknown-unknown", "release", "uttered_engine.wasm"), wasm);
console.log(`wasm: ${statSync(wasm).size} bytes`);

if (!process.argv.includes("--wasm")) {
  run(process.execPath, [join(root, "node_modules", "vite", "bin", "vite.js"), "build", "--config", join(demo, "vite.config.ts")]);
}
