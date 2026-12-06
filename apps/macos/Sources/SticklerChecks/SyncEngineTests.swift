import Automerge
import Foundation
@testable import SticklerCore
@testable import SticklerSync

/// The sync engine against an in-memory fake of Stickler Server (spec, "Building it": each app's sync
/// engine against a fake server that can drop messages and go offline). The fake syncs documents with
/// Automerge's real sync messages, delivered when a check pumps them.
final class FakeServer: @unchecked Sendable {
    struct Entry { var owner: String; var shares: [String: String] = [:] }
    var notes: [UUID: Entry] = [:]
    var docs: [String: Document] = [:]
    var devices: [FakeDevice] = []
    /// The chance each sync message is lost; a lost message ends that device's connection.
    var dropRate = 0.0

    func device(_ user: String) -> FakeDevice {
        let d = FakeDevice(user: user, server: self)
        devices.append(d)
        return d
    }

    /// Delivers sync messages, in order, between every connected device and the server, until none are left.
    func pump() {
        var busy = true
        var rounds = 0
        while busy, rounds < 200 {
            busy = false
            rounds += 1
            for device in devices where device.online {
                for (id, link) in device.links {
                    guard let serverDoc = docs[id] else { continue }
                    if let m = link.doc.generateSyncMessage(state: link.mine) {
                        busy = true
                        if Double.random(in: 0..<1) < dropRate { device.reconnect(); break }
                        if device.mayWrite(id) { try? serverDoc.receiveSyncMessage(state: link.theirs, message: m) }
                        else { try? serverDoc.fork().receiveSyncMessage(state: link.theirs, message: m) }
                    }
                    if let m = serverDoc.generateSyncMessage(state: link.theirs) {
                        busy = true
                        if Double.random(in: 0..<1) < dropRate { device.reconnect(); break }
                        try? link.doc.receiveSyncMessage(state: link.mine, message: m)
                    }
                }
            }
        }
    }

    func entry(_ id: UUID, for user: String) -> ServerAPI.NoteEntry? {
        guard let note = notes[id] else { return nil }
        let role = note.owner == user ? "owner" : note.shares[user]
        guard let role else { return nil }
        return .init(id: id.uuidString.lowercased(), document: id.uuidString, role: role, personalDocument: "\(user)/\(id.uuidString)",
                     owner: .init(username: note.owner, displayName: note.owner, color: "#336699", photo: nil))
    }

    /// The owner shares a note: the server makes their personal document.
    func share(_ id: UUID, with user: String, role: String) {
        notes[id]?.shares[user] = role
        docs["\(user)/\(id.uuidString)"] = try! NoteSync.newPersonalDocument()
    }
}

final class FakeDevice: SyncServer, DocumentTransport, @unchecked Sendable {
    final class Link {
        let doc: Document
        var mine = SyncState(), theirs = SyncState()
        init(_ doc: Document) { self.doc = doc }
    }
    let user: String
    unowned let server: FakeServer
    var links: [String: Link] = [:]
    var online = true
    var images: [String: Data] = [:]

    init(user: String, server: FakeServer) {
        self.user = user
        self.server = server
    }

    /// A new connection: both sides start a fresh sync, as the real server makes them.
    func reconnect() { for link in links.values { link.mine = SyncState(); link.theirs = SyncState() } }

    func mayWrite(_ doc: String) -> Bool {
        guard let id = UUID(uuidString: doc) else { return true }
        return server.entry(id, for: user)?.role != "viewer"
    }

    private func check() throws {
        if !online { throw ServerAPI.Failure(status: 0, code: "offline", message: "Can't reach this address.") }
    }

    func notes() async throws -> [ServerAPI.NoteEntry] {
        try check()
        return server.notes.keys.compactMap { server.entry($0, for: user) }
    }

    func register(_ id: UUID) async throws -> ServerAPI.NoteEntry {
        try check()
        if let note = server.notes[id], note.owner != user { throw ServerAPI.Failure(status: 409, code: "note_taken", message: "") }
        if server.notes[id] == nil {
            server.notes[id] = .init(owner: user)
            server.docs["\(user)/\(id.uuidString)"] = try NoteSync.newPersonalDocument()
        }
        return server.entry(id, for: user)!
    }

