# Initiative: a Rust server that can't read the notes

## Steps

| # | Step | Done when | State |
| --- | --- | --- | --- |
| | **Part A: the server as one Rust program** | | |
| 1 | **Tests from outside:** the server's tests, in Rust, driving any `goby-server` over HTTP and WebSockets | They pass against the Node server | **Done** |
| 2 | **The Rust server:** same protocol, database, settings and commands | Step 1's tests pass against it too | **Done** |
| 3 | **Switch over:** try it on a copy of real data, change the Docker image, publish the program by itself, delete the Node server | A deployment updates by pulling the image, and no device notices | Started: the image is the Rust server's, for both kinds of processor, and `scripts/package.sh` makes the program by itself. It runs on a copy of real data, and the Node server takes that over again. Left: publishing both, deleting the Node server |
| | **Part B: end-to-end encryption** | | |
| 4 | **Decide the design:** Keyhive or our own keys, the open questions below, and the format written down | `format/SyncFormat.md` has a reviewed draft of protocol 5 | Not started |
| 5 | **Keys in the core:** account and note keys, the recovery key, adding a device, codes to compare | Core tests cover them; no app uses them yet | Not started |
| 6 | **Encrypted sync (protocol 5):** notes, images, settings and presence, on both ends | Three devices sync, share and edit live through a server that stores only ciphertext | Not started |
| 7 | **Moving existing notes:** each is encrypted by a device, and its readable copy removed from the server | A copy of real data moves with every note the same, and none of its text is left in `/data` | Not started |
| 8 | **The apps:** recovery key, approving a device, comparing codes, a lost device, new wording | Every shipping app can do each of them | Not started |
| 9 | **Release** steps 5–8 together, server first | Every device in use is on protocol 5 | Not started |
| 10 | **An outside security review** | Its findings are fixed. Needed before hosting Goby for other people | Not started |

Part A ships by itself and is worth having without Part B. Steps 5–8 land on `main` only when they can be released together, since protocol 5 cuts older apps off.

**State (2026-12-30):** the Rust server is written and tested, ready to release without the encrypted store, on `server/rust-server/changes-2`; `server/rust-server/changes` has the store too. Nothing is deployed ([long/2026-12-25-rust-server.md](../long/2026-12-25-rust-server.md)).

**Piper settled the encryption design on 2026-12-25** (`encrypted-sync-design.md`, on `cross-platform/encrypted-sync/design`). The server's store of encrypted entries starts once the formats are in `format/SyncFormat.md`. Nothing more goes into what it replaces: syncing with Automerge (`SyncServer`, `sync.rs`), how notes are stored and read (`documents.rs`, titles, images' notes, `export`).

## Goal

1. Goby Server is a single Rust program, with no Node, npm or WebAssembly.
2. Whoever runs a server, or breaks into it, can't read the notes on it.

Sync, sharing, live editing and offline use keep working as they do. They're one initiative because encryption takes away most of what the server does with notes: Part A shouldn't build anything Part B throws away.

**Order:** the port comes first, with nothing else changing, so a fault in it can't be confused with a fault in the encryption. Some of it is dropped later (the core's `SyncServer`, export, note titles), but that code is already in Rust or small.

---

# Part A: the Rust server

## Why

- The sync itself is already Rust (`core/src/sync_server.rs`). What's left in TypeScript is about 2,100 lines: accounts, the API, the admin panel, presence and SQLite.
- The server runs Automerge twice, in the core's WebAssembly build and as the JavaScript package. Each changed note is saved whole by one and loaded by the other, only to index its images.
- WebAssembly can't catch a panic. That's the known `goby-server export` bug ([server.md](../apps/server.md), "Known bugs"). By reading the code, a panic while receiving a message could also leave `SyncServer` unusable until a restart; this hasn't been reproduced.
- One toolchain, and a program that runs without Docker.

Devices see no difference. Measurements are in [long/2026-12-25-rust-server.md](../long/2026-12-25-rust-server.md).

## Step 1: tests from outside

The 37 tests in `apps/server/test/` start the server inside the test, and many reach into its database. Write them again in Rust, as `apps/server/tests/`, starting whatever command `GOBY_SERVER` names on an empty data folder and making accounts through the setup link, invites and the admin panel.

