import CryptoKit
import Foundation
@testable import GobyCore
@testable import GobySync
import GobyRust

/// `swift run GobyChecks server-sync`: Macs, each with its own notes folder and the Rust core's sync through
/// `CoreHost`, syncing through a real Goby Server that `core/tests/server.mjs` starts (it needs Node and
/// `apps/server`'s `npm install`). Two Macs of one account, and a third of another for sharing. Not in the default
/// checks, since it needs the server.
@MainActor
enum ServerSyncCheck {
    @MainActor final class Mac {
        let store: NoteStore
        var host: CoreHost!
        let server: Server
        let events = Events()
        var client: SyncClient!
        var status: SyncStatus?
        var peers: [String: [GobyRust.Peer]] = [:]
        var applied: String?
        private var observer: NSObjectProtocol?

        init(_ base: String, _ username: String, _ password: String, _ name: String) async throws {
            let folder = FileManager.default.temporaryDirectory.appendingPathComponent("goby-server-sync-\(UUID().uuidString)")
            store = noteStore(folder)
            store.load()
            server = Server(address: base, token: nil)
            let signed = try await server.signIn(username: username, password: password, deviceName: name, platform: "macOS", appVersion: "checks")
            let host = CoreHost(store: store, images: folder.appendingPathComponent("Images"), delegate: events) { [weak self] event in
                DispatchQueue.main.async { MainActor.assumeIsolated { self?.received(event) } }
            }
            self.host = host
            client = try await startSync(host: host, library: store.library, server: server, username: signed.user.username,
                                         device: signed.device.id)
            events.mac = self
            // As SyncSession does: saves here go up, changes from elsewhere don't.
            observer = NotificationCenter.default.addObserver(forName: .noteStoreDidChange, object: store, queue: nil) { [client] n in
                guard let id = n.userInfo?["id"] as? UUID, n.userInfo?["fromCore"] as? Bool != true, let client else { return }
                Task { try? await client.noteChanged(id: id.uuidString) }
            }
        }

        func received(_ event: SyncEvent) {
            switch event {
            case let .status(status, _, _): self.status = status
            case let .peers(note, list): peers[note] = list
            default: break
            }
        }

        func edit(_ id: UUID, _ change: (inout Note) -> Void) {
            var note = store.note(id)!
            change(&note)
            note.modifiedAt = Date()
            store.save(note)
        }
    }

    /// The delegate the app's `NotesController` is: no windows here, the settings kept as given.
    @MainActor final class Events: SyncSessionDelegate {
        weak var mac: Mac?
        func flushEdits(to id: UUID) {}
        func noteDidArrive(_ note: Note) {}
        func sharedNoteArrives(_ note: Note) -> Note { note.moved(to: .active) }
        func syncedSettings() -> String { #"{"defaultColor": "mint"}"# }
        func applySyncedSettings(_ json: String) { mac?.applied = json }
    }

    /// Waits up to `seconds` for `condition`, letting the main queue run.
    static func until(_ seconds: Double, _ condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while !condition(), Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
        return condition()
    }

    /// Runs `work`, letting the main queue run until it's done.
    static func awaitResult<T>(_ work: @escaping @MainActor () async throws -> T) throws -> T {
        var result: Result<T, Error>?
        Task { @MainActor in
            do { result = .success(try await work()) } catch { result = .failure(error) }
        }
        while result == nil { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) }
        return try result!.get()
    }

    static func run(_ args: [String]) throws {
        let script = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent("../../core/tests/server.mjs").standardized
        let node = Process()
        node.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        node.arguments = ["node", script.path]
        let out = Pipe(), input = Pipe()
        node.standardOutput = out
        node.standardInput = input
        try node.run()
        defer { try? input.fileHandleForWriting.close(); node.waitUntilExit() }
        guard let line = String(data: out.fileHandleForReading.availableData, encoding: .utf8),
              let info = try JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: String],
              let base = info["base"], let username = info["username"], let password = info["password"],
              let other = info["other"], let otherPassword = info["otherPassword"],
              let temp = info["temp"], let tempPassword = info["tempPassword"] else {
            print("✗ the test server didn't start (it needs Node and apps/server's npm install)")
            exit(1)
        }

        var failures: [String] = []
        func step(_ what: String, _ ok: Bool) {
            print(ok ? "✓ \(what)" : "✗ \(what)")
            if !ok { failures.append(what) }
        }

        // An admin's temporary password: signing in asks for a new one, and works once it's chosen.
        let session = SyncSession()
        let (url, serverInfo) = try awaitResult { try await session.lookUp(base) }
        func signIn(_ password: String) throws -> SyncSession.Pending {
            try awaitResult { try await session.signIn(server: url, info: serverInfo, username: temp, password: password) }
        }
        var refused: String?
        do { _ = try signIn(tempPassword) } catch let failure as ServerAPI.Failure { refused = failure.code }
        step("a temporary password asks for a new one", refused == "password_change_required")
        try awaitResult { try await session.replaceTemporaryPassword(server: url, username: temp, current: tempPassword, new: "their-own-password") }
        let pending = try signIn("their-own-password")
        step("the new password signs in", pending.account.username == temp)
        SyncSession.savePassword("their-own-password", for: url, username: temp)
        step("a saved password comes back for its server and username only",
             SyncSession.savedPassword(for: url, username: temp.uppercased()) == "their-own-password"
                && SyncSession.savedPassword(for: url, username: other) == nil
                && SyncSession.savedPassword(for: URL(string: "https://elsewhere.invalid")!, username: temp) == nil)
        SyncSession.savePassword(nil, for: url, username: temp)
        step("and goes when it's removed", SyncSession.savedPassword(for: url, username: temp) == nil)
        let devices = try awaitResult { try await Server(address: base, token: pending.token).devices() }
        step("the tries before it leave no devices behind", devices.count == 1)

