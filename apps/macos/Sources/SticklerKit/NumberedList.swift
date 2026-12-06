import AppKit
import SticklerCore

/// Works out every numbered item's number. Items count on from the item above them at the same
/// indentation; the items counting on from one another form a succession, which shares the
/// look of its first item. Nothing is seen past an `:end`.
enum NumberedLists {
    struct Item: Equatable {
        /// Where its paragraph starts.
        var location: Int
        var indent: Int
        var number: Int
        /// The location of the first item of its succession.
        var head: Int
        var format: NumlistFormat
        var label: String
        /// Whether there's a numbered item above it at the same indentation (short of an
        /// `:end`) that it could carry on from.
        var canResume: Bool
        /// Whether it carries on from an item above.
        var continues: Bool
        /// How far its text starts from its indentation: the same for a whole succession, so its text lines up even
        /// when some labels are wider than others. Worked out by the editor.
        var slot: CGFloat = 0
    }

    /// `items` are the numbered items' options by the start of their paragraph; `ends` the
    /// locations of `:end` widgets.
    static func evaluate(_ source: LineSource, items: [Int: NumlistOptions], ends: [Int],
                         defaultFormat: (Int) -> NumlistFormat = { Settings.shared.numlistFormat(forIndent: $0) }) -> [Int: Item] {
        guard !items.isEmpty else { return [:] }
        let s = source.lineText
        let endLines = Set(ends.filter { $0 >= 0 && $0 < s.length }
            .map { s.paragraphRange(for: NSRange(location: $0, length: 0)).location })
        var results: [Int: Item] = [:]
        // The item each indentation could carry on from directly, with nothing but deeper
        // lines since; and the last item seen at each indentation, for resuming.
        var open: [Int: Item] = [:]
        var last: [Int: Item] = [:]
        var paragraphs = Array(s.paragraphs())
        // An empty last line can be an item too.
        if s.length == 0 || LineParser.isNewline(s.character(at: s.length - 1)) { paragraphs.append(NSRange(location: s.length, length: 0)) }
        for para in paragraphs {
            if endLines.contains(para.location) {
                open.removeAll()
                last.removeAll()
                continue
            }
            let prefix = LineParser.parse(source, paragraphRange: para)
            let indent = prefix.indent
            guard prefix.marker == .numbered, let options = items[para.location] else {
                open = open.filter { $0.key < indent }
                continue
            }
            let previous: Item?
            switch options.start {
            case .auto: previous = open[indent]
            case .resume: previous = last[indent]
            case .restart: previous = nil
            }
            let number = (previous?.number ?? 0) + 1
            let head = previous?.head ?? para.location
            let format = previous?.format ?? options.format ?? defaultFormat(indent)
            let item = Item(location: para.location, indent: indent, number: number, head: head, format: format,
                            label: format.label(number), canResume: last[indent] != nil, continues: previous != nil)
            results[item.location] = item
            open = open.filter { $0.key < indent }
            open[indent] = item
            last[indent] = item
        }
        return results
    }

    /// The members of each succession, by its head, in order.
    static func successions(_ items: [Int: Item]) -> [Int: [Item]] {
        Dictionary(grouping: items.values.sorted { $0.location < $1.location }, by: \.head)
    }

    /// The numbered items in `s` with their options, by the start of their paragraph, and the `:end` widgets. Items
    /// are kept beside the text (`.stLineStyle`), or in formatVersion 1's form as `numlist` attachments (`blocks`).
    static func scan(_ s: NSAttributedString) -> (items: [Int: NumlistOptions], blocks: [Int: NumlistBlock], ends: [Int]) {
        var items: [Int: NumlistOptions] = [:]
        var blocks: [Int: NumlistBlock] = [:]
        var ends: [Int] = []
        let ns = s.string as NSString
        let all = NSRange(location: 0, length: s.length)
        s.enumerateAttribute(.attachment, in: all, options: []) { value, range, _ in
            if let block = (value as? NumlistAttachment)?.block {
                for i in 0..<range.length {
                    let start = ns.paragraphRange(for: NSRange(location: range.location + i, length: 0)).location
                    items[start] = block.options
                    blocks[start] = block
                }
            } else if let widget = value as? WidgetAttachment, widget.block.kind == .end {
                for i in 0..<range.length { ends.append(range.location + i) }
            }
        }
        s.enumerateAttribute(.stLineStyle, in: all, options: []) { value, run, _ in
            guard let style = (value as? LineStyleValue)?.style, style.style == "numbered" else { return }
            // A line's style is its first character's.
            for para in ns.paragraphs(in: run) where para.location >= run.location {
                items[para.location] = style.numlist ?? NumlistOptions()
            }
        }
        if s.lastParagraphStart == s.length, let style = s.trailingLineStyle?.style, style.style == "numbered" {
            items[s.length] = style.numlist ?? NumlistOptions()
        }
        return (items, blocks, ends)
    }

