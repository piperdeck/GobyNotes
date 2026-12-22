import Foundation
import GobyRust

extension Notification.Name {
    /// Posted after a note is saved or deleted. `userInfo["id"]` holds the note's UUID, and `userInfo["fromCore"]` is
    /// true when the change came from elsewhere (through sync) rather than a save here.
    public static let noteStoreDidChange = Notification.Name("GobyNoteStoreDidChange")
    /// Posted when notes' links to another note show something new (its title, a heading, or it was trashed, put back
    /// or deleted). `userInfo["ids"]` holds the UUIDs of the notes to redraw.
    public static let noteLinksDidChange = Notification.Name("GobyNoteLinksDidChange")
    /// Posted on the main queue when sync has written an image file, which notes may already show as missing. The
    /// object is its file name.
    public static let noteImageDidArrive = Notification.Name("GobyNoteImageDidArrive")
}

/// The notes, kept by the Rust core's library (`core/src/library.rs`): each note is its Automerge documents under
/// `Notes/docs/<UUID>/`. A library of note files from before (`Notes/<UUID>.json`) is migrated at the first `load`,
/// and the files moved to `Notes/json-backup/`. `notes` is the library's notes as the Mac's `Note`s, kept in step.
public final class NoteStore {
    public static let shared = NoteStore(directory: NoteStore.defaultDirectory)

    public static var defaultDirectory: URL {
        // GOBY_NOTES_DIR points the app at a scratch folder, for development.
        if let override = ProcessInfo.processInfo.environment["GOBY_NOTES_DIR"], !override.isEmpty {
            return URL(fileURLWithPath: override, isDirectory: true)
        }
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return base.appendingPathComponent("Goby", isDirectory: true)
            .appendingPathComponent("Notes", isDirectory: true)
    }

    public let directory: URL
    public private(set) var notes: [UUID: Note] = [:]
    /// True when the notes folder didn't exist before this launch.
    public private(set) var isFirstLaunch = false
    /// True when some note couldn't be read on the last load.
    public private(set) var hadUnreadableNotes = false
    /// The core's library, and the storage it keeps the notes in.
    public let files: LibraryFiles
    public let library: NoteLibrary
    /// A note changed elsewhere and came in through sync (on the main thread): show it.
    public var arrived: ((Note) -> Void)?

    /// How every note file is written; the shared format fixtures check these bytes.
    public static let encoder: JSONEncoder = {
        let e = JSONEncoder()
        e.outputFormatting = [.prettyPrinted, .sortedKeys]
        e.dateEncodingStrategy = .iso8601
        return e
    }()

    public static let decoder: JSONDecoder = {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .iso8601
        return d
    }()

    private static let compact: JSONEncoder = {
        let e = JSONEncoder()
        e.dateEncodingStrategy = .iso8601
        return e
    }()

    /// A note file, of any format version, read by the Rust core as formatVersion 2's note (format/NoteFormat.md), or
    /// nil when it isn't one. The same reader as every other app's.
    public static func note(fromFile data: Data) -> Note? {
        guard let json = readNoteFile(file: String(decoding: data, as: UTF8.self)) else { return nil }
        return try? decoder.decode(Note.self, from: Data(json.utf8))
    }

    /// A note as its file, written by the Rust core byte for byte as every app writes it.
    public static func file(for note: Note) throws -> Data {
        Data(try writeNoteFile(note: String(decoding: compact.encode(note), as: UTF8.self)).utf8)
    }

    public init(directory: URL) {
        self.directory = directory
        files = LibraryFiles(directory: directory)
        library = NoteLibrary(host: files)
        files.store = self
    }

