import AppKit
import GobyRust
import GobyCore

extension NoteTextView {
    // MARK: Headings

    /// The heading level of the paragraph holding the caret (or the selection's first line).
    var currentHeadingLevel: Int {
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: selectedRange().location)
        return isInCodeBlock(prefix) ? 0 : HeadingParser.level(ns, prefix)
    }

    /// What the title bar's text style picker offers, and shows for the caret's line.
    enum TextStyle: String, CaseIterable {
        case body = "Body", h1 = "H1", h2 = "H2", h3 = "H3", h4 = "H4", h5 = "H5", h6 = "H6", bullet = "Bullet", numlist = "Numbered List",
             checklist = "Checklist", codeBlock = "Code Block", quote = "Quote"

        /// What the title bar's button says while it's the line's style; the menu has the long names.
        var shortName: String {
            switch self {
            case .numlist: "Numlist"
            case .codeBlock: "Code"
            default: rawValue
            }
        }

        /// The heading level this style sets, or nil for anything but a heading.
        var headingLevel: Int? { rawValue.first == "H" ? Int(rawValue.dropFirst()) : nil }

        /// Whether a table's cell can have it.
        var fitsCell: Bool { ![.bullet, .numlist, .codeBlock].contains(self) }

        /// Whether a line of a checklist widget can have it.
        var fitsChecklist: Bool { [.body, .bullet, .checklist].contains(self) }
    }

    /// The text style of the caret's line (or the selection's first line).
    var currentTextStyle: TextStyle {
        if let style = editingTable?.currentStyle {
            return style.marker == .quote ? .quote : style.marker != nil ? .checklist : [.body, .h1, .h2, .h3, .h4, .h5, .h6][style.heading]
        }
        let prefix = linePrefix(containing: selectedRange().location)
        if isInCodeBlock(prefix) { return .codeBlock }
        switch prefix.marker {
        case .bullet: return .bullet
        case .numbered: return .numlist
        case .unchecked, .checked: return .checklist
        case .quote: return .quote
        case nil: return [.body, .h1, .h2, .h3, .h4, .h5, .h6][HeadingParser.level(ns, prefix)]
        }
    }

    /// Gives the selected lines `style`, by way of body text, so a heading doesn't become a bullet starting "# ".
    func applyTextStyle(_ style: TextStyle) {
        guard isEditable, style != currentTextStyle else { return }
        let names: [TextStyle: String] = [.body: "body", .bullet: "bullet", .numlist: "numbered", .checklist: "checklist", .codeBlock: "codeBlock", .quote: "quote"]
        let input = EditInput.setTextStyle(style: names[style] ?? "heading\(style.headingLevel!)")
        if let table = editingTable { return style.fitsCell ? table.setStyle(input, name: style.rawValue) : NSSound.beep() }
        perform(input, name: style.rawValue)
    }

    /// Puts the selected lines in a fenced code block, or takes the fences off the block the caret is in.
    @objc public func toggleCodeBlock(_ sender: Any?) {
        guard isEditable, editingTable == nil else { NSSound.beep(); return }
        perform(.toggleCodeBlock, name: "Code Block")
    }

    /// Menu and toolbar action: the sender's tag is the level, 0 for body text.
    @objc public func setHeading(_ sender: Any?) {
        let level = (sender as? NSMenuItem)?.tag ?? (sender as? NSControl)?.tag ?? 0
        applyHeading(level: level)
    }

    /// Makes every selected line a heading of `level` (0 for body text). Applying the level
    /// the lines already have turns them back into body text. List markers are replaced.
    public func applyHeading(level: Int) {
        guard (0...HeadingParser.maxLevel).contains(level) else { return }
        if let table = editingTable {
            return table.setStyle(.setHeading(level: UInt8(level)), name: level == 0 || table.currentStyle.heading == level ? "Body Text" : "Heading")
        }
        let prefixes = selectedPrefixes.filter { !isInCodeBlock($0) && !CodeParser.isFence(ns, $0) }
        guard !prefixes.isEmpty else { NSSound.beep(); return }
        let off = level == 0 || prefixes.allSatisfy { $0.heading == level }
        perform(.setHeading(level: UInt8(level)), name: off ? "Body Text" : "Heading")
    }

    public override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        if item.action == #selector(copy(_:)), selectedAnswer != nil { return true }
        if hasExtraCursors, item.action == #selector(copy(_:)) || item.action == #selector(cut(_:)) {
            return !copyRanges.isEmpty && (item.action == #selector(copy(_:)) || isEditable)
        }
        return validateFormatItem(item) ?? super.validateUserInterfaceItem(item)
    }

    public override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if item.action == #selector(breakOutToNewNote(_:)) { return isEditable && !copyRanges.isEmpty }
        if item.action == #selector(copy(_:)), selectedAnswer != nil { return true }
        if hasExtraCursors, item.action == #selector(copy(_:)) || item.action == #selector(cut(_:)) {
            return !copyRanges.isEmpty && (item.action == #selector(copy(_:)) || isEditable)
        }
        return validateFormatItem(item) ?? super.validateMenuItem(item)
    }

    /// Where ⌘C puts a selected math answer. Checks swap in a private pasteboard.
    nonisolated(unsafe) static var answerPasteboard: NSPasteboard = .general

    /// With a math answer selected, copies the answer.
    public override func copy(_ sender: Any?) {
        if hasExtraCursors, selectedAnswer == nil {
            if !copyAtCursors(to: .general) { NSSound.beep() }
            return
        }
        guard let answer = selectedAnswerText else { return super.copy(sender) }
        let pboard = Self.answerPasteboard
        pboard.clearContents()
        pboard.setString(answer, forType: .string)
    }

    public override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        updateClipboardWatch()
        updateImageAnimation()
        readerContents.update()
    }

    /// The caret stays out of sight while an answer is selected. While bold is on it's thicker,
    /// while italic is on it leans like italic text does, while strikethrough is on a small ~
    /// crosses its middle, and while highlighting is on a dot of the highlight's color hangs from its foot.
    public override func drawInsertionPoint(in rect: NSRect, color: NSColor, turnedOn flag: Bool) {
        let on = flag && selectedAnswer == nil
        lastCaretWidth = rect.width
        // At the end of a collapsed line, the caret is drawn before its ellipsis, or after it
        // when it's just past it.
        if selectedRanges.count == 1, !hasExtraCursors, selectedRange().length == 0, !foldedRanges.isEmpty,
           let section = collapsedSection(endingAt: selectedRange().location),
           let ellipsis = ellipsisRect(forParagraph: section.paragraph) {
            let gap = Self.ellipsisGap(style.regular)
            var moved = rect
            moved.origin.x = caretPastEllipsis ? ellipsis.maxX + gap : ellipsis.minX - gap - rect.width / 2
            let shape = caretShape
            super.drawInsertionPoint(in: rect, color: color, turnedOn: false)
            caretOverlay.caret = on ? CaretOverlayView.Caret(rect: moved, color: color, bold: shape.bold, italic: shape.italic,
                                                             highlight: shape.highlight, strikethrough: shape.strikethrough) : nil
            return
        }
        extraCaretsView.textViewDrewCaret(in: rect, on: on)
        let shape = caretShape
        guard on, shape.isShaped else {
            caretOverlay.caret = nil
            return super.drawInsertionPoint(in: rect, color: color, turnedOn: on)
        }
        super.drawInsertionPoint(in: rect, color: color, turnedOn: false)
        caretOverlay.caret = CaretOverlayView.Caret(rect: rect, color: color, bold: shape.bold, italic: shape.italic,
                                                    highlight: shape.highlight, strikethrough: shape.strikethrough)
    }

    /// Whatever is typed next: bold, italic, highlighted, struck through, or any mix.
    struct CaretShape: Equatable {
        var bold = false
        var italic = false
        var highlight: HighlightColor?
        var strikethrough = false

        /// Whether the caret looks any different from a regular one.
        var isShaped: Bool { bold || italic || highlight != nil || strikethrough }
    }

    var caretShape: CaretShape {
        guard selectedRange().length == 0, selectedRanges.count == 1 else { return CaretShape() }
        let attrs = typingAttributes
        return CaretShape(bold: attrs[.stBold] != nil, italic: attrs[.stItalic] != nil,
                          highlight: (attrs[.stHighlight] as? String).flatMap(HighlightColor.init(rawValue:)),
                          strikethrough: attrs[.stStrikethrough] != nil)
    }

    /// How far an italic caret leans: about the slant of the system font's italic.
    static let caretSlant: CGFloat = 0.2

    /// The caret drawn in `rect` (a regular caret's rectangle, in this flipped view), made
    /// `boldening` points thicker when it's bold.
    /// How much thicker than a regular caret a bold one is.
    static let caretBoldening: CGFloat = 1.5

    static func caretPath(in rect: NSRect, bold: Bool, italic: Bool, boldening: CGFloat = caretBoldening) -> NSBezierPath {
        let regular = max(rect.width, 1)
        let width = bold ? regular + boldening : regular
        // The lean pivots on the caret's middle, so it stays centred on the gap between letters.
        let lean = italic ? rect.height * caretSlant / 2 : 0
        let x = rect.midX - width / 2
        let path = NSBezierPath()
        path.move(to: NSPoint(x: x + lean, y: rect.minY))
        path.line(to: NSPoint(x: x + lean + width, y: rect.minY))
        path.line(to: NSPoint(x: x - lean + width, y: rect.maxY))
        path.line(to: NSPoint(x: x - lean, y: rect.maxY))
        path.close()
        return path
    }

    /// The ~ across a struck-through caret in `rect`: one wave, centred on the caret's middle
    /// (which an italic caret's lean pivots on), and level however the caret leans. It's stroked
    /// at the caret's width, so it's thicker when the caret is bold.
    static func caretSquigglePath(in rect: NSRect, bold: Bool, boldening: CGFloat = caretBoldening) -> NSBezierPath {
        let width = rect.height * 0.5
        let rise = rect.height * 0.09
        let path = NSBezierPath()
        let steps = 24
        for step in 0...steps {
            let t = CGFloat(step) / CGFloat(steps)
            // Up then down, like a ~ (y grows downwards in this flipped view).
            let point = NSPoint(x: rect.midX - width / 2 + width * t, y: rect.midY - rise * sin(2 * .pi * t))
            step == 0 ? path.move(to: point) : path.line(to: point)
        }
        path.lineWidth = max(rect.width, 1) + (bold ? boldening : 0)
        path.lineCapStyle = .round
        path.lineJoinStyle = .round
        return path
    }

    /// How wide the dot under a highlighting caret is, border included.
    static let caretDotDiameter: CGFloat = 7

    /// The dot under a highlighting caret in `rect`: centred under the caret's foot (which an
    /// italic caret's lean moves left), its top border running into the caret so they read as one.
    static func caretDotRect(in rect: NSRect, italic: Bool) -> NSRect {
        let lean = italic ? rect.height * caretSlant / 2 : 0
        let border = max(rect.width, 1)
        let d = caretDotDiameter
        return NSRect(x: rect.midX - lean - d / 2, y: rect.maxY - border, width: d, height: d)
    }

    private func validateFormatItem(_ item: NSValidatedUserInterfaceItem) -> Bool? {
        // Bold, italic and code apply to the cell being edited, or the selected cells.
        if let table = editingTable, let valid = table.validateFormatItem(item) { return valid }
        guard let valid = validateNoteFormatItem(item) else { return nil }
        // A checklist widget has checklist lines, bullets and body text only.
        if checklist != nil, [#selector(setHeading(_:)), #selector(toggleNumberedList(_:)), #selector(toggleQuote(_:))].contains(item.action) { return false }
        // While a table's cell is being edited, the note's other formatting doesn't apply.
        return editingTable == nil && valid
    }

    private func validateNoteFormatItem(_ item: NSValidatedUserInterfaceItem) -> Bool? {
        if let valid = validateHighlightItem(item) { return valid }
        switch item.action {
        case #selector(toggleBold(_:)):
            (item as? NSMenuItem)?.state = isActive(.stBold) ? .on : .off
            return isEditable && canStyleSelection
        case #selector(toggleItalic(_:)):
            (item as? NSMenuItem)?.state = isActive(.stItalic) ? .on : .off
            return isEditable && canStyleSelection
        case #selector(clearFormatting(_:)):
            return isEditable && canClearFormatting
        case #selector(toggleStrikethrough(_:)):
            (item as? NSMenuItem)?.state = isActive(.stStrikethrough) ? .on : .off
            return isEditable && canStyleSelection
        case #selector(toggleCode(_:)):
            (item as? NSMenuItem)?.state = isSelectionCode ? .on : .off
            return isEditable && canStyleSelection
        case #selector(setHeading(_:)):
            if let menuItem = item as? NSMenuItem { menuItem.state = currentHeadingLevel == menuItem.tag ? .on : .off }
            return isEditable
        case #selector(toggleChecked(_:)), #selector(toggleCheckedWithChildren(_:)):
            return isEditable && selectedPrefixes.contains { $0.marker?.isCheckbox == true }
        case #selector(toggleChecklistWidget(_:)):
            (item as? NSMenuItem)?.title = checklist == nil ? "Make Checklist Widget" : "Dissolve Checklist Widget"
            return isEditable && (checklist != nil || selectedPrefixes.contains { $0.marker?.isCheckbox == true })
        case #selector(insertLink(_:)):
            return isEditable && !isSelectionInCode
        case #selector(showMathOperations(_:)):
            return mathOperationTarget != nil
        case #selector(paste(_:)) where isEditable && ImagePasteboard.hasImages(Self.imagePasteboard):
            return true
        case #selector(toggleQuote(_:)):
            (item as? NSMenuItem)?.state = isEditable && !selectedPrefixes.isEmpty
                && selectedPrefixes.allSatisfy { $0.isQuote && !isInCodeBlock($0) } ? .on : .off
            return isEditable
        // (Each pattern its own `where`: one after both applies to the second only.)
        case #selector(indentLines(_:)) where (item as? NSMenuItem)?.tag == MainMenu.arrowIndentTag,
             #selector(outdentLines(_:)) where (item as? NSMenuItem)?.tag == MainMenu.arrowIndentTag:
            return isEditable && Settings.shared.tabKey == .typesTab
        case #selector(toggleBulletList(_:)), #selector(toggleChecklist(_:)), #selector(toggleNumberedList(_:)),
             #selector(indentLines(_:)), #selector(outdentLines(_:)),
             #selector(moveLinesUp(_:)), #selector(moveLinesDown(_:)):
            return isEditable
        default:
            return nil
        }
    }
}
