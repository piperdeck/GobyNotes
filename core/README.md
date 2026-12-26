# Goby's core

A note's logic, written once in Rust, for every app, on which every app's front end is built (how it came about: [specs/old/rust-core.md](../specs/old/rust-core.md)). What's in it:

- `src/sync.rs`: the note ↔ Automerge mapping (`format/SyncFormat.md`, mapping version 2), which the server reads through the WebAssembly build.
- Syncing with Goby Server (not in the WebAssembly build): `src/api.rs` (the HTTP API), `src/engine.rs` (each note's documents, synced over `src/connection.rs` with protocol 3, `src/protocol.rs`), `src/live.rs` (`/api/live`) and `src/session.rs` (a signed-in device: status, presence, notices, pausing, synced settings, signing out). An app supplies `Host`: its notes, images and storage, and it's told what changed.
- `src/ffi.rs`: sync as the apps call it through UniFFI (`Server`, `startSync`, `SyncClient`, with `Host` as a foreign trait), on a Tokio runtime the core owns. `src/lib.rs` keeps step 1's small API too.
- TLS everywhere trusts what the device trusts (`rustls-platform-verifier`). On Android, the app must hand it a JNI context first (rust-core step 2).

## Design

- **`core/`**, one Rust crate (or a few), with bindings:
  - **UniFFI** for Swift (Mac, iOS) and Kotlin (Android).
  - **None** for Windows, whose front end is in Rust and calls the core directly (decided 2026-12-23, [windows.md](../specs/apps/windows.md), decision 3). `cxx` (`core/cxx`) serves the Qt app until that's deleted.
  - **wasm-bindgen** for the browser ([web](../specs/apps/web.md)) and for the Node server, until it's deleted (specs/initiatives/encrypted-sync.md, step 3).
- **Native front ends** on the Mac (AppKit), iOS (UIKit) and Android (the custom `EditText`), because the editor is the product. Text input, keyboards, accessibility and the platform's look are where cross-platform toolkits fall short, and worst on phones.
- **Windows** has a Win32 front end in Rust, with RichEdit for text ([Windows](../specs/apps/windows.md)); **Linux** will have a GTK one of its own ([Linux](../specs/apps/linux.md)). Qt isn't used on the Mac, phones or the web.
- **The web** is the core built to WebAssembly, with a browser editor ([web.md](../specs/apps/web.md)).
- **The format's fixtures** (`format/fixtures`) are the core's conformance tests. The format's rules don't change: unknown data is kept and written back unchanged.

### Where the engine ends and the front end begins

The engine decides **what** the note is and what an edit does. The front end decides **how** it looks, and reports what the person did.

- **Engine:** the note model and its JSON, parsing, widget evaluation (sum, count, math, variables, the table of contents, the graph's data), tracking what each widget depends on, and the editing rules. The editing rules are "given this text, selection and key, here's the edit", covering things like Enter in a list, auto-pairing, indenting and breaking out.
- **Engine → front end:** a **display model** for each object, with no pixels in it: its kind, label, value text, state (such as an error) and colour *roles* (not colours). After each edit, the engine also says which widgets changed.
- **Front end:** the text view, fonts, input and the keyboard (IME), and the U+FFFC attachments and spans that draw the display model, measured and drawn natively. Also selection, dark mode, accessibility labels, hit-testing, popovers and sheets.
- **Front end → engine:** **actions**, such as tapping a widget, changing its options or pasting. Each returns new object JSON or an edit to apply. The front end never changes a note's data itself.
- **No images or HTML from the engine.** Images break fonts, dark mode, screen resolution and accessibility. HTML would force a web view into every editor.

### API rules

- **Positions are UTF-16 offsets**, as in the format and `/api/live`. Swift's `NSString`, Kotlin and JavaScript count in UTF-16, while Rust counts in UTF-8 bytes, so the core converts in one place.
- **Front ends send edits, not the whole note**, once per keystroke at most. UniFFI copies data across the boundary, so many small calls, or the whole note on each keystroke, would show up in typing speed.
- **Performance isn't why there is a core.** Typing speed is mostly text layout and drawing, which stay native. Widget maths takes microseconds in any language. Redrawing only the widgets that changed comes from dependency tracking, which could be added to the current apps too. Measure with the Mac's `TypingPerf` before and after each step.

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

- **mac:** `build/apple/GobyCoreFFI.xcframework` (a static library) and the Swift bindings in `apps/macos/Sources/GobyRust/`. The Mac's `scripts/build.sh` and `scripts/check-all.sh` run it first, since SwiftPM won't load the package without the XCFramework.
- **android:** `.so` files and Kotlin bindings in `apps/android/app/build/rust/`, plus this computer's library for the JVM unit tests. Gradle runs it before every build (`buildRustCore`).
- **wasm:** `build/wasm/`, for Node (the old server).
- **Windows** builds the core as a crate of the app's (`apps/windows/`). The Qt app builds `cxx/` (the `goby-core-cxx` crate, the `cxx` bridge for Qt) from `apps/desktop/`'s CMake, through corrosion; it isn't built by the commands above.

## Tests

- `cargo test -p goby-core`: the core itself, including the mapping against `format/fixtures/sync` (`GOBY_WRITE_SYNC_FIXTURES=1` rewrites them).
- `cargo test --test server_sync -- --ignored`: three devices syncing through a real Goby Server, two of one account and one of another (`apps/server/scripts/test-server.sh` builds and starts it).
- `cargo test --lib editor`: the edit API (`src/editor/`, specs/old/edit-api.md), its rules tested in a notation of their own (`src/editor/tests.rs`), with the Mac's checks ported; `cargo test --release --test edit_speed -- --ignored --nocapture` measures a keystroke. `cargo test -p goby-core-cxx`: the bridge for Qt.
- `node scripts/check-wasm.mjs`: the WebAssembly build from Node.
- The Mac's `swift run GobyChecks CoreTests` and Android's `CoreTest` call it through their bindings, beside each app's own Automerge library.

`bindgen/` is the `uniffi-bindgen` tool, pinned to the core's UniFFI version. `cxx/` is the `cxx` bridge for the Qt app (`apps/desktop`).
