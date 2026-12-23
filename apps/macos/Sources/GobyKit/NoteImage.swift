import AppKit
import CryptoKit
import UniformTypeIdentifiers
import GobyCore


// MARK: - Image files

/// The image files notes refer to: one file per distinct image, named by a hash of its bytes,
/// in the format it was pasted in.
public final class ImageStore {
    nonisolated(unsafe) public static var shared = ImageStore(directory: ImageStore.directory(besideNotesIn: NoteStore.defaultDirectory))

    public static func directory(besideNotesIn notes: URL) -> URL {
        notes.appendingPathComponent("Images", isDirectory: true)
    }

    public let directory: URL
    /// Images read lately, up to a limit of decoded pixels (an image a note shows is kept by
    /// its block anyway). Unlimited, it kept every image All Notes or a note ever drew.
    private let cache: NSCache<NSString, NSImage> = {
        let cache = NSCache<NSString, NSImage>()
        cache.totalCostLimit = 64 << 20  // bytes of decoded pixels
        return cache
    }()

    public init(directory: URL) {
        self.directory = directory
    }

    public func url(for file: String) -> URL { directory.appendingPathComponent(file) }

    /// Saves `data` (unless an identical image is already saved) and returns its file name.
    public func add(_ data: Data, type: UTType) -> String? {
        let hash = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
        let ext = type.preferredFilenameExtension ?? "img"
        let file = "\(hash.prefix(32)).\(ext)"
        let url = url(for: file)
        if !FileManager.default.fileExists(atPath: url.path) {
            do {
                try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
                try data.write(to: url, options: .atomic)
            } catch {
                NSLog("Goby: failed to save image: \(error)")
                return nil
            }
        }
        return file
    }

    public func data(for file: String) -> Data? { try? Data(contentsOf: url(for: file)) }

    /// Whether each image read lately is animated, and its frames if it is.
    private let animations = NSCache<NSString, AnimationEntry>()
    private final class AnimationEntry {
        let animation: ImageAnimation?
        init(_ animation: ImageAnimation?) { self.animation = animation }
    }

    /// The frames of an animated image (a GIF, say), or nil if it's a still.
    func animation(for file: String) -> ImageAnimation? {
        if let cached = animations.object(forKey: file as NSString) { return cached.animation }
        let animation = ImageAnimation(url: url(for: file))
        animations.setObject(AnimationEntry(animation), forKey: file as NSString)
        return animation
    }

    /// `file` is now there (sync wrote it): what was found out about it while it was missing is forgotten.
    func arrived(_ file: String) {
        animations.removeObject(forKey: file as NSString)
    }

    func image(for file: String) -> NSImage? {
        if let cached = cache.object(forKey: file as NSString) { return cached }
        // Mapped, the file's bytes (which the image keeps) are the file's pages, not the app's
        // memory. Image files are never changed in place: they're named by their contents.
        guard let data = try? Data(contentsOf: url(for: file), options: .alwaysMapped),
              let image = NSImage(data: data) else { return nil }
        cache.setObject(image, forKey: file as NSString, cost: Self.cost(of: image))
        return image
    }

    /// An image's size in points, and the most pixels along a side if it's a bitmap (nil for
    /// vectors). Kept for every image read, so laying notes and tables out never reads a file
    /// again once the image itself has left the cache.
    struct Info { let size: NSSize; let bitmapPixels: Int? }
    private var infos: [String: Info] = [:]

    /// The image's `Info`, or nil if its file can't be read.
    func info(for file: String) -> Info? {
        if let info = infos[file] { return info }
        guard let image = image(for: file) else { return nil }
        let reps = image.representations
        let info = Info(size: image.size, bitmapPixels: reps.allSatisfy { $0 is NSBitmapImageRep }
                            ? reps.map { max($0.pixelsWide, $0.pixelsHigh) }.max() : nil)
        infos[file] = info
        return info
    }

    /// Bytes of decoded pixels.
    private static func cost(of image: NSImage) -> Int {
        (image.representations.map { $0.pixelsWide * $0.pixelsHigh }.max() ?? 0) * 4
    }

    /// Copies of images decoded about as small as they're shown, so scrolling doesn't redraw
    /// them from their full size each time.
    private let scaledCache: NSCache<NSString, NSImage> = {
        let cache = NSCache<NSString, NSImage>()
        cache.totalCostLimit = 128 << 20  // bytes of decoded pixels
        return cache
    }()

