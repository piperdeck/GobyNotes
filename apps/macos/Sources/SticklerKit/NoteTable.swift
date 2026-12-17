import AppKit
import SticklerCore

extension TableContent {
    /// A cell's text, with its formatting as attributes (`.stBold`, `.stItalic`…) and each link
    /// chip as a fresh `LinkChipAttachment`.
    public func attributedText(row: Int, column: Int) -> NSAttributedString {
        let s = attributedCell(row: row, column: column)
        formatting[row][column].apply(to: s)
        return s
    }

    /// Sets a cell's text, formatting, link chips, widgets and stamps from attributed text
    /// (chips being `LinkChipAttachment`s, and so on).
    public mutating func setText(_ s: NSAttributedString, row: Int, column: Int) {
        setText(s.string, formatting: CellFormatting(of: s), row: row, column: column)
        links[row][column] = NoteDocument.links(in: s)
        widgets[row][column] = NoteDocument.widgets(in: s).filter { Self.cellWidgetKinds.contains($0.kind) || $0.kind == .unknown }
        stamps[row][column] = NoteDocument.stamps(in: s)
    }

    /// The table as a Markdown table, for other apps. Bold and italic are written as `**` and `*`,
    /// and link chips as `[title](address)`. (Images are left out, as they are from the rest of
    /// the note.)
    public var markdown: String {
        func line(_ row: Int) -> String {
            "| " + (0..<columnCount).map {
                markdownCell(row: row, column: $0)
                    .replacingOccurrences(of: "|", with: "\\|").replacingOccurrences(of: "\n", with: " ")
                    .replacingOccurrences(of: CellText.softBreak, with: "<br>")
            }.joined(separator: " | ") + " |"
        }
        var lines = [line(0), "|" + Array(repeating: " --- |", count: columnCount).joined()]
        lines += (1..<rowCount).map(line)
        return lines.joined(separator: "\n")
    }

    /// Reads a Markdown table (a header row, a `---` row, then the other rows) back in.
    public static func parseMarkdown(_ lines: [String]) -> TableContent? {
        func cells(_ line: String) -> [String]? {
            var s = line.trimmingCharacters(in: .whitespaces)
            guard s.hasPrefix("|"), s.hasSuffix("|"), s.count >= 2 else { return nil }
            s = String(s.dropFirst().dropLast())
            var out: [String] = []
            var current = ""
            var escaped = false
            for ch in s {
                if escaped {
                    current.append(ch == "|" ? "|" : "\\\(ch)")
                    escaped = false
                } else if ch == "\\" {
                    escaped = true
                } else if ch == "|" {
                    out.append(current.trimmingCharacters(in: .whitespaces))
                    current = ""
                } else {
                    current.append(ch)
                }
            }
            if escaped { current.append("\\") }
            out.append(current.trimmingCharacters(in: .whitespaces))
            return out.map {
                $0.replacingOccurrences(of: #"<br\s*/?>"#, with: CellText.softBreak, options: [.regularExpression, .caseInsensitive])
            }
        }
        guard lines.count >= 2, let header = cells(lines[0]), let rule = cells(lines[1]), rule.count == header.count,
              rule.allSatisfy({ !$0.isEmpty && $0.allSatisfy { ":-".contains($0) } && $0.contains("-") }) else { return nil }
        var rows = [header]
        for line in lines.dropFirst(2) {
            guard let row = cells(line) else { return nil }
            rows.append(row)
        }
        return TableContent(markdownCells: rows)
    }
}


// MARK: - Live table state

/// The live state of one table in the editor. Edits change it in place; the note's undo
/// manager keeps the earlier contents.
final class TableBlock: NSObject {
    var content: TableContent {
        didSet { cachedLayout = nil }
    }
    /// Set for a table made from pasted Markdown, whose chips' pages are still to be looked up.
    var needsLookUp = false
    /// Keys of the saved object this version doesn't know, saved back with it.
    var extras = UnknownKeys()

    init(_ content: TableContent = TableContent()) {
        self.content = content
    }

    convenience init(_ table: NoteTable) {
        self.init(table.content)
        extras = table.extras
    }

    func noteTable(at location: Int) -> NoteTable {
        var table = NoteTable(location: location, content: content)
        table.extras = extras
        return table
    }

    func duplicate() -> TableBlock {
        let copy = TableBlock(content)
        copy.needsLookUp = needsLookUp
        copy.extras = extras
        return copy
    }

