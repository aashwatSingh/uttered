# Building from source

You need [Rust](https://rustup.rs) (stable) and [Node.js](https://nodejs.org) 22 or newer.

**Windows:** install the Visual Studio Build Tools with "Desktop development with C++".
The WebView2 runtime is already part of current Windows.

**Linux:** run `./scripts/setup-linux.sh`.

Then:

```sh
npm ci
npm run tauri dev      # run it while working on it
npm run tauri build    # make installers, in target/release/bundle
```

The first build downloads the prebuilt speech library from the
[sherpa-onnx releases](https://github.com/k2-fsa/sherpa-onnx/releases/tag/v2.0.4). The
crate that downloads it does not check it. To check it yourself, download the archive,
compare its SHA-256 with the value in `.github/actions/speech-library/action.yml`, and
point `SHERPA_ONNX_ARCHIVE_DIR` at its folder before building.

The speech models come from sherpa-onnx's releases too, and the app checks each against the
hash in `crates/engine/src/catalogue.rs`. If a file there is ever replaced, its download
fails until the hash is updated or the old file is served from elsewhere.

The Windows installer of a release also holds the program that writes meeting summaries,
and the licences. Building that program needs [CMake](https://cmake.org) and LLVM's
libclang (`LIBCLANG_PATH` names the folder of `libclang.dll`):

```sh
node scripts/build-writer.mjs      # the program that writes meeting summaries
node scripts/make-notices.mjs      # the licences that ship with the app
npm run tauri build -- --bundles nsis --config scripts/windows/tauri.windows-release.json --config scripts/tauri.notices.json --config scripts/tauri.writer.json
```

The setup program's pictures are in `scripts/windows/installer`. Draw them again with
`node scripts/windows/make-installer-images.mjs` after changing the mark or the water.

## Tests

```sh
cargo test              # Rust
npm run typecheck
npm test                # front end
npm run test:ui         # the interface in a browser; first `npx playwright install chromium`
```

The Windows end-to-end test presses real shortcuts and dictates into real windows. It
needs the .NET 8 SDK and takes over the keyboard while it runs:

```sh
npm run tauri build -- --no-bundle --features e2e
dotnet build scripts/e2e/Helper -c Release -o e2e-helper
node scripts/e2e/run.mjs --helper e2e-helper/Helper.exe --out e2e-results --app target/release/uttered.exe
```

## Making a release

1. Set the version in `package.json` (`npm version <version> --no-git-tag-version` also
   does `package-lock.json`) and under `[workspace.package]` in `Cargo.toml`. Build once and commit the
   `Cargo.lock` that changes with it. CI fails if the two versions differ.
2. Update `docs/release-notes.md`.
3. Try it: push the commit to a branch named `dry-run/anything`. The release workflow
   builds and tests the installer and publishes nothing.
4. Tag a commit of `main` as `v<version>` and push the tag. The release is published only
   if CI and the Windows end-to-end run both passed on exactly that commit, and the
   installer passes its install, self-test, upgrade and uninstall checks.

Signing is used when the repository secrets `WINDOWS_CERTIFICATE` (a base64 `.pfx`) and
`WINDOWS_CERTIFICATE_PASSWORD` exist.
