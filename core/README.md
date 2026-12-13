# Stickler's core

A note's logic, written once in Rust, for every app: see [specs/initiatives/rust-core.md](../specs/initiatives/rust-core.md). So far it's step 1's spike: a small API (Automerge included) that each app calls through its bindings.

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

- `cargo test -p stickler-core`: the core itself.
- `node scripts/check-wasm.mjs`: the WebAssembly build from Node.
- The Mac's `swift run SticklerChecks CoreTests` and Android's `CoreTest` call it through their bindings, beside each app's own Automerge library.

`bindgen/` is the `uniffi-bindgen` tool, pinned to the core's UniFFI version.