    private var cachedLayout: TableLayout?

    /// Where everything goes, for cells set in `fonts`.
    func layout(fonts: CellFonts) -> TableLayout {
        if let cached = cachedLayout, cached.metrics.fonts == fonts { return cached }
        let layout = TableLayout(content: content, metrics: TableMetrics(fonts: fonts))
        cachedLayout = layout
        return layout
    }

    func layout(font: NSFont) -> TableLayout { layout(fonts: CellFonts(font)) }
}

/// The faces a table's cells are set in: the note's text face, its bold and italic, and the
/// monospaced face of code.
struct CellFonts: Equatable {
    let regular: NSFont
    let bold: NSFont
    let italic: NSFont
    let boldItalic: NSFont
    let mono: NSFont
    /// Headings' faces, level by level, upright then italic.
    private let headings: [NSFont]
    /// The text's color, and how far it's set in for a checkbox or a quote's bar (`styled`).
    private(set) var color = Theme.text
    private(set) var indent: CGFloat = 0

    private init(regular: NSFont, italic: NSFont, mono: NSFont) {
        (self.regular, bold, self.italic, boldItalic, self.mono, headings) = (regular, regular, italic, italic, mono, [])
    }

    /// The faces of a cell with a text style: a heading's, or with room for its marker.
    func styled(_ style: StoredLineStyle) -> CellFonts {
        if style.heading > 0, headings.count >= style.heading * 2 {
            return CellFonts(regular: headings[style.heading * 2 - 2], italic: headings[style.heading * 2 - 1], mono: mono)
        }
        guard let marker = style.marker else { return self }
        var out = self
        out.indent = (checkboxDiameter + regular.pointSize * 0.5).rounded()
        if marker == .checked { out.color = Theme.checkedText }
        if marker == .quote { out.color = Theme.quoteText }
        return out
    }

    /// As wide as a checkbox in the note's text.
    var checkboxDiameter: CGFloat { (regular.capHeight * 1.45).rounded() }

    init(_ style: NoteStyle) {
        regular = style.regular
        bold = style.bold
        italic = style.italic
        boldItalic = style.boldItalic
        mono = style.monoFont(bold: false, italic: false)
        headings = (1...HeadingParser.maxLevel).flatMap { [style.headingFont(level: $0, italic: false), style.headingFont(level: $0, italic: true)] }
    }

    /// Faces derived from `font`, for a table outside a note.
    init(_ font: NSFont) {
        let manager = NSFontManager.shared
        regular = font
        bold = manager.convert(font, toHaveTrait: .boldFontMask)
        italic = manager.convert(font, toHaveTrait: .italicFontMask)
        boldItalic = manager.convert(bold, toHaveTrait: .italicFontMask)
        mono = .monospacedSystemFont(ofSize: (font.pointSize * 0.9).rounded(), weight: .regular)
        let faces = (bold, boldItalic)
        headings = (1...HeadingParser.maxLevel).flatMap { level -> [NSFont] in
            let size = (font.pointSize * (NoteStyle.headingScale[level] ?? 1)).rounded()
            return [manager.convert(faces.0, toSize: size), manager.convert(faces.1, toSize: size)]
        }
    }

    func font(bold isBold: Bool, italic isItalic: Bool) -> NSFont {
        switch (isBold, isItalic) {
        case (true, true): return boldItalic
        case (true, false): return bold
        case (false, true): return italic
        case (false, false): return regular
        }
    }
}

/// Sizes that depend on the cells' font.
struct TableMetrics {
    let fonts: CellFonts
    var font: NSFont { fonts.regular }
    let padX: CGFloat
    let padY: CGFloat
    let lineHeight: CGFloat
    /// How thick the grab handles above the columns and beside the rows are.
    let handle: CGFloat = 8
    /// The space between the handles and the cells.
    let handleGap: CGFloat = 3
    let topPad: CGFloat = 4
    let bottomPad: CGFloat = 6
    let minColumnWidth: CGFloat
    let defaultMaxColumnWidth: CGFloat
    var minRowHeight: CGFloat { lineHeight + 2 * padY }

    init(fonts: CellFonts) {
        self.fonts = fonts
        let size = fonts.regular.pointSize
        padX = (size * 0.45).rounded()
        padY = max(2, (size * 0.2).rounded())
        lineHeight = CellText.lineHeight(fonts.regular)
        minColumnWidth = (size * 3).rounded()
        defaultMaxColumnWidth = (size * 16).rounded()
    }