    /// The image at `file` decoded at most `maxPixels` on its longer side. It keeps the whole
    /// image's size in points, so crops (in points) apply to it as they do to the image.
    func scaled(_ file: String, maxPixels: Int) -> NSImage? {
        let key = "\(file)|\(maxPixels)" as NSString
        if let cached = scaledCache.object(forKey: key) { return cached }
        guard let size = info(for: file)?.size else { return nil }
        return keep(Self.decode(url(for: file), maxPixels: maxPixels, size: size), file: file, key: key)
    }

    /// Like `scaled`, but without waiting: nil until the copy is made, in the background, and
    /// `ready` is called once it is. (Decoding a big image takes tens of milliseconds, too long
    /// to do while scrolling.)
    func scaled(_ file: String, maxPixels: Int, ready: @escaping () -> Void) -> NSImage? {
        let key = "\(file)|\(maxPixels)" as NSString
        if let cached = scaledCache.object(forKey: key) { return cached }
        if decoding[key] != nil {
            decoding[key]?.append(ready)
            return nil
        }
        guard let size = info(for: file)?.size else { return nil }
        decoding[key] = [ready]
        let url = url(for: file)
        DispatchQueue.global(qos: .userInitiated).async {
            let decoded = Self.decode(url, maxPixels: maxPixels, size: size)
            DispatchQueue.main.async {
                _ = self.keep(decoded, file: file, key: key)
                for ready in self.decoding.removeValue(forKey: key) ?? [] { ready() }
            }
        }
        return nil
    }

    /// Copies being made in the background, with who's waiting for each.
    private var decoding: [NSString: [() -> Void]] = [:]

    /// Caches a copy, or the image itself when there's no copy (so it isn't tried again).
    private func keep(_ decoded: CGImage?, file: String, key: NSString) -> NSImage? {
        guard let decoded, let size = info(for: file)?.size else {
            let image = image(for: file)
            if let image { scaledCache.setObject(image, forKey: key, cost: Self.cost(of: image)) }
            return image
        }
        let scaled = NSImage(cgImage: decoded, size: size)
        scaledCache.setObject(scaled, forKey: key, cost: decoded.bytesPerRow * decoded.height)
        return scaled
    }

    private static func decode(_ url: URL, maxPixels: Int, size: NSSize) -> CGImage? {
        guard size.width > 0, size.height > 0, let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                                        kCGImageSourceCreateThumbnailWithTransform: true,
                                        kCGImageSourceShouldCacheImmediately: true,
                                        kCGImageSourceThumbnailMaxPixelSize: maxPixels]
        guard let cg = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary),
              // Turned differently from how AppKit reads it (EXIF orientation): use the image itself.
              abs(CGFloat(cg.width) / CGFloat(cg.height) - size.width / size.height) < 0.05 * size.width / size.height
        else { return nil }
        return cg
    }

    /// The file's type, from its extension.
    public func type(of file: String) -> UTType? {
        UTType(filenameExtension: (file as NSString).pathExtension)
    }

    /// Deletes the image files no note refers to.
    public func removeUnused(keeping used: Set<String>) {
        let files = (try? FileManager.default.contentsOfDirectory(atPath: directory.path)) ?? []
        for file in files where !used.contains(file) && !file.hasPrefix(".") {
            try? FileManager.default.removeItem(at: url(for: file))
            cache.removeObject(forKey: file as NSString)
            infos[file] = nil
            animations.removeObject(forKey: file as NSString)
        }
    }
}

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

// MARK: - Live image state