- Cover every route, both WebSockets, each role, and the cases that lose or expose data: a viewer sending changes, someone removed while connected, a deleted user's notes, a locked account, a changed password, quotas, plain HTTP refused, `X-Forwarded-*` from an untrusted address.
- Add what the TypeScript tests don't check: the admin panel's CSRF tokens and sessions, and `backup` restored into a new server.
- Migration tests keep small databases from 0.5 (`stickler.db`, automerge-repo's `chunks`) and 0.9 as fixtures.
- These start the same test server through `core/tests/server.mjs` and move to the new way: `core/tests/server_sync.rs`, the Mac's `ServerSyncCheck.swift` and Android's `SyncTest.kt`.

## Step 2: the server

A crate of its own in `apps/server`, with `goby-core` as a path dependency, as `apps/windows` has. Built beside the Node server until step 3.

| Part | With |
| --- | --- |
| HTTP and WebSockets | `axum` on `tokio` (the core already uses `tokio`) |
| SQLite | `rusqlite` with SQLite built in |
| Passwords | `argon2` |
| Bonjour | `mdns-sd` |
| Notes and sync | `goby-core` directly: `SyncServer`, `sync::read`, `note::save` |

What has to stay exactly the same, and is easy to get wrong:

- **Password hashes** are PHC strings with base64**url** salts and hashes, which a PHC parser may refuse. Read them by hand, as `auth.ts` does, or everybody is locked out.
- **One thing at a time.** Node runs each request's database work without interruption, and the code relies on it (checking a permission, then applying a message). Keep the database and `SyncServer` behind one lock, never held while waiting on the network. Hash passwords outside it.
- **Stored before sent:** a change is in SQLite before anyone is sent it.
- **A caught panic** drops that document from memory, so it's loaded again from storage, and disconnects the devices syncing it, which then send what's missing.
- **Limits:** 64 MB for a sync message, 64 KB for a live one, `GOBY_MAX_IMAGE_MB`, and the sign-in limits. A wrong username takes as long as a wrong password.
- **The user in the container** is `node`, uid 1000, which owns `/data` in existing volumes. The new image runs as uid 1000 too.
- **Old data:** `STICKLER_*` settings, `stickler.db`, and the migration from automerge-repo's `chunks` all still work.
- **`backup`** runs the system's `tar`, which a bare program can't count on: use the `tar` crate.

## Step 3: switching over

1. Run both servers on copies of a real server's data. Compare every note's heads and exported file, then sync real apps against the Rust one. Measure memory, start-up and image size.
2. Change the Dockerfile to a static build on Alpine (which keeps `wget` for the health check), for `linux/amd64` and `linux/arm64`. Docker stays the main way to run it.
3. Publish the program by itself on GitHub Releases for the same two. HTTPS still comes from a proxy in front.
4. Delete `src/*.ts`, `package.json` and the TypeScript tests. The version moves to `Cargo.toml`, so `scripts/check-versions.sh` and `scripts/check-all.sh` change, and `project.md` ("Versions"), `server.md`, and the server's README and CLAUDE.md with them.
5. Remove the core's Node build (`core/src/wasm.rs`'s server parts, `check-wasm.mjs`) unless the web app has started by then.

**Going back** is running the old image: the database's version doesn't change in Part A.

---

# Part B: end-to-end encryption

## What it protects

| | |
| --- | --- |
| **Hidden from the server** | Notes' text, titles, objects, images and history; personal values (color, folds, stars, trash); settings' values (tag names are in them); cursors |
| **Still visible to it** | Usernames, profiles and devices; who shares which note with whom and their roles; how many notes and images there are, their rough sizes, and when they change; addresses; who is in a note |
| **Not protected against** | Someone with an unlocked device, a person a note was shared with, and a changed app. Someone removed from a note keeps what they already had |
| **Still in the server's power** | Refusing service, deleting data, or holding back changes. It can't forge or alter them without devices noticing |

Keys don't change with every message, so whoever gets a note's key can read everything encrypted with it.

## Decision 1: Keyhive or our own

| | **Keyhive and Subduction** (Ink & Switch) | **Our own, small** |
| --- | --- | --- |
| What it gives | Keys, groups, delegated access, revocation, and a sync server that stores what it can't read | Only what Goby needs: one owner, editors and viewers |
| State, December 2026 | Pre-alpha, "DO NOT use" in production, unstable API, no security audit; a red team audit is planned for 2027 | Nothing written |
| Fit | Rust. Its own sync and storage would replace protocol 5 below, and `SyncServer` | Fits the server and core as they are |
| Risk | Changes under us; a large dependency to understand | Mistakes in our own design |
| Doesn't cover | Recovering keys or adding devices: it leaves both to the app | — |

**Recommended:** look again when step 4 starts. If Keyhive has had its audit and a stable release, build a trial on it. Otherwise do our own, as described below, from well-known parts and with nothing invented: X25519 and HPKE to give someone a key, Ed25519 to sign, XChaCha20-Poly1305 to encrypt, from maintained Rust crates. Either way, step 10's review comes before hosting. The rest of Part B describes our own.

## Keys

