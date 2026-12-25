import AppKit
import GobyCore

/// Draws list markers. The marker characters ("•", "[ ]", "[x]") stay in the text but their
/// glyphs are never drawn; this draws a crisp bullet or round checkbox in their place.
final class NoteLayoutManager: NSLayoutManager, NSLayoutManagerDelegate {
    /// The last step of the storage reporting an edit: from here, what it still says is pending is a new batch, which the
    /// core hasn't seen (`NoteTextView.isReportingEdit`).
    override func processEditing(for textStorage: NSTextStorage, edited editMask: NSTextStorageEditActions, range newCharRange: NSRange,
                                 changeInLength delta: Int, invalidatedRange invalidatedCharRange: NSRange) {
        super.processEditing(for: textStorage, edited: editMask, range: newCharRange, changeInLength: delta, invalidatedRange: invalidatedCharRange)
        (firstTextView as? NoteTextView)?.isReportingEdit = false
    }

    var style = NoteStyle(fontSize: Note.defaultFontSize)
    var palette = NotePalette.of(.yellow)
    /// Called whenever a pass of layout finishes, which may have moved the note's tables.
    var onLayoutComplete: (() -> Void)?

    override init() {
        super.init()
        delegate = self
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func layoutManager(_ layoutManager: NSLayoutManager, didCompleteLayoutFor textContainer: NSTextContainer?, atEnd layoutFinishedFlag: Bool) {
        onLayoutComplete?()
    }

    // MARK: Collapsed sections

    func isFolded(_ charIndex: Int) -> Bool {
        guard let storage = textStorage, charIndex >= 0, charIndex < storage.length else { return false }
        return storage.attribute(.stFolded, at: charIndex, effectiveRange: nil) != nil
    }

    /// Text inside a collapsed section gets no visible glyphs…
    func layoutManager(_ layoutManager: NSLayoutManager, shouldGenerateGlyphs glyphs: UnsafePointer<CGGlyph>,
                       properties props: UnsafePointer<NSLayoutManager.GlyphProperty>,
                       characterIndexes charIndexes: UnsafePointer<Int>, font aFont: NSFont,
                       forGlyphRange glyphRange: NSRange) -> Int {
        guard let storage = textStorage, glyphRange.length > 0 else { return 0 }
        let first = charIndexes[0], last = charIndexes[glyphRange.length - 1]
        var any = false
        storage.enumerateAttributes(in: NSRange(location: first, length: last - first + 1), options: []) { attrs, _, stop in
            if attrs[.stFolded] != nil { any = true; stop.pointee = true }
        }
        guard any else { return 0 }
        var properties = Array(UnsafeBufferPointer(start: props, count: glyphRange.length))
        for i in 0..<glyphRange.length where isFolded(charIndexes[i]) && !properties[i].contains(.controlCharacter) {
            properties[i] = .null
        }
        properties.withUnsafeBufferPointer { buffer in
            setGlyphs(glyphs, properties: buffer.baseAddress!, characterIndexes: charIndexes, font: aFont, forGlyphRange: glyphRange)
        }
        return glyphRange.length
    }

    /// …and its lines take up no room.
    func layoutManager(_ layoutManager: NSLayoutManager, shouldSetLineFragmentRect lineFragmentRect: UnsafeMutablePointer<NSRect>,
                       lineFragmentUsedRect: UnsafeMutablePointer<NSRect>, baselineOffset: UnsafeMutablePointer<CGFloat>,
                       in textContainer: NSTextContainer, forGlyphRange glyphRange: NSRange) -> Bool {
        guard glyphRange.length > 0, isFolded(characterIndexForGlyph(at: glyphRange.location)) else { return false }
        lineFragmentRect.pointee.size.height = 0
        lineFragmentUsedRect.pointee.size.height = 0
        baselineOffset.pointee = 0
        return true
    }

    override func drawGlyphs(forGlyphRange glyphsToShow: NSRange, at origin: NSPoint) {
        guard let storage = textStorage, storage.length > 0 else {
            return super.drawGlyphs(forGlyphRange: glyphsToShow, at: origin)
        }
        let charRange = characterRange(forGlyphRange: glyphsToShow, actualGlyphRange: nil)

        // Draw everything except folded text and empty math slots.
        var cursor = glyphsToShow.location
        var skipped: [NSRange] = []
        storage.enumerateAttributes(in: charRange, options: []) { attrs, range, _ in
            if attrs[.stFolded] != nil { skipped.append(range) }
        }
        // An empty math slot is drawn as a box of its own.
        skipped += Self.overlapping(mathTerms, charRange, \.range).filter(\.isPlaceholder)
            .map { NSIntersectionRange($0.range, charRange) }.filter { $0.length > 0 }
        for range in skipped.sorted(by: { $0.location < $1.location }) {
            let glyphs = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            if glyphs.location > cursor {
                super.drawGlyphs(forGlyphRange: NSRange(location: cursor, length: glyphs.location - cursor), at: origin)
            }
            cursor = max(cursor, NSMaxRange(glyphs))
        }
        if cursor < NSMaxRange(glyphsToShow) {
            super.drawGlyphs(forGlyphRange: NSRange(location: cursor, length: NSMaxRange(glyphsToShow) - cursor), at: origin)
        }
        drawMathAnswers(in: charRange, at: origin)

        // Markers kept beside the text, in the room before it.
        for (location, raw, rect) in lineMarkers(in: charRange) {
            guard let marker = Marker(rawValue: raw & 0xF) else { continue }
            if marker == .numbered {
                let start = (storage.string as NSString).paragraphRange(for: NSRange(location: location, length: 0)).location
                drawNumlistLabel(at: start, markerRect: rect.offsetBy(dx: origin.x, dy: origin.y))
            } else {
                draw(marker, indent: (raw >> 4) & 0xF, faded: raw & Self.fadedMarker != 0, in: rect.offsetBy(dx: origin.x, dy: origin.y))
            }
        }
        if NSMaxRange(charRange) >= storage.length { drawTrailingMarker(at: origin) }
    }

    /// The marker of an empty last line, which has no character to carry it. (In an empty note there are no glyphs to
    /// draw, so the text view draws it.)
    func drawTrailingMarker(at origin: NSPoint) {
        guard let storage = textStorage, let rect = trailingMarkerRect(), let marker = storage.trailingLineStyle?.stored.marker,
              marker != .quote else { return }
        if marker == .numbered {
            drawNumlistLabel(at: storage.length, markerRect: rect.offsetBy(dx: origin.x, dy: origin.y))
        } else {
            draw(marker, indent: 0, in: rect.offsetBy(dx: origin.x, dy: origin.y))
        }
    }

    /// The markers kept beside the text in `charRange` that show: each one's character, `stLineMarker` value and box
    /// (in text-container coordinates).
    func lineMarkers(in charRange: NSRange) -> [(location: Int, raw: Int, rect: NSRect)] {
        guard let storage = textStorage else { return [] }
        var markers: [(location: Int, raw: Int, rect: NSRect)] = []
        storage.enumerateAttribute(.stLineMarker, in: charRange, options: []) { value, run, _ in
            guard let raw = value as? Int else { return }
            // Each character of a run is a line's: an empty item's newline and the next item's first character have
            // the same value, so they come as one run.
            for location in run.location..<NSMaxRange(run) where !isFolded(location) {
                if let rect = lineMarkerRect(forCharacterAt: location, after: raw & Self.markerAfter != 0) { markers.append((location, raw, rect)) }
            }
        }
        return markers
    }

    /// The label's box of the numbered item `item`, whose marker (were it a checkbox) would be at `markerRect`: right
    /// against its text, in the room its succession makes before it.
    func numlistBox(_ item: NumberedLists.Item, markerRect: NSRect) -> (box: NSRect, baseline: CGFloat) {
        let font = style.regular
        let baseline = markerRect.midY + font.capHeight / 2
        let slot = max(item.slot, style.markerWidth)
        let height = ceil(font.ascender - font.descender)
        let cell = NSRect(x: markerRect.minX + style.markerWidth - slot, y: baseline - font.descender - height, width: slot, height: height)
        return (NumlistCell.boxRect(item.label, format: item.format, inCell: cell, font: font, style: style), baseline)
    }

    private func drawNumlistLabel(at start: Int, markerRect: NSRect) {
        guard let item = (firstTextView as? NoteTextView)?.numlistItems[start] else { return }
        let (box, baseline) = numlistBox(item, markerRect: markerRect)
        NumlistCell.draw(item.label, format: item.format, in: box, baseline: baseline,
                         metrics: NumlistCell.metrics(font: style.regular, style: style, format: item.format))
    }

    /// Where a marker kept beside the text is drawn, for the line whose text starts at `charIndex` (or, `after`, whose
    /// last tab it is), in text-container coordinates.
    func lineMarkerRect(forCharacterAt charIndex: Int, after: Bool = false) -> NSRect? {
        guard var rect = markerRect(forCharacterAt: charIndex) else { return nil }
        if after {
            let glyph = glyphIndexForCharacter(at: charIndex)
            let container = textContainer(forGlyphAt: glyph, effectiveRange: nil)
            if let container { rect.origin.x = boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).maxX }
        }
        rect.origin.x -= style.markerWidth
        return rect
    }

