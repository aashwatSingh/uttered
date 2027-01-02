import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "src/e2e",
  // The accessibility tests read whole pages, drawn in software: one alone takes 20 s.
  timeout: 60_000,
  fullyParallel: true,
  workers: 2,
  reporter: [["list"]],
  use: {
    baseURL: "http://localhost:1421",
    trace: "off",
    video: "off",
    screenshot: "off",
    viewport: { width: 1000, height: 720 },
    launchOptions: { args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"] },
  },
  webServer: {
    command: "npx vite build && npx vite preview --port 1421 --strictPort",
    port: 1421,
    reuseExistingServer: true,
    timeout: 120_000,
  },
});
