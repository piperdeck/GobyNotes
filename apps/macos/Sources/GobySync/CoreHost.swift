import Foundation
import GobyCore
import GobyRust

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

/// The Mac's side of the core's sync (`core/src/engine.rs`, `SyncHost`): the images, and the core's state as files
/// under the notes folder (`Notes/sync/…`), through the library's storage. The notes themselves are the library's
/// (`NoteStore`). The core calls it from its own threads; everything touching the store happens on the main thread.
final class CoreHost: SyncHost, @unchecked Sendable {
    let store: NoteStore
    let images: URL
    weak var delegate: SyncSessionDelegate?
    let events: (SyncEvent) -> Void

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
        guard (try? data.write(to: file, options: .atomic)) != nil else { return }
        DispatchQueue.main.async { NotificationCenter.default.post(name: .noteImageDidArrive, object: name) }
    }

    // MARK: Storage, the library's

    func load(key: String) -> Data? { store.files.load(key: key) }
    func loadPrefix(prefix: String) -> [Stored] { store.files.loadPrefix(prefix: prefix) }
    func put(key: String, data: Data) { store.files.put(key: key, data: data) }
    func remove(key: String) { store.files.remove(key: key) }

    // MARK: The session

    func event(event: SyncEvent) { events(event) }
    func settings() -> String { main { delegate?.syncedSettings() } ?? "{}" }
    func applySettings(json: String) { main { delegate?.applySyncedSettings(json) } }
}
