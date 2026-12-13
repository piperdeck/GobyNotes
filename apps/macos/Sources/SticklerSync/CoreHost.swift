import Foundation
import SticklerCore
import SticklerRust

/// Told about notes changing underneath an open window, and asked for the synced settings.
@MainActor public protocol SyncSessionDelegate: AnyObject {
    /// Write any edits waiting in the note's window to the store now, before the note changes.
    func flushEdits(to id: UUID)
    /// The note changed on another device (or person's): show it.
    func noteDidArrive(_ note: Note)
    /// A note someone shared with this person, arriving for the first time with no personal values yet:
    /// gives it this person's own, as for a new note (spec, "What's shared and what's yours").
    func sharedNoteArrives(_ note: Note) -> Note
    /// This Mac's values of the synced settings (`format/Settings.md`), as one JSON object.
    func syncedSettings() -> String
    /// The account's synced settings: a key that's missing is back to its default.
    func applySyncedSettings(_ json: String)
}

/// The Mac's side of the core's sync (`core/src/engine.rs`, `SyncHost`): the store's notes as their files' JSON,
/// the images, and the core's storage as files under the notes folder (`Notes/sync/…`). The core calls it from its
/// own threads; everything touching the store happens on the main thread.
final class CoreHost: SyncHost, @unchecked Sendable {
    let store: NoteStore
    let images: URL
    weak var delegate: SyncSessionDelegate?
    let events: (SyncEvent) -> Void
    /// While the core itself saves a note into the store (main thread only), so it isn't sent back up.
    var applying = false

    init(store: NoteStore, images: URL, delegate: SyncSessionDelegate?, events: @escaping (SyncEvent) -> Void) {
        self.store = store
        self.images = images
        self.delegate = delegate
        self.events = events
    }

    private func main<T>(_ work: @MainActor () -> T) -> T {
        Thread.isMainThread ? MainActor.assumeIsolated(work) : DispatchQueue.main.sync { MainActor.assumeIsolated(work) }
    }

    private static func decode(_ json: String) -> Note? { try? NoteStore.decoder.decode(Note.self, from: Data(json.utf8)) }
    private static func encode(_ note: Note) -> String? { (try? NoteStore.encoder.encode(note)).map { String(decoding: $0, as: UTF8.self) } }

    // MARK: Notes

    func noteIds() -> [String] { main { store.notes.keys.map(\.uuidString) } }
    func note(id: String) -> String? { UUID(uuidString: id).flatMap { id in main { store.note(id) } }.flatMap(Self.encode) }

    func saveNote(json: String) {
        guard let note = Self.decode(json) else { return }
        main {
            guard note != store.note(note.id) else { return }
            applying = true
            store.save(note)
            applying = false
            delegate?.noteDidArrive(note)
        }
    }

    func deleteNote(id: String) {
        guard let id = UUID(uuidString: id) else { return }
        main {
            applying = true
            store.delete(id)
            applying = false
        }
    }

    func flushEdits(id: String) {
        guard let id = UUID(uuidString: id) else { return }
        main { delegate?.flushEdits(to: id) }
    }

    func sharedNoteArrives(json: String) -> String {
        guard let note = Self.decode(json) else { return json }
        return main { delegate?.sharedNoteArrives(note) }.flatMap(Self.encode) ?? json
    }

    // MARK: Images

    func imageNames() -> [String] { main { Array(Set(store.notes.values.flatMap(\.imageFiles))) } }

    /// An image's file, unless the name (which comes from notes others wrote) would reach outside the folder.
    private func image(_ name: String) -> URL? {
        name.isEmpty || name.hasPrefix(".") || name.contains("/") ? nil : images.appendingPathComponent(name)
    }

    func readImage(name: String) -> Data? { image(name).flatMap { try? Data(contentsOf: $0) } }

    func writeImage(name: String, data: Data) {
        guard let file = image(name) else { return }
        try? FileManager.default.createDirectory(at: images, withIntermediateDirectories: true)
        try? data.write(to: file, options: .atomic)
    }

    // MARK: Storage

    private func file(_ key: String) -> URL { store.directory.appendingPathComponent(key) }

    func load(key: String) -> Data? { try? Data(contentsOf: file(key)) }

    func loadPrefix(prefix: String) -> [Stored] {
        let folder = file((prefix as NSString).deletingLastPathComponent)
        guard let found = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: [.isRegularFileKey],
                                                         options: .skipsHiddenFiles) else { return [] }
        let root = store.directory.resolvingSymlinksInPath().path + "/"
        return found.compactMap { item -> Stored? in
            guard let url = item as? URL, (try? url.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true,
                  let data = try? Data(contentsOf: url) else { return nil }
            let key = String(url.resolvingSymlinksInPath().path.dropFirst(root.count))
            return key.hasPrefix(prefix) ? Stored(key: key, data: data) : nil
        }
    }

    /// The core stores and removes from several threads at once: a folder emptied by one mustn't go while another puts
    /// a file in it (compacting a document writes its new snapshot as it removes the old pieces).
    private let storage = NSLock()

    func put(key: String, data: Data) {
        let url = file(key)
        storage.withLock {
            do {
                try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                try data.write(to: url, options: .atomic)
            } catch { NSLog("Stickler: couldn't save \(key): \(error)") }
        }
    }

    func remove(key: String) {
        storage.withLock {
            guard (try? FileManager.default.removeItem(at: file(key))) != nil else { return }
            // The folders a key's file was in go once they're empty, so signing out leaves none behind. (rmdir only
            // removes an empty folder.)
            let root = store.directory.standardizedFileURL.path
            var folder = file(key).deletingLastPathComponent().standardizedFileURL
            while folder.path.count > root.count, folder.path.hasPrefix(root), rmdir(folder.path) == 0 {
                folder = folder.deletingLastPathComponent()
            }
        }
    }

    // MARK: The session

    func event(event: SyncEvent) { events(event) }
    func settings() -> String { main { delegate?.syncedSettings() } ?? "{}" }
    func applySettings(json: String) { main { delegate?.applySyncedSettings(json) } }
}
