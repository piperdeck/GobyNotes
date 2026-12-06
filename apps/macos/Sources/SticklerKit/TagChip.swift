import AppKit
import SticklerCore

// MARK: - Attachment and drawing

/// A `#tag` in the editor: one character, so it's typed, selected and deleted whole and can't
/// be edited inside. Saved and copied, it's the text `#name` again.
final class TagAttachment: NSTextAttachment {
    /// The tag's name, without its `#`.
    let name: String

    init(name: String) {
        self.name = name
        super.init(data: nil, ofType: nil)
        attachmentCell = TagCell(name: name)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// The tag as text: `#name`.
    var text: String { "#" + name }

    /// One tag character carrying `attributes`, less bold and italic: tags can't be formatted.
    static func string(name: String, attributes: [NSAttributedString.Key: Any] = [:]) -> NSAttributedString {
        var attrs = NoteTextView.withoutDerivedKeys(attributes)
        attrs[.stBold] = nil
        attrs[.stItalic] = nil
        attrs[.attachment] = TagAttachment(name: name)
        return NSAttributedString(string: "\u{FFFC}", attributes: attrs)
    }
}

/// Draws a tag: its name, `#` included, in bold in a deep shade of the note's color, on a
/// rounded fill in the accent color. The `#` is fainter than the name. The fill spans no more
/// than the text around it does, from its ascender to its descender, with the name set a size
/// smaller inside it, so a tag never makes its line taller.
final class TagCell: NSTextAttachmentCell {
    let name: String

    init(name: String) {
        self.name = name
        super.init(textCell: "")
    }

    required init(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    struct Metrics {
        /// The face of the text around the tag, which sets the fill's height.
        var font: NSFont
        /// The tag's own, smaller face.
        var labelFont: NSFont
        /// Between the text and the edge of the fill.
        var padX: CGFloat
        /// Clear space outside the fill on each side, so a tag stands off from the margin and
        /// the text beside it, and the caret beside it is never on it.
        var margin: CGFloat
    }

    static func metrics(for font: NSFont) -> Metrics {
        let size = font.pointSize
        let label = NSFont(descriptor: font.fontDescriptor, size: (size * 0.82).rounded()) ?? font
        return Metrics(font: font, labelFont: label, padX: (size * 0.3).rounded(), margin: max(2, (size * 0.15).rounded()))
    }

    /// The bold, upright face of the text the tag sits in, whatever bold or italic is around it.
    static func font(at index: Int, in layoutManager: NSLayoutManager?) -> NSFont {
        let base: NSFont
        if let storage = layoutManager?.textStorage, index < storage.length,
           let font = storage.attribute(.font, at: index, effectiveRange: nil) as? NSFont {
            base = font
        } else {
            base = .systemFont(ofSize: NSFont.systemFontSize)
        }
        if let cached = faces.object(forKey: base) { return cached }
        let manager = NSFontManager.shared
        let face = manager.convert(manager.convert(base, toNotHaveTrait: .italicFontMask), toHaveTrait: .boldFontMask)
        faces.setObject(face, forKey: base)
        return face
    }

    private static let faces = NSCache<NSFont, NSFont>()

    var text: String { "#" + name }

    func frame(for font: NSFont) -> NSRect {
        let m = Self.metrics(for: font)
        let textWidth = ceil((text as NSString).size(withAttributes: [.font: m.labelFont]).width)
        // From the baseline, down no further than the descender and up no higher than the
        // ascender of the text around it, rounded inward.
        let bottom = font.descender.rounded(.up), top = font.ascender.rounded(.down)
        return NSRect(x: 0, y: bottom, width: m.margin * 2 + m.padX * 2 + textWidth, height: top - bottom)
    }

    override func cellFrame(for textContainer: NSTextContainer, proposedLineFragment lineFrag: NSRect,
                            glyphPosition position: NSPoint, characterIndex charIndex: Int) -> NSRect {
        frame(for: Self.font(at: charIndex, in: textContainer.layoutManager))
    }

    override func cellSize() -> NSSize { frame(for: .boldSystemFont(ofSize: NSFont.systemFontSize)).size }

    override func cellBaselineOffset() -> NSPoint {
        NSPoint(x: 0, y: frame(for: .boldSystemFont(ofSize: NSFont.systemFontSize)).minY)
    }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?) {
        draw(cellFrame, font: .boldSystemFont(ofSize: NSFont.systemFontSize), textColor: .labelColor)
    }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?, characterIndex charIndex: Int,
                       layoutManager: NSLayoutManager) {
        let palette = (layoutManager as? NoteLayoutManager)?.palette ?? NotePalette.of(.yellow)
        draw(cellFrame, font: Self.font(at: charIndex, in: layoutManager), textColor: palette.tagText)
    }