    /// Works out the numbers in `s` and keeps them in its items, for writing them out.
    static func stampNumbers(in s: NSAttributedString) {
        let (items, blocks, ends) = scan(s)
        guard !items.isEmpty else { return }
        let results = evaluate(s, items: items, ends: ends)
        for (location, block) in blocks {
            guard let item = results[location] else { continue }
            block.number = item.number
            block.label = item.label
            block.format = item.format
        }
    }
}

extension NSAttributedString.Key {
    /// Transient: on the first character of a numbered item copied out of the editor, its number there (an `Int`).
    static let stNumlistNumber = NSAttributedString.Key("app.stickler.numlistNumber")
}

extension LineStyleValue {
    /// A numbered item's style, with the options of `attachment`'s item if it's one.
    static func numbered(from attachment: Any?) -> LineStyleValue {
        guard let block = (attachment as? NumlistAttachment)?.block else { return .numbered(nil) }
        return .numbered(block.options, extras: block.extras)
    }

    /// A numbered item's options as an item, for writing it out as a `numlist` widget.
    var numlistBlock: NumlistBlock {
        let block = NumlistBlock(options: style.numlist ?? NumlistOptions())
        block.extras = style.extras
        return block
    }
}

// MARK: - The item in the editor

/// The live state of one numbered item. Its number and look are worked out after every edit.
final class NumlistBlock: NSObject {
    var options: NumlistOptions
    /// Worked out: its number, its label and its succession's look.
    var number = 0
    var label = ""
    var format = NumlistFormat()
    /// How far its item's text starts from the marker: the same for a whole succession, so
    /// its text lines up even when some labels are wider than others.
    var slotWidth: CGFloat = 0
    /// Keys of the saved object this version doesn't know, saved back with it.
    var extras = UnknownKeys()

    init(options: NumlistOptions = NumlistOptions()) {
        self.options = options
        self.format = options.format ?? NumlistFormat()
    }

    convenience init(_ widget: NoteWidget) {
        self.init(options: widget.numlist ?? NumlistOptions())
        extras = widget.extras
    }

    func duplicate() -> NumlistBlock {
        let copy = NumlistBlock(options: options)
        copy.extras = extras
        copy.number = number
        copy.label = label
        copy.format = format
        copy.slotWidth = slotWidth
        return copy
    }

    func noteWidget(at location: Int) -> NoteWidget {
        var widget = NoteWidget(location: location, kind: .numlist, numlist: options == NumlistOptions() ? nil : options)
        widget.extras = extras
        return widget
    }
}

/// The attachment behind a numbered item's marker. Its cell draws the label.
final class NumlistAttachment: NSTextAttachment, BlockAttachment {
    let block: NumlistBlock

    init(_ block: NumlistBlock) {
        self.block = block
        super.init(data: nil, ofType: nil)
        attachmentCell = NumlistCell(block: block)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// A whole numbered marker: the item and the space after it.
    static func marker(for block: NumlistBlock, attributes: [NSAttributedString.Key: Any] = [:]) -> NSMutableAttributedString {
        var attrs = attributes
        attrs[.attachment] = nil
        let s = NSMutableAttributedString(string: Marker.numbered.text, attributes: attrs)
        s.addAttribute(.attachment, value: NumlistAttachment(block), range: NSRange(location: 0, length: 1))
        return s
    }
}

/// Draws a numbered item's label, right-aligned in the space before the item's text, so the
/// labels of a list line up on their punctuation.
final class NumlistCell: NSTextAttachmentCell {
    let block: NumlistBlock

    init(block: NumlistBlock) {
        self.block = block
        super.init(textCell: "")
    }