    /// Where the marker of an empty last line goes, if it has one.
    func trailingMarkerRect() -> NSRect? {
        guard let storage = textStorage, storage.trailingLineStyle?.stored.marker != nil,
              storage.lastParagraphStart == storage.length else { return nil }
        let line = extraLineFragmentRect
        guard !line.isEmpty else { return nil }
        let d = style.checkboxDiameter
        // Its text would start where the typing attributes' paragraph style puts it.
        let indent = (firstTextView?.typingAttributes[.paragraphStyle] as? NSParagraphStyle)?.firstLineHeadIndent ?? style.markerWidth
        let centerY = line.minY + style.textBaseline - style.regular.capHeight / 2
        return NSRect(x: line.minX + indent - style.markerWidth, y: (centerY - d / 2).rounded(), width: d, height: d)
    }

    /// The marker's box for the line `prefix`, wherever its marker is (in the text or beside it), in text-container
    /// coordinates.
    func markerRect(for prefix: LinePrefix) -> NSRect? {
        guard let storage = textStorage else { return nil }
        if prefix.contentStart < NSMaxRange(prefix.paragraphRange) { return lineMarkerRect(forCharacterAt: prefix.contentStart) }
        if prefix.contentStart > prefix.start { return lineMarkerRect(forCharacterAt: prefix.contentStart - 1, after: true) }
        return prefix.start == storage.length ? trailingMarkerRect() : nil
    }

