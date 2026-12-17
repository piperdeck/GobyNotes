import AppKit
import SticklerCore
import SticklerRust

// Bold, italic, strikethrough and code in table cells, and copying and pasting cells with their formatting.
//
// A cell's formatting is kept as flags on its text (`.stBold`, `.stItalic`, any kind listed in
// `CellFormatting.kinds`), exactly as in a note's text; fonts and colors are derived from them.
// Inline code is backticks in the text, as in a note.

// MARK: - Formatting the cell being edited

extension TableCellEditor {
    private var all: NSRange { NSRange(location: 0, length: (string as NSString).length) }

    /// The inline code spans in the cell's text, backticks included.
    var codeSpans: [NSRange] { CodeParser.inlineSpans(string as NSString, in: all) }

    /// The parts of `range` that aren't code.
    func textOutsideCode(_ range: NSRange) -> [NSRange] { CodeParser.outside(codeSpans, in: range) }

    /// The code span a caret at `location` would type into.
    private func codeContaining(_ location: Int) -> NSRange? {
        codeSpans.first { location > $0.location && location < NSMaxRange($0) }
    }

    var isCaretInCode: Bool { codeContaining(selectedRange().location) != nil }

    /// Whether the selection (or the caret) is within code.
    var isSelectionCode: Bool {
        let sel = selectedRange()
        guard let code = codeContaining(sel.location) ?? codeContaining(sel.location + 1) else { return false }
        return sel.location >= code.location && NSMaxRange(sel) <= NSMaxRange(code)
    }

    private func isApplied(_ key: NSAttributedString.Key, in ranges: [NSRange]) -> Bool {
        guard let textStorage else { return false }
        var all = true
        for range in ranges {
            textStorage.enumerateAttribute(key, in: range, options: []) { value, _, stop in
                if value == nil { all = false; stop.pointee = true }
            }
        }
        return all
    }

    /// Whether `key` applies to the selected text outside code, or (with nothing selected) to
    /// what's typed next.
    func isFormatActive(_ key: NSAttributedString.Key) -> Bool {
        let sel = selectedRange()
        if sel.length == 0 { return !isCaretInCode && typingAttributes[key] != nil }
        let ranges = textOutsideCode(sel)
        return !ranges.isEmpty && isApplied(key, in: ranges)
    }

    /// Whether bold and italic can apply: some of the selection is outside code.
    var canFormatSelection: Bool {
        let sel = selectedRange()
        return sel.length == 0 ? !isCaretInCode : !textOutsideCode(sel).isEmpty
    }

    /// Turns `key` on or off for the selected text (skipping code, which is never bold or
    /// italic), or for what's typed next.
    func toggleFormat(_ key: NSAttributedString.Key, actionName: String) {
        guard isEditable, textStorage != nil else { return }
        let sel = selectedRange()
        if sel.length == 0 {
            if isCaretInCode { return NSSound.beep() }
            var attrs = typingAttributes
            attrs[key] = attrs[key] == nil ? true : nil
            typingAttributes = attrs
            return refreshFormattingControls()
        }
        table?.toggleFormat(key, actionName: actionName)
    }

    /// Sets `key` to `value` (nil takes it off) across `ranges`, as an undoable step of its own.
    private func setFormat(_ key: NSAttributedString.Key, to value: Any?, in ranges: [NSRange], actionName: String) {
        guard let textStorage, !ranges.isEmpty else { return }
        let whole = ranges.dropFirst().reduce(ranges[0]) { NSUnionRange($0, $1) }
        separateEdit(actionName) {
            guard shouldChangeText(in: whole, replacementString: nil) else { return }
            textStorage.beginEditing()
            for range in ranges {
                if let value {
                    textStorage.addAttribute(key, value: value, range: range)
                } else {
                    textStorage.removeAttribute(key, range: range)
                }
            }
            textStorage.endEditing()
            didChangeText()
        }
        refreshFormattingControls()
    }

    /// Clear Formatting: takes bold, italic, strikethrough and highlighting off the selected text,
    /// or with nothing selected, off what's typed next.
    func clearFormatting() {
        guard isEditable else { return }
        let sel = selectedRange()
        guard sel.length > 0 else {
            var attrs = typingAttributes
            NoteTextView.clearableKeys.forEach { attrs[$0] = nil }
            typingAttributes = attrs
            return refreshFormattingControls()
        }
        if table?.perform(.clearFormatting, name: "Clear Formatting", alone: true) != true { NSSound.beep() }
    }

