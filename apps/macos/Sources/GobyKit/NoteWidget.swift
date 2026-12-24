import AppKit
import GobyCore
import GobyRust


/// The colors a numbered list's background can be.
enum WidgetColors {
    static let hues: [(CGFloat, CGFloat, CGFloat)] = [
        (1.00, 0.58, 0.00),  // orange
        (0.10, 0.52, 1.00),  // blue
        (0.20, 0.74, 0.32),  // green
        (0.72, 0.36, 0.92),  // purple
        (1.00, 0.26, 0.42),  // pink
        (0.12, 0.70, 0.76),  // teal
    ]

    static var count: Int { hues.count }

    static func base(_ index: Int) -> NSColor {
        let (r, g, b) = hues[((index % count) + count) % count]
        return NSColor(srgbRed: r, green: g, blue: b, alpha: 1)
    }

    /// Behind the numbers a sum adds up, while the pointer is on the sum: the system's accent color.
    static let sumHighlight = NSColor(name: nil) {
        NSColor.controlAccentColor.withAlphaComponent(Theme.isDark($0) ? 0.42 : 0.30)
    }
}

/// The live state of one widget in the editor. What it shows is worked out after every edit.
final class WidgetBlock: NSObject {
    let kind: NoteWidget.Kind
    var direction: NoteWidget.Direction { didSet { savedJSON = nil } }
    /// What a `:count` counts.
    var count: NoteWidget.CountOptions { didSet { savedJSON = nil } }
    /// How a `:math` shows answers.
    var math: NoteWidget.MathOptions { didSet { savedJSON = nil } }
    /// How a `:paste` writes.
    var paste: NoteWidget.PasteOptions { didSet { savedJSON = nil } }
    /// What a `:sum` adds up.
    var sum: NoteWidget.SumOptions = .init() { didSet { savedJSON = nil } }
    /// Keys of the saved object this version doesn't know, saved back with it.
    var extras: UnknownKeys {
        get {
            if let given {
                self.given = nil
                known = (try? JSONDecoder().decode(NoteWidget.self, from: Data("{\"location\":0,\(given.dropFirst())".utf8)))?.extras ?? known
            }
            return known
        }
        set { (known, given, savedJSON) = (newValue, nil, nil); revision += 1 }
    }
    private var known = UnknownKeys()
    /// Goes up with each change to `extras`, for a checklist's view to see that there's one.
    private(set) var revision = 0
    /// A checklist's JSON from the core, read into `extras` only when they're asked for: it comes with every key typed.
    private var given: String?
    /// How tall a checklist's view is, which its cell makes room for.
    var height: CGFloat = 0
    /// `json`, kept until an option changes: it's asked for after every edit.
    private var savedJSON: String?
    /// What the chip shows, as the core worked it out with the rest of the note's widgets
    /// (`WidgetResults.displays`); nil until then, and for one that isn't worked out.
    var display: WidgetDisplay?
    /// What a `:toc` lists: the note's headings, worked out after every edit.
    var toc: [TOCEntry] = []
    /// Which of `toc` the `:toc` itself is under (the nearest heading above it), if any.
    var tocCurrent: Int?

    /// One line of a `:toc`.
    typealias TOCEntry = WidgetEngine.Heading

    init(kind: NoteWidget.Kind, direction: NoteWidget.Direction? = nil,
         count: NoteWidget.CountOptions = .words, math: NoteWidget.MathOptions = .init(),
         paste: NoteWidget.PasteOptions = .init()) {
        self.kind = kind
        self.direction = direction ?? kind.defaultDirection
        self.count = count
        self.math = math
        self.paste = paste
    }

    convenience init(_ widget: NoteWidget) {
        self.init(kind: widget.kind, direction: widget.direction, count: widget.count ?? .words,
                  math: widget.math ?? .init(), paste: widget.paste ?? .init())
        sum = widget.sum ?? .init()
        extras = widget.extras
    }

    /// The widget as its file has it, for the core, which reads where it is from beside it, not from this.
    var json: String {
        if let savedJSON { return savedJSON }
        let made = (try? JSONEncoder().encode(noteWidget(at: 0))).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
        savedJSON = made
        return made
    }

    /// A checklist's items, as a note of their own.
    var items: Note? { noteWidget(at: 0).items }