        let a = try awaitResult { try await Mac(base, username, password, "Checks A") }
        let b = try awaitResult { try await Mac(base, username, password, "Checks B") }
        step("both Macs connect", until(10) { a.status == .connected && b.status == .connected })
        step("A's settings go up to the empty account and B takes them", until(10) { b.applied?.contains("mint") == true })

        let note = Note(version1: Note(text: "Synced through the server \(UUID().uuidString.prefix(6))\nfirst line"))
        a.store.save(note)
        // The server tells nobody about a new note: B finds it catching up.
        step("a note made on A downloads to B", until(10) {
            if b.store.note(note.id) == nil { try? awaitResult { await b.client.syncNow() } }
            return b.store.note(note.id)?.text == note.text
        })
        a.edit(note.id) { $0.text += "\nadded on A" }
        step("an edit on A arrives on B live", until(10) { b.store.note(note.id)?.text == a.store.note(note.id)?.text })

        b.edit(note.id) { $0.text = "B was here. " + $0.text }
        a.edit(note.id) { $0.text += " and more" }
        step("edits on both at once merge the same on both", until(10) {
            let text = a.store.note(note.id)?.text
            return text?.hasPrefix("B was here. ") == true && text?.hasSuffix(" and more") == true && b.store.note(note.id)?.text == text
        })

        // Presence: both Macs in the note, each told where the other's cursor is.
        let noteID = note.id.uuidString
        a.client.present(id: noteID, ranges: [TextRange(location: 3, length: 0)])
        b.client.present(id: noteID, ranges: [TextRange(location: 5, length: 2)])
        step("each Mac sees where the other's cursor is", until(5) {
            a.peers[noteID]?.first?.ranges == [TextRange(location: 5, length: 2)] && b.peers[noteID]?.first?.ranges == [TextRange(location: 3, length: 0)]
        })
        try awaitResult { await b.client.leave(id: noteID) }
        step("leaving says so", until(5) { a.peers[noteID]?.isEmpty != false })

        // Sharing, with the other account.
        let c = try awaitResult { try await Mac(base, other, otherPassword, "Checks C") }
        _ = try awaitResult { try await a.server.share(note: noteID, username: other, role: "viewer") }
        step("a note shared to view arrives without a window", until(10) { c.store.note(note.id)?.text == a.store.note(note.id)?.text }
             && c.store.note(note.id)?.state == .active)
        step("as a viewer", (try? awaitResult { await c.client.role(id: noteID) }) == "viewer")
        c.edit(note.id) { $0.text += " viewer was here" }
        step("a viewer's edit doesn't go up", !until(2) { a.store.note(note.id)?.text.contains("viewer was here") == true })
        let shares = try awaitResult { try await a.server.share(note: noteID, username: other, role: "editor") }
        step("the owner lists them", shares.map(\.role) == ["owner", "editor"])
        step("an editor now", until(10) { (try? awaitResult { await c.client.role(id: noteID) }) == "editor" })
        c.edit(note.id) { $0.text = "C edits. " + (a.store.note(note.id)?.text ?? "") }
        step("an editor's edit arrives on the owner's Mac", until(10) { a.store.note(note.id)?.text.hasPrefix("C edits. ") == true })
        // Images put in the shared note on either Mac reach the other person's (named, as every app names them, by hash).
        func addImage(_ mac: Mac, _ bytes: String) -> String {
            let data = Data(bytes.utf8)
            let name = String(SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined().prefix(32)) + ".png"
            try? FileManager.default.createDirectory(at: mac.host.images, withIntermediateDirectories: true)
            try? data.write(to: mac.host.images.appendingPathComponent(name))
            mac.edit(note.id) { n in
                n.text += "\n\u{FFFC}"
                let image = #"{"location": \#((n.text as NSString).length - 1), "file": "\#(name)", "alignment": "left"}"#
                n.images.append(try! NoteStore.decoder.decode(NoteImage.self, from: Data(image.utf8)))
            }
            return name
        }
        func has(_ mac: Mac, _ name: String, _ bytes: String) -> Bool {
            (try? Data(contentsOf: mac.host.images.appendingPathComponent(name))) == Data(bytes.utf8)
        }
        let fromA = addImage(a, "An image from A \(UUID())")
        step("an image put in on the owner's Mac reaches the other person's", until(10) { c.store.note(note.id)?.images.contains { $0.file == fromA } == true }
             && until(10) { (try? Data(contentsOf: c.host.images.appendingPathComponent(fromA))) != nil })
        let cBytes = "An image from C \(UUID())"
        let fromC = addImage(c, cBytes)
        step("an image put in on theirs reaches the owner's", until(10) { has(a, fromC, cBytes) })
        try awaitResult { try await a.server.unshare(note: noteID, username: other) }
        step("taking them off removes it from their Mac", until(10) { c.store.note(note.id) == nil })

        // As in the app: to the Trash first (everyone's, since A owns it), then out of it.
        a.edit(note.id) { $0.trashedAt = Date() }
        step("trashing it on A trashes it on B", until(10) { b.store.note(note.id)?.isTrashed == true })
        a.store.delete(note.id)
        step("deleting it on A deletes it on B", until(10) { b.store.note(note.id) == nil })

        for mac in [a, b, c] { try awaitResult { await mac.client.stop() } }
        print(failures.isEmpty ? "✓ server sync" : "✗ \(failures.count) failed")
        exit(failures.isEmpty ? 0 : 1)
    }
}