    /// Whether Clear Formatting has anything to take off: in the selection, or for what's typed next.
    var hasClearableFormatting: Bool {
        let sel = selectedRange()
        guard sel.length > 0 else { return NoteTextView.clearableKeys.contains { typingAttributes[$0] != nil } }
        guard let textStorage else { return false }
        return NoteTextView.clearableKeys.contains { key in
            var found = false
            textStorage.enumerateAttribute(key, in: sel, options: []) { value, _, stop in
                if value != nil { found = true; stop.pointee = true }
            }
            return found
        }
    }

    // MARK: Highlights

    /// The highlight typed text gets, if highlighting is on.
    var typingHighlight: HighlightColor? {
        (typingAttributes[.stHighlight] as? String).flatMap(HighlightColor.init(rawValue:))
    }

    private func setTypingHighlight(_ color: HighlightColor?) {
        var attrs = typingAttributes
        attrs[.stHighlight] = color?.rawValue
        typingAttributes = attrs
        refreshFormattingControls()
    }

    private func highlightRun(at index: Int) -> NSRange? { textStorage?.highlightRun(at: index) }

    /// What a highlight color applies to, as in a note: the selection outside code, or with
    /// only a caret, the highlight it's in (or right at the end of).
    var highlightTargets: [NSRange] {
        let sel = selectedRange()
        if sel.length > 0 { return textOutsideCode(sel) }
        for index in [sel.location, sel.location - 1] {
            if let run = highlightRun(at: index) { return textOutsideCode(run) }
        }
        return []
    }

    /// The color all of `ranges` is highlighted in, if it's all one.
    func uniformHighlightColor(in ranges: [NSRange]) -> HighlightColor? { textStorage?.uniformHighlightColor(in: ranges) }

    /// Whether any of `ranges` is highlighted.
    func hasHighlight(in ranges: [NSRange]) -> Bool {
        guard let textStorage else { return false }
        return ranges.contains { range in
            var found = false
            textStorage.enumerateAttribute(.stHighlight, in: range, options: []) { value, _, stop in
                if value != nil { found = true; stop.pointee = true }
            }
            return found
        }
    }

    /// ⇧⌘H: highlights the selection in the current color, or takes the highlight off if it's
    /// all highlighted already; with nothing selected, highlighting turns on or off for what's typed next.
    func toggleHighlight() {
        guard isEditable else { return }
        let sel = selectedRange()
        if sel.length == 0 {
            if isCaretInCode { return NSSound.beep() }
            return setTypingHighlight(typingHighlight == nil ? NoteTextView.highlightColor : nil)
        }
        let ranges = textOutsideCode(sel)
        if ranges.isEmpty { return NSSound.beep() }
        let turnOn = !isApplied(.stHighlight, in: ranges)
        setFormat(.stHighlight, to: turnOn ? NoteTextView.highlightColor.rawValue : nil, in: ranges,
                  actionName: turnOn ? "Highlight" : "Remove Highlight")
    }

    /// Highlights the selection (or recolors the highlight the caret is in) in `color`, or with
    /// nothing to apply it to, highlights what's typed next. Nil takes the highlight off.
    func setHighlight(_ color: HighlightColor?) {
        guard isEditable else { return }
        let ranges = highlightTargets
        if ranges.isEmpty {
            if color != nil, isCaretInCode || selectedRange().length > 0 { return NSSound.beep() }
            return setTypingHighlight(color)
        }
        setFormat(.stHighlight, to: color?.rawValue, in: ranges, actionName: color == nil ? "Remove Highlight" : "Highlight")
    }

    /// Makes `change` an undoable step of its own, named `actionName`, rather than part of the
    /// cell's typing.
    private func separateEdit(_ actionName: String, _ change: () -> Void) {
        table?.commitSession()
        change()
        table?.textView?.undoManager?.setActionName(actionName)
        table?.commitSession()
    }
}

// MARK: - Formatting a table

extension TableView {
    /// Bold, italic or the like on or off: for the selection in the cell being edited (or what's
    /// typed next), or for all the text of the selected cells.
    func toggleFormat(_ key: NSAttributedString.Key, actionName: String) {
        // With nothing selected, it's for what's typed next.
        if active != nil, cellCursorsWithPrimary().cursors.allSatisfy({ $0.range.length == 0 }) {
            return editor.toggleFormat(key, actionName: actionName)
        }
        guard let kind = CellFormatting.kinds.first(where: { $0.key == key })?.name else { return }
        setStyle(.toggleFormat(kind: kind), name: actionName)
    }