    /// Makes a checklist what the core says it is now.
    func take(checklist json: String) { (given, savedJSON) = (json, json); revision += 1 }

    /// What the chip shows, as the core says (no pixels or colours: those are the cell's): from
    /// the note's widgets worked out, or from its options alone for one that isn't (a `:paste` in
    /// a table cell) or isn't yet (a copy with options just changed, until the next refresh).
    var shown: WidgetDisplay { display ?? widgetDisplay(widget: WidgetInput(location: 0, json: json)) }

    func noteWidget(at location: Int) -> NoteWidget {
        var widget = NoteWidget(location: location, kind: kind, direction: direction,
                   count: kind == .count && count != .words ? count : nil,
                   math: kind == .math && math != .init() ? math : nil,
                   paste: kind == .paste && paste != .init() ? paste : nil,
                   sum: kind == .sum && sum != .init() ? sum : nil)
        widget.extras = extras
        return widget
    }

    /// What its chip says it is: for a kind this version doesn't know, the name it was saved with.
    var name: String { NoteWidget.name(of: kind, extras: extras) }

    func duplicate() -> WidgetBlock {
        let copy = WidgetBlock(kind: kind, direction: direction, count: count, math: math, paste: paste)
        copy.sum = sum
        copy.toc = toc
        copy.tocCurrent = tocCurrent
        copy.extras = extras
        return copy
    }
}

// MARK: - Attachment and drawing

/// The attachment behind each widget character. Its cell draws the widget.
final class WidgetAttachment: NSTextAttachment, BlockAttachment {
    let block: WidgetBlock

    init(_ block: WidgetBlock) {
        self.block = block
        super.init(data: nil, ofType: nil)
        attachmentCell = WidgetCell(block: block)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }
}

/// Draws a widget: a chip holding its label, what it has worked out, and an arrow showing
/// which way it looks. An `:end` is a dashed rule across the line instead, and an `:hr` a
/// plain one with room above and below.
final class WidgetCell: NSTextAttachmentCell {
    let block: WidgetBlock
    private var tocSizeCache: (key: TOCSizeKey, size: NSSize)?

    init(block: WidgetBlock) {
        self.block = block
        super.init(textCell: "")
    }

