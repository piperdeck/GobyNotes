#!/bin/bash
# Builds the core and its bindings for an app.  Usage: core/scripts/build.sh mac|android|wasm…
#   mac      build/apple/SticklerCoreFFI.xcframework, and the Swift bindings in apps/macos/Sources/SticklerRust
#   android  the .so files and Kotlin bindings in apps/android/app/build/rust, and a host library for unit tests
#   wasm     build/wasm, for Node (the server)
# Everything it writes is ignored by Git. Needs rustup's targets, cargo-ndk and wasm-bindgen-cli (core/README.md).
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
bindgen() { cargo run -q -p uniffi-bindgen -- generate --no-format --library "$@"; }

for platform in "$@"; do case "$platform" in
mac)
    cargo build -q --release -p stickler-core --target aarch64-apple-darwin
    lib=target/aarch64-apple-darwin/release
    # Headers in a folder of their own: automerge-swift's XCFramework also has an include/module.modulemap.
    h=build/apple/headers/stickler_coreFFI
    rm -rf build/apple && mkdir -p "$h" ../apps/macos/Sources/SticklerRust
    bindgen "$lib/libstickler_core.dylib" --language swift --out-dir build/apple/gen
    cp build/apple/gen/stickler_coreFFI.h "$h/"
    cp build/apple/gen/stickler_coreFFI.modulemap "$h/module.modulemap"
    cp build/apple/gen/stickler_core.swift ../apps/macos/Sources/SticklerRust/
    xcodebuild -create-xcframework -library "$lib/libstickler_core.a" -headers build/apple/headers \
        -output build/apple/SticklerCoreFFI.xcframework >/dev/null
    ;;
android)
    # cargo-ndk needs the NDK: the newest one Android Studio installed, unless ANDROID_NDK_HOME says otherwise.
    export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$(ls -d "$HOME/Library/Android/sdk/ndk/"* | sort -V | tail -1)}"
    out=../apps/android/app/build/rust
    # The Maven repository stays: Gradle reads it while this runs (a dependency of the app), so it's never removed.
    rm -rf "$out/jniLibs" "$out/host" "$out/kotlin" && mkdir -p "$out/maven"
    cargo ndk -t arm64-v8a -t x86_64 -o "$out/jniLibs" build -q --release -p stickler-core
    # The JVM unit tests load the same code built for this computer.
    cargo build -q --release -p stickler-core && mkdir -p "$out/host" && cp target/release/libstickler_core.dylib "$out/host/"
    bindgen target/release/libstickler_core.dylib --language kotlin --out-dir "$out/kotlin"
    # The certificate verifier's Kotlin side, as the Maven repository its crate ships (rustls-platform-verifier's README).
    verifier=$(cargo metadata -q --format-version 1 | python3 -c 'import json,sys,os; print(next(os.path.dirname(p["manifest_path"]) for p in json.load(sys.stdin)["packages"] if p["name"] == "rustls-platform-verifier-android"))')
    rsync -a "$verifier/maven/" "$out/maven/"
    ;;
wasm)
    cargo build -q --release -p stickler-core --target wasm32-unknown-unknown
    rm -rf build/wasm
    wasm-bindgen --target nodejs --out-dir build/wasm target/wasm32-unknown-unknown/release/stickler_core.wasm
    ;;
*) echo "Usage: $0 mac|android|wasm…" >&2; exit 1 ;;
esac; done
