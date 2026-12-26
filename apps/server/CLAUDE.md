Goby Server (`specs/apps/server.md`). Run everything from this folder (apps/server).

- One Rust program: `src/main.rs` says what's in each module. Notes and sync are the core's (`../../core`, a path dependency); this crate is accounts, storage, the API, the admin panel and the sockets around it.
- **The Node server it replaces is still here** (`src/*.ts`, `test/`, `package.json`) until the Rust one has run on a copy of real data: step 3 of `../../specs/initiatives/encrypted-sync.md`. The Docker image is the Rust one. Fix a bug in both until then.
- `cargo test` (needs `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"`, see `../../core/README.md`). Nearly all the tests are in `tests/server/`: they start a real server on an empty folder and talk to it from outside, as devices and browsers do, so they run against any server: `GOBY_SERVER="node $PWD/src/main.ts" cargo test --test server` runs them on the Node one (after `npm install` and `../../core/scripts/build.sh wasm`). Unit tests in `src/` are for what can't be seen from outside. `cargo clippy --all-targets` too.
- Run it locally: `GOBY_DATA=.data GOBY_ALLOW_HTTP=true GOBY_ADVERTISE=false PORT=8080 cargo run`, then open the setup link it prints.
- `scripts/test-server.sh` starts one for the apps' own tests, with accounts in it (`examples/test_server.rs`): `../../core/tests/server_sync.rs` (three devices on the core; run it after changing `src/sync.rs`), the Mac's `swift run GobyChecks server-sync` and Android's `SyncTest`.
- The container, built from the repository's root (`Dockerfile.dockerignore` keeps the context small): `docker build -f apps/server/Dockerfile -t goby-server:dev ../..` from here, then `docker run --rm -p 8080:8080 -v goby-dev:/data -e GOBY_ALLOW_HTTP=true goby-server:dev`. Both architectures: `docker buildx build --platform linux/amd64,linux/arm64 -f apps/server/Dockerfile ../..`
- `scripts/package.sh` makes the program by itself for Linux, arm64 and amd64, in `dist/` (from the Dockerfile's `program` stage; publishes nothing). The amd64 one is built under emulation on an Apple silicon Mac, so it's slow.
- Rules the code relies on:
  - One lock is around everything (`App::server`). It's never held while waiting for the network or hashing a password (requests don't compile if they do), so what was checked before such a wait is checked again after it.
  - A change is stored before anyone is sent it, and a document that can't be stored, or makes Automerge panic, is read again from storage (`src/sync.rs`).
  - Password hashes are base64url without padding, which ready-made PHC parsers refuse (`src/passwords.rs`).
  - A change to the database is a new entry in `MIGRATIONS` (`src/db.rs`); `schema.sql` is the first one, and never changes.
- Versions: the server shares the apps' version line (`specs/project.md`, "Versions"). `version` in `Cargo.toml` (and `package.json`, while it's here) is the newest `server/v*` branch (`0.5.0` for `server/v0.5`); cutting a release bumps it in the "Changelog" commit, which every platform's version branch then points at. `../../scripts/check-versions.sh` checks it. Changes go in `CHANGELOG.md` under "## Unreleased".
- The protocol is in `../../format/SyncFormat.md` ("Protocol"): change it there in the same commit as the code.
- The server never writes notes. The only documents it makes are empty personal documents.
