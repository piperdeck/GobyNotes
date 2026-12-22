import AppKit
import LinkPresentation
import GobyCore


/// The live, editable state of one chip. Fetching a page's details fills it in place.
final class LinkChip: NSObject {
    var url: String
    var title: String
    var icon: NSImage?
    /// The icon as it's saved, kept while the icon stays the same: encoding it is slow, and the
    /// note is saved (and its title worked out) often.
    private var savedIcon: (image: NSImage, data: Data?)?
    /// Keys of the saved object this version doesn't know, saved back with it.
    var extras = UnknownKeys()

    init(url: String, title: String = "", icon: NSImage? = nil) {
        self.url = url
        self.title = title
        self.icon = icon
    }

    convenience init(_ link: NoteLink) {
        self.init(url: link.url, title: link.title, icon: link.icon.flatMap(NSImage.init(data:)))
        // Saved back as it came, byte for byte, until the icon changes: encoding it again would change the note.
        if let icon, let data = link.icon { savedIcon = (icon, data) }
        extras = link.extras
    }

    func noteLink(at location: Int) -> NoteLink {
        var link = NoteLink(location: location, url: url, title: title, icon: iconData)
        link.extras = extras
        return link
    }

    private var iconData: Data? {
        guard let icon else { return nil }
        if let saved = savedIcon, saved.image === icon { return saved.data }
        let data = LinkChip.pngData(icon)
        savedIcon = (icon, data)
        return data
    }

    var displayTitle: String { Self.displayTitle(title: title, url: url) }

    /// Whether the chip links to a note, or a heading in one, rather than a web page.
    var isNoteLink: Bool { NoteLinkTarget(url) != nil }

    /// For a link to a note or heading with no title of its own, what it shows, in parts.
    var linkTitle: LinkTitle? {
        guard title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, let target = NoteLinkTarget(url) else { return nil }
        return NoteTextView.noteLinks?.linkTitle(for: target)
    }

    /// Whether the chip links to a note, or a heading, that isn't there any more.
    var isDeadLink: Bool {
        guard let target = NoteLinkTarget(url), let links = NoteTextView.noteLinks else { return false }
        return links.title(for: target) == nil
    }

    static func displayTitle(title: String, url: String) -> String {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty { return trimmed }
        // A link to a note or a heading with no title of its own shows what it links to, as
        // that is now.
        if let target = NoteLinkTarget(url) {
            if let found = NoteTextView.noteLinks?.title(for: target), !found.isEmpty { return found }
            return target.isHeading ? "Missing Heading" : "Missing Note"
        }
        if let host = URL(string: url)?.host, !host.isEmpty {
            return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
        }
        return url.isEmpty ? "New Link" : url
    }

    /// The chip as Markdown: `[title](url)`.
    var markdown: String { "[\(displayTitle)](\(url))" }

    // MARK: URLs

    /// The URL if `string` is nothing but one web address (surrounding whitespace allowed).
    static func webURL(in string: String) -> URL? {
        let trimmed = string.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !trimmed.contains(where: \.isWhitespace),
              let url = URL(string: trimmed), let scheme = url.scheme?.lowercased(),
              scheme == "http" || scheme == "https", let host = url.host, !host.isEmpty else { return nil }
        return url
    }

    /// What someone typed into the URL field, made into a web address: "example.com" gets https://.
    static func normalized(_ typed: String) -> String {
        let trimmed = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return "" }
        if trimmed.range(of: #"^[A-Za-z][A-Za-z0-9+.-]*:"#, options: .regularExpression) != nil { return trimmed }
        return "https://" + trimmed
    }

    /// `[title](https://…)` in plain text, or `[title](goby://note/…)`.
    static let markdownPattern = try! NSRegularExpression(pattern: #"\[([^\[\]\n]*)\]\(((?:https?|goby)://[^\s()]+)\)"#)

    // MARK: Icons

    static let iconPixels: CGFloat = 64

    /// The icon scaled down to at most 64 pixels square, as PNG.
    static func pngData(_ image: NSImage) -> Data? {
        let side = iconPixels
        let size = image.size
        guard size.width > 0, size.height > 0 else { return nil }
        let scale = min(1, side / max(size.width, size.height))
        let target = NSSize(width: max(1, (size.width * scale).rounded()), height: max(1, (size.height * scale).rounded()))
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(target.width), pixelsHigh: Int(target.height),
                                         bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                         colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { return nil }
        rep.size = target
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        NSGraphicsContext.current?.imageInterpolation = .high
        image.draw(in: NSRect(origin: .zero, size: target), from: .zero, operation: .copy, fraction: 1)
        NSGraphicsContext.restoreGraphicsState()
        return rep.representation(using: .png, properties: [:])
    }

    /// The icon as it's stored: at most 64 pixels square.
    static func thumbnail(_ image: NSImage) -> NSImage? { pngData(image).flatMap(NSImage.init(data:)) }

    /// Shown until (or instead of) the page's own icon.
    static let placeholderIcon: NSImage = symbol("globe", "Link")
    /// Shown for a link to a heading.
    /// Shown for a link to a note.
    static let noteIcon: NSImage = symbol("note.text", "Note")

    private static func symbol(_ name: String, _ description: String) -> NSImage {
        let image = NSImage(systemSymbolName: name, accessibilityDescription: description) ?? NSImage()
        image.isTemplate = true
        return image
    }

    /// The icon shown when the chip has none of its own.
    static let deadLinkIcon: NSImage = symbol("xmark.circle", "Missing")

    var placeholder: NSImage {
        NoteLinkTarget(url) == nil ? Self.placeholderIcon : Self.noteIcon
    }
}

// MARK: - Fetching titles and icons

/// Looks up a page's title and icon. Swappable so checks never touch the network.
enum LinkMetadata {
    struct Result {
        var title: String?
        var icon: NSImage?
    }