    /// Code backgrounds go down first, so the selection highlight is drawn over them.
    override func drawBackground(forGlyphRange glyphsToShow: NSRange, at origin: NSPoint) {
        if let storage = textStorage, storage.length > 0, let container = textContainers.first {
            let charRange = characterRange(forGlyphRange: glyphsToShow, actualGlyphRange: nil)
            let all = NSRange(location: 0, length: storage.length)
            let lineSpacing = style.lineSpacing
            palette.codeBackground.setFill()

            var blocksDrawn = Set<Int>()
            var numberedLines: [NSRange] = []
            storage.enumerateAttribute(.stCodeBlock, in: charRange, options: []) { value, range, _ in
                guard value != nil else { return }
                var block = NSRange()
                _ = storage.attribute(.stCodeBlock, at: range.location, longestEffectiveRange: &block, in: all)
                guard blocksDrawn.insert(block.location).inserted else { return }
                let glyphs = glyphRange(forCharacterRange: block, actualCharacterRange: nil)
                var rect = NSRect.null
                enumerateLineFragments(forGlyphRange: glyphs) { line, _, _, _, _ in
                    if line.height > 0 { rect = rect.union(line) }
                }
                guard !rect.isNull else { return }
                // The text view clips to the container, so the panel stays inside it and the
                // code is padded in from its edges by the paragraph style instead.
                rect.size.height -= lineSpacing / 2 + style.paragraphSpacing
                let box = rect.insetBy(dx: 0, dy: -2).offsetBy(dx: origin.x, dy: origin.y)
                NSBezierPath(roundedRect: box, xRadius: 6, yRadius: 6).fill()
                if style.codeLineNumbers { numberedLines.append(block) }
            }
            for block in numberedLines { drawLineNumbers(of: block, container: container, at: origin) }

            drawMathTerms(in: charRange, container: container, at: origin)
            drawThreadLines(in: charRange, container: container, at: origin)
            drawQuoteBars(in: charRange, container: container, at: origin)
        }
        super.drawBackground(forGlyphRange: glyphsToShow, at: origin)
    }

    /// Numbers each line of code in `block` (its fences left out) in the gutter at its left,
    /// beside the first line fragment of the line, so a line that wraps gets one number.
    private func drawLineNumbers(of block: NSRange, container: NSTextContainer, at origin: NSPoint) {
        let attrs: [NSAttributedString.Key: Any] = [.font: style.lineNumberFont, .foregroundColor: Theme.codeDelimiter]
        let rightEdge = container.lineFragmentPadding + style.codePadding + style.lineNumberDigitsWidth
        for (index, line, baseline) in lineNumbers(of: block) {
            let number = String(index) as NSString
            let width = number.size(withAttributes: attrs).width
            // On the code's baseline.
            let point = NSPoint(x: line.minX + rightEdge - width, y: baseline - style.lineNumberFont.ascender)
            number.draw(at: NSPoint(x: point.x + origin.x, y: point.y + origin.y), withAttributes: attrs)
        }
    }

    /// The numbered lines of the code panel `block`, each with its number, line fragment and
    /// baseline (in the container's coordinates). Blocks that meet share one panel, so the
    /// numbering starts again at each opening fence, and fences aren't numbered.
    func lineNumbers(of block: NSRange) -> [(number: Int, line: NSRect, baseline: CGFloat)] {
        guard let storage = textStorage else { return [] }
        let ns = storage.string as NSString
        var numbered: [(NSRange, Int)] = []
        var number = 0
        for para in ns.paragraphs(in: block) {
            if CodeParser.isFence(ns, LineParser.parse(storage, paragraphRange: para).droppingQuote) {
                number = 0
            } else {
                number += 1
                numbered.append((para, number))
            }
        }
        // An empty line's only glyph, its line break, sits below the baseline, so empty lines
        // use the offset of the block's first line (a fence, in the same font).
        let first = glyphIndexForCharacter(at: block.location)
        let usualOffset = first < numberOfGlyphs ? location(forGlyphAt: first).y : nil
        var result: [(number: Int, line: NSRect, baseline: CGFloat)] = []
        for (para, index) in numbered {
            let glyph = glyphIndexForCharacter(at: para.location)
            guard glyph < numberOfGlyphs else { continue }
            let line = lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
            guard line.height > 0, !isFolded(para.location) else { continue }
            let isEmpty = para.length == 0 || LineParser.isNewline(ns.character(at: para.location))
            let offset = isEmpty ? usualOffset ?? location(forGlyphAt: glyph).y : location(forGlyphAt: glyph).y
            result.append((index, line, line.minY + offset))
        }
        return result
    }

