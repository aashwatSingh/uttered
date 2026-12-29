// node demo/single.mjs   packs demo/dist into one file that opens with a double click: demo/dist-single/uttered-demo.html
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const demo = dirname(fileURLToPath(import.meta.url));
const dist = join(demo, "dist");
const read = (path) => readFileSync(join(dist, path), "utf8");
const asset = (end) => {
  const found = readdirSync(join(dist, "assets")).filter((f) => f.endsWith(end));
  if (found.length !== 1) throw new Error(`expected one ${end} in dist/assets, found ${found.length}`);
  return found[0];
};
const data = (path, type) => `data:${type};base64,${readFileSync(join(dist, path)).toString("base64")}`;
// Functions as replacements, because the code contains "$&" and the like.
const swap = (text, from, to) => {
  const parts = text.split(from);
  if (parts.length < 2) throw new Error(`nothing to replace: ${from}`);
  return parts.join(to);
};

const [js, css, wasm] = [asset(".js"), asset(".css"), asset(".wasm")];
const script = read(`assets/${js}`)
  .replace(new RegExp(`(["'\`])[^"'\`]*${wasm.replaceAll(".", "\\.")}\\1`, "g"), () => JSON.stringify(data(`assets/${wasm}`, "application/wasm")))
  .replace(/(["'`])(?:\.\/)?mark\.svg\1/g, () => JSON.stringify(data("mark.svg", "image/svg+xml")))
  .replaceAll("</script", "<\\/script");
if (script.includes(wasm)) throw new Error("the engine is still loaded from a file");
const style = read(`assets/${css}`).replace(/url\((["']?)[^)"']*fonts\/([\w.-]+)\1\)/g, (_all, _quote, font) => `url(${data(`fonts/${font}`, "font/woff2")})`);
if (/url\((?!["']?(data:|#))/.test(style)) throw new Error("the styles still load a file");

let html = read("index.html").replace(/^.*rel="preload".*\n/gm, "").replace(/^.*<script type="module".*\n/m, "").replace(/^.*<link rel="stylesheet".*\n/m, "");
html = swap(html, "./mark.svg", data("mark.svg", "image/svg+xml"));
html = swap(html, '<script src="./theme.js"></script>', `<script>${read("theme.js")}</script>\n    <style>${style}</style>`);
html = swap(html, "  </body>", `    <script type="module">${script}</script>\n  </body>`);
mkdirSync(join(demo, "dist-single"), { recursive: true });
const out = join(demo, "dist-single", "uttered-demo.html");
writeFileSync(out, html);
console.log(`${out}: ${(html.length / 1e6).toFixed(1)} MB`);
