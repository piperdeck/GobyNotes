#!/bin/bash
# Makes the program by itself for Linux, as the Docker image has it: dist/goby-server-<version>-linux-<amd64|arm64>.tar.gz
# and dist/SHA256SUMS. Publishes nothing. Needs Docker.  Usage: scripts/package.sh [docker buildx options…]
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rm -rf dist && mkdir dist
# One at a time: each takes over a gigabyte of memory at the end.
for arch in arm64 amd64; do
    name="goby-server-$version-linux-$arch"
    docker buildx build "$@" --platform "linux/$arch" --target program --output "type=local,dest=dist/$name" -f Dockerfile ../..
    cp README.md "dist/$name/"
    # Without the Mac's extra files.
    COPYFILE_DISABLE=1 tar -C dist -czf "dist/$name.tar.gz" "$name"
    rm -r "dist/$name"
done
cd dist && shasum -a 256 ./*.tar.gz | sed 's#\./##' | tee SHA256SUMS