/// The live state of one image in the editor.
final class ImageBlock: NSObject {
    let file: String
    var maxWidth: CGFloat?
    var alignment: NoteImage.Alignment
    var background: NoteImage.Background?
    /// Keys of the saved object this version doesn't know, saved back with it.
    var extras = UnknownKeys()
    /// Keys of the saved crop this version doesn't know, saved back with it.
    var cropExtras = UnknownKeys()
    /// The part of the image shown, in the unit square from the top left (see `NoteImage.Crop`).
    /// Nil: all of it.
    var crop: NSRect?
    /// The image, from the store's cache. Blocks don't keep it: an NSImage holds its whole file
    /// (and its pixels once drawn full size), so open notes kept every image they showed.
    var image: NSImage? { size == nil ? nil : store.image(for: file) }
    /// The image's size in points, or nil when its file wasn't found.
    private(set) var size: NSSize?
    /// The most pixels along a side of a still bitmap; nil for vectors and animations.
    private var bitmapPixels: Int?
    /// The frames, for an animated image.
    private(set) var animation: ImageAnimation?
    /// The frame last drawn, so the note only redraws an animated image when its frame changes.
    var frameShown = 0
    /// Set while the image is being dragged somewhere else in the note.
    var isBeingMoved = false
    /// Set while it's being cropped, when the crop overlay draws it instead.
    var isBeingCropped = false
    /// While it's being cropped: the crop being dragged and the width it shows at (nil: it fills
    /// the width), so the note lays it out as it will be once the crop is done.
    var cropPreview: (crop: NSRect, width: CGFloat?)?
    private let store: ImageStore

    init(file: String, maxWidth: CGFloat? = nil, alignment: NoteImage.Alignment = .left,
         background: NoteImage.Background? = nil, crop: NSRect? = nil, store: ImageStore = .shared) {
        self.file = file
        self.maxWidth = maxWidth
        self.alignment = alignment
        self.background = background
        self.crop = crop.flatMap(Self.normalized)
        self.store = store
        super.init()
        load()
    }

    /// Reads what the block keeps of its image: again, once a missing file arrives.
    func load() {
        let info = store.info(for: file)
        size = info?.size
        animation = store.animation(for: file)
        bitmapPixels = animation == nil ? info?.bitmapPixels : nil
    }

    /// The image to draw now: an animated image's current frame.
    var currentImage: NSImage? {
        guard let animation else { return image }
        frameShown = animation.frameIndex(at: CACurrentMediaTime())
        return animation.frame(frameShown, size: size)
    }

    /// What to draw in `rect` (points, in the current context): for a still bitmap drawn on
    /// screen smaller than its own pixels, a copy decoded about that small; otherwise the image.
    /// Drawn in `view` in a window on screen, it's nil (draw a placeholder) until the copy is
    /// ready, and the view is redrawn then; anywhere else (All Notes' previews), it waits for it.
    func drawable(in rect: NSRect, view: NSView? = nil) -> NSImage? {
        guard animation == nil, let size, rect.width > 0, let context = NSGraphicsContext.current, context.isDrawingToScreen,
              let pixels = bitmapPixels, pixels > 0
        else { return currentImage }
        let t = context.cgContext.userSpaceToDeviceSpaceTransform
        let deviceWidth = rect.width * max(hypot(t.a, t.b), hypot(t.c, t.d))
        // Pixels needed along the whole image's longer side, rounded up to a step so resizing
        // doesn't decode it again at every width.
        let shownWidth = size.width * (crop?.width ?? 1)
        let needed = deviceWidth / shownWidth * max(size.width, size.height)
        let step = 256
        let maxPixels = (Int(needed.rounded(.up)) + step - 1) / step * step
        guard maxPixels < pixels * 3 / 4 else { return image }
        guard let view, view.window?.isVisible == true else { return store.scaled(file, maxPixels: maxPixels) ?? image }
        return store.scaled(file, maxPixels: maxPixels) { [weak view] in
            guard let view else { return }
            view.setNeedsDisplay(view.visibleRect)
        }
    }

    convenience init(_ image: NoteImage) {
        self.init(file: image.file, maxWidth: image.maxWidth.map { CGFloat($0) }, alignment: image.alignment,
                  background: image.background, crop: image.crop?.rect)
        extras = image.extras
        cropExtras = image.crop?.extras ?? UnknownKeys()
    }

    func noteImage(at location: Int) -> NoteImage {
        var image = NoteImage(location: location, file: file, maxWidth: maxWidth.map { Double($0) }, alignment: alignment,
                              background: background, crop: crop.map(NoteImage.Crop.init))
        image.extras = extras
        image.crop?.extras = cropExtras
        return image
    }

    func duplicate() -> ImageBlock {
        let copy = ImageBlock(file: file, maxWidth: maxWidth, alignment: alignment, background: background, crop: crop)
        copy.extras = extras
        copy.cropExtras = cropExtras
        return copy
    }

