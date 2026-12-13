import Foundation
import SticklerRust

extension Notification.Name {
    /// Posted after a note is saved or deleted. `userInfo["id"]` holds the note's UUID.
    public static let noteStoreDidChange = Notification.Name("SticklerNoteStoreDidChange")
}

/// Persists each note as its own JSON file, written atomically.
public final class NoteStore {
    public static let shared = NoteStore(directory: NoteStore.defaultDirectory)

    public static var defaultDirectory: URL {
        // STICKLER_NOTES_DIR points the app at a scratch folder, for development.
        if let override = ProcessInfo.processInfo.environment["STICKLER_NOTES_DIR"], !override.isEmpty {
            return URL(fileURLWithPath: override, isDirectory: true)
        }
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return base.appendingPathComponent("Stickler", isDirectory: true)
            .appendingPathComponent("Notes", isDirectory: true)
    }

    public let directory: URL
    public private(set) var notes: [UUID: Note] = [:]
    /// True when the notes folder didn't exist before this launch.
    public private(set) var isFirstLaunch = false
    /// True when some note file couldn't be read on the last load.
    public private(set) var hadUnreadableNotes = false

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
    }

    public func load() {
        let fm = FileManager.default
        if !fm.fileExists(atPath: directory.path) {
            isFirstLaunch = true
            try? fm.createDirectory(at: directory, withIntermediateDirectories: true)
        }
        notes = [:]
        hadUnreadableNotes = false
        let files = (try? fm.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)) ?? []
        for url in files where url.pathExtension == "json" {
            guard let data = try? Data(contentsOf: url),
                  let note = Self.note(fromFile: data) else {
                NSLog("Stickler: skipping unreadable note at \(url.path)")
                hadUnreadableNotes = true
                continue
            }
            notes[note.id] = note
        }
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
        if notes[note.id] == note, FileManager.default.fileExists(atPath: url(for: note.id).path) {
            return true
        }
        notes[note.id] = note
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            let data = try Self.file(for: note)
            try data.write(to: url(for: note.id), options: .atomic)
        } catch {
            NSLog("Stickler: failed to save note \(note.id): \(error)")
            return false
        }
        NotificationCenter.default.post(name: .noteStoreDidChange, object: self, userInfo: ["id": note.id])
        return true
    }

    public func delete(_ id: UUID) {
        notes[id] = nil
        try? FileManager.default.removeItem(at: url(for: id))
        NotificationCenter.default.post(name: .noteStoreDidChange, object: self, userInfo: ["id": id])
    }

    /// The JSON file a note is kept in.
    public func fileURL(for id: UUID) -> URL { url(for: id) }

    private func url(for id: UUID) -> URL {
        directory.appendingPathComponent("\(id.uuidString).json")
    }
}