    init(font: NSFont) { self.init(fonts: CellFonts(font)) }

    /// The widest a column can be set to.
    static let maxColumnWidth: CGFloat = 2000
    static let maxRowHeight: CGFloat = 2000
}

/// Where a table's handles and cells go, relative to the table's top-left corner, before
/// any scrolling or freezing.
struct TableLayout {
    let metrics: TableMetrics
    /// How wide each column is drawn, and how tall each row.
    let columnWidths: [CGFloat]
    let rowHeights: [CGFloat]
    /// Where each column and row starts, relative to the first; one more than there are
    /// columns or rows, the last being where the grid ends.
    let columnX: [CGFloat]
    let rowY: [CGFloat]
    /// Where the first cell's top-left corner is.
    let gridOrigin: NSPoint
    /// Each cell's text, set in its fonts and colors, row by row.
    let styledCells: [[NSAttributedString]]

    init(content: TableContent, metrics m: TableMetrics) {
        metrics = m
        let styled = (0..<content.rowCount).map { r in
            (0..<content.columnCount).map { c in
                content.displayText(row: r, column: c, fonts: m.fonts)
            }
        }
        var widths: [CGFloat] = []
        for c in 0..<content.columnCount {
            let limit = content.columnWidths[c].map { CGFloat($0) } ?? m.defaultMaxColumnWidth
            // An image fills its column, and has no width of its own: a column with one in it
            // is as wide as its maximum.
            let holdsImage = content.images.contains { c < $0.count && $0[c] != nil }
            let widest = holdsImage ? .greatestFiniteMagnitude
                : styled.map { CellText.size($0[c], width: nil).width }.max() ?? 0
            widths.append(max(m.minColumnWidth, min(ceil(widest) + 2 * m.padX, max(limit, m.minColumnWidth))).rounded())
        }
        var heights: [CGFloat] = []
        for r in 0..<content.rowCount {
            var natural = m.minRowHeight
            for c in 0..<content.columnCount {
                if let image = content.image(row: r, column: c) {
                    // An image fills its cell, up to the grid line along its top.
                    natural = max(natural, ceil(Self.imageSize(image, columnWidth: widths[c], metrics: m).height) + Self.border)
                } else if !content.cells[r][c].isEmpty {
                    natural = max(natural, ceil(CellText.size(styled[r][c], width: widths[c] - 2 * m.padX).height) + 2 * m.padY)
                } else {
                    natural = max(natural, CellText.lineHeight(m.fonts.styled(content.styles[r][c].stored).regular) + 2 * m.padY)
                }
            }
            let limit = content.rowHeights[r].map { max(CGFloat($0), m.minRowHeight) } ?? .greatestFiniteMagnitude
            heights.append(min(natural, limit).rounded())
        }
        styledCells = styled
        columnWidths = widths
        rowHeights = heights
        columnX = widths.reduce(into: [0]) { $0.append($0.last! + $1) }
        rowY = heights.reduce(into: [0]) { $0.append($0.last! + $1) }
        gridOrigin = NSPoint(x: m.handle + m.handleGap, y: m.topPad + m.handle + m.handleGap)
    }

    /// How thick the grid's lines are. Each cell's are along its top and left edges.
    static let border: CGFloat = 1

    /// How big an image is drawn in a column `columnWidth` wide: filling the cell, inside its
    /// grid lines, with no padding, and as tall as that makes it.
    static func imageSize(_ image: TableImage, columnWidth: CGFloat, metrics m: TableMetrics) -> NSSize {
        let width = max(1, columnWidth - border)
        return NSSize(width: width, height: (width * image.aspect).rounded())
    }

    /// Where a cell's image is drawn, in a cell drawn at `cell`.
    func imageRect(_ image: TableImage, inCell cell: NSRect) -> NSRect {
        let size = Self.imageSize(image, columnWidth: cell.width, metrics: metrics)
        return NSRect(x: cell.minX + Self.border, y: cell.minY + Self.border, width: size.width, height: size.height)
    }

    var gridSize: NSSize { NSSize(width: columnX.last ?? 0, height: rowY.last ?? 0) }