    /// A crop kept inside the unit square, or nil when it shows (all but a hair of) the whole image.
    static func normalized(_ crop: NSRect) -> NSRect? { NoteImage.Crop.normalized(crop) }

    /// The whole image's own size in points; a stand-in for a missing file.
    var fullSize: NSSize {
        guard let size, size.width > 0, size.height > 0 else { return NSSize(width: 160, height: 90) }
        return size
    }

    /// The size in points of the part that's shown.
    var naturalSize: NSSize {
        let full = fullSize
        guard let crop else { return full }
        return NSSize(width: max(1, full.width * crop.width), height: max(1, full.height * crop.height))
    }

    /// The part of the image to draw, in the image's own (unflipped) coordinates; `.zero` for all of it.
    var sourceRect: NSRect { sourceRect(for: crop) }

    func sourceRect(for crop: NSRect?) -> NSRect {
        guard let crop, let size else { return .zero }
        return NSRect(x: crop.minX * size.width, y: (1 - crop.maxY) * size.height,
                      width: crop.width * size.width, height: crop.height * size.height)
    }

    /// The image as it's shown: cropped, when it is. Bitmaps keep their pixels exactly; vectors
    /// are drawn at twice their size.
    var shownImage: NSImage? {
        guard let image else { return nil }
        guard let crop else { return image }
        var result: NSImage?
        if image.representations.allSatisfy({ $0 is NSBitmapImageRep }),
           let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil) {
            let w = CGFloat(cg.width), h = CGFloat(cg.height)
            let pixels = NSRect(x: crop.minX * w, y: crop.minY * h, width: crop.width * w, height: crop.height * h).integral
                .intersection(NSRect(x: 0, y: 0, width: w, height: h))
            if !pixels.isEmpty, let cropped = cg.cropping(to: pixels) { result = NSImage(cgImage: cropped, size: naturalSize) }
        }
        if result == nil {
            let size = naturalSize
            let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int((size.width * 2).rounded()),
                                       pixelsHigh: Int((size.height * 2).rounded()), bitsPerSample: 8, samplesPerPixel: 4,
                                       hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
            if let rep {
                rep.size = size
                NSGraphicsContext.saveGraphicsState()
                NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
                image.draw(in: NSRect(origin: .zero, size: size), from: sourceRect, operation: .copy, fraction: 1)
                NSGraphicsContext.restoreGraphicsState()
                let out = NSImage(size: size)
                out.addRepresentation(rep)
                result = out
            }
        }
        // Not kept: a cropped CGImage holds on to the whole image's decoded pixels.
        return result
    }

    /// The cropped image as PNG, for copying and saving; nil when it isn't cropped.
    var croppedPNG: Data? {
        guard crop != nil, let shown = shownImage, let tiff = shown.tiffRepresentation,
              let rep = NSBitmapImageRep(data: tiff) else { return nil }
        return rep.representation(using: .png, properties: [:])
    }

    var aspect: CGFloat {
        guard let preview = cropPreview else { return naturalSize.height / naturalSize.width }
        let full = fullSize
        return (full.height * preview.crop.height) / max(0.0001, full.width * preview.crop.width)
    }

    // MARK: Geometry

    /// Room around the image for its shadow. (Text views clip drawing to their text container,
    /// so the shadow can't fall in the note's margin.)
    static let padX: CGFloat = 4
    static let padTop: CGFloat = 4
    static let padBottom: CGFloat = 8
    static let minWidth: CGFloat = 24

    /// Gives a new image its own width as its maximum, or with Reader Layout's `lineLength`,
    /// no more than the column's width.
    func setStartingWidth(lineLength: CGFloat?) {
        guard size != nil else { return }
        let natural = naturalSize.width.rounded()
        maxWidth = lineLength.map { min(natural, Self.contentWidth(inCellWidth: $0)) } ?? natural
    }

    /// The widest the image can be in a cell `cellWidth` wide.
    static func contentWidth(inCellWidth cellWidth: CGFloat) -> CGFloat { max(minWidth, cellWidth - 2 * padX) }

    func imageSize(cellWidth: CGFloat) -> NSSize {
        let room = Self.contentWidth(inCellWidth: cellWidth)
        let width = max(Self.minWidth, min((cropPreview.map(\.width) ?? maxWidth) ?? room, room)).rounded()
        return NSSize(width: width, height: (width * aspect).rounded())
    }

    /// Where the image is drawn inside its cell, in a flipped view.
    func imageRect(inCell cell: NSRect) -> NSRect {
        let size = imageSize(cellWidth: cell.width)
        let x: CGFloat
        switch alignment {
        case .left: x = cell.minX + Self.padX
        case .center: x = cell.midX - size.width / 2
        case .right: x = cell.maxX - Self.padX - size.width
        }
        return NSRect(x: x.rounded(), y: cell.minY + Self.padTop, width: size.width, height: size.height)
    }
}

