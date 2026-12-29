// npx vitest run --config demo/tests/engine.vitest.config.ts   (after node demo/build.mjs --wasm)
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

export default defineConfig({
  root: fileURLToPath(new URL("../..", import.meta.url)),
  test: {
    environment: "node",
    include: ["demo/tests/engine.test.ts"],
    testTimeout: 120_000,
    hookTimeout: 120_000,
  },
});
