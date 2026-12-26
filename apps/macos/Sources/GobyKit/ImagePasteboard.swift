import AppKit
import UniformTypeIdentifiers

// MARK: - Reading images from the pasteboard

enum ImagePasteboard {
    /// Image formats in the order they're preferred: vectors first, then GIF (which apps only
    /// offer when it's the original, and which may be animated), then lossless, then the rest.
    static let types: [UTType] = [.svg, .pdf, .gif, .png, .jpeg, .heic, .webP, .tiff, .bmp]

    struct Item {
        var data: Data
        var type: UTType
    }

    /// The images to paste from `pboard`, if what's on it is images rather than text: image
    /// files copied in the Finder, or image data with no text beside it (or only the image's
    /// own address, as browsers add).
    static func images(from pboard: NSPasteboard) -> [Item] {
        guard pboard.availableType(from: [NoteDocument.noteFragmentType]) == nil else { return [] }
        let urls = pboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        if !urls.isEmpty {
            // Files that aren't images are left to the usual paste (which gives their names).
            let items = urls.compactMap { url -> Item? in
                guard let type = UTType(filenameExtension: url.pathExtension), type.conforms(to: .image),
                      let data = try? Data(contentsOf: url) else { return nil }
                return Item(data: data, type: type)
            }
            return items.count == urls.count ? items : []
        }
        if let string = pboard.string(forType: .string),
           !string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, LinkChip.webURL(in: string) == nil {
            return []
        }
        for type in types {
            let pbType = NSPasteboard.PasteboardType(type.identifier)
            if let data = pboard.data(forType: pbType), NSImage(data: data) != nil { return [Item(data: data, type: type)] }
        }
        return []
    }

    static func hasImages(_ pboard: NSPasteboard) -> Bool { !images(from: pboard).isEmpty }

    // MARK: Dragging

    static let dragTypes: [NSPasteboard.PasteboardType] =
        [NoteDocument.noteFragmentType] + types.map { NSPasteboard.PasteboardType($0.identifier) } + [.fileURL] + NSFilePromiseReceiver.readableDraggedTypes.map {
            NSPasteboard.PasteboardType($0)
        }

    /// A quick check, made as a drag moves, that doesn't read any files.
    static func mayHoldImages(_ pboard: NSPasteboard) -> Bool {
        guard pboard.availableType(from: [NoteDocument.noteFragmentType]) == nil else { return false }
        let urls = pboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        if !urls.isEmpty {
            return urls.allSatisfy { UTType(filenameExtension: $0.pathExtension)?.conforms(to: .image) == true }
        }
        if !imagePromises(on: pboard).isEmpty { return true }
        if let string = pboard.string(forType: .string),
           !string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, LinkChip.webURL(in: string) == nil {
            return false
        }
        return pboard.availableType(from: types.map { NSPasteboard.PasteboardType($0.identifier) }) != nil
    }

    /// Promised files (from apps like Photos) that are all images.
    static func imagePromises(on pboard: NSPasteboard) -> [NSFilePromiseReceiver] {
        let receivers = pboard.readObjects(forClasses: [NSFilePromiseReceiver.self]) as? [NSFilePromiseReceiver] ?? []
        let images = receivers.filter { receiver in
            receiver.fileTypes.allSatisfy { UTType($0)?.conforms(to: .image) == true }
        }
        return images.count == receivers.count ? images : []
    }

    private static let promiseQueue: OperationQueue = {
        let queue = OperationQueue()
        queue.qualityOfService = .userInitiated
        return queue
    }()

    /// Has the promised files written to a temporary folder, then hands back their contents, in order.
    static func receive(_ receivers: [NSFilePromiseReceiver], completion: @escaping ([Item]) -> Void) {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("goby-drop-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let group = DispatchGroup()
        let lock = NSLock()
        var found: [(Int, Item)] = []
        for (i, receiver) in receivers.enumerated() {
            let count = max(1, receiver.fileTypes.count)
            for _ in 0..<count { group.enter() }
            receiver.receivePromisedFiles(atDestination: folder, options: [:], operationQueue: promiseQueue) { url, error in
                defer { group.leave() }
                guard error == nil, let type = UTType(filenameExtension: url.pathExtension), type.conforms(to: .image),
                      let data = try? Data(contentsOf: url) else { return }
                lock.lock()
                found.append((i, Item(data: data, type: type)))
                lock.unlock()
            }
        }
        group.notify(queue: .main) {
            try? FileManager.default.removeItem(at: folder)
            completion(found.sorted { $0.0 < $1.0 }.map(\.1))
        }
    }
}
