import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import type { Plugin } from "vite";

// The Tauri command line sets this for the build that goes into the app.
const inApp = Boolean(process.env.TAURI_ENV_PLATFORM);

// The pretend backend is for the browser and the tests. It must never ship: the app's build drops it,
// and fails if any of it is left.
const pretend = (id: string) => /[\\/](lib[\\/]mock\w*\.ts|BarPreview\.tsx)$/.test(id);
const noPretendBackend: Plugin = {
  name: "no-pretend-backend-in-the-app",
  apply: "build",
  config: () => ({ define: { __APP_BUILD__: "true" } }),
  // Its tables may go too when nothing asks for them.
  transform: (code, id) => (pretend(id) ? { code, map: null, moduleSideEffects: false } : null),
  generateBundle(_, bundle) {
    for (const file of Object.values(bundle)) {
      if (file.type !== "chunk") continue;
      const left = Object.entries(file.modules).find(([id, part]) => pretend(id) && part.renderedLength > 0);
      if (left) this.error(`The pretend backend is in the app's build: ${left[0]}`);
    }
  },
};

// Tauri expects a fixed port and its own console output.
export default defineConfig({
  plugins: [react(), inApp && noPretendBackend],
  define: { __APP_BUILD__: "false" },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**", "**/docs/**"] },
  },
  preview: { port: 1420, strictPort: true },
  build: {
    // macOS 12 ships Safari 15. WebKitGTK and WebView2 are newer.
    target: ["es2021", "safari15", "chrome105"],
    cssTarget: ["safari15", "chrome105"],
    assetsInlineLimit: 0,
    chunkSizeWarningLimit: 700,
    rollupOptions: { input: { main: "index.html", bar: "bar.html" } },
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    restoreMocks: true,
  },
});
