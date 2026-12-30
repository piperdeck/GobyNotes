#!/bin/bash
# Starts a Goby Server for an app's tests (examples/test_server.rs), building it first if it has changed.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$PWD/target"
cargo build -q --bin goby-server --example test_server >&2
# Copies of its own: on a Mac, cargo replaces the programs even when nothing changed, so while another test's server
# starts they're missing for a moment.
own=$(mktemp -d)
trap 'rm -rf "$own"' EXIT
until cp "$CARGO_TARGET_DIR/debug/goby-server" "$CARGO_TARGET_DIR/debug/examples/test_server" "$own/" 2>/dev/null; do sleep 0.1; done
export GOBY_SERVER="${GOBY_SERVER:-$own/goby-server}"
"$own/test_server"