    func delete(_ id: UUID) async throws {
        try check()
        guard let note = server.notes[id] else { return }
        if note.owner == user {
            server.notes[id] = nil
            server.docs = server.docs.filter { !$0.key.hasSuffix(id.uuidString) }
        } else {
            server.notes[id]?.shares[user] = nil
            server.docs["\(user)/\(id.uuidString)"] = nil
        }
    }

    func upload(image name: String, data: Data) async throws -> Bool {
        try check()
        defer { server.devices.forEach { $0.images[name] = data } }
        return images[name] == nil
    }

    func image(_ name: String) async throws -> Data {
        try check()
        guard let data = images[name] else { throw ServerAPI.Failure(status: 404, code: "not_found", message: "") }
        return data
    }

    func add(_ doc: Document, id: String) async throws -> Document {
        if let link = links[id] { try link.doc.merge(other: doc); return link.doc }
        if server.docs[id] == nil { server.docs[id] = Document() }
        links[id] = Link(doc)
        return doc
    }

    func fetch(id: String) async throws -> Document {
        try check()
        guard let doc = server.docs[id] else { throw ServerAPI.Failure(status: 0, code: "unavailable", message: "") }
        let copy = try Document(doc.save())
        links[id] = Link(copy)
        return copy
    }

    func remove(id: String) async { links[id] = nil }
}

/// A device: a notes folder, its store and its engine.
@MainActor final class SyncTestDevice {
    let folder: URL
    let store: NoteStore
    let link: FakeDevice
    var engine: SyncEngine!

    init(_ link: FakeDevice, folder: URL? = nil) {
        self.link = link
        self.folder = folder ?? FileManager.default.temporaryDirectory.appendingPathComponent("stickler-sync-\(UUID().uuidString)")
        store = NoteStore(directory: self.folder)
        store.load()
        launch()
    }

    /// Starts an engine on what's on disk, as a launch does.
    func launch() {
        engine?.stop()
        engine = SyncEngine(store: store, server: link, transport: link, author: .init(user: link.user, device: UUID().uuidString),
                            directory: SyncEngine.directory(besideNotesIn: folder), imagesDirectory: folder.appendingPathComponent("Images"))
        engine.start()
    }

    func catchUp() throws { try wait { try await self.engine.catchUp() } }

    func edit(_ id: UUID, _ change: (inout Note) -> Void) {
        var note = store.note(id)!
        change(&note)
        note.modifiedAt = Date()
        store.save(note)
    }
}

/// Runs async work to the end, letting the main queue (renders, engine tasks) run meanwhile.
@MainActor func wait(_ work: @escaping @MainActor () async throws -> Void) throws {
    var done = false
    var failure: Error?
    Task { @MainActor in
        do { try await work() } catch { failure = error }
        done = true
    }
    let deadline = Date().addingTimeInterval(10)
    while !done, Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) }
    if let failure { throw failure }
    if !done { failures.append("\(currentCheck) — timed out") }
}

/// Lets queued renders and engine tasks run.
@MainActor func settle(_ server: FakeServer) {
    for _ in 0..<3 {
        server.pump()
        RunLoop.main.run(until: Date().addingTimeInterval(0.12))
    }
}

@MainActor
enum SyncEngineTests {
    static func note(_ text: String) -> Note { Note(version1: Note(text: text)) }

    static func uploadsAndDownloads() throws {
        let server = FakeServer()
        let mac = SyncTestDevice(server.device("piper"))
        let a = note("Groceries\nmilk"), b = note("Ideas")
        mac.store.save(a)
        mac.store.save(b)
        try mac.catchUp()
        settle(server)
        expect(server.notes.count == 2)

        let other = SyncTestDevice(server.device("piper"))
        let c = note("From the other Mac")
        other.store.save(c)
        try other.catchUp()
        settle(server)
        expect(other.store.note(a.id)?.text == "Groceries\nmilk")
        expect(other.store.note(b.id)?.text == "Ideas")
        try mac.catchUp()
        settle(server)
        expect(mac.store.note(c.id)?.text == "From the other Mac")
        expect(mac.store.notes.count == 3 && other.store.notes.count == 3)
    }