    public func load() {
        let fm = FileManager.default
        if !fm.fileExists(atPath: directory.path) {
            isFirstLaunch = true
            try? fm.createDirectory(at: directory, withIntermediateDirectories: true)
        }
        let unreadable = library.load()
        for id in unreadable { NSLog("Goby: skipping unreadable note \(id)") }
        hadUnreadableNotes = !unreadable.isEmpty
        notes = [:]
        for id in library.ids() {
            if let note = Self.decoded(library.note(id: id)) { notes[note.id] = note }
        }
    }

    static func decoded(_ json: String?) -> Note? {
        json.flatMap { try? decoder.decode(Note.self, from: Data($0.utf8)) }
    }

    /// Notes with a window of their own, oldest change first.
    public var openNotes: [Note] {
        notes.values.filter { $0.state == .windowed }.sorted { $0.modifiedAt < $1.modifiedAt }
    }

    /// Active notes, with a window or without one, most recently changed first.
    public var activeNotes: [Note] {
        notes.values.filter(\.isActive).sorted { $0.modifiedAt > $1.modifiedAt }
    }

    public var trashedNotes: [Note] {
        notes.values.filter(\.isTrashed).sorted { ($0.trashedAt ?? .distantPast) > ($1.trashedAt ?? .distantPast) }
    }

    /// Notes in `state`; `.active` includes the windowed ones.
    public func notes(in state: Note.State) -> [Note] {
        switch state {
        case .windowed, .active: return activeNotes
        case .archived: return archivedNotes
        case .trashed: return trashedNotes
        }
    }

    /// Deletes the notes that have been in the trash for `Note.trashDays` days. Returns their ids.
    @discardableResult
    public func purgeTrash(now: Date = Date()) -> [UUID] {
        let expired = notes.values.filter { ($0.purgeDate ?? .distantFuture) <= now }.map(\.id)
        expired.forEach(delete)
        return expired
    }

    public var archivedNotes: [Note] {
        notes.values.filter(\.isArchived).sorted { ($0.archivedAt ?? .distantPast) > ($1.archivedAt ?? .distantPast) }
    }

    public func note(_ id: UUID) -> Note? { notes[id] }

    @discardableResult
    public func save(_ note: Note) -> Bool {
        if notes[note.id] == note { return true }
        // (The library may write it after edits it's still writing from an open window: it doesn't wait for them.)
        guard let json = try? Self.compact.encode(note), library.save(note: String(decoding: json, as: UTF8.self)) else {
            NSLog("Goby: failed to save note \(note.id)")
            return false
        }
        notes[note.id] = note
        NotificationCenter.default.post(name: .noteStoreDidChange, object: self, userInfo: ["id": note.id])
        return true
    }

    public func delete(_ id: UUID) {
        notes[id] = nil
        library.delete(id: id.uuidString)
        NotificationCenter.default.post(name: .noteStoreDidChange, object: self, userInfo: ["id": id])
    }

    /// Where a note's documents are kept: a folder (`Notes/docs/<UUID>`).
    public func fileURL(for id: UUID) -> URL {
        directory.appendingPathComponent("docs", isDirectory: true).appendingPathComponent(id.uuidString, isDirectory: true)
    }

    /// The library says a note changed elsewhere, or went (main thread).
    fileprivate func coreChanged(_ id: UUID, _ json: String?) {
        if let json {
            guard let note = Self.decoded(json), note != notes[id] else { return }
            notes[id] = note
            NotificationCenter.default.post(name: .noteStoreDidChange, object: self, userInfo: ["id": id, "fromCore": true])
            arrived?(note)
        } else {
            guard notes.removeValue(forKey: id) != nil else { return }
            NotificationCenter.default.post(name: .noteStoreDidChange, object: self, userInfo: ["id": id, "fromCore": true])
        }
    }
}

/// The Mac's side of the core's library (`LibraryHost`): its storage as files under the notes folder, the note files
/// from before step 7.5, and what the library tells the app. The core calls it from its own threads.
public final class LibraryFiles: LibraryHost, @unchecked Sendable {
    let root: URL
    weak var store: NoteStore?
    /// How a date stamp reads (GobyKit sets the app's format): its date (ISO 8601) and kind (`now` or `today`).
    public var stamp: (String, String) -> String = { date, _ in date }

