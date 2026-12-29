import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const at = (path: string) => fileURLToPath(new URL(path, import.meta.url));

export default defineConfig({
  root: at("./web"),
  // Relative URLs, so the site works from any subpath.
  base: "./",
  // The app's own fonts.
  publicDir: at("../public"),
  plugins: [react()],
  server: { fs: { allow: [at("..")] } },
  build: {
    outDir: at("./dist"),
    emptyOutDir: true,
    assetsInlineLimit: 0,
    // The preload helper calls fetch for chunks; a static page does not need it.
    modulePreload: { polyfill: false },
  },
});
