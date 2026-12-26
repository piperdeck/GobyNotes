# Goby Server in Rust

2026-12-25, on `server/rust-server/changes`. Steps 1 and 2 of [encrypted-sync](../initiatives/encrypted-sync.md), and the reversible parts of step 3. How it's built is in [server.md](../apps/server.md), "Implementation".

## Nothing changes for devices or whoever runs it

Same protocol (4), API, admin panel, settings, commands, volume and database version. Because the database is the same, going back is running the old image.

## Checked

- **Tests from outside** (`apps/server/tests/`, 53): over HTTP and WebSockets, on empty folders. All pass on both servers.
- **The core's own devices** (`core/tests/server_sync.rs`, 10) sync through the Rust server.
- **One folder under Node, then Rust, then Node:** every sync fixture as a note, shared with a second person as viewer and editor, and edited under Rust. What the API, sync (each document's heads), the admin panel and `export` say was compared at each change of server: 139 things, all the same. (Done once, by a test that wasn't kept, since it needs both servers.)
- **By eye:** the admin panel, and that Bonjour announces the server.
- **The apps' own sync tests**, the Mac's (`GobyChecks server-sync`) and Android's (`SyncTest`, 7), pass through the Rust server.
- **The Docker image** (arm64), on a data volume made by the Node server: signing in with a password Node hashed, the health check, `backup`, `export` and a clean stop.

| | Node | Rust |
| --- | --- | --- |
| Memory with 400 test notes loaded | about 120 MB | about 25 MB (a debug build) |
| Starting again on that folder | 0.20 s | 0.01 s |
| Docker image, on disk | not measured | 26 MB (8 MB to download) |

- **The amd64 image** (2026-12-26, under emulation): the first account, signing in, the health check, `backup` and a clean stop.
- **The program by itself**, for arm64 and amd64 (`apps/server/scripts/package.sh`, about 4 MB each to download): each starts in an image with nothing else in it, though only as far as printing its version. Making both took 20 minutes on two processors.

**Not checked:** a copy of real data, a real Intel or AMD machine, and speed under load (the test client was the slow part).

## Choices made on the way

- **`axum`, `tokio` and `rusqlite`**, and one lock around the database and documents, as Node's single thread was.
- **The server reads notes only through the core** (`sync::read`), for images, titles, trashing and export, so changes to how documents keep a note, such as tables, don't touch it. A document it can't read (an older mapping) keeps the list of images it had.
- **When a document can't be stored or makes Automerge panic,** everyone syncing it is disconnected, not only whoever sent the change: they'd otherwise believe they had what the server has dropped. They reconnect by themselves.
- **A bad `PORT` or `GOBY_TRUSTED_PROXIES` stops the server at start,** rather than being guessed. A number that makes no sense is ignored, as before, and the log now says so.
- **At most four passwords are hashed at once,** since each takes memory.
- **An image is on the disk before the device is told so.** Images uploaded at the same moment can go over a quota by what's on its way.
- **What's left of a refused request is read and thrown away,** for up to a minute. Otherwise the connection is reset under a device that's still sending, and it never learns, say, that its image was too large.

## Bugs found in the Node server, fixed in both unless said

- A deleted user's note going to someone who could only look at it: their devices couldn't change it until they reconnected.
- The limit on password guesses was checked only before each guess, so many sent at once all got an answer; and `POST /api/password` counted wrong guesses but never refused any.
- `backup` to a folder that doesn't exist failed, though the admin panel suggests one.
- *Rust only:* `export` failed on an upgraded note's folds; a change that couldn't be stored stayed in memory and was lost at the next restart; a backup could stop at half a file.