    override func wantsToTrackMouse() -> Bool { false }

    private func draw(_ rect: NSRect, font: NSFont, textColor: NSColor) {
        let m = Self.metrics(for: font)
        let fill = rect.insetBy(dx: m.margin, dy: 0)
        let radius = min(fill.height / 2, font.pointSize * 0.4)
        TagColors.fill(for: name).setFill()
        NSBezierPath(roundedRect: fill, xRadius: radius, yRadius: radius).fill()

        let label = NSMutableAttributedString(string: text, attributes: [.font: m.labelFont, .foregroundColor: textColor])
        label.addAttribute(.foregroundColor, value: textColor.withAlphaComponent(0.5), range: NSRange(location: 0, length: 1))
        let lineHeight = ceil(m.labelFont.ascender - m.labelFont.descender)
        let textRect = NSRect(x: fill.minX + m.padX, y: rect.minY + (rect.height - lineHeight) / 2,
                              width: fill.width - m.padX * 2 + 1, height: lineHeight)
        label.draw(with: textRect, options: [.usesLineFragmentOrigin])
    }
}

// MARK: - Text <-> tags

extension NoteDocument {
    /// Turns every `#tag` in `s` (outside code) into a tag object, except one ending at
    /// `keeping`, which is still being typed. Returns how many it made.
    @discardableResult
    static func makeTags(in s: NSMutableAttributedString, keeping: Int? = nil) -> Int {
        let ns = s.string as NSString
        let spans = TagParser.allSpans(ns).filter { NSMaxRange($0) != keeping }
        for span in spans.reversed() {
            let name = ns.substring(with: NSRange(location: span.location + 1, length: span.length - 1))
            s.replaceCharacters(in: span, with: TagAttachment.string(name: name, attributes: s.attributes(at: span.location, effectiveRange: nil)))
        }
        return spans.count
    }

    /// The tags in `s`, with their locations.
    static func tagAttachments(in s: NSAttributedString) -> [(location: Int, attachment: TagAttachment)] {
        s.attachments(TagAttachment.self)
    }

    /// `s` with each tag object written out as its text, `#name`, as it's saved and copied.
    static func expandingTags(_ s: NSAttributedString) -> NSAttributedString {
        let tags = tagAttachments(in: s)
        guard !tags.isEmpty else { return s }
        let out = NSMutableAttributedString(attributedString: s)
        // The editor's text keeps its empty last line's style.
        out.trailingLineStyle = s.trailingLineStyle
        for (location, tag) in tags.reversed() {
            var attrs = out.attributes(at: location, effectiveRange: nil)
            attrs[.attachment] = nil
            attrs[.stBold] = nil
            attrs[.stItalic] = nil
            out.replaceCharacters(in: NSRange(location: location, length: 1), with: NSAttributedString(string: tag.text, attributes: attrs))
        }
        return out
    }

    /// Where `location` in the saved text (tags written out) falls in `s`; inside a tag, at the tag.
    static func shownLocation(_ location: Int, in s: NSAttributedString) -> Int {
        var shift = 0
        for (at, tag) in tagAttachments(in: s) {
            let start = at + shift, length = (tag.text as NSString).length
            if location <= start { break }
            if location < start + length { return at }
            shift += length - 1
        }
        return location - shift
    }

    /// Where `location` in `s` falls once its tags are written out.
    static func expandedLocation(_ location: Int, in s: NSAttributedString) -> Int {
        tagAttachments(in: s).reduce(location) { result, tag in
            tag.0 < location ? result + (tag.1.text as NSString).length - 1 : result
        }
    }
}