    /// The rounded backgrounds behind inline code, the highlights, and numbers seen by sums, in `rect` (the text view's
    /// coordinates). The text view draws these itself, before the text: drawn here, a run at the
    /// start of a line would lose the left edge of its background, which reaches past the text
    /// and so past the container the text view clips the text's drawing to.
    func drawSpanBackgrounds(in rect: NSRect, origin: NSPoint) {
        guard let storage = textStorage, storage.length > 0, let container = textContainers.first else { return }
        // Widened by the padding the backgrounds reach past their text, so redrawing just
        // beside a run (the caret blinking after it) still repaints its edge.
        let area = rect.insetBy(dx: -4, dy: 0).offsetBy(dx: -origin.x, dy: -origin.y)
        let glyphs = glyphRange(forBoundingRect: area, in: container)
        let charRange = characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        palette.codeBackground.setFill()
        for box in spanBoxes(of: .stInlineCode, in: charRange, at: origin) {
            NSBezierPath(roundedRect: box, xRadius: 3.5, yRadius: 3.5).fill()
        }
        drawHighlights(in: charRange, container: container, at: origin)
        drawNumberHighlights(in: charRange, container: container, at: origin)
    }

    /// The boxes around each run of text marked with `key`, one per line the run is on, in the
    /// text view's coordinates, padded 2 points either side.
    private func spanBoxes(of key: NSAttributedString.Key, in charRange: NSRange, at origin: NSPoint) -> [NSRect] {
        guard let storage = textStorage else { return [] }
        var boxes: [NSRect] = []
        let all = NSRange(location: 0, length: storage.length)
        storage.enumerateAttribute(key, in: charRange, options: []) { value, range, _ in
            guard value != nil, !self.isFolded(range.location) else { return }
            var span = NSRange()
            _ = storage.attribute(key, at: range.location, longestEffectiveRange: &span, in: all)
            boxes += self.textBoxes(for: span, at: origin).map { $0.insetBy(dx: -2, dy: 0) }
        }
        return boxes
    }

    /// The boxes around `span`'s text, one per line it's on, in the text view's coordinates. Each
    /// spans the text's font from ascender to descender around the baseline, so it's the same
    /// height whatever space the line keeps above or below it (the last line of a note keeps none).
    private func textBoxes(for span: NSRange, at origin: NSPoint) -> [NSRect] {
        guard let storage = textStorage, span.length > 0 else { return [] }
        var boxes: [NSRect] = []
        let font = storage.attribute(.font, at: span.location, effectiveRange: nil) as? NSFont ?? style.regular
        let spanGlyphs = glyphRange(forCharacterRange: span, actualCharacterRange: nil)
        enumerateLineFragments(forGlyphRange: spanGlyphs) { line, _, _, lineGlyphs, _ in
            let onLine = NSIntersectionRange(spanGlyphs, lineGlyphs)
            guard onLine.length > 0 else { return }
            // From the first glyph to the end of the last one's own advance, leaving out any
            // room kept after it.
            let last = NSMaxRange(onLine) - 1
            let lastChar = self.characterIndexForGlyph(at: last)
            let lastFont = storage.attribute(.font, at: lastChar, effectiveRange: nil) as? NSFont ?? font
            let minX = line.minX + self.location(forGlyphAt: onLine.location).x
            let maxX = line.minX + self.location(forGlyphAt: last).x + lastFont.advancement(forCGGlyph: self.cgGlyph(at: last)).width
            let baseline = line.minY + self.location(forGlyphAt: onLine.location).y
            let box = NSRect(x: minX, y: baseline - font.ascender, width: maxX - minX, height: font.ascender - font.descender)
            boxes.append(box.offsetBy(dx: origin.x, dy: origin.y))
        }
        return boxes
    }

    /// Highlighted text gets a highlighter-pen stroke behind it. Code, line breaks and blocks (images,
    /// widgets, tables) are never highlighted; link chips are. Like inline code, the strokes reach
    /// past their text, so they're drawn with `drawSpanBackgrounds`, outside the container's clip.
    private func drawHighlights(in charRange: NSRange, container: NSTextContainer, at origin: NSPoint) {
        guard let storage = textStorage else { return }
        let ns = storage.string as NSString
        // Whole runs, so a highlight that starts above what's being drawn still gets its ends right.
        var runs: [(NSRange, HighlightColor)] = []
        storage.enumerateAttribute(.stHighlight, in: charRange, options: []) { value, range, _ in
            guard let raw = value as? String, let color = HighlightColor(rawValue: raw) else { return }
            var full = NSRange()
            _ = storage.attribute(.stHighlight, at: range.location, longestEffectiveRange: &full,
                                  in: NSRange(location: 0, length: storage.length))
            if runs.last?.0 != full { runs.append((full, color)) }
        }
        guard !runs.isEmpty else { return }
        for (run, color) in runs {
            color.fill.setFill()
            // One piece per line, and none over code, blocks or folded text.
            var pieceStart: Int?
            func flush(_ end: Int) {
                guard let start = pieceStart else { return }
                pieceStart = nil
                // A stroke per line, ending at the last word on it rather than at the margin.
                let glyphs = glyphRange(forCharacterRange: NSRange(location: start, length: end - start), actualCharacterRange: nil)
                enumerateLineFragments(forGlyphRange: glyphs) { _, _, _, lineGlyphs, _ in
                    let piece = self.characterRange(forGlyphRange: NSIntersectionRange(lineGlyphs, glyphs), actualGlyphRange: nil)
                    var length = piece.length
                    while length > 0, let scalar = UnicodeScalar(ns.character(at: piece.location + length - 1)),
                          CharacterSet.whitespacesAndNewlines.contains(scalar) { length -= 1 }
                    guard length > 0 else { return }
                    for box in self.textBoxes(for: NSRange(location: piece.location, length: length), at: origin) {
                        NSBezierPath(roundedRect: box.insetBy(dx: -1.5, dy: 0), xRadius: 2.5, yRadius: 2.5).fill()
                    }
                }
            }
            for i in run.location..<NSMaxRange(run) {
                let attrs = storage.attributes(at: i, effectiveRange: nil)
                let attachment = attrs[.attachment]
                let skip = LineParser.isNewline(ns.character(at: i)) || attrs[.stInlineCode] != nil
                    || attrs[.stCodeBlock] != nil || attrs[.stFolded] != nil
                    || (attachment != nil && !(attachment is LinkChipAttachment))
                if skip { flush(i) } else if pieceStart == nil { pieceStart = i }
            }
            flush(NSMaxRange(run))
        }
    }

