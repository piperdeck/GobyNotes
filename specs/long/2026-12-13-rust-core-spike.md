# The Rust core spike (step 1)

Branch `cross-platform/rust-core/spike`, 2026-12-13. Step 1 of [initiatives/rust-core.md](../initiatives/rust-core.md): a `core/` crate, its bindings into the Mac and Android apps, a WebAssembly build, and how each fits its app's build.

## What was built

- **`core/`**, the `stickler-core` crate (Rust 2024, `automerge` 0.12 with `utf16-indexing`, UniFFI 0.33). Its API is a spike's: `core_version`, `note_document(text, author)` (a document with `text`, made in one change whose message is the author) and `note_document_summary(bytes)` (its text, UTF-16 length and last change's message, or `CoreError.NotANoteDocument`). `src/wasm.rs` exports the same through `wasm-bindgen`, since UniFFI doesn't generate JavaScript.
- **`core/scripts/build.sh mac|android|wasm`** builds each platform's library and bindings into ignored folders. Nothing generated is committed. Setup and use are in `core/README.md`.
- **Mac:** a static library in `core/build/apple/SticklerCoreFFI.xcframework`, as a SwiftPM `binaryTarget`, and the generated Swift in a `SticklerRust` target (ignored by Git). Only `SticklerChecks` uses it so far, so the app itself is unchanged. `scripts/build.sh` builds the core first, since SwiftPM won't load the package without the XCFramework. Check: `CoreTests`.
- **Android:** `cargo-ndk` builds arm64-v8a and x86_64 `.so` files into `app/build/rust/jniLibs`, and the Kotlin bindings into `app/build/rust/kotlin`. A Gradle `Exec` task (`buildRustCore`) runs before every build, and the bindings call the library through JNA (the aar on devices, the jar in unit tests). The JVM unit tests load a library built for the computer, through `jna.library.path`. Test: `CoreTest`.
- **WebAssembly:** `wasm-bindgen --target nodejs` into `core/build/wasm`, checked from Node by `core/scripts/check-wasm.mjs`.
- **`scripts/check-all.sh`** runs the core's tests and its WebAssembly check first, building the Mac's XCFramework on the way.

## What the spike answered

**Binary size.** All of these include Automerge, which is nearly all of the size:

| Build | Size |
| --- | --- |
| Mac, as a dylib (arm64) | 3.0 MB |
| Android `.so`, arm64-v8a / x86_64 (APK stores them uncompressed) | 3.9 / 3.6 MB |
| WebAssembly, before `wasm-opt` | 2.8 MB |

automerge-java's JNI library is 6.4 MB on arm64, so Android gets smaller once the core replaces it. Until then the APK carries both. The Mac links the core statically, so the app gains less than the dylib's size. That wasn't measured, because the app doesn't link the core yet.

**Build times**, release, from cold: Mac and WebAssembly together about 50 s, and Android's two ABIs plus the host library about 75 s. After that, Cargo rebuilds only what changed, so an unchanged core costs a few seconds per build.

**Two Rust libraries in one app work.** The Mac links the core beside automerge-swift's own Rust library, and Android loads it beside automerge-java's. Documents cross both ways in both apps (the `CoreTests` and `CoreTest` checks), with no symbol clashes. The one problem was SwiftPM: both XCFrameworks put a `module.modulemap` at the top of `include/`, so the core's headers sit in a folder of their own (`include/stickler_coreFFI/`).

**UTF-16 positions come from Automerge itself.** The `automerge` crate's `utf16-indexing` feature counts text in UTF-16 code units, the unit Stickler's format, `/api/live`, Swift, Kotlin and JavaScript all use. So the core's text positions need no conversion. (automerge-java counts in code points, which the Kotlin mapping works around today.)

**automerge-repo.** Keep each platform's automerge-repo for networking for now, with the core handing documents over as bytes: it works today on the Mac, and the server is JavaScript. The Rust candidate for moving sync into the core is `samod` (0.16, by Automerge's maintainer, compatible with JavaScript's automerge-repo). `automerge-repo-rs` (0.3) is the older one. Decide in step 2, when Android needs a transport: `samod` there would replace `automerge-repo-java` too.

**Checks.** The Mac's checks call the core like any Swift code. Android's JVM unit tests run against the host library. Android's device tests weren't run: no device was connected, and that's still to try.

**Not answered: Qt.** Qt isn't installed, so `cxx-qt` (0.10) against a plain C interface waits for step 7.

## Left for later steps

- **32-bit Android** (armeabi-v7a, x86): the core isn't built for them, while automerge-java ships them. Before the app calls the core, either build those ABIs too or limit the app to 64-bit (`abiFilters`). Few phones still need 32-bit, though minSdk 26 allows them.
- **`wasm-opt`** on the WebAssembly build, and the build for the browser as well as Node.
- **Release builds for the Mac's Intel** (`x86_64-apple-darwin`) if the app ever ships for it: the XCFramework is arm64 only, like the app's build.
- **The toolchain on PATH:** `rustup` from Homebrew is keg-only. The build scripts add it to PATH themselves, but a shell needs the line in `core/README.md`.