// MARK: - Animated images

/// The frames of an animated image (GIF, animated PNG or WebP) and how long each shows.
/// Frames are decoded as they're first drawn. It loops forever, as browsers do.
final class ImageAnimation {
    private let source: CGImageSource
    /// When each frame ends, from the start of a loop.
    private let ends: [CFTimeInterval]
    /// Frames already decoded. A long animation's frames don't all stay: past the limit, the
    /// ones least used are decoded again when they next show.
    private let frames: NSCache<NSNumber, NSImage> = {
        let cache = NSCache<NSNumber, NSImage>()
        cache.totalCostLimit = 64 << 20  // bytes of decoded pixels
        return cache
    }()

    var frameCount: Int { ends.count }
    var duration: CFTimeInterval { ends.last ?? 0 }
    /// The shortest time any frame shows, which is how often the note checks for a new one.
    let shortestFrame: CFTimeInterval

    init?(url: URL) {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let count = CGImageSourceGetCount(source)
        guard count > 1 else { return nil }
        var ends: [CFTimeInterval] = []
        var total: CFTimeInterval = 0
        var shortest = CFTimeInterval.infinity
        for i in 0..<count {
            let delay = Self.delay(of: source, at: i)
            total += delay
            shortest = min(shortest, delay)
            ends.append(total)
        }
        self.source = source
        self.ends = ends
        shortestFrame = shortest
    }

    /// How long frame `i` shows. Like browsers, very short delays (often 0, meaning "as fast as
    /// possible") are taken as a tenth of a second.
    private static func delay(of source: CGImageSource, at i: Int) -> CFTimeInterval {
        let props = CGImageSourceCopyPropertiesAtIndex(source, i, nil) as? [CFString: Any] ?? [:]
        let keys: [(CFString, CFString, CFString)] = [
            (kCGImagePropertyGIFDictionary, kCGImagePropertyGIFUnclampedDelayTime, kCGImagePropertyGIFDelayTime),
            (kCGImagePropertyPNGDictionary, kCGImagePropertyAPNGUnclampedDelayTime, kCGImagePropertyAPNGDelayTime),
            (kCGImagePropertyWebPDictionary, kCGImagePropertyWebPUnclampedDelayTime, kCGImagePropertyWebPDelayTime),
        ]
        for (dict, unclamped, clamped) in keys {
            guard let d = props[dict] as? [CFString: Any] else { continue }
            let value = (d[unclamped] as? Double).flatMap { $0 > 0 ? $0 : nil } ?? (d[clamped] as? Double) ?? 0
            return value < 0.02 ? 0.1 : value
        }
        return 0.1
    }

    /// The frame showing at `time` (in seconds, from any fixed start).
    func frameIndex(at time: CFTimeInterval) -> Int {
        guard duration > 0 else { return 0 }
        let t = time.truncatingRemainder(dividingBy: duration)
        return ends.firstIndex { t < $0 } ?? (frameCount - 1)
    }

    func frame(_ i: Int, size: NSSize?) -> NSImage? {
        if let frame = frames.object(forKey: i as NSNumber) { return frame }
        guard let cg = CGImageSourceCreateImageAtIndex(source, i, nil) else { return nil }
        let frame = NSImage(cgImage: cg, size: size ?? NSSize(width: cg.width, height: cg.height))
        frames.setObject(frame, forKey: i as NSNumber, cost: cg.bytesPerRow * cg.height)
        return frame
    }
}

// MARK: - Attachment and drawing

/// The attachment behind each image character. Its cell draws the image as a block across
/// the whole line, so the image never shares a line with text.
final class ImageAttachment: NSTextAttachment, BlockAttachment {
    let block: ImageBlock