    init(directory: URL) { root = directory }

    private func file(_ key: String) -> URL { root.appendingPathComponent(key) }

    public func load(key: String) -> Data? { try? Data(contentsOf: file(key)) }

    public func keys(prefix: String) -> [String] { found(prefix).map(\.key) }

    public func loadPrefix(prefix: String) -> [Stored] {
        found(prefix).compactMap { item in (try? Data(contentsOf: item.url)).map { Stored(key: item.key, data: $0) } }
    }

    /// The files whose keys start with `prefix`.
    private func found(_ prefix: String) -> [(key: String, url: URL)] {
        let folder = file((prefix as NSString).deletingLastPathComponent)
        guard let all = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: [.isRegularFileKey],
                                                       options: .skipsHiddenFiles) else { return [] }
        let base = root.resolvingSymlinksInPath().path + "/"
        return all.compactMap { item -> (String, URL)? in
            guard let url = item as? URL, (try? url.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true else { return nil }
            let key = String(url.resolvingSymlinksInPath().path.dropFirst(base.count))
            return key.hasPrefix(prefix) ? (key, url) : nil
        }
    }

    /// The core stores and removes from several threads at once: a folder emptied by one mustn't go while another puts
    /// a file in it (compacting a document writes its new snapshot as it removes the old pieces).
    private let lock = NSLock()

    public func put(key: String, data: Data) {
        let url = file(key)
        lock.withLock {
            do {
                try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                try data.write(to: url, options: .atomic)
            } catch { NSLog("Goby: couldn't save \(key): \(error)") }
        }
    }

    public func remove(key: String) {
        lock.withLock {
            guard (try? FileManager.default.removeItem(at: file(key))) != nil else { return }
            // The folders a key's file was in go once they're empty, so signing out or deleting leaves none behind.
            // (rmdir only removes an empty folder.)
            let top = root.standardizedFileURL.path
            var folder = file(key).deletingLastPathComponent().standardizedFileURL
            while folder.path.count > top.count, folder.path.hasPrefix(top), rmdir(folder.path) == 0 {
                folder = folder.deletingLastPathComponent()
            }
        }
    }

    public func stampText(date: String, kind: String) -> String { stamp(date, kind) }

    // The note files from before

    public func legacyIds() -> [String] {
        let files = (try? FileManager.default.contentsOfDirectory(at: root, includingPropertiesForKeys: nil)) ?? []
        return files.filter { $0.pathExtension == "json" && !$0.lastPathComponent.hasPrefix(".") }
            .map { $0.deletingPathExtension().lastPathComponent }
    }

    public func readLegacy(id: String) -> String? {
        (try? Data(contentsOf: root.appendingPathComponent("\(id).json"))).map { String(decoding: $0, as: UTF8.self) }
    }

    public func backupLegacy(id: String) {
        let backup = root.appendingPathComponent("json-backup", isDirectory: true)
        try? FileManager.default.createDirectory(at: backup, withIntermediateDirectories: true)
        let name = "\(id).json"
        try? FileManager.default.removeItem(at: backup.appendingPathComponent(name))
        try? FileManager.default.moveItem(at: root.appendingPathComponent(name), to: backup.appendingPathComponent(name))
    }

    // What the library tells the app

    public func changed(id: String, note: String?) {
        guard let uuid = UUID(uuidString: id) else { return }
        DispatchQueue.main.async { MainActor.assumeIsolated { self.store?.coreChanged(uuid, note) } }
    }

    public func linksChanged(ids: [String]) {
        let ids = ids.compactMap(UUID.init(uuidString:))
        DispatchQueue.main.async {
            NotificationCenter.default.post(name: .noteLinksDidChange, object: self.store, userInfo: ["ids": ids])
        }
    }
}
