import Foundation
@testable import SticklerCore
@testable import SticklerSync

/// `swift run SticklerChecks server-sync <address> <username> <password>`: two Macs' engines, each with
/// its own notes folder and the real `automerge-repo-swift` transport, sync through a running Stickler
/// Server (`apps/server/CLAUDE.md` runs one). Not in the default checks, since it needs the server.
@MainActor
enum ServerSyncCheck {
    @MainActor final class Mac {
        let store: NoteStore
        let engine: SyncEngine
        let transport = RepoTransport()
        let api: ServerAPI
        let session: ServerAPI.Session
        var live: LiveSocket?
        var heard: [[String: Any]] = []

        init(_ api: ServerAPI, _ session: ServerAPI.Session) {
            self.api = api
            self.session = session
            let folder = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-server-sync-\(UUID().uuidString)")
            store = NoteStore(directory: folder)
            store.load()
            engine = SyncEngine(store: store, server: api, transport: transport, author: .init(user: session.user.username, device: session.device.id),
                                directory: SyncEngine.directory(besideNotesIn: folder), imagesDirectory: folder.appendingPathComponent("Images"))
            engine.start()
        }

        /// `/api/live`, keeping every message that arrives.
        func openLive() -> Bool {
            let live = LiveSocket(base: api.base, token: session.token)
            var up = false
            live.onConnected = { up = $0 }
            live.onMessage = { [unowned self] in self.heard.append($0) }
            live.open()
            self.live = live
            return until(5) { up }
        }
    }

    static func signIn(_ base: URL, _ username: String, _ password: String, _ name: String) async throws -> Mac {
        let api = ServerAPI(base: base)
        let session = try await api.signIn(username: username, password: password, deviceName: name, appVersion: "checks")
        api.token = session.token
        let mac = Mac(api, session)
        try await mac.transport.connect(to: base, token: session.token)
        return mac
    }

    /// Waits up to `seconds` for `condition`, letting the main queue run.
    static func until(_ seconds: Double, _ condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while !condition(), Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
        return condition()
    }

    static func run(_ args: [String]) throws {
        guard args.count == 3 || args.count == 5, let base = ServerAPI.address(args[0]) else {
            print("usage: SticklerChecks server-sync <address> <username> <password> [<other username> <password>]")
            exit(2)
        }
        var a: Mac!, b: Mac!
        try wait {
            a = try await signIn(base, args[1], args[2], "Checks A")
            b = try await signIn(base, args[1], args[2], "Checks B")
        }
        func step(_ what: String, _ ok: Bool) {
            print(ok ? "✓ \(what)" : "✗ \(what)")
            if !ok { failures.append(what) }
        }

        var note = Note(version1: Note(text: "Synced through the server \(UUID().uuidString.prefix(6))\nfirst line"))
        a.store.save(note)
        try wait { try await a.engine.catchUp() }
        try wait { try await b.engine.catchUp() }
        step("a note made on A downloads to B", until(10) { b.store.note(note.id)?.text == note.text })

        note.text += "\nadded on A"
        note.modifiedAt = Date()
        a.store.save(note)
        step("an edit on A arrives on B live", until(10) { b.store.note(note.id)?.text == note.text })

        var other = b.store.note(note.id)!
        other.text = "B was here. " + other.text
        other.modifiedAt = Date()
        b.store.save(other)
        note.text += " and more"
        note.modifiedAt = Date()
        a.store.save(note)
        step("edits on both at once merge the same on both",
             until(10) { a.store.note(note.id)?.text == "B was here. " + note.text && b.store.note(note.id)?.text == a.store.note(note.id)?.text })

        // Presence: both Macs in the note, each told where the other's cursor is.
        step("both Macs open /api/live", a.openLive() && b.openLive())
        let noteID = note.id.uuidString
        a.live?.send(["type": "presence", "note": noteID, "ranges": [[3, 0]]])
        b.live?.send(["type": "presence", "note": noteID, "ranges": [[5, 2]]])
        func presence(_ mac: Mac, from other: Mac) -> [[Int]]? {
            mac.heard.last { $0["type"] as? String == "presence" && ($0["device"] as? [String: Any])?["id"] as? String == other.session.device.id }?["ranges"] as? [[Int]]
        }
        step("each Mac sees where the other's cursor is", until(5) { presence(a, from: b) == [[5, 2]] && presence(b, from: a) == [[3, 0]] })
        b.live?.send(["type": "leave", "note": noteID])
        step("leaving says so", until(5) { a.heard.contains { $0["type"] as? String == "left" && $0["device"] as? String == b.session.device.id } })
        a.live?.close()
        b.live?.close()

        // Sharing, with a second account when one's given.
        if args.count == 5 {
            var c: Mac!
            try wait { c = try await signIn(base, args[3], args[4], "Checks C") }
            _ = try awaitResult { try await a.api.share(note.id, with: args[3], role: "viewer") }
            try wait { try await c.engine.catchUp() }
            step("a note shared to view arrives without a window", until(10) { c.store.note(note.id)?.text == a.store.note(note.id)?.text }
                 && c.store.note(note.id)?.state == .active && c.engine.role(of: note.id) == "viewer")
            var theirs = c.store.note(note.id)!
            theirs.text += " viewer was here"
            theirs.modifiedAt = Date()
            c.store.save(theirs)
            step("a viewer's edit doesn't go up", !until(2) { a.store.note(note.id)?.text.contains("viewer was here") == true })
            let shares = try awaitResult { try await a.api.share(note.id, with: args[3], role: "editor") }
            step("the owner lists them", shares.map(\.role) == ["owner", "editor"])
            try wait { try await c.engine.catchUp() }
            theirs = c.store.note(note.id)!
            theirs.text = "C edits. " + (a.store.note(note.id)?.text ?? "")
            theirs.modifiedAt = Date()
            c.store.save(theirs)
            step("an editor's edit arrives on the owner's Mac", until(10) { a.store.note(note.id)?.text.hasPrefix("C edits. ") == true })
            try wait { try await a.api.unshare(note.id, from: args[3]) }
            try wait { try await c.engine.catchUp() }
            step("taking them off removes it from their Mac", c.store.note(note.id) == nil)
        }

        // As in the app: to the Trash first (everyone's, since A owns it), then out of it.
        note = a.store.note(note.id)!
        note.trashedAt = Date()
        a.store.save(note)
        step("trashing it on A trashes it on B", until(10) { b.store.note(note.id)?.isTrashed == true })
        a.store.delete(note.id)
        step("deleting it on A deletes it on the server", until(10) { (try? awaitResult { try await a.engine.server.notes() })?.contains { $0.uuid == note.id } == false })
        try wait { try await b.engine.catchUp() }
        step("and B's copy goes on catching up", b.store.note(note.id) == nil)

        print(failures.isEmpty ? "✓ server sync" : "✗ \(failures.count) failed")
        exit(failures.isEmpty ? 0 : 1)
    }

    static func awaitResult<T>(_ work: @escaping @MainActor () async throws -> T) throws -> T {
        var result: T?
        try wait { result = try await work() }
        return try require(result)
    }
}