    /// ⇧⌘H: the highlight on or off, for the selection in the cell being edited (or what's typed
    /// next), or for all the text of the selected cells.
    func toggleHighlight() {
        if let targets = cellCursorTargets() {
            return setHighlight(isApplied(.stHighlight, at: targets) ? nil : NoteTextView.highlightColor)
        }
        if active != nil { return editor.toggleHighlight() }
        setSelectedCellsHighlight(isFormatActive(.stHighlight) ? nil : NoteTextView.highlightColor)
    }

    /// Highlights in `color` (nil: takes the highlight off) the selection in the cell being
    /// edited, or all the text of the selected cells.
    func setHighlight(_ color: HighlightColor?) {
        if let targets = cellCursorTargets() {
            return formatAtCellCursors(targets, actionName: color == nil ? "Remove Highlight" : "Highlight") { text, range in
                if let color { text.addAttribute(.stHighlight, value: color.rawValue, range: range) } else { text.removeAttribute(.stHighlight, range: range) }
            }
        }
        if active != nil { return editor.setHighlight(color) }
        setSelectedCellsHighlight(color)
    }

    private func setSelectedCellsHighlight(_ color: HighlightColor?) {
        guard let selection = cellSelection else { return }
        update(color == nil ? "Remove Highlight" : "Highlight") { content in
            for (row, column) in Self.cells(of: selection, in: content) {
                let text = NSMutableAttributedString(attributedString: content.attributedText(row: row, column: column))
                for range in Self.textOutsideCode(text.string) {
                    if let color {
                        text.addAttribute(.stHighlight, value: color.rawValue, range: range)
                    } else {
                        text.removeAttribute(.stHighlight, range: range)
                    }
                }
                content.setText(text, row: row, column: column)
            }
        }
        needsDisplay = true
    }

    /// The color everything the highlight colors apply to is highlighted in, if it's all one:
    /// in the cell being edited (or what's typed next there), or in the selected cells.
    var currentHighlightColor: HighlightColor? {
        if active != nil {
            let targets = editor.highlightTargets
            return targets.isEmpty ? editor.typingHighlight : editor.uniformHighlightColor(in: targets)
        }
        guard let selection = cellSelection else { return nil }
        var found: HighlightColor?
        for (row, column) in Self.cells(of: selection, in: content) {
            let text = content.attributedText(row: row, column: column)
            for range in Self.textOutsideCode(text.string) {
                var mixed = false
                text.enumerateAttribute(.stHighlight, in: range, options: []) { value, _, stop in
                    guard let raw = value as? String, let color = HighlightColor(rawValue: raw), found == nil || found == color else {
                        mixed = true
                        stop.pointee = true
                        return
                    }
                    found = color
                }
                if mixed { return nil }
            }
        }
        return found
    }

    /// Whether there's a highlight for Remove Highlight to take off.
    var hasHighlightToRemove: Bool {
        if active != nil {
            let targets = editor.highlightTargets
            return targets.isEmpty ? editor.typingHighlight != nil : editor.hasHighlight(in: targets)
        }
        guard let selection = cellSelection else { return false }
        return Self.cells(of: selection, in: content).contains { row, column in
            CellFormatting.kinds.contains { $0.key == .stHighlight && !content.formatting[row][column][$0.name].isEmpty }
        }
    }

    /// Clear Formatting: for the selection in the cell being edited (or what's typed next), or
    /// for all the text of the selected cells.
    func clearFormatting() {
        if active != nil, cellCursorsWithPrimary().cursors.allSatisfy({ $0.range.length == 0 }) { return editor.clearFormatting() }
        setStyle(.clearFormatting, name: "Clear Formatting")
    }

    // MARK: Several cursors

    /// With several cursors, the text each one selects, outside code, cell by cell; nil when
    /// there's just the one cursor, or none of them selects any text.
    func cellCursorTargets() -> [(cell: Cell, ranges: [NSRange])]? {
        guard active != nil, hasExtraCursors else { return nil }
        var targets: [(cell: Cell, ranges: [NSRange])] = []
        for c in cellCursorsWithPrimary().cursors where c.range.length > 0 {
            let text = c.cell == active ? editor.string : content.cells[c.cell.row][c.cell.column]
            let ranges = Self.textOutsideCode(text).map { NSIntersectionRange($0, c.range) }.filter { $0.length > 0 }
            if ranges.isEmpty { continue }
            if let i = targets.firstIndex(where: { $0.cell == c.cell }) { targets[i].ranges += ranges } else { targets.append((c.cell, ranges)) }
        }
        return targets.isEmpty ? nil : targets
    }

