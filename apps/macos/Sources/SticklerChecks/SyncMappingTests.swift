import Automerge
import Foundation
@testable import SticklerCore
@testable import SticklerSync

/// The note ↔ Automerge document mapping (`format/SyncFormat.md`), checked against the shared
/// fixtures: every note fixture round-trips through its documents, the committed documents in
/// `format/fixtures/sync/` read back as their notes, and each merge scenario merges as recorded.
@MainActor
enum SyncMappingTests {
    /// `format/fixtures/sync/`.
    static let directory = FormatConformanceTests.directory.deletingLastPathComponent().appendingPathComponent("sync")
    static var merges: [URL] {
        let dir = directory.appendingPathComponent("merges")
        return ((try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? [])
            .filter(\.hasDirectoryPath).sorted { $0.lastPathComponent < $1.lastPathComponent }
    }

    static func load(_ url: URL) throws -> Note { try NoteStore.decoder.decode(Note.self, from: Data(contentsOf: url)) }
    static func bytes(_ note: Note) throws -> Data { try NoteStore.encoder.encode(note) }
    static func name(_ url: URL) -> String { url.deletingPathExtension().lastPathComponent }

    /// What a fixture comes back from sync as: what the Mac saves it as (old files save in today's form), less what
    /// lines' styles entries hold that mapping version 1 has no place for: styles it doesn't know, and keys it doesn't
    /// know on any but a numbered item with options (which go with them) or a smart checklist item (with its mark).
    static func expected(_ url: URL) throws -> Data {
        var note = try load(url)
        note.styles = note.styles.compactMap { style in
            guard LineStyle.known.contains(style.style) else { return nil }
            var kept = style
            if style.style != "numbered" || style.numlist == nil { kept.extras = UnknownKeys() }
            return kept
        }
        return try bytes(note)
    }

    static func documents(_ note: Note, owner: Bool = true) throws -> (Document, Document) {
        let shared = try NoteSync.newSharedDocument(), personal = try NoteSync.newPersonalDocument()
        try NoteSync.apply(note, to: shared, personal: personal, owner: owner)
        return (shared, personal)
    }

    static func everyFixtureRoundTrips() throws {
        expect(FormatConformanceTests.fixtures.count >= 5)
        for url in FormatConformanceTests.fixtures {
            let note = try load(url), want = try expected(url), label = "\(currentCheck) — \(url.lastPathComponent)"
            let (shared, personal) = try documents(note)
            if try bytes(NoteSync.note(shared: shared, personal: personal, device: note)) != want { failures.append("\(label): in memory") }
            let s = try Document(shared.save()), p = try Document(personal.save())
            if try bytes(NoteSync.note(shared: s, personal: p, device: note)) != want { failures.append("\(label): saved and loaded") }
            // A save is one change, and saving it again unchanged is none.
            try NoteSync.apply(note, to: s, personal: p)
            _ = s.save(); _ = p.save()
            if s.getHistory().count != 1 || p.getHistory().count != 1 { failures.append("\(label): not one change, or applying it again changed something") }
        }
    }

    /// The apps that commit documents to `format/fixtures/sync/`: each reads every app's.
    static let apps = ["mac", "android"]

    static func committedDocumentsReadAsTheirNotes() throws {
        for url in FormatConformanceTests.fixtures {
            for app in apps {
                let shared = directory.appendingPathComponent("\(name(url)).\(app).shared.automerge")
                let personal = directory.appendingPathComponent("\(name(url)).\(app).personal.automerge")
                guard let s = try? Document(Data(contentsOf: shared)), let p = try? Document(Data(contentsOf: personal)) else {
                    failures.append("\(currentCheck) — no \(app) documents for \(url.lastPathComponent)")
                    continue
                }
                if try bytes(NoteSync.note(shared: s, personal: p, device: load(url))) != expected(url) {
                    failures.append("\(currentCheck) — \(shared.lastPathComponent) doesn't read as \(url.lastPathComponent)")
                }
            }
        }
    }

    /// `base` → documents, `a` and `b` applied to two forks of them, merged.
    static func merged(_ dir: URL) throws -> Note {
        let base = try load(dir.appendingPathComponent("base.json"))
        let (shared, personal) = try documents(base)
        _ = shared.save(); _ = personal.save()
        var forks: [(Document, Document)] = []
        for side in ["a", "b"] {
            let fork = (shared.fork(), personal.fork())
            try NoteSync.apply(load(dir.appendingPathComponent("\(side).json")), to: fork.0, personal: fork.1)
            forks.append(fork)
        }
        try forks[0].0.merge(other: forks[1].0)
        try forks[0].1.merge(other: forks[1].1)
        return try NoteSync.note(shared: forks[0].0, personal: forks[0].1, device: base)
    }

    static func mergesMergeAsRecorded() throws {
        expect(merges.count >= 4)
        for dir in merges where try bytes(merged(dir)) != Data(contentsOf: dir.appendingPathComponent("merged.json")) {
            failures.append("\(currentCheck) — \(dir.lastPathComponent) doesn't merge as merged.json")
        }
    }

    /// Text typed before objects moves them; it doesn't remake them.
    static func objectsKeepTheirKeysThroughEdits() throws {
        let dir = directory.appendingPathComponent("merges/text-and-objects")
        let (shared, personal) = try documents(load(dir.appendingPathComponent("base.json")))
        let objects = try NoteSync.root(shared, "objects", .Map)
        let keys = try shared.mapEntries(obj: objects).map(\.0)
        try NoteSync.apply(load(dir.appendingPathComponent("a.json")), to: shared, personal: personal)
        let after = try shared.mapEntries(obj: objects).map(\.0)
        expect(after == keys && keys.count == 16)
    }

    /// The window frame, pinning and collapsing to a bar are each device's own.
    static func deviceKeysStayOnTheDevice() throws {
        let note = try load(FormatConformanceTests.directory.appendingPathComponent("window.json"))
        expect(note.frame != nil && note.pinned && note.collapsedToBar)
        let (shared, personal) = try documents(note)
        let elsewhere = try NoteSync.note(shared: shared, personal: personal, device: nil)
        expect(elsewhere.frame == nil && !elsewhere.pinned && !elsewhere.collapsedToBar)
        expect(elsewhere.text == note.text && elsewhere.color == note.color)
    }

    /// The owner's trash is everyone's; anyone else's is their own.
    static func onlyTheOwnersTrashIsShared() throws {
        let trashed = try load(FormatConformanceTests.directory.appendingPathComponent("trashed.json"))
        var kept = trashed
        kept.trashedAt = nil
        // Someone else trashes it: only their personal document has it.
        let (shared, theirs) = try documents(trashed, owner: false)
        let mine = try NoteSync.newPersonalDocument()
        func trash(_ personal: Document) throws -> Date? { try NoteSync.note(shared: shared, personal: personal, device: nil).trashedAt }
        let theirTrash = try trash(theirs), myTrash = try trash(mine)
        expect(theirTrash == trashed.trashedAt && myTrash == nil)
        // The owner trashes it: everyone sees it, and the owner restoring it restores it for them.
        try NoteSync.apply(kept, to: shared, personal: theirs, owner: false)
        try NoteSync.apply(trashed, to: shared, personal: mine)
        let ownersTrash = try trash(theirs)
        expect(ownersTrash == trashed.trashedAt)
        try NoteSync.apply(trashed, to: shared, personal: theirs, owner: false)
        try NoteSync.apply(kept, to: shared, personal: mine)
        let restored = try trash(theirs)
        expect(restored == nil)
    }

    /// The offsets in a note are UTF-16; the documents count unicode scalars, or whatever they were made with.
    static func offsetsConvertInEveryEncoding() throws {
        let note = try load(FormatConformanceTests.directory.appendingPathComponent("text.json"))
        for encoding in [TextEncoding.unicodeScalar, .utf16, .utf8] {
            let shared = Document(textEncoding: encoding)
            for (k, t) in [("text", ObjType.Text), ("objects", .Map), ("props", .Map)] { _ = try shared.putObject(obj: .ROOT, key: k, ty: t) }
            let personal = try NoteSync.newPersonalDocument()
            try NoteSync.apply(note, to: shared, personal: personal)
            let got = try bytes(NoteSync.note(shared: shared, personal: personal, device: note)), want = try bytes(note)
            expect(got == want)
        }
    }

    /// A save into a repo's documents is one change each, saying who made it, with no new actors; saving
    /// it again changes nothing.
    static func savesAreOneChangeBySomeone() throws {
        let dir = directory.appendingPathComponent("merges/text-and-objects")
        let (shared, personal) = try documents(load(dir.appendingPathComponent("base.json")))
        let author = NoteSync.Author(user: "piper", device: "3f2a9c1b77d04e15")
        let actor = shared.actor, before = shared.getHistory().count
        var note = try load(dir.appendingPathComponent("a.json"))
        note.collapsed = [0]
        let at = Date(timeIntervalSince1970: 1_796_000_000)
        try NoteSync.save(note, to: shared, personal: personal, by: author, at: at)
        let history = shared.getHistory()
        expect(history.count == before + 1)
        let change = shared.change(hash: history.last!)
        expect(NoteSync.Author(message: change?.message) == author && change?.actorId == actor)
        expect(change?.timestamp == at)
        expect(NoteSync.Author(message: personal.change(hash: personal.getHistory().last!)?.message) == author)
        let readBack = try bytes(NoteSync.note(shared: shared, personal: personal, device: note)), want = try bytes(note)
        expect(readBack == want)
        expect(author.message == #"{"device":"3f2a9c1b77d04e15","user":"piper"}"#)
        try NoteSync.save(note, to: shared, personal: personal, by: author)
        expect(shared.getHistory().count == before + 1)
    }

    /// `swift run SticklerChecks sync-fixtures`: writes each note fixture's documents, and each merge
    /// scenario's inputs (in the Mac's form) and `merged.json`. Review the diff.
    static func regenerate() throws {
        for url in FormatConformanceTests.fixtures {
            let (shared, personal) = try documents(load(url))
            try shared.save().write(to: directory.appendingPathComponent("\(name(url)).mac.shared.automerge"))
            try personal.save().write(to: directory.appendingPathComponent("\(name(url)).mac.personal.automerge"))
            print("▸ \(name(url))")
        }
        for dir in merges {
            for side in ["base", "a", "b"] {
                let url = dir.appendingPathComponent("\(side).json")
                try bytes(load(url)).write(to: url)
            }
            try bytes(merged(dir)).write(to: dir.appendingPathComponent("merged.json"))
            print("▸ merges/\(dir.lastPathComponent)")
        }
    }
}

@MainActor
let syncMappingChecks: [(String, () throws -> Void)] = [
    ("SyncMappingTests.everyFixtureRoundTrips", { try SyncMappingTests.everyFixtureRoundTrips() }),
    ("SyncMappingTests.committedDocumentsReadAsTheirNotes", { try SyncMappingTests.committedDocumentsReadAsTheirNotes() }),
    ("SyncMappingTests.mergesMergeAsRecorded", { try SyncMappingTests.mergesMergeAsRecorded() }),
    ("SyncMappingTests.objectsKeepTheirKeysThroughEdits", { try SyncMappingTests.objectsKeepTheirKeysThroughEdits() }),
    ("SyncMappingTests.deviceKeysStayOnTheDevice", { try SyncMappingTests.deviceKeysStayOnTheDevice() }),
    ("SyncMappingTests.onlyTheOwnersTrashIsShared", { try SyncMappingTests.onlyTheOwnersTrashIsShared() }),
    ("SyncMappingTests.offsetsConvertInEveryEncoding", { try SyncMappingTests.offsetsConvertInEveryEncoding() }),
    ("SyncMappingTests.savesAreOneChangeBySomeone", { try SyncMappingTests.savesAreOneChangeBySomeone() }),
]