    static func concurrentEditsMerge() throws {
        let server = FakeServer()
        let mac = SyncTestDevice(server.device("piper")), other = SyncTestDevice(server.device("piper"))
        let n = note("one\ntwo")
        mac.store.save(n)
        try mac.catchUp()
        settle(server)
        try other.catchUp()
        settle(server)
        mac.link.online = false
        other.link.online = false
        mac.edit(n.id) { $0.text = "one 1\ntwo" }
        other.edit(n.id) { $0.text = "one\ntwo 2" }
        mac.link.online = true
        other.link.online = true
        mac.link.reconnect()
        other.link.reconnect()
        settle(server)
        expect(mac.store.note(n.id)?.text == "one 1\ntwo 2")
        expect(other.store.note(n.id)?.text == "one 1\ntwo 2")
    }

    /// Changes made offline survive quitting, and go up on reconnecting.
    static func offlineChangesSurviveARelaunch() throws {
        let server = FakeServer()
        let mac = SyncTestDevice(server.device("piper")), other = SyncTestDevice(server.device("piper"))
        let n = note("draft")
        mac.store.save(n)
        try mac.catchUp()
        settle(server)
        try other.catchUp()
        settle(server)
        mac.link.online = false
        mac.edit(n.id) { $0.text = "draft, finished offline" }
        // Quit and relaunch, still offline: the transport forgets everything but what's on disk.
        mac.link.links.removeAll()
        mac.store.load()
        mac.launch()
        mac.link.online = true
        try mac.catchUp()
        settle(server)
        expect(other.store.note(n.id)?.text == "draft, finished offline")
    }

    /// A paused note's edits stay here and others' don't arrive; resuming merges both ways, also after a relaunch.
    static func pausingANote() throws {
        for relaunch in [false, true] {
            let server = FakeServer()
            let mac = SyncTestDevice(server.device("piper")), other = SyncTestDevice(server.device("piper"))
            let n = note("one\ntwo")
            mac.store.save(n)
            try mac.catchUp()
            settle(server)
            try other.catchUp()
            settle(server)
            mac.engine.pause(n.id)
            mac.edit(n.id) { $0.text = "one 1\ntwo" }
            other.edit(n.id) { $0.text = "one\ntwo 2" }
            settle(server)
            expect(mac.store.note(n.id)?.text == "one 1\ntwo")
            expect(other.store.note(n.id)?.text == "one\ntwo 2")
            if relaunch {
                mac.link.links.removeAll()
                mac.store.load()
                mac.launch()
                try mac.catchUp()
                settle(server)
                expect(mac.engine.pausedNotes == [n.id])
                expect(mac.store.note(n.id)?.text == "one 1\ntwo")
            }
            try wait { await mac.engine.resume(n.id) }
            settle(server)
            expect(mac.store.note(n.id)?.text == "one 1\ntwo 2")
            expect(other.store.note(n.id)?.text == "one 1\ntwo 2")
        }
    }

    /// Lost messages end the connection; the next one starts a fresh sync and nothing is lost.
    static func droppedMessagesStillConverge() throws {
        let server = FakeServer()
        let mac = SyncTestDevice(server.device("piper")), other = SyncTestDevice(server.device("piper"))
        let n = note("start")
        mac.store.save(n)
        try mac.catchUp()
        settle(server)
        try other.catchUp()
        settle(server)
        server.dropRate = 0.3
        for i in 0..<10 {
            mac.edit(n.id) { $0.text += " m\(i)" }
            other.edit(n.id) { $0.text = "o\(i) " + $0.text }
            server.pump()
            RunLoop.main.run(until: Date().addingTimeInterval(0.07))
        }
        server.dropRate = 0
        settle(server)
        let text = mac.store.note(n.id)?.text ?? ""
        expect(text == other.store.note(n.id)?.text)
        expect((0..<10).allSatisfy { text.contains(" m\($0)") && text.contains("o\($0) ") })
    }

