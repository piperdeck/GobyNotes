# Stickler's core

A note's logic, written once in Rust, for every app: see [specs/initiatives/rust-core.md](../specs/initiatives/rust-core.md). So far:

- `src/sync.rs`: the note ↔ Automerge mapping (`format/SyncFormat.md`, mapping version 2), which the server reads through the WebAssembly build.
- `src/engine.rs` and `src/api.rs`: syncing with Stickler Server on `samod` (not in the WebAssembly build). An app supplies `Host`: its notes, images and storage.
- `src/lib.rs`: step 1's small API through the bindings; the apps don't call the mapping or the engine yet.

## Setup (once)

```
brew install rustup            # replaces Homebrew's `rust`; rustup is keg-only, so put it on PATH:
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"   # in ~/.zshrc
rustup default stable
rustup target add aarch64-apple-darwin aarch64-linux-android x86_64-linux-android wasm32-unknown-unknown
cargo install cargo-ndk
cargo install wasm-bindgen-cli --version <wasm-bindgen's version in Cargo.lock>
```

Android also needs an NDK (Android Studio ▸ SDK Manager ▸ SDK Tools ▸ NDK); the build uses the newest one unless `ANDROID_NDK_HOME` says otherwise.

## Building

`scripts/build.sh mac|android|wasm…` builds the core and its bindings. Everything it writes is ignored by Git:

- **mac:** `build/apple/SticklerCoreFFI.xcframework` (a static library) and the Swift bindings in `apps/macos/Sources/SticklerRust/`. The Mac's `scripts/build.sh` and `scripts/check-all.sh` run it first, since SwiftPM won't load the package without the XCFramework.
- **android:** `.so` files and Kotlin bindings in `apps/android/app/build/rust/`, plus this computer's library for the JVM unit tests. Gradle runs it before every build (`buildRustCore`).
- **wasm:** `build/wasm/`, for Node (the server).

## Tests

- `cargo test -p stickler-core`: the core itself, including the mapping against `format/fixtures/sync` (`STICKLER_WRITE_SYNC_FIXTURES=1` rewrites them).
- `cargo test --test server_sync -- --ignored`: two engines syncing through a real Stickler Server (needs Node and `apps/server`'s `npm install`).
- `node scripts/check-wasm.mjs`: the WebAssembly build from Node.
- The Mac's `swift run SticklerChecks CoreTests` and Android's `CoreTest` call it through their bindings, beside each app's own Automerge library.

`bindgen/` is the `uniffi-bindgen` tool, pinned to the core's UniFFI version.