    required init(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    struct Metrics {
        var font: NSFont
        var labelFont: NSFont
        /// The height of the background or outline, the same as a checkbox's.
        var boxHeight: CGFloat
        var padX: CGFloat
        /// Between the label and the item's text.
        var gap: CGFloat
        var markerWidth: CGFloat
    }

    static func metrics(font: NSFont, style: NoteStyle?, format: NumlistFormat) -> Metrics {
        let size = font.pointSize
        let boxed = format.background || format.punctuation.isOutlined
        let labelFont = boxed ? NSFont(descriptor: font.fontDescriptor, size: (size * 0.82).rounded()) ?? font : font
        let boxHeight = style?.checkboxDiameter ?? (font.capHeight * 1.45).rounded()
        return Metrics(font: font, labelFont: Self.tabularDigits(labelFont), boxHeight: boxHeight,
                       padX: boxed ? max(2, (size * 0.22).rounded()) : 0,
                       gap: (size * 0.3).rounded(), markerWidth: style?.markerWidth ?? (boxHeight + size * 0.5).rounded())
    }

    private static func tabularDigits(_ font: NSFont) -> NSFont {
        let descriptor = font.fontDescriptor.addingAttributes([.featureSettings: [[
            NSFontDescriptor.FeatureKey.typeIdentifier: kNumberSpacingType,
            NSFontDescriptor.FeatureKey.selectorIdentifier: kMonospacedNumbersSelector,
        ]]])
        return NSFont(descriptor: descriptor, size: font.pointSize) ?? font
    }

    static func attributes(_ m: Metrics) -> [NSAttributedString.Key: Any] {
        [.font: m.labelFont, .foregroundColor: Theme.text]
    }

    /// The label's box: the text, plus padding when it has a background or outline (never
    /// narrower than tall, so short labels stay round).
    static func boxWidth(_ label: String, _ m: Metrics, format: NumlistFormat) -> CGFloat {
        let text = ceil((label as NSString).size(withAttributes: attributes(m)).width)
        guard m.padX > 0 else { return text }
        return max(m.boxHeight, text + m.padX * 2)
    }

    /// How far the item's text starts from the marker, for the widest label in its succession.
    static func slotWidth(widestBox: CGFloat, _ m: Metrics) -> CGFloat {
        max(m.markerWidth, ceil(widestBox + m.gap))
    }

    private func context(_ charIndex: Int, _ layoutManager: NSLayoutManager?) -> (NSFont, NoteStyle?) {
        (WidgetCell.font(at: charIndex, in: layoutManager), (layoutManager as? NoteLayoutManager)?.style)
    }

    private func width(font: NSFont, style: NoteStyle?) -> CGFloat {
        if block.slotWidth > 0 { return block.slotWidth }
        let m = Self.metrics(font: font, style: style, format: block.format)
        return Self.slotWidth(widestBox: Self.boxWidth(block.label.isEmpty ? "1." : block.label, m, format: block.format), m)
    }

    override func cellFrame(for textContainer: NSTextContainer, proposedLineFragment lineFrag: NSRect,
                            glyphPosition position: NSPoint, characterIndex charIndex: Int) -> NSRect {
        let (font, style) = context(charIndex, textContainer.layoutManager)
        return NSRect(x: 0, y: font.descender, width: width(font: font, style: style), height: ceil(font.ascender - font.descender))
    }

    override func cellSize() -> NSSize {
        let font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
        return NSSize(width: width(font: font, style: nil), height: ceil(font.ascender - font.descender))
    }

    override func cellBaselineOffset() -> NSPoint { NSPoint(x: 0, y: NSFont.systemFont(ofSize: NSFont.systemFontSize).descender) }

    override func wantsToTrackMouse() -> Bool { false }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?) {
        draw(cellFrame, font: .systemFont(ofSize: NSFont.systemFontSize), style: nil)
    }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?, characterIndex charIndex: Int,
                       layoutManager: NSLayoutManager) {
        let (font, style) = context(charIndex, layoutManager)
        draw(cellFrame, font: font, style: style)
    }

    /// Where the label's box is in a cell drawn at `cellFrame` (flipped coordinates).
    func boxRect(inCell cellFrame: NSRect, font: NSFont, style: NoteStyle?) -> NSRect {
        Self.boxRect(block.label.isEmpty ? "1." : block.label, format: block.format, inCell: cellFrame, font: font, style: style)
    }