    required init(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    struct Metrics {
        var font: NSFont
        var padX: CGFloat
        var padY: CGFloat
        var gap: CGFloat
        var arrowSide: CGFloat
    }

    static func metrics(for font: NSFont) -> Metrics {
        let size = font.pointSize
        return Metrics(font: font, padX: (size * 0.5).rounded(), padY: max(1, (size * 0.12).rounded()),
                       gap: (size * 0.35).rounded(), arrowSide: (size * 0.85).rounded())
    }

    static func font(at index: Int, in layoutManager: NSLayoutManager?) -> NSFont {
        guard let storage = layoutManager?.textStorage, index < storage.length,
              let font = storage.attribute(.font, at: index, effectiveRange: nil) as? NSFont else {
            return .systemFont(ofSize: NSFont.systemFontSize)
        }
        return font
    }

    /// The chip's label and value, as drawn.
    func label(_ font: NSFont) -> NSAttributedString {
        let dim: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: NSColor.secondaryLabelColor]
        let strong: [NSAttributedString.Key: Any] = [
            .font: NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask), .foregroundColor: NSColor.labelColor,
        ]
        let s = NSMutableAttributedString()
        // What it is and what it shows are the core's (its display model); the words around them are the Mac's.
        let shown = block.shown
        let value = shown.value.isEmpty ? "0" : shown.value
        #if DEBUG
        // The core's display says what the typed options say (rust-core step 6).
        switch block.kind {
        case .count: assert(shown.detail == block.count.unit, "count: \(shown.detail) / \(block.count.unit)")
        case .paste: assert(shown.detail == (block.paste.backAndForth != nil ? "back and forth" : block.paste.overwrite ? "overwrite" : "insert"),
                            "paste: \(shown.detail)")
        case .unknown: assert(shown.kind == block.name, "unknown: \(shown.kind) / \(block.name)")
        default: break
        }
        assert(shown.direction == nil || shown.direction == block.direction.rawValue, "direction: \(shown.direction ?? "") / \(block.direction)")
        #endif
        switch block.kind {
        case .sum:
            s.append(NSAttributedString(string: "Σ  ", attributes: dim))
            s.append(NSAttributedString(string: value, attributes: strong))
        case .count:
            s.append(NSAttributedString(string: "Count  ", attributes: dim))
            s.append(NSAttributedString(string: shown.detail + "  ", attributes: [.font: font, .foregroundColor: NSColor.labelColor]))
            s.append(NSAttributedString(string: value, attributes: strong))
        case .math:
            s.append(NSAttributedString(string: "Math", attributes: dim))
        case .hr:
            break
        case .paste:
            s.append(NSAttributedString(string: "Paste  ", attributes: dim))
            s.append(NSAttributedString(string: shown.detail, attributes: strong))
        case .numlist, .toc, .checklist:
            break
        case .end:
            s.append(NSAttributedString(string: "end", attributes: [
                .font: NSFont.systemFont(ofSize: (font.pointSize * 0.75).rounded()), .foregroundColor: NSColor.tertiaryLabelColor,
            ]))
        case .unknown:
            s.append(NSAttributedString(string: "Unknown Widget: ", attributes: dim))
            s.append(NSAttributedString(string: shown.kind, attributes: [.font: font, .foregroundColor: NSColor.labelColor]))
        }
        return s
    }

    /// The width of what's drawn before the label: a `:paste`'s dot and the space after it.
    func leading(_ font: NSFont) -> CGFloat {
        guard block.kind == .paste else { return 0 }
        let m = Self.metrics(for: font)
        return Self.dotSide(for: font) + m.gap * 0.8
    }

    static func dotSide(for font: NSFont) -> CGFloat { (font.pointSize * 0.42).rounded() }

    /// How long one pulse of a `:paste`'s dot takes.
    static let pulsePeriod: TimeInterval = 1.6

    /// The dot's opacity right now, while its note is watching the clipboard. Every dot
    /// pulses together.
    static func pulseAlpha(at time: TimeInterval = CACurrentMediaTime()) -> CGFloat {
        let phase = (time.truncatingRemainder(dividingBy: pulsePeriod)) / pulsePeriod
        return 0.3 + 0.7 * CGFloat(0.5 + 0.5 * cos(phase * 2 * .pi))
    }

    func frame(for font: NSFont, lineWidth: CGFloat) -> NSRect {
        let m = Self.metrics(for: font)
        let height = ceil(font.ascender - font.descender) + m.padY * 2
        let y = (font.descender - m.padY).rounded()
        if block.kind == .checklist {
            // Its `ChecklistView` is laid over it.
            return NSRect(x: 0, y: font.descender.rounded(), width: max(40, lineWidth), height: block.height > 0 ? block.height : height)
        }
        if block.kind == .end { return NSRect(x: 0, y: y, width: max(40, lineWidth - 1), height: height) }
        if block.kind == .hr {
            // As tall as two lines of text, with the rule through the middle of the text line.
            let lineHeight = ceil(font.ascender - font.descender)
            let ruleHeight = (lineHeight * 2).rounded()
            return NSRect(x: 0, y: (font.descender - (ruleHeight - lineHeight) / 2).rounded(),
                          width: max(40, lineWidth - 1), height: ruleHeight)
        }
        if block.kind == .toc {
            let size = tocSize(font)
            let width = min(size.width, max(40, lineWidth - 1))
            // The bottom row sits on the line's baseline, like a one-line chip; the rest rise above it.
            return NSRect(x: 0, y: y, width: width, height: size.height)
        }
        let labelWidth = ceil(label(font).size().width)
        let arrow = block.kind.hasDirection ? m.gap + m.arrowSide : 0
        let width = m.padX + leading(font) + labelWidth + arrow + m.padX
        return NSRect(x: 0, y: y, width: min(width, max(40, lineWidth - 1)), height: height)
    }

    /// Where the direction arrow is, in a cell drawn at `cellFrame`.
    func arrowRect(inCell cellFrame: NSRect, font: NSFont) -> NSRect? {
        guard block.kind.hasDirection else { return nil }
        let m = Self.metrics(for: font)
        return NSRect(x: cellFrame.maxX - m.padX - m.arrowSide, y: cellFrame.midY - m.arrowSide / 2,
                      width: m.arrowSide, height: m.arrowSide)
    }

    override func cellFrame(for textContainer: NSTextContainer, proposedLineFragment lineFrag: NSRect,
                            glyphPosition position: NSPoint, characterIndex charIndex: Int) -> NSRect {
        let font = Self.font(at: charIndex, in: textContainer.layoutManager)
        var available = lineFrag.width
        if let storage = textContainer.layoutManager?.textStorage, charIndex < storage.length,
           let paragraph = storage.attribute(.paragraphStyle, at: charIndex, effectiveRange: nil) as? NSParagraphStyle {
            available -= max(paragraph.headIndent, paragraph.firstLineHeadIndent)
            if paragraph.tailIndent < 0 { available += paragraph.tailIndent }
        }
        return frame(for: font, lineWidth: available)
    }

    override func cellSize() -> NSSize { frame(for: .systemFont(ofSize: NSFont.systemFontSize), lineWidth: 300).size }

    override func cellBaselineOffset() -> NSPoint {
        NSPoint(x: 0, y: frame(for: .systemFont(ofSize: NSFont.systemFontSize), lineWidth: 300).minY)
    }

    override func wantsToTrackMouse() -> Bool { false }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?) {
        draw(cellFrame, font: .systemFont(ofSize: NSFont.systemFontSize), in: controlView)
    }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?, characterIndex charIndex: Int,
                       layoutManager: NSLayoutManager) {
        draw(cellFrame, font: Self.font(at: charIndex, in: layoutManager), in: controlView)
    }

    /// The box a widget is in, in `rect`; outlined in the accent color when it's selected.
    static func drawBox(_ rect: NSRect, font: NSFont, isSelected: Bool = false) {
        let box = rect.insetBy(dx: isSelected ? 1 : 0.5, dy: isSelected ? 1 : 0.5)
        // As round as a one-line chip, whatever its height.
        let oneLine = ceil(font.ascender - font.descender) + metrics(for: font).padY * 2 - 1
        let radius = min(box.height / 2, oneLine / 2, font.pointSize * 0.45)
        let shape = NSBezierPath(roundedRect: box, xRadius: radius, yRadius: radius)
        NSColor.labelColor.withAlphaComponent(0.07).setFill()
        shape.fill()
        (isSelected ? NSColor.controlAccentColor : NSColor.labelColor.withAlphaComponent(0.16)).setStroke()
        shape.lineWidth = isSelected ? 2 : 1
        shape.stroke()
    }

    private func draw(_ rect: NSRect, font: NSFont, in controlView: NSView?) {
        guard block.kind != .checklist else { return }
        let m = Self.metrics(for: font)
        let text = label(font)
        let textSize = text.size()

        if block.kind == .hr {
            let y = rect.midY.rounded() + 0.5
            let line = NSBezierPath()
            line.move(to: NSPoint(x: rect.minX, y: y))
            line.line(to: NSPoint(x: rect.maxX, y: y))
            line.lineWidth = 1
            NSColor.labelColor.withAlphaComponent(0.25).setStroke()
            line.stroke()
            return
        }

        if block.kind == .end {
            let y = rect.midY.rounded() + 0.5
            let gapHalf = textSize.width / 2 + m.gap
            NSColor.tertiaryLabelColor.setStroke()
            for (from, to) in [(rect.minX, rect.midX - gapHalf), (rect.midX + gapHalf, rect.maxX)] where to > from {
                let line = NSBezierPath()
                line.move(to: NSPoint(x: from, y: y))
                line.line(to: NSPoint(x: to, y: y))
                line.lineWidth = 1
                line.setLineDash([3, 3], count: 2, phase: 0)
                line.stroke()
            }
            text.draw(at: NSPoint(x: rect.midX - textSize.width / 2, y: rect.midY - textSize.height / 2))
            return
        }

        Self.drawBox(rect, font: font)

        if block.kind == .toc {
            if let controlView { drawnFrame = (rect, ObjectIdentifier(controlView)) }
            drawTOC(in: rect, font: font, flipped: controlView?.isFlipped ?? true)
            return
        }

        if block.kind == .paste {
            // The dot pulses while the note is watching the clipboard, and is still otherwise.
            let side = Self.dotSide(for: font)
            let watching = Self.isWatching(in: controlView)
            let dot = NSRect(x: rect.minX + m.padX, y: rect.midY - side / 2, width: side, height: side)
            NSColor.controlAccentColor.withAlphaComponent(watching ? Self.pulseAlpha() : 1).setFill()
            NSBezierPath(ovalIn: dot).fill()
        }

        let lineHeight = ceil(font.ascender - font.descender)
        let lead = leading(font)
        let textRect = NSRect(x: rect.minX + m.padX + lead, y: rect.minY + (rect.height - lineHeight) / 2,
                              width: max(0, rect.width - m.padX * 2 - lead - m.gap - m.arrowSide), height: lineHeight)
        text.draw(with: textRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])

        if let arrowRect = arrowRect(inCell: rect, font: font) {
            Self.drawArrow(block.shown.direction.flatMap(NoteWidget.Direction.init(rawValue:)) ?? block.direction, in: arrowRect)
        }
    }

    // MARK: Table of contents

    /// Where the cell was last drawn, and in which view: what clicks on its rows go by.
    var drawnFrame: (rect: NSRect, view: ObjectIdentifier)?

    /// How far each heading level is indented past the one above it.
    static func tocIndent(for font: NSFont) -> CGFloat { (font.pointSize * 1.1).rounded() }

    /// The height of one row of a `:toc`.
    static func tocRowHeight(for font: NSFont) -> CGFloat { ceil((font.ascender - font.descender) * 1.25) }

    /// A `:toc` row's text, as drawn: in the note's font, top-level headings bold.
    func tocText(_ entry: WidgetBlock.TOCEntry, font: NSFont) -> NSAttributedString {
        let top = entry.level == tocBaseLevel
        let face = top ? NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask) : font
        return NSAttributedString(string: entry.text, attributes: [
            .font: face, .foregroundColor: top ? NSColor.labelColor : NSColor.labelColor.withAlphaComponent(0.8),
        ])
    }

    /// What an empty `:toc` says.
    func tocPlaceholder(_ font: NSFont) -> NSAttributedString {
        NSAttributedString(string: "No headings", attributes: [.font: font, .foregroundColor: NSColor.tertiaryLabelColor])
    }

    /// The shallowest heading level listed, which sits at the left edge.
    private var tocBaseLevel: Int { block.toc.map(\.level).min() ?? 1 }

    private func tocLeading(_ entry: WidgetBlock.TOCEntry, font: NSFont) -> CGFloat {
        CGFloat(entry.level - tocBaseLevel) * Self.tocIndent(for: font)
    }

    /// The whole chip's size, fitting its longest row. Kept while the font and the headings' text
    /// and levels stay the same: layout asks for it often, and measuring every row is slow.
    func tocSize(_ font: NSFont) -> NSSize {
        let key = TOCSizeKey(font: font, rows: block.toc.map { "\($0.level) \($0.text)" })
        if let cached = tocSizeCache, cached.key == key { return cached.size }
        let size = measureTOC(font)
        tocSizeCache = (key, size)
        return size
    }

    private struct TOCSizeKey: Equatable {
        var font: NSFont
        var rows: [String]
    }

    private func measureTOC(_ font: NSFont) -> NSSize {
        let m = Self.metrics(for: font)
        let rows = max(1, block.toc.count)
        let widest = block.toc.isEmpty ? ceil(tocPlaceholder(font).size().width)
            : block.toc.map { tocLeading($0, font: font) + ceil(tocText($0, font: font).size().width) }.max() ?? 0
        let height = CGFloat(rows) * Self.tocRowHeight(for: font) + m.padY * 2 + Self.tocRowInset(for: font) * 2
        return NSSize(width: ceil(widest + m.padX * 2), height: ceil(height))
    }

    /// Room above the first row and below the last, besides the chip's own padding.
    static func tocRowInset(for font: NSFont) -> CGFloat { (font.pointSize * 0.25).rounded() }
    /// Room either side of a row's text inside its highlight.
    static func tocRowPad(for font: NSFont) -> CGFloat { (font.pointSize * 0.3).rounded() }

    /// Where row `index` is in a chip drawn at `cellFrame`.
    func tocRowRect(_ index: Int, inCell cellFrame: NSRect, font: NSFont, flipped: Bool) -> NSRect {
        let m = Self.metrics(for: font)
        let height = Self.tocRowHeight(for: font)
        let top = m.padY + Self.tocRowInset(for: font) + CGFloat(index) * height
        let x = cellFrame.minX + m.padX - Self.tocRowPad(for: font)
        let width = cellFrame.width - (m.padX - Self.tocRowPad(for: font)) * 2
        let y = flipped ? cellFrame.minY + top : cellFrame.maxY - top - height
        return NSRect(x: x, y: y, width: width, height: height)
    }

    /// The row of a chip drawn at `cellFrame` that `point` is on.
    func tocRow(at point: NSPoint, inCell cellFrame: NSRect, font: NSFont, flipped: Bool = true) -> Int? {
        block.toc.indices.first { tocRowRect($0, inCell: cellFrame, font: font, flipped: flipped).contains(point) }
    }

    private func drawTOC(in rect: NSRect, font: NSFont, flipped: Bool) {
        let pad = Self.tocRowPad(for: font)
        let lineHeight = ceil(font.ascender - font.descender)
        guard !block.toc.isEmpty else {
            let row = tocRowRect(0, inCell: rect, font: font, flipped: flipped)
            tocPlaceholder(font).draw(at: NSPoint(x: row.minX + pad, y: row.minY + (row.height - lineHeight) / 2))
            return
        }
        // (Setting the text of rows out of sight is slow in a note with many headings.)
        let clip = NSGraphicsContext.current?.cgContext.boundingBoxOfClipPath ?? rect
        for (i, entry) in block.toc.enumerated() {
            let row = tocRowRect(i, inCell: rect, font: font, flipped: flipped)
            guard row.intersects(clip) else { continue }
            if i == block.tocCurrent {
                // The heading this table of contents is under.
                let radius = min(row.height / 2, font.pointSize * 0.35)
                NSColor.labelColor.withAlphaComponent(0.08).setFill()
                NSBezierPath(roundedRect: row.insetBy(dx: 0, dy: 0.5), xRadius: radius, yRadius: radius).fill()
            }
            let lead = tocLeading(entry, font: font)
            let textRect = NSRect(x: row.minX + pad + lead, y: row.minY + (row.height - lineHeight) / 2,
                                  width: max(0, row.width - pad * 2 - lead), height: lineHeight)
            tocText(entry, font: font).draw(with: textRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        }
    }

    static func drawArrow(_ direction: NoteWidget.Direction, in rect: NSRect) {
        let name = direction == .both ? "arrow.up.and.down" : "arrow." + direction.rawValue
        guard let symbol = NSImage(systemSymbolName: name, accessibilityDescription: direction.title)?
            .withSymbolConfiguration(.init(pointSize: rect.height * 0.8, weight: .semibold)) else { return }
        let tinted = NSImage(size: rect.size, flipped: false) { r in
            let s = symbol.size
            let fit = min(r.width / max(s.width, 1), r.height / max(s.height, 1), 1)
            symbol.draw(in: NSRect(x: (r.width - s.width * fit) / 2, y: (r.height - s.height * fit) / 2,
                                   width: s.width * fit, height: s.height * fit))
            NSColor.secondaryLabelColor.set()
            r.fill(using: .sourceAtop)
            return true
        }
        tinted.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
    }
}