    /// How many thread lines the paragraph at `range` gets: one per indent level, if it's an
    /// indented plain paragraph (not a list item, heading or code), even one holding only
    /// tabs, that comes straight after another paragraph that isn't completely empty. Zero otherwise.
    func threadDepth(ofParagraph range: NSRange) -> Int {
        guard let storage = textStorage, range.location > 0, range.length > 0, !isFolded(range.location) else { return 0 }
        let ns = storage.string as NSString
        let prefix = LineParser.parse(storage, paragraphRange: range)
        guard prefix.indent > 0, prefix.marker == nil,
              storage.attribute(.stCodeBlock, at: range.location, effectiveRange: nil) == nil,
              HeadingParser.level(ns, prefix) == 0 else { return 0 }
        let previous = ns.paragraphRange(for: NSRange(location: range.location - 1, length: 0))
        // Only a truly empty line ends the thread; one holding just tabs carries it on.
        let text = ns.substring(with: previous).trimmingCharacters(in: .newlines)
        return text.isEmpty ? 0 : prefix.indent
    }

    /// The paragraph at `location`'s `IndentShift`.
    func indentShift(ofParagraphAt location: Int) -> IndentShift {
        guard let storage = textStorage, location < storage.length else { return IndentShift() }
        return NoteStyler.storedShift(storage, at: location)
    }

    /// Faint vertical lines to the left of indented plain paragraphs, one per level, joined
    /// up between consecutive paragraphs, like the threads of a forum's comments.
    private func drawThreadLines(in charRange: NSRange, container: NSTextContainer, at origin: NSPoint) {
        guard let storage = textStorage else { return }
        let ns = storage.string as NSString
        let width = Self.threadLineWidth
        var location = ns.paragraphRange(for: NSRange(location: charRange.location, length: 0)).location
        let end = NSMaxRange(charRange)
        var any = false
        while location < ns.length, location <= end {
            let paragraph = ns.paragraphRange(for: NSRange(location: location, length: 0))
            defer { location = NSMaxRange(paragraph) }
            let depth = threadDepth(ofParagraph: paragraph)
            guard depth > 0 else { continue }
            let glyphs = glyphRange(forCharacterRange: paragraph, actualCharacterRange: nil)
            guard glyphs.length > 0 else { continue }
            let first = lineFragmentRect(forGlyphAt: glyphs.location, effectiveRange: nil)
            let last = lineFragmentRect(forGlyphAt: NSMaxRange(glyphs) - 1, effectiveRange: nil)
            // Joined to the next paragraph's lines at the levels it has too; otherwise stopping
            // at the text rather than running on through the space below it.
            // (Hidden lines in between don't count: it's the next one shown.)
            var nextStart = NSMaxRange(paragraph)
            if isFolded(nextStart) {
                var hidden = NSRange()
                _ = storage.attribute(.stFolded, at: nextStart, longestEffectiveRange: &hidden, in: NSRange(location: 0, length: storage.length))
                nextStart = NSMaxRange(hidden)
            }
            let nextDepth = nextStart < ns.length
                ? threadDepth(ofParagraph: ns.paragraphRange(for: NSRange(location: nextStart, length: 0))) : 0
            // The bottom of the last line's text.
            let textBottom = last.minY + self.location(forGlyphAt: NSMaxRange(glyphs) - 1).y - self.style.regular.descender
            if !any {
                Theme.threadLine.setFill()
                any = true
                // Thread lines leave room around the chevrons showing.
                NSGraphicsContext.saveGraphicsState()
                let gaps = (firstTextView as? NoteTextView)?.threadGaps ?? []
                if !gaps.isEmpty {
                    let clip = NSBezierPath(rect: NSRect(x: -1e5, y: -1e5, width: 2e5, height: 2e5))
                    for gap in gaps { clip.appendRect(gap) }
                    clip.windingRule = .evenOdd
                    clip.addClip()
                }
            }
            let shift = indentShift(ofParagraphAt: paragraph.location)
            for level in 1...depth {
                let x = Self.threadLineCenter(level: level, shift: shift.threadOffset(level: level), lineStart: first.minX,
                                              container: container, style: self.style)
                let bottom = level <= nextDepth ? last.maxY : textBottom
                NSRect(x: x - width / 2, y: first.minY, width: width, height: bottom - first.minY)
                    .offsetBy(dx: origin.x, dy: origin.y).fill()
            }
        }
        if any { NSGraphicsContext.restoreGraphicsState() }
    }

    static let threadLineWidth: CGFloat = 1.5

