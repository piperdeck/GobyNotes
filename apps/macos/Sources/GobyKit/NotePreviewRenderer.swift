import AppKit
import GobyCore

/// Draws the top of a note as it looks in its window, for the grid, and makes thumbnails
/// of images for the list. Each note keeps one picture (for each of light and dark) until it
/// changes, up to a limit, past which the least used are drawn again when next shown.
final class NotePreviewRenderer {
    static let shared = NotePreviewRenderer()

    /// Notes are laid out this wide, then scaled down to the card.
    static let renderWidth: CGFloat = 300

    /// A note's picture, with the key of the note as it was drawn.
    private final class Preview {
        let key: String
        let image: NSImage
        init(key: String, image: NSImage) { self.key = key; self.image = image }
    }
    /// By note and appearance, so a note that changes replaces its old picture.
    private let previews: NSCache<NSString, Preview> = {
        let cache = NSCache<NSString, Preview>()
        cache.totalCostLimit = 64 << 20  // bytes of pixels: a screenful of cards, and more
        return cache
    }()
    private let thumbnails = NSCache<NSString, NSImage>()
    private lazy var window: NSWindow = {
        let window = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: Self.renderWidth, height: 400),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSView(frame: NSRect(x: 0, y: 0, width: Self.renderWidth, height: 400))
        return window
    }()
    private lazy var textView: NoteTextView = {
        let view = NoteTextView(frame: NSRect(x: 0, y: 0, width: Self.renderWidth, height: 400))
        view.isEditable = false
        view.isSelectable = false
        view.textContainerInset = NSSize(width: NoteWindowController.margin, height: NoteWindowController.margin - 3)
        window.contentView?.addSubview(view)
        return view
    }()

    private func key(_ note: Note, dark: Bool) -> String {
        "\(note.id)|\(TagColors.version)|\(note.modifiedAt.timeIntervalSinceReferenceDate)|\(note.color.rawValue)|\(note.font.rawValue)|\(note.fontSize)|\(note.text.hashValue)|\(dark)"
    }

    /// Drops a note's pictures, for a change its key doesn't show.
    func forget(_ note: UUID) {
        for dark in [true, false] { previews.removeObject(forKey: "\(note)|\(dark)" as NSString) }
    }

    func image(of note: Note, appearance: NSAppearance) -> NSImage? {
        let dark = Theme.isDark(appearance)
        let key = key(note, dark: dark)
        let slot = "\(note.id)|\(dark)" as NSString
        if let cached = previews.object(forKey: slot), cached.key == key { return cached.image }
        let height = (Self.renderWidth * NoteGridItem.cardSize.height / NoteGridItem.cardSize.width).rounded(.up)
        window.appearance = appearance
        let view = textView
        view.appearance = appearance
        view.noteID = note.id
        view.setFrameSize(NSSize(width: Self.renderWidth, height: height))
        view.setContent(NoteDocument.attributedString(note), style: NoteStyle(fontSize: CGFloat(note.fontSize), family: note.font))
        view.palette = NotePalette.of(note.color)
        view.setFrameSize(NSSize(width: Self.renderWidth, height: max(view.frame.height, height)))
        view.layoutSubtreeIfNeeded()
        let rect = NSRect(x: 0, y: 0, width: Self.renderWidth, height: height)
        guard let rep = view.bitmapImageRepForCachingDisplay(in: rect) else { return nil }
        var image: NSImage?
        appearance.performAsCurrentDrawingAppearance {
            view.cacheDisplay(in: rect, to: rep)
            let result = NSImage(size: rect.size)
            result.addRepresentation(rep)
            image = result
        }
        if let image { previews.setObject(Preview(key: key, image: image), forKey: slot, cost: rep.bytesPerRow * rep.pixelsHigh) }
        return image
    }

    func thumbnail(_ file: String, size: CGFloat) -> NSImage? {
        let key = "\(file)|\(size)" as NSString
        if let cached = thumbnails.object(forKey: key) { return cached }
        guard let full = ImageStore.shared.image(for: file), full.size.width > 0, full.size.height > 0 else { return nil }
        // A square from the middle of the image, at twice the size for Retina screens, drawn
        // once into pixels of its own so the whole image needn't be kept for it.
        let side = size * 2
        // Decoded only as big as the square needs: its shorter side fills the square.
        let long = max(full.size.width, full.size.height) / min(full.size.width, full.size.height)
        let image = ImageStore.shared.scaled(file, maxPixels: Int((side * long).rounded(.up))) ?? full
        let pixels = Int(side.rounded(.up))
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8,
                                         samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                                         bytesPerRow: 0, bitsPerPixel: 0) else { return nil }
        rep.size = NSSize(width: side, height: side)
        let scale = max(side / image.size.width, side / image.size.height)
        let drawn = NSSize(width: image.size.width * scale, height: image.size.height * scale)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        image.draw(in: NSRect(x: (side - drawn.width) / 2, y: (side - drawn.height) / 2, width: drawn.width, height: drawn.height))
        NSGraphicsContext.restoreGraphicsState()
        let thumb = NSImage(size: rep.size)
        thumb.addRepresentation(rep)
        thumbnails.setObject(thumb, forKey: key)
        return thumb
    }
}