    /// Where `label`'s box is in a cell (the room before an item's text) at `cellFrame` (flipped coordinates).
    static func boxRect(_ label: String, format: NumlistFormat, inCell cellFrame: NSRect, font: NSFont, style: NoteStyle?) -> NSRect {
        let m = metrics(font: font, style: style, format: format)
        let width = boxWidth(label, m, format: format)
        let baseline = cellFrame.maxY + font.descender
        let center = baseline - font.capHeight / 2
        let height = m.padX > 0 ? m.boxHeight : ceil(m.labelFont.ascender - m.labelFont.descender)
        let right = cellFrame.minX + max(width, cellFrame.width - m.gap)
        return NSRect(x: right - width, y: (center - height / 2).rounded(), width: width, height: height)
    }

    private func draw(_ cellFrame: NSRect, font: NSFont, style: NoteStyle?) {
        let label = block.label.isEmpty ? "1." : block.label
        let box = boxRect(inCell: cellFrame, font: font, style: style)
        Self.draw(label, format: block.format, in: box, baseline: cellFrame.maxY + font.descender,
                  metrics: Self.metrics(font: font, style: style, format: block.format))
    }

    /// The fill behind a label with a background.
    static func backgroundFill(_ format: NumlistFormat) -> NSColor {
        guard let color = format.backgroundColor else { return NSColor.labelColor.withAlphaComponent(0.09) }
        let base = WidgetColors.base(color)
        return NSColor(name: nil) { Theme.isDark($0) ? base.withAlphaComponent(0.38) : base.withAlphaComponent(0.24) }
    }

    /// Draws `label` in its box (flipped coordinates), on its background or in its outline.
    static func draw(_ label: String, format: NumlistFormat, in box: NSRect, baseline: CGFloat, metrics m: Metrics) {
        if m.padX > 0 {
            let radius = format.punctuation == .circle ? box.height / 2 : min(box.height / 2, (m.font.pointSize * 0.28).rounded())
            let shape = NSBezierPath(roundedRect: box, xRadius: radius, yRadius: radius)
            if format.background {
                backgroundFill(format).setFill()
                shape.fill()
            }
            if format.punctuation.isOutlined {
                let ring = NSBezierPath(roundedRect: box.insetBy(dx: 0.6, dy: 0.6), xRadius: radius - 0.6, yRadius: radius - 0.6)
                ring.lineWidth = 1.2
                NSColor.secondaryLabelColor.setStroke()
                ring.stroke()
            }
        }
        let text = NSAttributedString(string: label, attributes: attributes(m))
        let size = text.size()
        // Centered in a box on the label's own cap height; otherwise on the line's baseline.
        let y = m.padX > 0 ? box.midY - (m.labelFont.ascender - m.labelFont.capHeight / 2) : baseline - m.labelFont.ascender
        text.draw(at: NSPoint(x: box.midX - size.width / 2, y: y))
    }

    /// `labels` side by side, each drawn just as it is in a list, for menus.
    static func image(_ labels: [String], format: NumlistFormat, font: NSFont = .systemFont(ofSize: NSFont.systemFontSize)) -> NSImage {
        let m = metrics(font: font, style: nil, format: format)
        let widths = labels.map { boxWidth($0, m, format: format) }
        let spacing: CGFloat = m.padX > 0 ? 4 : 8
        let height = ceil(max(m.boxHeight, font.ascender - font.descender))
        let width = widths.reduce(0, +) + spacing * CGFloat(max(0, labels.count - 1))
        let image = NSImage(size: NSSize(width: ceil(width), height: height), flipped: true) { _ in
            var x: CGFloat = 0
            let center = (height / 2).rounded()
            let baseline = center + font.capHeight / 2
            for (label, w) in zip(labels, widths) {
                let boxHeight = m.padX > 0 ? m.boxHeight : ceil(m.labelFont.ascender - m.labelFont.descender)
                let box = NSRect(x: x, y: (center - boxHeight / 2).rounded(), width: w, height: boxHeight)
                draw(label, format: format, in: box, baseline: baseline, metrics: m)
                x += w + spacing
            }
            return true
        }
        image.accessibilityDescription = labels.joined(separator: ", ")
        return image
    }

    /// A round swatch of a background color, for menus.
    static func swatch(_ format: NumlistFormat, diameter: CGFloat = 12) -> NSImage {
        NSImage(size: NSSize(width: diameter, height: diameter), flipped: true) { rect in
            let fill = format.backgroundColor.map(WidgetColors.base) ?? NSColor.systemGray
            fill.setFill()
            NSBezierPath(ovalIn: rect.insetBy(dx: 0.5, dy: 0.5)).fill()
            return true
        }
    }
}