- **Account key:** a signing pair and an encryption pair, made on the first device. The server has the public halves. The private halves stay on the person's devices, in the platform's secure storage.
- **Note key:** a random key for each note, sealed to each member's account key. The personal document has its own, sealed only to its person.
- **Members list:** who has a note, their roles and public keys, and which note key is current, numbered and signed by the owner. Devices follow this list, not the server's word, so a server can't add a reader or turn a viewer into an editor. A device refuses a list older than one it has seen. Make Owner is signed by the old owner.
- **Sharing needs the other person's key**, so they must have set up encryption first. Until they have, the app says so and doesn't share the note.
- **Removing someone** makes a new note key for everyone left, used from then on. The owner's device then uploads a new snapshot of the whole note under the new key, so someone added later can read all of it with the current key alone. The older entries are kept as after any compacting ("Storage", below).

**The password isn't a key.** It goes to the server at sign-in, so nothing can be encrypted with it. Sign-in, an admin's reset and temporary passwords all stay as they are, and none of them lets anyone read notes. A new device gets the account key in one of two ways:

1. **From another device:** both show a short code, and the person approves it on the old one.
2. **From the recovery key**, shown once when encryption is set up, to print or save. It opens a copy of the account key that the server keeps sealed.

**Losing every device and the recovery key loses the notes on the server.** Nobody can undo it, the admin included. The app has to say so plainly, and check that the recovery key was saved.

**A lost device** has the account key, so signing it out isn't enough. "This device was lost" makes a new account key, a new recovery key, and new keys for every note. People they share with are told the key changed. An ordinary Sign Out only deletes the key from that device.

**Checking who you share with:** the server hands out public keys, so it could hand out its own. The first time you share with someone, the app remembers their key and offers a code to compare in person or on a call. It warns if the key ever changes.

## Protocol 5

The server stops being an Automerge peer. For each document it keeps a numbered list of encrypted entries.

- **An entry** holds one or more Automerge changes, encrypted with the note key and padded. It's bound to its document, the key it uses and its kind, and signed by whoever made it. Devices drop an entry whose signer wasn't an editor.
- **Sending:** a device sends an entry. The server checks the role, stores it, numbers it, and passes it to the others. Until the device hears that it's stored, it counts as unsent, across relaunches too.
- **Catching up:** the device asks for everything after the last number it has, takes it in, then sends whatever the server's entries don't have. Automerge ignores repeats, so sending twice is harmless.
- **Compacting** is a device's job ("Storage", below).
- **The empty personal document** is made by devices, not the server. Two may make it at once, so the core makes exactly the same change every time, as it does when converting Done sections (`format/SyncFormat.md`).
- **`SyncServer` goes.** `core/src/connection.rs` changes; the library, the editor and mapping 2 don't.

### Storage

Automerge's columnar encoding needs the readable changes, so the server can store, pass on and delete entries, but never combine or compress them. Only devices compact.

