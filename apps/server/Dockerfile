# Stickler Server: one container, one volume (/data), one port (8080). See README.md.
# Built from the repository's root, since the server reads notes through the Rust core (core/), built here to WebAssembly:
#   docker build -f apps/server/Dockerfile -t stickler-server:dev .
FROM rust:1-slim AS core
RUN rustup target add wasm32-unknown-unknown
WORKDIR /stickler/core
COPY core/Cargo.toml core/Cargo.lock ./
RUN cargo install wasm-bindgen-cli --locked --version "$(grep -A1 'name = "wasm-bindgen"$' Cargo.lock | grep version | cut -d'"' -f2)"
COPY core/bindgen ./bindgen
COPY core/src ./src
RUN cargo build --release -p stickler-core --target wasm32-unknown-unknown \
 && wasm-bindgen --target nodejs --out-dir build/wasm target/wasm32-unknown-unknown/release/stickler_core.wasm

FROM node:24-alpine
# The repository's layout, so the server finds the core where it does in a checkout.
WORKDIR /stickler/apps/server
ENV NODE_ENV=production STICKLER_DATA=/data PORT=8080
COPY apps/server/package.json apps/server/package-lock.json ./
RUN npm ci --omit=dev --ignore-scripts && npm cache clean --force
COPY --from=core /stickler/core/build/wasm /stickler/core/build/wasm
COPY apps/server/src ./src
RUN printf '#!/bin/sh\nexec node /stickler/apps/server/src/main.ts "$@"\n' > /usr/local/bin/stickler-server \
 && chmod +x /usr/local/bin/stickler-server \
 && mkdir -p /data && chown node:node /data
USER node
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s CMD wget -qO /dev/null http://127.0.0.1:8080/api/info || exit 1
ENTRYPOINT ["stickler-server"]
CMD ["serve"]
