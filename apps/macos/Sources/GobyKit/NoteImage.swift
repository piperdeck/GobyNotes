import AppKit
import GobyCore
import CryptoKit
import UniformTypeIdentifiers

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