- **Compress, then pad, then encrypt.** Encrypted data doesn't compress.
- **Compact by size, not by count.** A device sends a new snapshot, saying which number it covers, when the entries since the last one add up to more than that snapshot, and to at least a minimum (to set by measuring; 64 KB to start with). A snapshot every 64 entries, as `SyncServer` makes them, would be one every 6 or 7 seconds of live typing, each a whole upload.
- **Compact at a quiet moment:** after a pause in typing, and on a phone preferably on Wi-Fi.
- **Send changes together** when nobody else is in the note: one entry for a few seconds' edits, not one for each save.
- **What's kept for 30 days,** since the server can't check that a snapshot is complete: the newest snapshot from more than 30 days ago (or the first, if there's none that old), every entry since it, and the latest snapshot. Snapshots between those two are deleted as soon as they're replaced: the entries make them again.
- **Room for blocks in between:** an entry's kind can also be a block that covers a range of entries, so that a device can compact recent changes without sending the whole note again. Nothing makes them yet. Automerge's bundles (`Automerge::bundle`) are that, with the same compression as a snapshot, but 0.12 calls them experimental and not for production.

Expected, not measured: 100–200 bytes for each entry's encryption and signature, up to about 12% for padding, and about today's size for a note nobody is editing.

## What the server does now by reading notes

| Now | Instead |
| --- | --- |
| Works out which images a note uses, so its members can fetch them | Images are uploaded to a note, encrypted with a key of the note's. Members of the note can fetch them. One used in two notes is stored twice |
| Names an image by its contents' hash | A name only members can work out, or the server could test whether a note has an image it knows |
| Tells everyone when the owner trashes a note | Each device sees `trashedAt` arrive and says so itself, even after being offline |
| Puts the title in the "shared with you" notice | The device shows it once it has the note |
| Shows orphaned notes' titles, and gives them to someone | Nobody has their keys. A deleted user's unshared notes are deleted with them, and the admin is told how many first. Shared ones still pass to the next person, who has the key |
| `goby-server export` | Goes. Each person exports from their own app. `backup` stays, with everything in it encrypted |
| Merges settings key by key | The same, with each value encrypted and the keys' names visible |
| Relays cursors | The same, encrypted with the note key |
| The web app's note list and search (planned) | Needs a new plan: [web.md](../apps/web.md). A server that serves the web app could also serve one that takes keys |

**Until this is done, don't add server features that read notes.**

## Step 7: moving existing notes

Every device already has its notes' full history, so most of this is uploading them again. For each note:

1. The owner's updated device fetches the server's readable documents one last time and merges them, in case another device left something only there.
2. It makes the note key and members list, then uploads the encrypted note and its images.
3. It reads them back from the server and checks they're the same note, and only then has the server delete the readable copy.

- **A shared note waits for its owner.** Until they update, the others can edit it offline, and their changes merge afterwards.
- **Someone it's shared with who hasn't set up encryption** keeps their place. The owner's device gives them the note key once they have.
- **An account nobody uses** keeps its readable notes. The admin panel lists these, and the admin can delete them.
- **Readable copies hide elsewhere too:** deleted rows in SQLite's file and its WAL (`secure_delete`, then `VACUUM`), `/data/backups/`, and `chunks_automerge_repo`. The server cleans these up once an admin agrees. Backups kept elsewhere are the admin's to delete, and the app says so.
- **The server backs itself up first**, and that backup is readable. Delete it when the move is finished.
- Going back to an older server isn't possible after this.

## Step 8: the apps

The Mac and Android, and Windows if it syncs by then. The logic is in the core; each app adds the screens:

- Setting up encryption, with the recovery key.
- "Approve this device", on both devices.
- Comparing codes, and a warning when someone's key changes.
- "This device was lost".
- A note that's waiting for its owner, or can't be decrypted, says so and is never overwritten.
- Settings no longer says that whoever runs the server can read your notes. It says what the server can still see.
- An app left behind by protocol 5 says it needs updating: step 5 of [ota-updates](ota-updates.md), which has to come first.

## Testing Part B

- **The server knows nothing:** sync notes containing a known phrase, a known image and a known tag, then search all of `/data` for them.
- **A hostile server:** changed, repeated, reordered and missing entries, an old members list, a swapped public key, and a viewer's change passed on. Devices refuse or report each.
- **Fixtures** in `format/fixtures/` for every encrypted form, so each platform reads what the others write.
- **Keys:** a removed member can't read later changes; someone added after a removal reads the whole note; a recovered account reads everything; a lost device reads nothing new.
- **Speed:** a first sync of 10,000 notes on a phone, and live typing every 100 ms.
- **Space:** real notes' size on disk and what's uploaded, against today's server, both left alone and after an hour of live typing.

## Open questions, for Piper

1. **Is encryption always on?** *Recommended: yes.* An unencrypted mode would mean keeping and testing two kinds of sync. The cost is that friends on a private server need recovery keys too, and an admin can't rescue their notes.
2. **A recovery key and approving devices, or encryption from the password?** *Recommended: the first.* Password-based encryption is simpler to use, but it's only as strong as the password, sign-in has to change, and an admin's reset loses the notes.
3. **Does the server speak protocol 4 and 5 for a while?** *Recommended: no, a cut-over, as with 3 and 4.* [ota-updates](ota-updates.md) says to speak both once there are testers, but here that means a server that reads some notes and not others. It needs deciding against how many testers there are.
4. **Is 30 days right for replaced entries?** They count against storage.
5. **Is it a priority?** The roadmap has Windows and iOS first, and needs encryption only before hosting ([project.md](../project.md)). Part A has no deadline either.

## Sources

Read 2026-12-25: [Keyhive](https://github.com/inkandswitch/keyhive) and its [design](https://github.com/inkandswitch/keyhive/blob/main/design/README.md), [Subduction](https://github.com/inkandswitch/subduction) (Beelay's successor), and Automerge's [November](https://automerge.org/blog/2026-november/) and [December](https://automerge.org/blog/2026-december/) 2026 updates. Neither library has been tried with Goby.

## Changes

- 2026-12-25 — Initiative written: the server as one Rust program, then end-to-end encryption. It replaces the design that was under "Later" in [sync.md](../features/sync.md).
- 2026-12-25 — Added: a new snapshot under the new key when someone's removed, and sharing only with people who've set up encryption.
- 2026-12-25 — Storage rules: devices compact by size and at quiet moments, only one old snapshot is kept beside the latest, and entries may later cover a range.
- 2026-12-25 — Steps 1 and 2 done, and step 3 started.
- 2026-12-25 — Work on the parts the encryption design replaces is on hold until it's decided.
- 2026-12-26 — The amd64 image and the program by itself build and run; neither is published. The encryption design is settled, so the entry store waits only for the formats.
