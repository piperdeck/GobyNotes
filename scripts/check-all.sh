#!/bin/bash
# Runs every app's tests and the note-format checks. Skips (with a message) any whose toolchain
# isn't installed, and exits with an error if anything that ran failed.
cd "$(dirname "$0")/.."
failed=()

run() {  # run <name> <command…>
    echo "▸ $1"
    if ! "${@:2}"; then failed+=("$1"); fi
}

# The Rust core first: the Mac's package needs its XCFramework (core/README.md).
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
if command -v cargo >/dev/null; then
    run "Rust core" bash -c 'cd core && cargo test -q -p goby-core && scripts/build.sh mac wasm && node scripts/check-wasm.mjs'
    run "Server tests" bash -c 'cd apps/server && cargo test -q'
    run "Rust core syncing through a server" bash -c 'cd core && cargo test -q --test server_sync -- --ignored'
else
    echo "▸ Skipping the Rust core: cargo isn't installed"
fi

if command -v swift >/dev/null && [ "$(uname)" = Darwin ]; then
    run "macOS checks" bash -c 'cd apps/macos && swift run GobyChecks'
else
    echo "▸ Skipping the macOS checks: Swift on macOS isn't available"
fi

if [ -x apps/android/gradlew ]; then
    jbr="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
    run "Android tests" bash -c 'cd apps/android && if [ -z "$JAVA_HOME" ] && [ -d "$1" ]; then export JAVA_HOME="$1"; fi && ./gradlew -q :app:testDebugUnitTest' _ "$jbr"
else
    echo "▸ Skipping the Android tests: apps/android/gradlew isn't there yet"
fi

if command -v node >/dev/null && node -e 'const [a,b]=process.versions.node.split(".").map(Number); process.exit(a>24||(a==24&&b>=7)?0:1)'; then
    # The server before the Rust one, until it's deleted (specs/initiatives/encrypted-sync.md, step 3).
    run "Node server tests" bash -c 'cd apps/server && npm install --silent --no-audit --no-fund && npm test --silent && npm run --silent typecheck'
else
    echo "▸ Skipping the Node server's tests: Node 24.7 or later isn't installed"
fi

if command -v node >/dev/null; then
    run "Every platform on the same version" scripts/check-versions.sh
fi

if command -v npx >/dev/null; then
    run "Note fixtures against the schema" npx --yes ajv-cli@5.0.0 validate --spec=draft2020 \
        -s format/schema/note.schema.json -d 'format/fixtures/notes/*.json'
    run "Settings fixture against its schema" npx --yes ajv-cli@5.0.0 validate --spec=draft2020 \
        -s format/schema/settings.schema.json -d 'format/fixtures/settings/*.json'
else
    echo "▸ Skipping the schema check: npx (Node.js) isn't installed"
fi

if [ ${#failed[@]} -gt 0 ]; then
    printf '✗ Failed: %s\n' "${failed[@]}"
    exit 1
fi
echo "✓ Everything that ran passed"
