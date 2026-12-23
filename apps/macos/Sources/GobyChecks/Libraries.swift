import Foundation
import GobyCore

/// The note stores the checks make, so a check's folder is removed only once their libraries have written what it
/// did: the core writes an open note's edits on a thread of its own, and a folder removed first made a write still on
/// its way fail ("couldn't save …").
private final class Libraries: @unchecked Sendable {
    static let shared = Libraries()
    private let lock = NSLock()
    private var stores: [(path: String, store: NoteStore)] = []

    func store(_ directory: URL) -> NoteStore {
        let store = NoteStore(directory: directory)
        lock.withLock { stores.append((directory.standardizedFileURL.path, store)) }
        return store
    }

    func remove(_ directory: URL) {
        let path = directory.standardizedFileURL.path
        let made = lock.withLock {
            let inside = stores.filter { $0.path == path || $0.path.hasPrefix(path + "/") }
            stores.removeAll { $0.path == path || $0.path.hasPrefix(path + "/") }
            return inside
        }
        // The library's `ids` waits for its writer first.
        for (_, store) in made { _ = store.library.ids() }
        try? FileManager.default.removeItem(at: directory)
    }
}

/// A note store for a check, in `directory`: remove the folder with `removeLibrary`.
func noteStore(_ directory: URL) -> NoteStore { Libraries.shared.store(directory) }

/// Removes a check's library folder once the stores made in it have written everything.
func removeLibrary(_ directory: URL) { Libraries.shared.remove(directory) }