extension NoteWidget {
    /// Reads a line like `:sum`, `:sum ↑` or `:count up` back into a widget, and `---` into a rule.
    public static func parse(_ line: String) -> (Kind, Direction)? {
        if isMarkdownRule(line) { return (.hr, .down) }
        let parts = line.trimmingCharacters(in: .whitespaces).split(separator: " ", omittingEmptySubsequences: true)
        guard (1...2).contains(parts.count), parts[0].hasPrefix(":") || parts[0].hasPrefix(character),
              case let typed = String(parts[0].dropFirst()).lowercased(),
              let kind = Kind(rawValue: typed == "wc" ? "count" : typed) ?? Settings.shared.widgetName(forAlias: typed).flatMap(Kind.init(rawValue:)),
              kind != .unknown
        else { return nil }
        guard parts.count == 2 else { return (kind, kind.defaultDirection) }
        switch parts[1].lowercased() {
        case "↕", "both": return kind.defaultDirection == .both ? (kind, .both) : nil
        case "↑", "up": return kind.hasDirection ? (kind, .up) : nil
        case "↓", "down": return (kind, .down)
        // Only a `:paste` (in a table cell) looks sideways.
        case "←", "left": return kind == .paste ? (kind, .left) : nil
        case "→", "right": return kind == .paste ? (kind, .right) : nil
        default: return nil
        }
    }
}