    /// The middle of the thread line at indent `level`, from the left of the line fragment,
    /// `shift` levels further right, with the line's edges on whole points.
    static func threadLineCenter(level: Int, shift: Int, lineStart: CGFloat, container: NSTextContainer, style: NoteStyle) -> CGFloat {
        let x = lineStart + container.lineFragmentPadding + (CGFloat(level + shift) - 0.5) * style.indentWidth
        return (x - threadLineWidth / 2).rounded() + threadLineWidth / 2
    }

    /// Where a quote bar at indent `level` sits, `shift` levels further right, from the left of the line fragment.
    func quoteBarX(level: Int, shift: Int, container: NSTextContainer) -> CGFloat {
        container.lineFragmentPadding + CGFloat(level + shift) * style.indentWidth + (style.checkboxDiameter * 0.3).rounded()
    }

    var quoteBarWidth: CGFloat { max(2, (style.fontSize * 0.2).rounded()) }

    /// A bar to the left of each quote line, joined up through the quote. A line quoted inside
    /// another (indented deeper) gets the outer quote's bar as well as its own.
    private func drawQuoteBars(in charRange: NSRange, container: NSTextContainer, at origin: NSPoint) {
        guard textStorage != nil, let view = firstTextView as? NoteTextView else { return }
        let runs = view.quoteRuns(touching: charRange)
        guard !runs.isEmpty else { return }
        Theme.quoteBar.setFill()
        let width = quoteBarWidth
        for run in runs {
            let shown = run.lines.filter { !isFolded($0.start) }
            for (i, line) in shown.enumerated() {
                let glyphs = glyphRange(forCharacterRange: line.paragraphRange, actualCharacterRange: nil)
                guard glyphs.length > 0 else { continue }
                let first = lineFragmentRect(forGlyphAt: glyphs.location, effectiveRange: nil)
                let last = lineFragmentRect(forGlyphAt: NSMaxRange(glyphs) - 1, effectiveRange: nil)
                // The bottom of the last line's text, where the quote ends.
                let textBottom = last.minY + location(forGlyphAt: NSMaxRange(glyphs) - 1).y - style.regular.descender
                let nextIndent = i + 1 < shown.count ? shown[i + 1].indent : -1
                let shift = indentShift(ofParagraphAt: line.start)
                for level in run.base...max(run.base, line.indent) {
                    let bottom = level <= nextIndent ? last.maxY : textBottom
                    let x = first.minX + quoteBarX(level: level, shift: shift.quoteOffset(level: level), container: container)
                    NSRect(x: x, y: first.minY, width: width, height: bottom - first.minY)
                        .offsetBy(dx: origin.x, dy: origin.y).fill()
                }
            }
        }
    }

    // MARK: What widgets show
    // Kept here, from the widget engine's results, rather than as attributes of the text:
    // changing an attribute makes TextKit lay the text out again, and these change with every
    // edit. Each is in order, and refreshed (by `NoteTextView.refreshWidgets`) after every edit.

    /// The numbers sums see, with the sums that see each.
    var numberHighlights: [WidgetEngine.Highlight] = []
    /// The numbers math lines work with, and the empty slots waiting for one.
    var mathTerms: [WidgetEngine.Term] = []
    /// Each math answer's text, by the location of the character it's drawn after.
    var mathAnswers: [Int: String] = [:]

    /// Those of `items` (in order, not overlapping) that overlap `range`, found by binary search.
    static func overlapping<T>(_ items: [T], _ range: NSRange, _ itemRange: (T) -> NSRange) -> ArraySlice<T> {
        var low = 0, high = items.count
        while low < high {
            let mid = (low + high) / 2
            if NSMaxRange(itemRange(items[mid])) <= range.location { low = mid + 1 } else { high = mid }
        }
        var end = low
        while end < items.count, itemRange(items[end]).location < NSMaxRange(range) { end += 1 }
        return items[low..<end]
    }

    /// Where the sum under the pointer is, whose numbers are highlighted.
    var hoveredSum: Int?
    /// The sums that add up each math answer, by the answer's location.
    var answerSums: [Int: [Int]] = [:]

