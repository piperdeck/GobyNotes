#!/bin/bash
# Builds the samod client and runs run.mjs against a real Stickler Server (needs apps/server's npm install).
set -e
cd "$(dirname "$0")"
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
cargo build -q
node run.mjs