    /// The whole table, handles included, plus a little room below it. (One more point
    /// across, for the grid's right-hand line.)
    var size: NSSize {
        NSSize(width: gridOrigin.x + gridSize.width + 1, height: gridOrigin.y + gridSize.height + 1 + metrics.bottomPad)
    }

    /// The natural height of a cell's styled text (without padding), wrapped at its column's width. `style`: the cell's,
    /// for one that's empty.
    func contentHeight(_ text: NSAttributedString, column: Int, style: CellStyle) -> CGFloat {
        guard text.length > 0 else { return CellText.lineHeight(metrics.fonts.styled(style.stored).regular) }
        return ceil(CellText.size(text, width: columnWidths[column] - 2 * metrics.padX).height)
    }
}

/// Measures, styles and draws a cell's text exactly the way the cell editor lays it out.
enum CellText {
    /// A line break within a cell (Shift-Return): the Unicode line separator, so the cell
    /// stays one paragraph. In Markdown tables it's written as `<br>`.
    static let softBreak = "\u{2028}"

    nonisolated(unsafe) private static let storage = NSTextStorage()
    nonisolated(unsafe) private static let layoutManager: CellLayoutManager = {
        let layout = CellLayoutManager()
        storage.addLayoutManager(layout)
        layout.addTextContainer(container)
        return layout
    }()
    nonisolated(unsafe) private static let container: NSTextContainer = {
        let container = NSTextContainer(size: NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude))
        container.lineFragmentPadding = 0
        return container
    }()

    /// How struck-through text is drawn: lined through, and a little quieter, as in a note.
    static let struckAttributes: [NSAttributedString.Key: Any] = [
        .strikethroughStyle: NSUnderlineStyle.single.rawValue, .foregroundColor: Theme.struckText,
    ]

    static func attributes(_ font: NSFont, color: NSColor = Theme.text, indent: CGFloat = 0) -> [NSAttributedString.Key: Any] {
        [.font: font, .foregroundColor: color, .paragraphStyle: paragraphStyle(font, indent: indent)]
    }

    /// A cell's text (with its formatting flags) set in its fonts and colors.
    static func styled(_ text: NSAttributedString, fonts: CellFonts) -> NSAttributedString {
        let out = NSMutableAttributedString(attributedString: text)
        restyle(out, fonts: fonts)
        return out
    }

    nonisolated(unsafe) private static var paragraphStyles: [NSFont: [CGFloat: NSParagraphStyle]] = [:]

    /// Every line at least as tall as a line of the regular face, so a line of nothing but
    /// (smaller) code doesn't come out shorter, and set in by `indent`.
    private static func paragraphStyle(_ font: NSFont, indent: CGFloat) -> NSParagraphStyle {
        if let cached = paragraphStyles[font]?[indent] { return cached }
        let style = NSMutableParagraphStyle()
        style.minimumLineHeight = lineHeight(font)
        style.firstLineHeadIndent = indent
        style.headIndent = indent
        paragraphStyles[font, default: [:]][indent] = style
        return style
    }

    /// Derives the fonts and colors of a cell's text from its bold, italic and strikethrough flags
    /// and the inline code in it, as a note's text does: struck-through text is lined through and
    /// quieter, and code is monospaced, never bold, italic or struck through, with its backticks
    /// dimmed. The flags themselves are left alone.
    static func restyle(_ s: NSMutableAttributedString, fonts: CellFonts) {
        let all = NSRange(location: 0, length: s.length)
        guard all.length > 0 else { return }
        var runs: [(NSRange, NSFont, Bool)] = []
        s.enumerateAttributes(in: all, options: []) { attrs, range, _ in
            runs.append((range, fonts.font(bold: attrs[.stBold] != nil, italic: attrs[.stItalic] != nil), attrs[.stStrikethrough] != nil))
        }
        s.beginEditing()
        s.removeAttribute(.stInlineCode, range: all)
        s.removeAttribute(.strikethroughStyle, range: all)
        s.addAttributes([.foregroundColor: fonts.color, .paragraphStyle: paragraphStyle(fonts.regular, indent: fonts.indent)], range: all)
        for (range, font, struck) in runs {
            s.addAttribute(.font, value: font, range: range)
            if struck { s.addAttributes(struckAttributes, range: range) }
        }
        let ns = s.string as NSString
        for span in CodeParser.inlineSpans(ns, in: all) {
            s.removeAttribute(.strikethroughStyle, range: span)
            s.addAttributes([.stInlineCode: true, .font: fonts.mono, .foregroundColor: fonts.color], range: span)
            var ticks = 0
            while ticks < span.length, ns.character(at: span.location + ticks) == 0x60 { ticks += 1 }
            s.addAttribute(.foregroundColor, value: Theme.codeDelimiter, range: NSRange(location: span.location, length: ticks))
            s.addAttribute(.foregroundColor, value: Theme.codeDelimiter,
                           range: NSRange(location: NSMaxRange(span) - ticks, length: ticks))
        }
        s.endEditing()
    }

