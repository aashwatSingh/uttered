# Uttered in the browser

A page to try Uttered without installing it: https://aashwatsingh.github.io/uttered/

- `engine/`: the app's clean-up engine (`crates/text`), compiled to WebAssembly.
- `web/engine/`: loads it, and listens through the browser's speech recognition.
- `web/`: the page. It shares its look with the app (`src/`).

The clean-up is the same code as in the app. The speech recognition is not: it is the browser's own, and
some browsers send the audio to their maker. The Windows app recognises speech on the computer.

```sh
rustup target add wasm32-unknown-unknown
npm ci
node demo/build.mjs          # the site, in demo/dist
node demo/single.mjs         # after that: one file that opens with a double click
npx vitest run --config demo/tests/engine.vitest.config.ts
node --test demo/tests/page.spec.mjs
```

A push to `main` publishes it through `.github/workflows/site.yml`.