    /// Whether every character of `targets` has `key`.
    private func isApplied(_ key: NSAttributedString.Key, at targets: [(cell: Cell, ranges: [NSRange])]) -> Bool {
        targets.allSatisfy { cell, ranges in
            let text: NSAttributedString = cell == active ? (editor.textStorage ?? NSAttributedString())
                                                          : content.attributedText(row: cell.row, column: cell.column)
            return ranges.allSatisfy { range in
                var all = true
                text.enumerateAttribute(key, in: range, options: []) { value, _, stop in
                    if value == nil { all = false; stop.pointee = true }
                }
                return all
            }
        }
    }

    /// Changes the formatting of each of `targets` with `change`, as one undoable step, keeping the cursors.
    private func formatAtCellCursors(_ targets: [(cell: Cell, ranges: [NSRange])], actionName: String,
                                     _ change: (NSMutableAttributedString, NSRange) -> Void) {
        let (cursors, primary) = cellCursorsWithPrimary()
        update(actionName) { content in
            for (cell, ranges) in targets {
                let text = NSMutableAttributedString(attributedString: content.attributedText(row: cell.row, column: cell.column))
                ranges.forEach { change(text, $0) }
                content.setText(text, row: cell.row, column: cell.column)
            }
        }
        setCellCursors(cursors, primary: primary)
        editor.refreshFormattingControls()
        needsDisplay = true
    }

    /// Whether Clear Formatting has anything to take off.
    var hasClearableFormatting: Bool {
        if active != nil { return editor.hasClearableFormatting }
        guard let selection = cellSelection else { return false }
        let keys = Set(NoteTextView.clearableKeys)
        return Self.cells(of: selection, in: content).contains { row, column in
            CellFormatting.kinds.contains { keys.contains($0.key) && !content.formatting[row][column][$0.name].isEmpty }
        }
    }

    /// Code on or off: in the cell being edited, as in a note; for selected cells, each cell's
    /// whole text becomes code, or (when all of them already are) stops being code.
    func toggleCode() {
        setStyle(.toggleCode, name: "Code")
    }

    func isFormatActive(_ key: NSAttributedString.Key) -> Bool {
        if let targets = cellCursorTargets() { return isApplied(key, at: targets) }
        if active != nil { return editor.isFormatActive(key) }
        guard let selection = cellSelection else { return false }
        var sawText = false
        for (row, column) in Self.cells(of: selection, in: content) {
            let text = content.attributedText(row: row, column: column)
            for range in Self.textOutsideCode(text.string) {
                sawText = true
                var all = true
                text.enumerateAttribute(key, in: range, options: []) { value, _, stop in
                    if value == nil { all = false; stop.pointee = true }
                }
                if !all { return false }
            }
        }
        return sawText
    }

    var canFormatSelection: Bool {
        if active != nil { return editor.canFormatSelection }
        guard let selection = cellSelection else { return false }
        return Self.cells(of: selection, in: content).contains { !Self.textOutsideCode(content.cells[$0.0][$0.1]).isEmpty }
    }

    /// Whether the selection in the cell is code, or every selected cell (with text) is all code.
    var isSelectionCode: Bool {
        if active != nil { return editor.isSelectionCode }
        guard let selection = cellSelection else { return false }
        let texts = Self.cells(of: selection, in: content).map { content.cells[$0.0][$0.1] }.filter { !$0.isEmpty }
        return !texts.isEmpty && texts.allSatisfy { Self.wholeCodeSpan($0) != nil }
    }