    /// The numbers the sum under the pointer adds up: a rounded patch in the accent color.
    private func drawNumberHighlights(in charRange: NSRange, container: NSTextContainer, at origin: NSPoint) {
        guard let storage = textStorage, let hoveredSum else { return }
        for highlight in Self.overlapping(numberHighlights, charRange, \.range) {
            let range = highlight.range
            guard highlight.sums.contains(hoveredSum), NSMaxRange(range) <= storage.length, !isFolded(range.location) else { continue }
            let glyphs = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            enumerateEnclosingRects(forGlyphRange: glyphs, withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0),
                                    in: container) { rect, _ in
                // Only around the text itself, not the space below the line.
                let font = storage.attribute(.font, at: range.location, effectiveRange: nil) as? NSFont ?? self.style.regular
                let top = self.lineFragmentRect(forGlyphAt: glyphs.location, effectiveRange: nil).minY
                    + self.location(forGlyphAt: glyphs.location).y - font.ascender
                let box = NSRect(x: rect.minX - 2, y: top - 1, width: rect.width + 4, height: font.ascender - font.descender + 2)
                    .offsetBy(dx: origin.x, dy: origin.y)
                WidgetColors.sumHighlight.setFill()
                NSBezierPath(roundedRect: box, xRadius: 3.5, yRadius: 3.5).fill()
            }
        }
    }

    /// The numbers math lines work with: a faint outline in the answers' color. An empty slot
    /// waiting for a number is a tinted box in its place.
    private func drawMathTerms(in charRange: NSRange, container: NSTextContainer, at origin: NSPoint) {
        guard let storage = textStorage else { return }
        for term in Self.overlapping(mathTerms, charRange, \.range) {
            let range = term.range, isSlot = term.isPlaceholder
            guard NSMaxRange(range) <= storage.length, !isFolded(range.location) else { continue }
            let glyphs = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            enumerateEnclosingRects(forGlyphRange: glyphs, withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0),
                                    in: container) { rect, _ in
                let font = storage.attribute(.font, at: range.location, effectiveRange: nil) as? NSFont ?? self.style.regular
                let line = self.lineFragmentRect(forGlyphAt: glyphs.location, effectiveRange: nil)
                let top = line.minY + self.location(forGlyphAt: glyphs.location).y - font.ascender
                // Kept inside the text's left edge, where the note clips its drawing.
                let left = max(rect.minX - 2, line.minX)
                var box = NSRect(x: left, y: top - 1, width: rect.maxX + 2 - left, height: font.ascender - font.descender + 2)
                    .offsetBy(dx: origin.x, dy: origin.y)
                if isSlot { box = box.insetBy(dx: 1.5, dy: 1) }
                let path = NSBezierPath(roundedRect: box.insetBy(dx: 0.5, dy: 0.5), xRadius: 3.5, yRadius: 3.5)
                path.lineWidth = 1
                if isSlot {
                    Theme.mathAnswer.withAlphaComponent(0.12).setFill()
                    path.fill()
                    Theme.mathAnswer.withAlphaComponent(0.7).setStroke()
                    path.setLineDash([2.5, 1.5], count: 2, phase: 0)
                } else {
                    Theme.mathAnswer.withAlphaComponent(0.35).setStroke()
                }
                path.stroke()
            }
        }
    }

    /// The math answer the note has selected, if any.
    var selectedAnswer: Int?

    /// How the answer drawn after the character at `location` is laid out, in container coordinates.
    func mathAnswerLayout(at location: Int) -> (rect: NSRect, text: String, attributes: [NSAttributedString.Key: Any])? {
        guard let storage = textStorage, location < storage.length, let container = textContainers.first,
              let answer = mathAnswers[location] else { return nil }
        let font = storage.attribute(.font, at: location, effectiveRange: nil) as? NSFont ?? style.regular
        let attrs = Self.answerAttributes(font: font)
        let size = (answer as NSString).size(withAttributes: attrs)
        // It goes in the room kept for it after the line's `=` (see `stMathAnswerRoom`): the
        // end of that room, less the answer's width, which lands a space after the `=`.
        var anchor = location
        let ns = storage.string as NSString
        let para = ns.paragraphRange(for: NSRange(location: location, length: 0))
        while anchor > para.location, storage.attribute(.stMathAnswerRoom, at: anchor, effectiveRange: nil) == nil { anchor -= 1 }
        let room = storage.attribute(.stMathAnswerRoom, at: anchor, effectiveRange: nil) as? CGFloat
        if room == nil { anchor = location }
        let glyph = glyphIndexForCharacter(at: anchor)
        guard glyph < numberOfGlyphs else { return nil }
        let line = lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        let baseline = line.minY + self.location(forGlyphAt: glyph).y
        let x: CGFloat
        if let room {
            let start = line.minX + self.location(forGlyphAt: glyph).x
            let advance = (ns.substring(with: NSRange(location: anchor, length: 1)) as NSString).size(withAttributes: [.font: font]).width
            x = start + advance + room - ceil(size.width)
        } else {
            let glyphRect = boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
            let gap = ns.character(at: location) == 0x20 ? 0 : Self.spaceWidth(font)
            x = glyphRect.maxX + gap
        }
        let rect = NSRect(x: x, y: baseline - font.ascender, width: ceil(size.width), height: ceil(size.height))
        return (rect, answer, attrs)
    }

    static func answerAttributes(font: NSFont) -> [NSAttributedString.Key: Any] {
        [.font: NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask), .foregroundColor: Theme.mathAnswer]
    }

    static func spaceWidth(_ font: NSFont) -> CGFloat { (" " as NSString).size(withAttributes: [.font: font]).width }

    /// The room an answer takes up after its `=`: a space, then the answer.
    static func answerWidth(_ answer: String, font: NSFont) -> CGFloat {
        spaceWidth(font) + ceil((answer as NSString).size(withAttributes: answerAttributes(font: font)).width)
    }

    /// Answers to math lines, drawn just after the line's last character. A selected answer
    /// sits on the selection color.
    private func drawMathAnswers(in charRange: NSRange, at origin: NSPoint) {
        for location in mathAnswers.keys.sorted() where NSLocationInRange(location, charRange) {
            guard !isFolded(location), let layout = mathAnswerLayout(at: location) else { continue }
            let rect = layout.rect.offsetBy(dx: origin.x, dy: origin.y)
            if location == selectedAnswer {
                let view = firstTextView
                let focused = view?.window?.isKeyWindow == true && view?.window?.firstResponder === view
                (focused ? NSColor.selectedTextBackgroundColor : NSColor.unemphasizedSelectedTextBackgroundColor).setFill()
                NSBezierPath(roundedRect: rect.insetBy(dx: -3, dy: -1), xRadius: 4, yRadius: 4).fill()
            } else if let hoveredSum, answerSums[location]?.contains(hoveredSum) == true {
                // An answer the sum under the pointer adds up, in place of the numbers in its line.
                WidgetColors.sumHighlight.setFill()
                NSBezierPath(roundedRect: rect.insetBy(dx: -2, dy: -1), xRadius: 3.5, yRadius: 3.5).fill()
            }
            (layout.text as NSString).draw(with: rect, options: [.usesLineFragmentOrigin], attributes: layout.attributes)
        }
    }

    /// An image selected on its own is outlined by its cell instead of highlighted.
    override func fillBackgroundRectArray(_ rectArray: UnsafePointer<NSRect>, count rectCount: Int,
                                          forCharacterRange charRange: NSRange, color: NSColor) {
        if charRange.length == 1, let storage = textStorage, charRange.location < storage.length,
           storage.attribute(.attachment, at: charRange.location, effectiveRange: nil) is ImageAttachment
            || storage.attribute(.attachment, at: charRange.location, effectiveRange: nil) is TableAttachment
            || (storage.attribute(.attachment, at: charRange.location, effectiveRange: nil) as? WidgetAttachment)?.block.kind == .checklist {
            return
        }
        super.fillBackgroundRectArray(rectArray, count: rectCount, forCharacterRange: charRange, color: color)
    }

    /// The marker's drawing box in text-container coordinates.
    func markerRect(forCharacterAt charIndex: Int) -> NSRect? {
        let glyphIndex = glyphIndexForCharacter(at: charIndex)
        guard glyphIndex < numberOfGlyphs else { return nil }
        let line = lineFragmentRect(forGlyphAt: glyphIndex, effectiveRange: nil, withoutAdditionalLayout: true)
        guard !line.isEmpty else { return nil }
        let glyph = location(forGlyphAt: glyphIndex)
        let d = style.checkboxDiameter
        if textStorage?.attribute(.attachment, at: charIndex, effectiveRange: nil) is ImageAttachment {
            // Beside an image, it's level with the image's top. (An attachment's glyph is at its cell's bottom.)
            let top = line.minY + glyph.y - attachmentSize(forGlyphAt: glyphIndex).height
            return NSRect(x: line.minX + glyph.x, y: (top + ImageBlock.padTop).rounded(), width: d, height: d)
        }
        // An empty line's newline isn't put on the baseline (it sits lower), so its baseline is where text would put it.
        let isEmptyLine = textStorage.map { LineParser.isNewline(($0.string as NSString).character(at: charIndex)) } ?? false
        let centerY = line.minY + (isEmptyLine ? style.textBaseline : glyph.y) - style.regular.capHeight / 2
        return NSRect(x: line.minX + glyph.x, y: (centerY - d / 2).rounded(), width: d, height: d)
    }

    /// In a marker's `stLineMarker` value: drawn faded, for a copy in a Done section.
    static let fadedMarker = 1 << 8
    /// In a `stLineMarker` value: the character it's on is a line's last tab, and its text (none) starts after it.
    static let markerAfter = 1 << 9

    private func draw(_ marker: Marker, indent: Int, faded: Bool = false, in box: NSRect) {
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        switch marker {
        case .bullet:
            let b = style.bulletDiameter
            let dot = NSRect(x: box.midX - b / 2, y: box.midY - b / 2, width: b, height: b)
            if indent % 2 == 0 {
                Theme.bullet.setFill()
                NSBezierPath(ovalIn: dot).fill()
            } else {
                Theme.bullet.setStroke()
                let ring = NSBezierPath(ovalIn: dot.insetBy(dx: 0.6, dy: 0.6))
                ring.lineWidth = 1.2
                ring.stroke()
            }
        case .unchecked, .checked:
            Self.drawCheckbox(checked: marker == .checked, faded: faded, paper: palette.paper, in: box)
        case .quote:
            break  // Quote bars are drawn with the background, joined up line to line.
        case .numbered:
            break  // Drawn by `drawNumlistLabel`, from its item.
        }
    }

    static func drawCheckbox(checked: Bool, faded: Bool = false, paper: NSColor, in box: NSRect) {
        let d = box.width
        guard checked else {
            let lineWidth = max(1.1, d / 13)
            let circle = NSBezierPath(ovalIn: box.insetBy(dx: lineWidth / 2, dy: lineWidth / 2))
            circle.lineWidth = lineWidth
            (faded ? Theme.checkedText : Theme.checkboxStroke).setStroke()
            return circle.stroke()
        }
        Theme.checkboxFill.setFill()
        NSBezierPath(ovalIn: box).fill()
        let check = NSBezierPath()
        check.move(to: NSPoint(x: box.minX + d * 0.28, y: box.minY + d * 0.52))
        check.line(to: NSPoint(x: box.minX + d * 0.44, y: box.minY + d * 0.67))
        check.line(to: NSPoint(x: box.minX + d * 0.73, y: box.minY + d * 0.35))
        check.lineWidth = max(1.4, d / 9)
        check.lineCapStyle = .round
        check.lineJoinStyle = .round
        paper.setStroke()
        check.stroke()
    }
}