    init(_ block: ImageBlock) {
        self.block = block
        super.init(data: nil, ofType: nil)
        attachmentCell = ImageCell(block: block)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }
}

final class ImageCell: NSTextAttachmentCell {
    let block: ImageBlock

    init(block: ImageBlock) {
        self.block = block
        super.init(textCell: "")
    }

    required init(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    private func frame(cellWidth: CGFloat, descender: CGFloat) -> NSRect {
        let height = ImageBlock.padTop + block.imageSize(cellWidth: cellWidth).height + ImageBlock.padBottom
        return NSRect(x: 0, y: descender.rounded(), width: cellWidth, height: height)
    }

    override func cellFrame(for textContainer: NSTextContainer, proposedLineFragment lineFrag: NSRect,
                            glyphPosition position: NSPoint, characterIndex charIndex: Int) -> NSRect {
        // As wide as a line of its paragraph, so nothing fits beside it.
        var available = lineFrag.width
        var descender: CGFloat = 0
        if let storage = textContainer.layoutManager?.textStorage, charIndex < storage.length {
            if let paragraph = storage.attribute(.paragraphStyle, at: charIndex, effectiveRange: nil) as? NSParagraphStyle {
                available -= max(paragraph.headIndent, paragraph.firstLineHeadIndent)
                if paragraph.tailIndent < 0 { available += paragraph.tailIndent }
            }
            if let font = storage.attribute(.font, at: charIndex, effectiveRange: nil) as? NSFont { descender = font.descender }
        }
        return frame(cellWidth: max(ImageBlock.minWidth + 2 * ImageBlock.padX, available), descender: descender)
    }

    override func cellSize() -> NSSize { frame(cellWidth: 300, descender: 0).size }
    override func cellBaselineOffset() -> NSPoint { .zero }
    override func wantsToTrackMouse() -> Bool { false }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?) {
        draw(cellFrame, selected: false)
    }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?, characterIndex charIndex: Int,
                       layoutManager: NSLayoutManager) {
        // The crop overlay shows it while it's being cropped.
        guard !block.isBeingCropped else { return }
        var selected = false
        if let view = controlView as? NSTextView, view.window?.firstResponder === view {
            // Outlined whenever it's selected, alone or with other images and text.
            selected = view.selectedRanges.contains { NSLocationInRange(charIndex, $0.rangeValue) }
        }
        draw(cellFrame, selected: selected, in: controlView)
    }

    static let shadow: NSShadow = {
        let shadow = NSShadow()
        shadow.shadowColor = NSColor.black.withAlphaComponent(0.28)
        shadow.shadowOffset = NSSize(width: 0, height: -1.5)
        shadow.shadowBlurRadius = 4
        return shadow
    }()

    private func draw(_ cellFrame: NSRect, selected: Bool, in view: NSView? = nil) {
        let rect = block.imageRect(inCell: cellFrame)
        // While it's being moved, everything here is faded together. (NSImage drawing ignores
        // the context's alpha, so it takes a transparency layer.)
        let context = NSGraphicsContext.current?.cgContext
        if block.isBeingMoved {
            context?.saveGState()
            context?.setAlpha(0.3)
            context?.beginTransparencyLayer(auxiliaryInfo: nil)
        }
        defer {
            if block.isBeingMoved {
                context?.endTransparencyLayer()
                context?.restoreGState()
            }
        }
        NSGraphicsContext.saveGraphicsState()
        Self.shadow.set()
        if let background = block.background {
            background.color.setFill()
            rect.fill()
            NSShadow().set()
        }
        if let image = block.drawable(in: rect, view: view) {
            image.draw(in: rect, from: block.sourceRect, operation: .sourceOver, fraction: 1, respectFlipped: true,
                       hints: [.interpolation: NSImageInterpolation.high.rawValue])
        } else {
            NSColor.labelColor.withAlphaComponent(0.06).setFill()
            rect.fill()
        }
        NSGraphicsContext.restoreGraphicsState()
        if block.size == nil {
            let text = "Image not found" as NSString
            let attrs: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: NSColor.secondaryLabelColor]
            let size = text.size(withAttributes: attrs)
            text.draw(at: NSPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2), withAttributes: attrs)
        }
        if selected {
            let outline = NSBezierPath(rect: rect.insetBy(dx: -1.5, dy: -1.5))
            outline.lineWidth = 2
            NSColor.controlAccentColor.setStroke()
            outline.stroke()
        }
    }
}