    /// Validates Bold, Italic, Strikethrough, Code, Clear Formatting and the highlight items for
    /// the table; nil for other items.
    func validateFormatItem(_ item: NSValidatedUserInterfaceItem) -> Bool? {
        let editable = textView?.isEditable == true
        switch item.action {
        case #selector(NoteTextView.toggleBold(_:)):
            (item as? NSMenuItem)?.state = isFormatActive(.stBold) ? .on : .off
            return editable && canFormatSelection
        case #selector(NoteTextView.toggleItalic(_:)):
            (item as? NSMenuItem)?.state = isFormatActive(.stItalic) ? .on : .off
            return editable && canFormatSelection
        case #selector(NoteTextView.toggleStrikethrough(_:)):
            (item as? NSMenuItem)?.state = isFormatActive(.stStrikethrough) ? .on : .off
            return editable && canFormatSelection
        case #selector(NoteTextView.clearFormatting(_:)):
            return editable && hasClearableFormatting
        case #selector(NoteTextView.toggleCode(_:)):
            (item as? NSMenuItem)?.state = isSelectionCode ? .on : .off
            return editable
        case #selector(NoteTextView.setHeading(_:)):
            (item as? NSMenuItem)?.state = currentStyle.heading == item.tag ? .on : .off
            return editable
        case #selector(NoteTextView.toggleChecklist(_:)):
            return editable
        case #selector(NoteTextView.toggleQuote(_:)):
            (item as? NSMenuItem)?.state = currentStyle.marker == .quote ? .on : .off
            return editable
        case #selector(NoteTextView.toggleChecked(_:)):
            return editable && currentStyle.marker?.isCheckbox == true
        case #selector(NoteTextView.toggleHighlight(_:)):
            (item as? NSMenuItem)?.state = isFormatActive(.stHighlight) ? .on : .off
            return editable && canFormatSelection
        case #selector(NoteTextView.setHighlightColor(_:)):
            guard let menuItem = item as? NSMenuItem else { return editable }
            menuItem.state = currentHighlightColor?.rawValue == menuItem.representedObject as? String ? .on : .off
            return editable && canFormatSelection
        case #selector(NoteTextView.removeHighlight(_:)):
            return editable && hasHighlightToRemove
        default:
            return nil
        }
    }

    private static func cells(of selection: CellRange, in content: TableContent) -> [(Int, Int)] {
        selection.rows.filter { $0 < content.rowCount }.flatMap { row in
            selection.columns.filter { $0 < content.columnCount }.map { (row, $0) }
        }
    }

    /// The parts of a cell's text that aren't code.
    private static func textOutsideCode(_ text: String) -> [NSRange] {
        let all = NSRange(location: 0, length: (text as NSString).length)
        return CodeParser.outside(CodeParser.inlineSpans(text as NSString, in: all), in: all)
    }

    /// The code span that is a cell's whole text, if it is one.
    private static func wholeCodeSpan(_ text: String) -> NSRange? {
        let ns = text as NSString
        let whole = NSRange(location: 0, length: ns.length)
        return CodeParser.inlineSpans(ns, in: whole).first { $0 == whole }
    }
}

// MARK: - Copy and paste

/// What can be pasted into a table: cells copied from a table, with their formatting, or text
/// (from a note or another app, with its bold and italic).
enum TableClip {
    case cells(TableContent)
    case text(NSAttributedString, plain: Bool)

    /// Cells copied from a table: their text and formatting, as JSON.
    static let type = NSPasteboard.PasteboardType("app.stickler.table-cells")
    static let readableTypes: [NSPasteboard.PasteboardType] = [type] + NoteDocument.readableTypes
    static let writableTypes: [NSPasteboard.PasteboardType] = [type, NoteDocument.noteFragmentType, .rtf, .string]

    /// Whether `pboard` holds cells copied from a table.
    static func hasCells(_ pboard: NSPasteboard) -> Bool { pboard.availableType(from: [type]) != nil }

    static func read(from pboard: NSPasteboard, types: [NSPasteboard.PasteboardType] = readableTypes) -> TableClip? {
        guard let type = pboard.availableType(from: types) else { return nil }
        if type == Self.type {
            guard let data = pboard.data(forType: type), var cells = try? JSONDecoder().decode(TableContent.self, from: data)
            else { return nil }
            cells.normalize()
            return .cells(cells)
        }
        guard let s = NoteDocument.read(from: pboard, type: type) else { return nil }
        // Links become their Markdown, tables theirs and widgets their names; images are left out.
        let text = NSMutableAttributedString(attributedString:
            NoteDocument.markdownExport(NoteDocument.flatteningChips(NoteDocument.forOtherApps(s))))
        text.mutableString.replaceOccurrences(of: "\u{FFFC}", with: "", options: [.literal],
                                              range: NSRange(location: 0, length: text.length))
        return .text(text, plain: type == .string)
    }

    /// Puts `cells` on the pasteboard in every form: for tables, for notes, and for other apps.
    static func write(_ cells: TableContent, to pboard: NSPasteboard, fontSize: CGFloat) {
        pboard.declareTypes(writableTypes, owner: nil)
        for type in writableTypes { _ = write(cells, to: pboard, type: type, fontSize: fontSize) }
    }

