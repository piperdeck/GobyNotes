#!/bin/bash
# Starts a Goby Server for an app's tests (examples/test_server.rs), building it first if it has changed.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$PWD/target"
cargo build -q --bin goby-server --example test_server >&2
export GOBY_SERVER="${GOBY_SERVER:-$CARGO_TARGET_DIR/debug/goby-server}"
exec "$CARGO_TARGET_DIR/debug/examples/test_server"