    /// The owner deleting a note deletes it everywhere; someone else deleting it only leaves it.
    static func deletingANote() throws {
        let server = FakeServer()
        let mac = SyncTestDevice(server.device("piper")), alex = SyncTestDevice(server.device("alex"))
        let mine = note("Mine"), shared = note("Shared")
        mac.store.save(mine)
        mac.store.save(shared)
        try mac.catchUp()
        settle(server)
        server.share(mine.id, with: "alex", role: "editor")
        server.share(shared.id, with: "alex", role: "editor")
        try alex.catchUp()
        settle(server)
        expect(alex.store.note(mine.id)?.text == "Mine")
        expect(alex.engine.role(of: mine.id) == "editor")

        // Alex leaves one: it's gone from Alex's Mac and the share, but not from the owner's.
        alex.store.delete(shared.id)
        settle(server)
        expect(server.notes[shared.id]?.shares["alex"] == nil)
        try mac.catchUp()
        expect(mac.store.note(shared.id) != nil)

        // The owner deletes the other: gone for everyone.
        mac.store.delete(mine.id)
        settle(server)
        expect(server.notes[mine.id] == nil)
        try alex.catchUp()
        expect(alex.store.note(mine.id) == nil)
    }

    /// A viewer's edits never reach the server.
    static func viewersDontWrite() throws {
        let server = FakeServer()
        let mac = SyncTestDevice(server.device("piper")), alex = SyncTestDevice(server.device("alex"))
        let n = note("Read only")
        mac.store.save(n)
        try mac.catchUp()
        settle(server)
        server.share(n.id, with: "alex", role: "viewer")
        try alex.catchUp()
        settle(server)
        alex.edit(n.id) { $0.text = "Changed" }
        settle(server)
        try mac.catchUp()
        settle(server)
        expect(mac.store.note(n.id)?.text == "Read only")
    }

    /// Images a note uses go up, and come down to devices without them.
    static func imagesFollowNotes() throws {
        let server = FakeServer()
        let mac = SyncTestDevice(server.device("piper")), other = SyncTestDevice(server.device("piper"))
        let file = "0123456789abcdef0123456789abcdef.png"
        try FileManager.default.createDirectory(at: mac.folder.appendingPathComponent("Images"), withIntermediateDirectories: true)
        try Data([1, 2, 3]).write(to: mac.folder.appendingPathComponent("Images/\(file)"))
        var n = note("\u{FFFC}")
        n.images = [NoteImage(location: 0, file: file)]
        mac.store.save(n)
        try mac.catchUp()
        settle(server)
        try other.catchUp()
        settle(server)
        expect((try? Data(contentsOf: other.folder.appendingPathComponent("Images/\(file)"))) == Data([1, 2, 3]))
    }
}

@MainActor
let syncEngineChecks: [(String, () throws -> Void)] = [
    ("SyncEngineTests.uploadsAndDownloads", { try SyncEngineTests.uploadsAndDownloads() }),
    ("SyncEngineTests.concurrentEditsMerge", { try SyncEngineTests.concurrentEditsMerge() }),
    ("SyncEngineTests.offlineChangesSurviveARelaunch", { try SyncEngineTests.offlineChangesSurviveARelaunch() }),
    ("SyncEngineTests.pausingANote", { try SyncEngineTests.pausingANote() }),
    ("SyncEngineTests.droppedMessagesStillConverge", { try SyncEngineTests.droppedMessagesStillConverge() }),
    ("SyncEngineTests.deletingANote", { try SyncEngineTests.deletingANote() }),
    ("SyncEngineTests.viewersDontWrite", { try SyncEngineTests.viewersDontWrite() }),
    ("SyncEngineTests.imagesFollowNotes", { try SyncEngineTests.imagesFollowNotes() }),
]