    private static func set(_ text: NSAttributedString, width: CGFloat?) -> NSRange {
        _ = layoutManager
        container.size = NSSize(width: width.map { max($0, 1) } ?? .greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        storage.setAttributedString(text)
        layoutManager.ensureLayout(for: container)
        return layoutManager.glyphRange(for: container)
    }

    /// The size of styled `text`, wrapped at `width` (nil: on one line).
    static func size(_ text: NSAttributedString, width: CGFloat?) -> NSSize {
        _ = set(text, width: width)
        let used = layoutManager.usedRect(for: container)
        let font = text.length > 0 ? text.attribute(.font, at: 0, effectiveRange: nil) as? NSFont : nil
        return NSSize(width: used.maxX, height: max(used.height, font.map(lineHeight) ?? 0))
    }

    /// The size of plain `text` set in `font`, wrapped at `width` (nil: on one line).
    static func size(_ text: String, font: NSFont, width: CGFloat?) -> NSSize {
        let size = size(NSAttributedString(string: text, attributes: attributes(font)), width: width)
        return NSSize(width: size.width, height: max(size.height, lineHeight(font)))
    }

    /// Draws styled `text`, with a panel of `codeBackground` behind any code.
    static func draw(_ text: NSAttributedString, width: CGFloat, at point: NSPoint, codeBackground: NSColor?) {
        guard text.length > 0 else { return }
        let glyphs = set(text, width: width)
        layoutManager.codeBackground = codeBackground
        layoutManager.drawBackground(forGlyphRange: glyphs, at: point)
        layoutManager.drawGlyphs(forGlyphRange: glyphs, at: point)
    }

    /// The character of `text`, wrapped at `width`, drawn under `point` (relative to where the
    /// text starts), if it's an attachment such as a link chip, with where it's drawn.
    static func attachment(in text: NSAttributedString, width: CGFloat, at point: NSPoint) -> (index: Int, rect: NSRect)? {
        guard text.length > 0 else { return nil }
        let glyphs = set(text, width: width)
        guard glyphs.length > 0 else { return nil }
        let glyph = layoutManager.glyphIndex(for: point, in: container, fractionOfDistanceThroughGlyph: nil)
        guard glyph < NSMaxRange(glyphs) else { return nil }
        let index = layoutManager.characterIndexForGlyph(at: glyph)
        guard index < text.length, text.attribute(.attachment, at: index, effectiveRange: nil) != nil else { return nil }
        let rect = layoutManager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
        return rect.contains(point) ? (index, rect) : nil
    }

    /// The character of `text`, wrapped at `width`, drawn under `point` (relative to where the
    /// text starts), or the nearest one.
    static func characterIndex(in text: NSAttributedString, width: CGFloat, at point: NSPoint) -> Int {
        guard text.length > 0 else { return 0 }
        _ = set(text, width: width)
        let glyph = layoutManager.glyphIndex(for: point, in: container, fractionOfDistanceThroughGlyph: nil)
        return min(layoutManager.characterIndexForGlyph(at: glyph), text.length - 1)
    }

    /// Where a caret goes for a click at `point` (relative to where the text starts) in
    /// `text`, wrapped at `width`.
    static func insertionIndex(in text: NSAttributedString, width: CGFloat, at point: NSPoint) -> Int {
        guard text.length > 0 else { return 0 }
        _ = set(text, width: width)
        var fraction: CGFloat = 0
        let glyph = layoutManager.glyphIndex(for: point, in: container, fractionOfDistanceThroughGlyph: &fraction)
        var index = layoutManager.characterIndexForGlyph(at: glyph)
        guard index < text.length else { return text.length }
        // Past the middle of a character, the caret goes after it; but not past a line's break.
        let isBreak = (text.string as NSString).character(at: index) == 0x2028
        if fraction > 0.5, !isBreak { index = NSMaxRange((text.string as NSString).rangeOfComposedCharacterSequence(at: index)) }
        return min(index, text.length)
    }

    /// Where the cell editor would draw a caret at `index` in `text` (wrapped at `width`),
    /// relative to where the text starts, with no width. An empty cell's caret is a line of
    /// `fonts` tall.
    static func caretRect(in text: NSAttributedString, width: CGFloat, at index: Int, fonts: CellFonts) -> NSRect {
        let empty = NSRect(x: fonts.indent, y: 0, width: 0, height: lineHeight(fonts.regular))
        guard text.length > 0 else { return empty }
        _ = set(text, width: width)
        let caret = NSRange(location: min(max(index, 0), text.length), length: 0)
        var count = 0
        guard let rects = layoutManager.rectArray(forCharacterRange: caret, withinSelectedCharacterRange: caret,
                                                  in: container, rectCount: &count), count > 0 else { return empty }
        return rects[0]
    }

    /// The rectangles a selection of `range` in `text` (wrapped at `width`) covers, relative
    /// to where the text starts.
    static func selectionRects(in text: NSAttributedString, width: CGFloat, range: NSRange) -> [NSRect] {
        guard text.length > 0, range.length > 0, NSMaxRange(range) <= text.length else { return [] }
        _ = set(text, width: width)
        var count = 0
        guard let rects = layoutManager.rectArray(forCharacterRange: range, withinSelectedCharacterRange: range,
                                                  in: container, rectCount: &count) else { return [] }
        return (0..<count).map { rects[$0] }
    }

    nonisolated(unsafe) private static var lineHeights: [NSFont: CGFloat] = [:]

    static func lineHeight(_ font: NSFont) -> CGFloat {
        if let cached = lineHeights[font] { return cached }
        let height = ceil(layoutManager.defaultLineHeight(for: font))
        lineHeights[font] = height
        return height
    }
}

/// Lays out a cell's text, drawing the rounded panel behind inline code that a note's text has.
final class CellLayoutManager: NSLayoutManager {
    var codeBackground: NSColor?