// MARK: - Resizing

/// Which edges of an image the pointer is on: -1 for the left or top, 1 for the right or
/// bottom, 0 for neither.
struct ImageEdge: Equatable {
    var horizontal: Int
    var vertical: Int

    static let tolerance: CGFloat = 5

    /// The edge of `rect` under `point` (both in a flipped view), if any.
    static func at(_ point: NSPoint, of rect: NSRect, tolerance t: CGFloat = tolerance) -> ImageEdge? {
        guard rect.insetBy(dx: -t, dy: -t).contains(point) else { return nil }
        let h = abs(point.x - rect.minX) <= t ? -1 : abs(point.x - rect.maxX) <= t ? 1 : 0
        let v = abs(point.y - rect.minY) <= t ? -1 : abs(point.y - rect.maxY) <= t ? 1 : 0
        return h == 0 && v == 0 ? nil : ImageEdge(horizontal: h, vertical: v)
    }

    /// The image's new width after dragging this edge by `delta`. A centered image grows on
    /// both sides, so its edges follow the pointer.
    func width(from start: NSSize, delta: NSPoint, alignment: NoteImage.Alignment) -> CGFloat {
        let factor: CGFloat = alignment == .center ? 2 : 1
        var candidates: [CGFloat] = []
        if horizontal != 0 { candidates.append(start.width + CGFloat(horizontal) * delta.x * factor) }
        if vertical != 0, start.height > 0 {
            candidates.append((start.height + CGFloat(vertical) * delta.y) * start.width / start.height)
        }
        return candidates.max() ?? start.width
    }

    var cursor: NSCursor {
        if #available(macOS 15.0, *) {
            let position: NSCursor.FrameResizePosition
            switch (horizontal, vertical) {
            case (-1, -1): position = .topLeft
            case (1, -1): position = .topRight
            case (-1, 1): position = .bottomLeft
            case (1, 1): position = .bottomRight
            case (-1, _): position = .left
            case (1, _): position = .right
            case (_, -1): position = .top
            default: position = .bottom
            }
            return .frameResize(position: position, directions: .all)
        }
        if vertical == 0 { return .resizeLeftRight }
        if horizontal == 0 { return .resizeUpDown }
        return .crosshair
    }
}

// MARK: - Maximum width picker

/// A small popover for typing an image's maximum width. Return or clicking away applies it;
/// Escape cancels.
final class ImageWidthPicker: NSViewController, NSTextFieldDelegate, NSPopoverDelegate {
    private let initial: Int
    private let range: ClosedRange<Int>
    private let label: String
    private let onFinish: (CGFloat?) -> Void
    private let field = NSTextField()
    private let stepper = NSStepper()
    private var cancelled = false
    private var finished = false
    weak var presentingPopover: NSPopover?

