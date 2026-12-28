import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

// Tauri expects a fixed port and its own console output.
export default defineConfig({
  plugins: [react()],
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