    nonisolated(unsafe) static var fetch: (URL, @escaping (Result) -> Void) -> Void = fetchWithLinkPresentation

    /// Providers in flight; each can fetch only once and must outlive its request.
    nonisolated(unsafe) private static var inFlight: [ObjectIdentifier: LPMetadataProvider] = [:]

    private static func fetchWithLinkPresentation(_ url: URL, _ completion: @escaping (Result) -> Void) {
        let provider = LPMetadataProvider()
        provider.timeout = 20
        let key = ObjectIdentifier(provider)
        inFlight[key] = provider
        provider.startFetchingMetadata(for: url) { metadata, _ in
            let finish: (Result) -> Void = { result in
                DispatchQueue.main.async {
                    inFlight[key] = nil
                    completion(result)
                }
            }
            guard let metadata else { return finish(Result()) }
            let title = metadata.title
            let iconProvider = metadata.iconProvider
            guard let iconProvider, iconProvider.canLoadObject(ofClass: NSImage.self) else {
                return finish(Result(title: title))
            }
            iconProvider.loadObject(ofClass: NSImage.self) { image, _ in
                finish(Result(title: title, icon: image as? NSImage))
            }
        }
    }
}

// MARK: - Attachment and drawing

/// The attachment behind each chip character. Its cell draws the chip.
final class LinkChipAttachment: NSTextAttachment, BlockAttachment {
    let chip: LinkChip
    var block: LinkChip { chip }

    init(_ chip: LinkChip) {
        self.chip = chip
        super.init(data: nil, ofType: nil)
        attachmentCell = LinkChipCell(chip: chip)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// A fresh attachment with a copy of this chip, so edits can be undone.
}

/// Draws a chip — a rounded button holding the icon and the title — sized to the text around it.
final class LinkChipCell: NSTextAttachmentCell {
    let chip: LinkChip
    /// Set while the pointer is over the chip.
    var isHovered = false

    init(chip: LinkChip) {
        self.chip = chip
        super.init(textCell: "")
    }

    required init(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    struct Metrics {
        var font: NSFont
        var padX: CGFloat
        var padY: CGFloat
        var iconSide: CGFloat
        var gap: CGFloat
    }

    static func metrics(for font: NSFont) -> Metrics {
        let size = font.pointSize
        return Metrics(font: font, padX: (size * 0.4).rounded(), padY: max(1, (size * 0.1).rounded()),
                       iconSide: (size * 1.0).rounded(), gap: (size * 0.3).rounded())
    }

    private static func font(at index: Int, in layoutManager: NSLayoutManager?) -> NSFont {
        guard let storage = layoutManager?.textStorage, index < storage.length,
              let font = storage.attribute(.font, at: index, effectiveRange: nil) as? NSFont else {
            return .systemFont(ofSize: NSFont.systemFontSize)
        }
        // A chip keeps its own look: bold or italic text around it doesn't change its title.
        return plainFaces.object(forKey: font) ?? {
            let manager = NSFontManager.shared
            let plain = manager.convert(manager.convert(font, toNotHaveTrait: .boldFontMask), toNotHaveTrait: .italicFontMask)
            plainFaces.setObject(plain, forKey: font)
            return plain
        }()
    }

    private static let plainFaces = NSCache<NSFont, NSFont>()

    private func titleAttributes(_ font: NSFont, dead: Bool = false) -> [NSAttributedString.Key: Any] {
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = .byTruncatingTail
        return [.font: font, .foregroundColor: dead ? NSColor.tertiaryLabelColor : NSColor.labelColor, .paragraphStyle: paragraph]
    }

    func frame(for font: NSFont, maxWidth: CGFloat) -> NSRect {
        let m = Self.metrics(for: font)
        let titleWidth = ceil((chip.displayTitle as NSString).size(withAttributes: [.font: font]).width)
        let natural = m.padX + m.iconSide + m.gap + titleWidth + m.padX
        let cap = max(m.padX * 2 + m.iconSide + m.gap + font.pointSize * 3, min(maxWidth, font.pointSize * 22))
        let height = ceil(font.ascender - font.descender) + m.padY * 2
        // Sits on the baseline like the text around it, dropping below by the descender.
        return NSRect(x: 0, y: (font.descender - m.padY).rounded(), width: min(natural, cap), height: height)
    }

    override func cellFrame(for textContainer: NSTextContainer, proposedLineFragment lineFrag: NSRect,
                            glyphPosition position: NSPoint, characterIndex charIndex: Int) -> NSRect {
        let font = Self.font(at: charIndex, in: textContainer.layoutManager)
        // Never wider than a line of its paragraph, so a long title truncates instead of overflowing.
        var available = lineFrag.width
        if let storage = textContainer.layoutManager?.textStorage, charIndex < storage.length,
           let paragraph = storage.attribute(.paragraphStyle, at: charIndex, effectiveRange: nil) as? NSParagraphStyle {
            available -= max(paragraph.headIndent, paragraph.firstLineHeadIndent)
            if paragraph.tailIndent < 0 { available += paragraph.tailIndent }
        }
        return frame(for: font, maxWidth: max(40, available - 2))
    }

    override func cellSize() -> NSSize { frame(for: .systemFont(ofSize: NSFont.systemFontSize), maxWidth: 300).size }

    override func cellBaselineOffset() -> NSPoint {
        NSPoint(x: 0, y: frame(for: .systemFont(ofSize: NSFont.systemFontSize), maxWidth: 300).minY)
    }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?) {
        draw(cellFrame, font: .systemFont(ofSize: NSFont.systemFontSize), in: controlView)
    }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?, characterIndex charIndex: Int,
                       layoutManager: NSLayoutManager) {
        draw(cellFrame, font: Self.font(at: charIndex, in: layoutManager), in: controlView)
    }