    override func drawBackground(forGlyphRange glyphsToShow: NSRange, at origin: NSPoint) {
        if let storage = textStorage, let codeBackground, let container = textContainers.first {
            let charRange = characterRange(forGlyphRange: glyphsToShow, actualGlyphRange: nil)
            codeBackground.setFill()
            storage.enumerateAttribute(.stInlineCode, in: charRange, options: []) { value, range, _ in
                guard value != nil else { return }
                let glyphs = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
                enumerateEnclosingRects(forGlyphRange: glyphs, withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0),
                                        in: container) { rect, _ in
                    let box = rect.insetBy(dx: -2, dy: 0).offsetBy(dx: origin.x, dy: origin.y)
                    NSBezierPath(roundedRect: box, xRadius: 3.5, yRadius: 3.5).fill()
                }
            }
        }
        drawHighlights(forGlyphRange: glyphsToShow, at: origin)
        super.drawBackground(forGlyphRange: glyphsToShow, at: origin)
    }

    /// Highlighted text gets the highlighter-pen stroke it has in a note's text: one per line,
    /// ending at the last word on it, and never over code. Link chips are highlighted too.
    private func drawHighlights(forGlyphRange glyphsToShow: NSRange, at origin: NSPoint) {
        guard let storage = textStorage, let container = textContainers.first else { return }
        let ns = storage.string as NSString
        let charRange = characterRange(forGlyphRange: glyphsToShow, actualGlyphRange: nil)
        var pieces: [(NSRange, HighlightColor)] = []
        storage.enumerateAttributes(in: charRange, options: []) { attrs, range, _ in
            guard attrs[.stInlineCode] == nil, let raw = attrs[.stHighlight] as? String,
                  let color = HighlightColor(rawValue: raw) else { return }
            if let last = pieces.last, last.1 == color, NSMaxRange(last.0) == range.location {
                pieces[pieces.count - 1].0.length += range.length
            } else {
                pieces.append((range, color))
            }
        }
        for (piece, color) in pieces {
            color.fill.setFill()
            let glyphs = glyphRange(forCharacterRange: piece, actualCharacterRange: nil)
            enumerateLineFragments(forGlyphRange: glyphs) { lineRect, _, _, lineGlyphs, _ in
                let onLine = NSIntersectionRange(lineGlyphs, glyphs)
                let chars = self.characterRange(forGlyphRange: onLine, actualGlyphRange: nil)
                var length = chars.length
                while length > 0, let scalar = UnicodeScalar(ns.character(at: chars.location + length - 1)),
                      CharacterSet.whitespacesAndNewlines.contains(scalar) || scalar.value == 0x2028 { length -= 1 }
                guard length > 0 else { return }
                let trimmed = self.glyphRange(forCharacterRange: NSRange(location: chars.location, length: length), actualCharacterRange: nil)
                var box = self.boundingRect(forGlyphRange: trimmed, in: container)
                let font = storage.attribute(.font, at: chars.location, effectiveRange: nil) as? NSFont
                if let font {
                    // From ascender to descender around the baseline, as in a note.
                    let baseline = lineRect.minY + self.location(forGlyphAt: trimmed.location).y
                    box.origin.y = baseline - font.ascender
                    box.size.height = font.ascender - font.descender
                }
                let rect = box.insetBy(dx: -1.5, dy: 0).offsetBy(dx: origin.x, dy: origin.y)
                NSBezierPath(roundedRect: rect, xRadius: 2.5, yRadius: 2.5).fill()
            }
        }
    }
}