    static func write(_ cells: TableContent, to pboard: NSPasteboard, type: NSPasteboard.PasteboardType, fontSize: CGFloat) -> Bool {
        switch type {
        case Self.type:
            guard let data = try? JSONEncoder().encode(cells) else { return false }
            return pboard.setData(data, forType: type)
        case NoteDocument.noteFragmentType:
            // In a note, a line break within a cell is a line break.
            guard let data = NoteDocument.fragmentData(for: text(of: cells, softBreak: "\n")) else { return false }
            return pboard.setData(data, forType: type)
        case .rtf:
            // Other apps get chips as their Markdown (or a lone chip's address).
            let rich = NoteDocument.flatteningCellObjects(text(of: cells, softBreak: "\n"))
            guard let data = NoteDocument.rtfData(for: rich, fontSize: fontSize) else { return false }
            return pboard.setData(data, forType: type)
        case .string:
            return pboard.setString(NoteDocument.flatteningCellObjects(text(of: cells, softBreak: CellText.softBreak)).string, forType: .string)
        default:
            return false
        }
    }

    /// The cells as text, with their formatting: a tab between columns and a line per row.
    static func text(of cells: TableContent, softBreak: String) -> NSAttributedString {
        let out = NSMutableAttributedString()
        for row in 0..<cells.rowCount {
            if row > 0 { out.append(NSAttributedString(string: "\n")) }
            for column in 0..<cells.columnCount {
                if column > 0 { out.append(NSAttributedString(string: "\t")) }
                out.append(cells.attributedText(row: row, column: column))
            }
        }
        if softBreak != CellText.softBreak {
            out.mutableString.replaceOccurrences(of: CellText.softBreak, with: softBreak, options: [.literal],
                                                 range: NSRange(location: 0, length: out.length))
        }
        return out
    }

    /// The cells' text with formatting, row by row.
    static func grid(of cells: TableContent) -> [[NSAttributedString]] {
        (0..<cells.rowCount).map { row in (0..<cells.columnCount).map { cells.attributedText(row: row, column: $0) } }
    }
}

extension TableView {
    /// Pasted text split into cells, keeping its formatting: a row per line, a column per tab.
    /// Nil when it all fits in one cell. A final line break doesn't make an extra row.
    static func grid(from text: NSAttributedString) -> [[NSAttributedString]]? {
        let s = NSMutableAttributedString(attributedString: text)
        for (target, replacement) in [("\r\n", "\n"), ("\r", "\n")] {
            s.mutableString.replaceOccurrences(of: target, with: replacement, options: [.literal],
                                               range: NSRange(location: 0, length: s.length))
        }
        var lines = split(s, at: 0x0A)
        while lines.count > 1, lines.last?.length == 0 { lines.removeLast() }
        let rows = lines.map { split($0, at: 0x09) }
        guard rows.count > 1 || rows[0].count > 1 else { return nil }
        let width = rows.map(\.count).max() ?? 1
        // Short rows are filled out, so the pasted cells make a rectangle.
        return rows.map { $0 + Array(repeating: NSAttributedString(), count: width - $0.count) }
    }

    private static func split(_ s: NSAttributedString, at separator: unichar) -> [NSAttributedString] {
        let ns = s.string as NSString
        var pieces: [NSAttributedString] = []
        var start = 0
        for i in 0...ns.length where i == ns.length || ns.character(at: i) == separator {
            pieces.append(s.attributedSubstring(from: NSRange(location: start, length: i - start)))
            start = i + 1
        }
        return pieces
    }

    /// The selected cells, with their formatting, chips and images.
    var selectedCells: TableContent? {
        guard let selection = cellSelection else { return nil }
        let rows = selection.rows.filter { $0 < content.rowCount }, columns = selection.columns.filter { $0 < content.columnCount }
        return TableContent(cells: rows.map { r in columns.map { content.cells[r][$0] } },
                            formatting: rows.map { r in columns.map { content.formatting[r][$0] } },
                            styles: rows.map { r in columns.map { content.styles[r][$0] } },
                            images: rows.map { r in columns.map { content.image(row: r, column: $0) } },
                            links: rows.map { r in columns.map { content.hasLinks(row: r, column: $0) ? content.links[r][$0] : [] } },
                            widgets: rows.map { r in columns.map { content.hasWidgets(row: r, column: $0) ? content.widgets[r][$0] : [] } },
                            stamps: rows.map { r in columns.map { content.hasStamps(row: r, column: $0) ? content.stamps[r][$0] : [] } })
    }
}