    init(width: CGFloat, range: ClosedRange<Int>, title: String = "Maximum width", onFinish: @escaping (CGFloat?) -> Void) {
        initial = Int(width.rounded())
        self.range = range
        self.label = title
        self.onFinish = onFinish
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func loadView() {
        let formatter = NumberFormatter()
        formatter.numberStyle = .none
        formatter.allowsFloats = false
        // No minimum or maximum: with them, typing over the number refused its first digit (as
        // too small), leaving the field empty. The value is kept within range when it's applied.
        field.formatter = formatter
        field.integerValue = initial
        field.alignment = .right
        field.delegate = self
        field.translatesAutoresizingMaskIntoConstraints = false
        field.widthAnchor.constraint(equalToConstant: 64).isActive = true

        stepper.minValue = Double(range.lowerBound)
        stepper.maxValue = Double(range.upperBound)
        stepper.increment = 10
        stepper.valueWraps = false
        stepper.integerValue = initial
        stepper.target = self
        stepper.action = #selector(stepped(_:))

        let caption = NSTextField(labelWithString: label)
        caption.textColor = .secondaryLabelColor
        let unit = NSTextField(labelWithString: "pt")
        unit.textColor = .secondaryLabelColor
        let row = NSStackView(views: [caption, field, stepper, unit])
        row.spacing = 6
        row.edgeInsets = NSEdgeInsets(top: 12, left: 14, bottom: 12, right: 14)
        view = row
        let size = row.fittingSize
        row.frame.size = size
        preferredContentSize = size
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        view.window?.makeFirstResponder(field)
    }

    @objc private func stepped(_ sender: NSStepper) { field.integerValue = sender.integerValue }

    func controlTextDidChange(_ obj: Notification) {
        if let value = Int(field.stringValue) { stepper.integerValue = value }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)): close(cancelling: false); return true
        case #selector(NSResponder.cancelOperation(_:)): close(cancelling: true); return true
        case #selector(NSResponder.moveUp(_:)): step(by: 10); return true
        case #selector(NSResponder.moveDown(_:)): step(by: -10); return true
        default: return false
        }
    }

    private func step(by delta: Int) {
        let value = min(max((Int(field.stringValue) ?? initial) + delta, range.lowerBound), range.upperBound)
        field.integerValue = value
        stepper.integerValue = value
        field.currentEditor()?.selectAll(nil)
    }

    override func cancelOperation(_ sender: Any?) { close(cancelling: true) }

    private func close(cancelling: Bool) {
        cancelled = cancelling
        if let popover = presentingPopover, popover.isShown { popover.performClose(nil) } else { finish() }
    }

    func popoverDidClose(_ notification: Notification) { finish() }

    private func finish() {
        guard !finished else { return }
        finished = true
        guard !cancelled, let value = Int(field.stringValue) else { return onFinish(nil) }
        onFinish(CGFloat(min(max(value, range.lowerBound), range.upperBound)))
    }

    @discardableResult
    static func show(width: CGFloat, range: ClosedRange<Int>, title: String = "Maximum width", relativeTo rect: NSRect, of view: NSView,
                     onFinish: @escaping (CGFloat?) -> Void) -> NSPopover {
        let picker = ImageWidthPicker(width: width, range: range, title: title, onFinish: onFinish)
        let popover = NSPopover()
        popover.behavior = .transient
        popover.contentViewController = picker
        popover.delegate = picker
        picker.presentingPopover = popover
        popover.show(relativeTo: rect, of: view, preferredEdge: .maxY)
        return popover
    }
}

// MARK: - Toast

/// A brief message that fades in at the bottom of a window, then fades away.
enum Toast {
    static func show(_ message: String, in window: NSWindow?) {
        guard let content = window?.contentView else { return }
        let label = NSTextField(labelWithString: message)
        label.font = .systemFont(ofSize: 12, weight: .medium)
        label.textColor = .labelColor
        let pill = NSVisualEffectView()
        pill.material = .hudWindow
        pill.blendingMode = .withinWindow
        pill.state = .active
        pill.wantsLayer = true
        pill.layer?.cornerRadius = 8
        pill.layer?.masksToBounds = true
        pill.translatesAutoresizingMaskIntoConstraints = false
        label.translatesAutoresizingMaskIntoConstraints = false
        pill.addSubview(label)
        content.addSubview(pill)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: pill.leadingAnchor, constant: 12),
            label.trailingAnchor.constraint(equalTo: pill.trailingAnchor, constant: -12),
            label.topAnchor.constraint(equalTo: pill.topAnchor, constant: 6),
            label.bottomAnchor.constraint(equalTo: pill.bottomAnchor, constant: -6),
            pill.centerXAnchor.constraint(equalTo: content.centerXAnchor),
            pill.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -14),
            pill.widthAnchor.constraint(lessThanOrEqualTo: content.widthAnchor, constant: -16),
        ])
        pill.alphaValue = 0
        NSAnimationContext.runAnimationGroup { $0.duration = 0.15; pill.animator().alphaValue = 1 }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.4) {
            NSAnimationContext.runAnimationGroup({ $0.duration = 0.4; pill.animator().alphaValue = 0 },
                                                 completionHandler: { pill.removeFromSuperview() })
        }
    }
}

extension NoteImage.Background {
        var color: NSColor {
            switch self {
            case .white: return .white
            case .light: return NSColor(white: 0.86, alpha: 1)
            case .gray: return NSColor(white: 0.55, alpha: 1)
            case .dark: return NSColor(white: 0.22, alpha: 1)
            case .black: return .black
            }
        }
}
