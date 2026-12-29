// Draws the installer's pictures: the app's mark over its black and white water (the same
// shader the app uses). Run after changing either:  node scripts/windows/make-installer-images.mjs
import { chromium } from "@playwright/test";
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = new URL("../../", import.meta.url);
const read = (path) => readFileSync(new URL(path, root));
const frag = /const FRAG = `([\s\S]*?)`;/.exec(read("src/lib/water.ts").toString())[1];
const font = (name) => read(`public/fonts/${name}`).toString("base64");

const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"] });
const page = await browser.newPage();
await page.setContent(`<style>
  @font-face { font-family: N; src: url(data:font/woff2;base64,${font("newsreader-italic.woff2")}); font-style: italic; }
</style><body></body>`);

const pictures = await page.evaluate(async ({ frag, mark }) => {
  await document.fonts.load("italic 500 40px N");
  const load = (src) => new Promise((done, fail) => { const i = new Image(); i.onload = () => done(i); i.onerror = fail; i.src = src; });
  const icon = await load("data:image/svg+xml;base64," + mark);

  function water(w, h, dark, scale) {
    const c = Object.assign(document.createElement("canvas"), { width: w, height: h });
    const gl = c.getContext("webgl", { preserveDrawingBuffer: true });
    const p = gl.createProgram();
    for (const [type, source] of [[gl.VERTEX_SHADER, "attribute vec2 p; void main(){gl_Position=vec4(p,0.,1.);}"], [gl.FRAGMENT_SHADER, frag]]) {
      const s = gl.createShader(type); gl.shaderSource(s, source); gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
      gl.attachShader(p, s);
    }
    gl.linkProgram(p); gl.useProgram(p);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    // The shader sizes its lines to the height; `scale` keeps them small in a short picture.
    gl.uniform2f(gl.getUniformLocation(p, "u_res"), w, h / scale);
    gl.uniform1f(gl.getUniformLocation(p, "u_time"), 14);
    gl.uniform1f(gl.getUniformLocation(p, "u_text"), -1);
    gl.uniform1f(gl.getUniformLocation(p, "u_dark"), dark);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    return c;
  }

  // Drawn four times too large, then reduced by halves, so lines and letters stay smooth.
  function half(from) {
    const c = Object.assign(document.createElement("canvas"), { width: from.width / 2, height: from.height / 2 });
    const x = c.getContext("2d"); x.imageSmoothingQuality = "high";
    x.drawImage(from, 0, 0, c.width, c.height);
    return c;
  }
  const pixels = (c) => Array.from(c.getContext("2d").getImageData(0, 0, c.width, c.height).data);
  function picture(w, h, draw) {
    const big = Object.assign(document.createElement("canvas"), { width: w * 4, height: h * 4 });
    const x = big.getContext("2d");
    x.scale(4, 4);
    draw(x);
    const twice = half(big), once = half(twice);
    return [{ w: once.width, h: once.height, rgba: pixels(once) }, { w: twice.width, h: twice.height, rgba: pixels(twice) }];
  }

  const sidebar = picture(164, 314, (x) => {
    x.drawImage(water(656, 1256, 1, 1), 0, 0, 164, 314);
    x.shadowColor = "rgba(0,0,0,.55)"; x.shadowBlur = 60;
    x.drawImage(icon, 46, 74, 72, 72);
    x.fillStyle = "#fff"; x.textAlign = "center"; x.font = "italic 500 34px N";
    x.shadowBlur = 40;
    x.fillText("Uttered", 82, 188);
  });
  const header = picture(150, 57, (x) => {
    x.fillStyle = "#fff"; x.fillRect(0, 0, 150, 57);
    x.drawImage(water(600, 228, 0, 0.45), 0, 0, 150, 57);
    // Fade to the white of the header, so the picture has no visible left edge.
    const fade = x.createLinearGradient(0, 0, 150, 0);
    fade.addColorStop(0, "rgba(255,255,255,1)"); fade.addColorStop(0.55, "rgba(255,255,255,.35)"); fade.addColorStop(1, "rgba(255,255,255,.2)");
    x.fillStyle = fade; x.fillRect(0, 0, 150, 57);
    x.fillStyle = "#161616"; x.font = "italic 500 21px N"; x.textAlign = "right";
    x.shadowColor = "#fff"; x.shadowBlur = 24;
    x.fillText("Uttered", 138, 36);
    x.shadowBlur = 0;
    x.drawImage(icon, 138 - x.measureText("Uttered").width - 36, 14, 29, 29);
  });
  return { "header.bmp": header[0], "header@2x.bmp": header[1], "sidebar.bmp": sidebar[0], "sidebar@2x.bmp": sidebar[1] };
}, { frag, mark: read("public/mark.svg").toString("base64") });
await browser.close();

// 24-bit bottom-up BMP, the one kind every version of the installer reads.
function bmp({ w, h, rgba }) {
  const row = Math.ceil((w * 3) / 4) * 4;
  const out = Buffer.alloc(54 + row * h);
  out.write("BM"); out.writeUInt32LE(out.length, 2); out.writeUInt32LE(54, 10);
  out.writeUInt32LE(40, 14); out.writeInt32LE(w, 18); out.writeInt32LE(h, 22);
  out.writeUInt16LE(1, 26); out.writeUInt16LE(24, 28); out.writeUInt32LE(row * h, 34);
  out.writeInt32LE(2835, 38); out.writeInt32LE(2835, 42);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const from = ((h - 1 - y) * w + x) * 4, to = 54 + y * row + x * 3;
      out[to] = rgba[from + 2]; out[to + 1] = rgba[from + 1]; out[to + 2] = rgba[from];
    }
  return out;
}
for (const [name, picture] of Object.entries(pictures)) {
  const path = fileURLToPath(new URL(`scripts/windows/installer/${name}`, root));
  writeFileSync(path, bmp(picture));
  console.log(`${path} ${picture.w}x${picture.h}`);
}