// MARK: - Attachment

/// The attachment behind each table character. Its cell only takes up the room: the table
/// itself is a `TableView` laid over it.
final class TableAttachment: NSTextAttachment, BlockAttachment {
    let block: TableBlock

    init(_ block: TableBlock) {
        self.block = block
        super.init(data: nil, ofType: nil)
        attachmentCell = TableAttachmentCell(block: block)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }
}

final class TableAttachmentCell: NSTextAttachmentCell {
    let block: TableBlock

    init(block: TableBlock) {
        self.block = block
        super.init(textCell: "")
    }

    required init(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    static func fonts(in layoutManager: NSLayoutManager?) -> CellFonts {
        guard let style = (layoutManager as? NoteLayoutManager)?.style else { return CellFonts(.systemFont(ofSize: NSFont.systemFontSize)) }
        return CellFonts(style)
    }

    override func cellFrame(for textContainer: NSTextContainer, proposedLineFragment lineFrag: NSRect,
                            glyphPosition position: NSPoint, characterIndex charIndex: Int) -> NSRect {
        // As wide as a line of its paragraph, so nothing fits beside it. A wider table runs on
        // under the note's edge.
        var available = lineFrag.width
        var descender: CGFloat = 0
        let layoutManager = textContainer.layoutManager
        if let storage = layoutManager?.textStorage, charIndex < storage.length {
            if let paragraph = storage.attribute(.paragraphStyle, at: charIndex, effectiveRange: nil) as? NSParagraphStyle {
                available -= max(paragraph.headIndent, paragraph.firstLineHeadIndent)
                if paragraph.tailIndent < 0 { available += paragraph.tailIndent }
            }
            if let font = storage.attribute(.font, at: charIndex, effectiveRange: nil) as? NSFont { descender = font.descender }
        }
        let size = block.layout(fonts: Self.fonts(in: layoutManager)).size
        return NSRect(x: 0, y: descender.rounded(), width: max(40, available), height: size.height)
    }

    override func cellSize() -> NSSize { block.layout(fonts: Self.fonts(in: nil)).size }
    override func cellBaselineOffset() -> NSPoint { .zero }
    override func wantsToTrackMouse() -> Bool { false }

    // The table view draws the table.
    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?) {}
    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?, characterIndex charIndex: Int,
                       layoutManager: NSLayoutManager) {}
}

extension TableImage {
    /// The image as one in a note's text would be, for drawing, copying and saving it.
    var block: ImageBlock {
        let block = ImageBlock(file: file, background: background, crop: crop?.rect)
        block.extras = extras
        block.cropExtras = crop?.extras ?? UnknownKeys()
        return block
    }

    /// Its height for each point of width, as it's shown (cropped, if it is).
    var aspect: CGFloat {
        let size = block.naturalSize
        return size.height / max(1, size.width)
    }

    init(_ block: ImageBlock) {
        self.init(file: block.file, background: block.background, crop: block.crop.map(NoteImage.Crop.init))
        extras = block.extras
        crop?.extras = block.cropExtras
    }
}