    override func wantsToTrackMouse() -> Bool { false }

    private func draw(_ rect: NSRect, font: NSFont, in view: NSView?) {
        let m = Self.metrics(for: font)
        // A link to a note or heading that's gone is greyed out, with an ✕ for its icon.
        let dead = chip.isDeadLink
        let box = rect.insetBy(dx: 0.5, dy: 0.5)
        let shape = NSBezierPath(roundedRect: box, xRadius: min(box.height / 2, font.pointSize * 0.45),
                                 yRadius: min(box.height / 2, font.pointSize * 0.45))
        NSColor.labelColor.withAlphaComponent(isHovered ? 0.13 : dead ? 0.03 : 0.07).setFill()
        shape.fill()
        NSColor.labelColor.withAlphaComponent(dead ? 0.1 : 0.16).setStroke()
        shape.lineWidth = 1
        shape.stroke()

        let iconRect = NSRect(x: rect.minX + m.padX, y: rect.midY - m.iconSide / 2, width: m.iconSide, height: m.iconSide)
        if let icon = chip.icon, !dead {
            NSGraphicsContext.saveGraphicsState()
            NSBezierPath(roundedRect: iconRect, xRadius: m.iconSide * 0.2, yRadius: m.iconSide * 0.2).addClip()
            icon.draw(in: iconRect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
            NSGraphicsContext.restoreGraphicsState()
        } else {
            let placeholder = dead ? LinkChip.deadLinkIcon : chip.placeholder
            let symbol = placeholder.withSymbolConfiguration(.init(pointSize: m.iconSide * 0.85, weight: .regular))
                ?? placeholder
            let tinted = NSImage(size: iconRect.size, flipped: false) { r in
                let s = symbol.size
                let fit = min(r.width / max(s.width, 1), r.height / max(s.height, 1))
                let drawn = NSRect(x: (r.width - s.width * fit) / 2, y: (r.height - s.height * fit) / 2,
                                   width: s.width * fit, height: s.height * fit)
                symbol.draw(in: drawn)
                (dead ? NSColor.tertiaryLabelColor : NSColor.secondaryLabelColor).set()
                r.fill(using: .sourceAtop)
                return true
            }
            tinted.draw(in: iconRect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        }

        let titleX = iconRect.maxX + m.gap
        let titleWidth = max(0, rect.maxX - m.padX - titleX)
        let lineHeight = ceil(font.ascender - font.descender)
        let titleRect = NSRect(x: titleX, y: rect.minY + (rect.height - lineHeight) / 2, width: titleWidth, height: lineHeight)
        let attributes = titleAttributes(font, dead: dead)
        let title = NSMutableAttributedString(string: chip.displayTitle, attributes: attributes)
        // A heading's note comes first, with a faded # between them.
        if let notePart = chip.linkTitle?.notePart, chip.displayTitle.hasPrefix(notePart + HeadingLinks.separator) {
            title.addAttribute(.foregroundColor, value: NSColor.tertiaryLabelColor,
                               range: NSRange(location: (notePart as NSString).length, length: (HeadingLinks.separator as NSString).length))
        }
        title.draw(with: titleRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
    }
}

extension NoteLink {
    /// What a chip shows as its title: the title, else the URL's host, else the URL.
    public var displayTitle: String { LinkChip.displayTitle(title: title, url: url) }
}
