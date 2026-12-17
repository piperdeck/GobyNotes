import AppKit
import SticklerCore
import SticklerRust

/// One of several cursors in a table: a caret (or selection) in a cell's text.
struct CellCursor: Equatable {
    var cell: TableView.Cell
    var cursor: TextCursor

    init(_ cell: TableView.Cell, _ cursor: TextCursor) {
        self.cell = cell
        self.cursor = cursor
    }

    var range: NSRange { cursor.range }

    /// Cursors go in reading order: row by row, then across, then along the text.
    static func inOrder(_ a: CellCursor, _ b: CellCursor) -> Bool {
        if a.cell.row != b.cell.row { return a.cell.row < b.cell.row }
        if a.cell.column != b.cell.column { return a.cell.column < b.cell.column }
        return a.range.location < b.range.location
    }
}

/// Multi-cursor editing in a table, as in a note's text. The editor's selection, in the cell
/// being edited, is the primary cursor; ⌘-click adds others, in that cell or any other cell
/// of text, kept in `extraCellCursors`. Typing, deleting, arrowing, pasting and copying act at
/// all of them, and Tab, Return and ⌘-arrows move each one to the next cell. Clicking without
/// ⌘, Escape, or leaving the table goes back to a single cursor.
extension TableView: ExtraCaretsHost {
    var hasExtraCursors: Bool { !extraCellCursors.isEmpty }

    var showsExtraCarets: Bool { window?.isKeyWindow == true && window?.firstResponder === editor }

    /// Every cursor in reading order, and which of them is the primary one.
    func cellCursorsWithPrimary() -> (cursors: [CellCursor], primary: Int) {
        guard let cell = active else { return ([], 0) }
        let sel = editor.selectedRange()
        var main = TextCursor(sel)
        if let anchor = primaryCellAnchor, sel.length > 0, anchor == NSMaxRange(sel) {
            main = TextCursor(anchor: anchor, head: sel.location)
        }
        var tagged = [(CellCursor(cell, main), true)] + extraCellCursors.map { ($0, false) }
        tagged.sort { CellCursor.inOrder($0.0, $1.0) }
        return (tagged.map(\.0), tagged.firstIndex { $0.1 } ?? 0)
    }

    func textLength(of cell: Cell) -> Int {
        guard cell.row < content.rowCount, cell.column < content.columnCount else { return 0 }
        return (content.cells[cell.row][cell.column] as NSString).length
    }

    /// Makes `cursors` the cursors, merging any in the same cell that overlap or meet. The
    /// primary one's cell is the one edited, and its text the editor's selection.
    func setCellCursors(_ cursors: [CellCursor], primary: Int) {
        var tagged = cursors.enumerated().compactMap { i, c -> (CellCursor, Bool)? in
            guard c.cell.row < content.rowCount, c.cell.column < content.columnCount else { return nil }
            let length = textLength(of: c.cell)
            let clamped = TextCursor(anchor: min(max(c.cursor.anchor, 0), length), head: min(max(c.cursor.head, 0), length))
            return (CellCursor(c.cell, clamped), i == primary)
        }
        tagged.sort { CellCursor.inOrder($0.0, $1.0) }
        var merged: [(CellCursor, Bool)] = []
        for (cursor, isPrimary) in tagged {
            if let (last, lastPrimary) = merged.last, last.cell == cursor.cell {
                let a = last.range, b = cursor.range
                if b.location < NSMaxRange(a) || b.location == a.location || (b.length == 0 && b.location == NSMaxRange(a)) {
                    let union = NSUnionRange(a, b)
                    let kept = lastPrimary ? last.cursor : cursor.cursor
                    let joined = kept.anchor > kept.head ? TextCursor(anchor: NSMaxRange(union), head: union.location) : TextCursor(union)
                    merged[merged.count - 1] = (CellCursor(cursor.cell, joined), lastPrimary || isPrimary)
                    continue
                }
            }
            merged.append((cursor, isPrimary))
        }
        guard !merged.isEmpty else { return }
        let primaryIndex = merged.firstIndex { $0.1 } ?? merged.count - 1
        let main = merged[primaryIndex].0
        // The others are set first, so the cell they're in isn't pruned away as the primary one's is entered.
        extraCellCursors = merged.enumerated().filter { $0.offset != primaryIndex }.map(\.element.0)
        if active != main.cell || window?.firstResponder !== editor {
            activate(main.cell, caret: .keep)
        }
        primaryCellAnchor = main.cursor.anchor
        editor.setSelectedRange(main.range)
        reveal(main.cell)
        refreshCellCursorDisplay()
        // The cells with cursors in them are outlined.
        needsDisplay = true
    }

    /// Goes back to just the primary cursor.
    func clearExtraCellCursors() {
        cellEditRun = nil
        guard hasExtraCursors else { return }
        extraCellCursors = []
        refreshCellCursorDisplay()
        needsDisplay = true
    }

    /// After the table changed some other way (undo, say): cursors stay inside their cells'
    /// text, and go where their cells have gone.
    func cellCursorsFollowContent() {
        guard !isEditingAtCellCursors else { return }
        cellEditRun = nil
        guard hasExtraCursors else { return }
        extraCellCursors = extraCellCursors.compactMap { c in
            guard c.cell.row < content.rowCount, c.cell.column < content.columnCount else { return nil }
            let length = textLength(of: c.cell)
            return CellCursor(c.cell, TextCursor(anchor: min(c.cursor.anchor, length), head: min(c.cursor.head, length)))
        }
        if let cell = active { extraCellCursors.removeAll { $0.cell == cell && $0.range == editor.selectedRange() } }
    }

    // MARK: Adding cursors

    /// ⌘-click adds a cursor: in a cell without one it selects the cell's text, as clicking
    /// into a cell does, and in a cell that has one already it's a caret where it lands, in
    /// place of any selection it lands in. ⌘-drag adds a selection within the cell. The new
    /// cursor is the primary one. ⌘-clicking one of several carets takes it away again.
    func addCellCursor(with event: NSEvent) {
        guard let window, let textView, textView.isEditable else { return }
        let point = convert(event.locationInWindow, from: nil)
        guard case .cell(let cell)? = hit(at: point), content.image(row: cell.row, column: cell.column) == nil else { return }
        let start = insertionIndex(in: cell, at: point)
        if event.clickCount >= 2 { return addCellUnitCursor(in: cell, with: event, at: start) }
        let (before, isNewCell) = commandClick(in: cell, at: start)
        var dragged = false
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            if next.type == .leftMouseUp { break }
            textView.autoscroll(with: next)
            let head = insertionIndex(in: cell, at: convert(next.locationInWindow, from: nil))
            dragged = dragged || head != start
            guard dragged else { continue }
            setCellCursors(before.cursors + [CellCursor(cell, TextCursor(anchor: start, head: head))], primary: before.cursors.count)
        }
        cellEditRun = nil
        if !dragged, !isNewCell, event.clickCount == 1 { toggleOffCellCursor(CellCursor(cell, .caret(start)), in: before) }
    }

    /// ⌘-double-click in a cell adds the word clicked on as a selection, and ⌘-triple-click
    /// the line; dragging on adds whole words or lines, within the cell.
    private func addCellUnitCursor(in cell: Cell, with event: NSEvent, at start: Int) {
        guard let window, let textView else { return }
        let clicks = event.clickCount
        let before = Self.removingSelection(at: CellCursor(cell, .caret(start)), from: cellCursorsWithPrimary())
        let unit = { (point: NSPoint) in self.text(of: cell).clickUnit(at: self.characterIndex(in: cell, at: point), clickCount: clicks) }
        let first = unit(convert(event.locationInWindow, from: nil))
        setCellCursors(before.cursors + [CellCursor(cell, TextCursor(first))], primary: before.cursors.count)
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            if next.type == .leftMouseUp { break }
            textView.autoscroll(with: next)
            let cursor = TextCursor(spanning: first, unit(convert(next.locationInWindow, from: nil)))
            setCellCursors(before.cursors + [CellCursor(cell, cursor)], primary: before.cursors.count)
        }
        cellEditRun = nil
    }

    /// A cell's text, as the editor holds it if it's the cell being edited.
    private func text(of cell: Cell) -> NSAttributedString {
        if cell == active, let storage = editor.textStorage { return storage }
        return layout.styledCells[cell.row][cell.column]
    }

    /// The character of `cell`'s text drawn under `point` (in the table), or the nearest one.
    func characterIndex(in cell: Cell, at point: NSPoint) -> Int {
        if cell == active, let layoutManager = editor.layoutManager, let container = editor.textContainer {
            guard layoutManager.numberOfGlyphs > 0 else { return 0 }
            let p = editor.convert(point, from: self)
            let glyph = layoutManager.glyphIndex(for: NSPoint(x: p.x - editor.textContainerOrigin.x, y: p.y - editor.textContainerOrigin.y),
                                                 in: container, fractionOfDistanceThroughGlyph: nil)
            return layoutManager.characterIndexForGlyph(at: glyph)
        }
        let element = element(row: cell.row, column: cell.column)
        let origin = textOrigin(of: element)
        return CellText.characterIndex(in: layout.styledCells[cell.row][cell.column], width: element.rect.width - 2 * layout.metrics.padX,
                                       at: NSPoint(x: point.x - origin.x, y: point.y - origin.y))
    }

    /// A ⌘-click at `index` in `cell`: adds a cursor there, which selects all the cell's text
    /// if it had no cursor in it (`isNewCell`), and is a caret in place of any selection it
    /// lands in if it had. Returns the cursors there were, less that selection.
    @discardableResult
    func commandClick(in cell: Cell, at index: Int) -> (before: (cursors: [CellCursor], primary: Int), isNewCell: Bool) {
        let existing = cellCursorsWithPrimary()
        let isNewCell = !existing.cursors.contains { $0.cell == cell }
        let before = Self.removingSelection(at: CellCursor(cell, .caret(index)), from: existing)
        let first = isNewCell ? TextCursor(NSRange(location: 0, length: textLength(of: cell))) : .caret(index)
        setCellCursors(before.cursors + [CellCursor(cell, first)], primary: before.cursors.count)
        return (before, isNewCell)
    }

    /// `existing` without the selection that `click` (a caret) lands in, if it lands in one.
    static func removingSelection(at click: CellCursor, from existing: (cursors: [CellCursor], primary: Int))
        -> (cursors: [CellCursor], primary: Int) {
        guard let index = existing.cursors.firstIndex(where: {
            $0.cell == click.cell && $0.range.length > 0
                && click.range.location >= $0.range.location && click.range.location <= NSMaxRange($0.range)
        }) else { return existing }
        var rest = existing.cursors
        rest.remove(at: index)
        return (rest, existing.primary - (index < existing.primary ? 1 : 0))
    }

    /// A ⌘-click on a caret that was already there, when there are others, removes it.
    private func toggleOffCellCursor(_ target: CellCursor, in existing: (cursors: [CellCursor], primary: Int)) {
        guard existing.cursors.count > 1, let index = existing.cursors.firstIndex(of: target) else { return }
        var rest = existing.cursors
        rest.remove(at: index)
        let primary = index == existing.primary ? rest.count - 1 : existing.primary - (index < existing.primary ? 1 : 0)
        setCellCursors(rest, primary: primary)
    }

    /// Where a click at `point` (in the table) puts the caret in `cell`'s text.
    func insertionIndex(in cell: Cell, at point: NSPoint) -> Int {
        if cell == active {
            return min(editor.characterIndexForInsertion(at: editor.convert(point, from: self)), textLength(of: cell))
        }
        let element = element(row: cell.row, column: cell.column)
        let m = layout.metrics
        let origin = textOrigin(of: element)
        let text = layout.styledCells[cell.row][cell.column]
        return CellText.insertionIndex(in: text, width: element.rect.width - 2 * m.padX,
                                       at: NSPoint(x: point.x - origin.x, y: point.y - origin.y))
    }

    /// Where a cell's text starts, as it's drawn.
    private func textOrigin(of element: Element) -> NSPoint {
        let m = layout.metrics
        let shift = contentShift(of: Cell(row: element.row, column: element.column))
        return NSPoint(x: element.rect.minX + m.padX, y: element.rect.minY + m.padY + shift)
    }

    // MARK: Drawing

    /// Has the extra carets drawn, and the extra selections highlighted.
    func refreshCellCursorDisplay() {
        let emphasized = showsExtraCarets
        extraHighlightsEmphasized = emphasized
        // Selections in the cell being edited are highlighted by its editor; in other cells,
        // when the table draws them.
        if let layoutManager = editor.layoutManager {
            let whole = NSRange(location: 0, length: (editor.string as NSString).length)
            if hasEditorHighlights {
                layoutManager.removeTemporaryAttribute(.backgroundColor, forCharacterRange: whole)
                hasEditorHighlights = false
            }
            for c in extraCellCursors where c.cell == active && c.range.length > 0 && NSMaxRange(c.range) <= whole.length {
                layoutManager.addTemporaryAttribute(.backgroundColor, value: selectionColor(emphasized: emphasized),
                                                   forCharacterRange: c.range)
                hasEditorHighlights = true
            }
        }
        if extraCellCursors.contains(where: { $0.cell != active && $0.range.length > 0 }) { needsDisplay = true }
        extraCaretsView.frame = bounds
        extraCaretsView.rects = extraCellCursors.compactMap { c in c.range.length == 0 ? caretRect(for: c) : nil }
    }

    private func selectionColor(emphasized: Bool) -> NSColor {
        emphasized ? .selectedTextBackgroundColor : .unemphasizedSelectedTextBackgroundColor
    }

    func refreshExtraHighlightEmphasis() {
        if showsExtraCarets != extraHighlightsEmphasized { refreshCellCursorDisplay() }
    }

    /// Where an extra caret is drawn, in the table: where the cell's editor would draw its
    /// own caret, centred on a whole point, and cut off where its cell is.
    private func caretRect(for c: CellCursor) -> NSRect? {
        guard c.cell.row < content.rowCount, c.cell.column < content.columnCount,
              content.image(row: c.cell.row, column: c.cell.column) == nil else { return nil }
        let width = max(1, editor.lastCaretWidth)
        var rect: NSRect
        let clip: NSRect
        if c.cell == active, let layoutManager = editor.layoutManager, let container = editor.textContainer, !editorClip.isHidden {
            let caret = NSRange(location: min(c.range.location, (editor.string as NSString).length), length: 0)
            var count = 0
            if editor.string.isEmpty {
                rect = NSRect(x: 0, y: 0, width: 0, height: CellText.lineHeight(fonts.regular))
            } else if let rects = layoutManager.rectArray(forCharacterRange: caret, withinSelectedCharacterRange: caret,
                                                         in: container, rectCount: &count), count > 0 {
                rect = rects[0]
            } else {
                return nil
            }
            rect = rect.offsetBy(dx: editor.textContainerOrigin.x, dy: editor.textContainerOrigin.y)
            rect = editor.convert(rect, to: self)
            clip = editorClip.frame
        } else {
            let element = element(row: c.cell.row, column: c.cell.column)
            let m = layout.metrics
            let origin = textOrigin(of: element)
            rect = CellText.caretRect(in: layout.styledCells[c.cell.row][c.cell.column], width: element.rect.width - 2 * m.padX,
                                      at: c.range.location, font: fonts.regular).offsetBy(dx: origin.x, dy: origin.y)
            clip = element.clip.intersection(element.rect)
        }
        let caret = NSRect(x: rect.minX.rounded() - width / 2, y: rect.minY, width: width, height: rect.height)
        let shown = caret.intersection(clip)
        return shown.isEmpty ? nil : shown
    }

    /// Highlights the extra cursors' selections in a cell that isn't being edited, under its text.
    func drawExtraSelections(in cell: Cell, text: NSAttributedString, width: CGFloat, origin: NSPoint) {
        guard hasExtraCursors, cell != active else { return }
        let ranges = extraCellCursors.filter { $0.cell == cell && $0.range.length > 0 }.map(\.range)
        guard !ranges.isEmpty else { return }
        selectionColor(emphasized: showsExtraCarets).setFill()
        for range in ranges {
            for rect in CellText.selectionRects(in: text, width: width, range: range) {
                rect.offsetBy(dx: origin.x, dy: origin.y).fill()
            }
        }
    }

    // MARK: Keys

    /// The keys a cell handles before its text does, while there are several cursors. Returns
    /// nil for the usual handling of the key (after going back to one cursor, when it wouldn't
    /// make sense at several).
    func handleMultiCursorKey(_ event: NSEvent) -> Bool? {
        let flags = event.modifierFlags.intersection([.shift, .control, .option, .command])
        let arrows: [UInt16: Direction] = [123: .left, 124: .right, 125: .down, 126: .up]
        switch event.keyCode {
        case 36, 76:  // Return, Enter
            if flags == [] { return false }
            if flags == [.shift] {
                insertAtCellCursors(CellText.softBreak)
                return true
            }
        case 48 where flags != [.option]:  // Tab
            return false
        default:
            guard let direction = arrows[event.keyCode] else { return false }
            switch flags {
            // Plain, Shift, Option and Shift-Option arrows move (or extend) each cursor in its text.
            case [], [.shift], [.option], [.option, .shift], [.command, .shift]: return false
            case [.command]:
                moveCellCursorsToNextCell(direction)
                return true
            default: break
            }
        }
        clearExtraCellCursors()
        return nil
    }

    /// Handles a command at every cursor. Returns false to let the editor handle it (after
    /// going back to one cursor, for anything that wouldn't make sense at several).
    func handleCellCursorCommand(_ selector: Selector) -> Bool {
        let name = NSStringFromSelector(selector)
        switch selector {
        case #selector(NSResponder.cancelOperation(_:)), #selector(NSResponder.complete(_:)):
            clearExtraCellCursors()
            return true
        case _ where name.hasPrefix("delete") && name.hasSuffix(":") && Self.deletions.contains(name):
            deleteAtCellCursors(name)
            return true
        case #selector(NSResponder.insertNewline(_:)), #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:)):
            moveCellCursorsToNextCell(.down)
            return true
        case #selector(NSResponder.insertTab(_:)), #selector(NSResponder.insertTabIgnoringFieldEditor(_:)):
            moveCellCursorsToNextCell(.right)
            return true
        case #selector(NSResponder.insertBacktab(_:)):
            moveCellCursorsToNextCell(.left)
            return true
        case #selector(NSResponder.insertLineBreak(_:)), #selector(NSResponder.insertParagraphSeparator(_:)):
            return true
        default:
            break
        }
        // Scrolling leaves the cursors be, and so does a key that does nothing.
        if name.hasPrefix("scroll") || name == "noop:" { return false }
        if name.hasPrefix("move") || name.hasPrefix("page") {
            let extending = name.hasSuffix("AndModifySelection:")
            let base = extending ? String(name.dropLast("AndModifySelection:".count)) + ":" : name
            if Self.movements.contains(base) {
                moveCellCursors(base, extending: extending)
                return true
            }
        }
        clearExtraCellCursors()
        return false
    }

    private static let deletions: Set<String> = [
        "deleteBackward:", "deleteBackwardByDecomposingPreviousCharacter:", "deleteForward:",
        "deleteWordBackward:", "deleteWordForward:", "deleteToBeginningOfLine:", "deleteToEndOfLine:",
        "deleteToBeginningOfParagraph:", "deleteToEndOfParagraph:",
    ]

    private static let movements: Set<String> = [
        "moveLeft:", "moveBackward:", "moveRight:", "moveForward:", "moveUp:", "moveDown:",
        "moveWordLeft:", "moveWordBackward:", "moveWordRight:", "moveWordForward:",
        "moveToBeginningOfLine:", "moveToLeftEndOfLine:", "moveToEndOfLine:", "moveToRightEndOfLine:",
        "moveToBeginningOfParagraph:", "moveParagraphBackward:", "moveToEndOfParagraph:", "moveParagraphForward:",
        "moveToBeginningOfDocument:", "moveToEndOfDocument:", "pageUp:", "pageDown:",
    ]

    // MARK: Moving

    /// Where a movement takes a caret at `location` in `text`, without leaving the cell.
    private func moved(_ name: String, from location: Int, in text: NSString) -> Int {
        let length = text.length
        switch name {
        case "moveLeft:", "moveBackward:":
            return location > 0 ? text.rangeOfComposedCharacterSequence(at: location - 1).location : 0
        case "moveRight:", "moveForward:":
            return location < length ? NSMaxRange(text.rangeOfComposedCharacterSequence(at: location)) : length
        case "moveWordLeft:", "moveWordBackward:":
            return Self.wordBoundary(in: text, from: location, forward: false)
        case "moveWordRight:", "moveWordForward:":
            return Self.wordBoundary(in: text, from: location, forward: true)
        case "moveToBeginningOfLine:", "moveToLeftEndOfLine:":
            return Self.lineBounds(in: text, at: location).lowerBound
        case "moveToEndOfLine:", "moveToRightEndOfLine:":
            return Self.lineBounds(in: text, at: location).upperBound
        case "moveUp:", "moveToBeginningOfParagraph:", "moveParagraphBackward:", "moveToBeginningOfDocument:", "pageUp:":
            return 0
        default:
            return length
        }
    }

    /// The next word's end (forward) or this word's start (backward) from `location`, as
    /// ⌥-arrows go.
    static func wordBoundary(in text: NSString, from location: Int, forward: Bool) -> Int {
        let word = CharacterSet.alphanumerics
        func isWord(_ i: Int) -> Bool { Unicode.Scalar(text.character(at: i)).map { word.contains($0) } ?? true }
        var i = location
        if forward {
            while i < text.length, !isWord(i) { i += 1 }
            while i < text.length, isWord(i) { i += 1 }
        } else {
            while i > 0, !isWord(i - 1) { i -= 1 }
            while i > 0, isWord(i - 1) { i -= 1 }
        }
        return i
    }

    /// The line of a cell's text that `location` is on: between its soft breaks.
    static func lineBounds(in text: NSString, at location: Int) -> ClosedRange<Int> {
        let separator = CellText.softBreak
        let before = text.range(of: separator, options: .backwards, range: NSRange(location: 0, length: location))
        let after = text.range(of: separator, options: [], range: NSRange(location: location, length: text.length - location))
        let start = before.location == NSNotFound ? 0 : NSMaxRange(before)
        let end = after.location == NSNotFound ? text.length : after.location
        return start...max(start, end)
    }

    /// Runs a movement at each cursor. A caret going left from the start of its text (or up)
    /// carries on to the end of the cell before, and right from the end (or down) to the
    /// start of the next, as a single cursor does, but none leaves the table. Extending
    /// moves each cursor's head within its cell.
    func moveCellCursors(_ name: String, extending: Bool) {
        let (cursors, primary) = cellCursorsWithPrimary()
        let after = cursors.map { c -> CellCursor in
            let text = content.cells[c.cell.row][c.cell.column] as NSString
            if extending {
                return CellCursor(c.cell, TextCursor(anchor: c.cursor.anchor, head: moved(name, from: c.cursor.head, in: text)))
            }
            let range = c.range
            let back = name == "moveLeft:" || name == "moveBackward:"
            let forth = name == "moveRight:" || name == "moveForward:"
            if back || forth, range.length > 0 {
                return CellCursor(c.cell, .caret(back ? range.location : NSMaxRange(range)))
            }
            if back, range.location == 0 {
                return neighbor(of: c.cell, before: true, rowsOnly: false).map { CellCursor($0, .caret(textLength(of: $0))) } ?? c
            }
            if forth, range.location == text.length {
                return neighbor(of: c.cell, before: false, rowsOnly: false).map { CellCursor($0, .caret(0)) } ?? c
            }
            if name == "moveUp:" {
                return neighbor(of: c.cell, before: true, rowsOnly: true).map { CellCursor($0, .caret(textLength(of: $0))) } ?? c
            }
            if name == "moveDown:" {
                return neighbor(of: c.cell, before: false, rowsOnly: true).map { CellCursor($0, .caret(0)) } ?? c
            }
            let from = name.contains("Left") || name.contains("Backward") || name.contains("Beginning") || name == "pageUp:"
                ? range.location : NSMaxRange(range)
            return CellCursor(c.cell, .caret(moved(name, from: from, in: text)))
        }
        cellEditRun = nil
        setCellCursors(after, primary: primary)
    }

    /// The cell before or after `cell`: in reading order, or straight up or down (`rowsOnly`).
    private func neighbor(of cell: Cell, before: Bool, rowsOnly: Bool) -> Cell? {
        if rowsOnly {
            let row = cell.row + (before ? -1 : 1)
            return row >= 0 && row < content.rowCount ? Cell(row: row, column: cell.column) : nil
        }
        let index = cell.row * content.columnCount + cell.column + (before ? -1 : 1)
        guard index >= 0, index < content.rowCount * content.columnCount else { return nil }
        return Cell(row: index / content.columnCount, column: index % content.columnCount)
    }

    /// Tab, Shift-Tab, Return and ⌘-arrows take every cursor to the next cell that way, with
    /// its text selected. One at the table's edge stays where it is.
    func moveCellCursorsToNextCell(_ direction: Direction) {
        let (cursors, primary) = cellCursorsWithPrimary()
        let after = cursors.map { c -> CellCursor in
            var cell = c.cell
            switch direction {
            case .left: cell.column -= 1
            case .right: cell.column += 1
            case .up: cell.row -= 1
            case .down: cell.row += 1
            }
            guard cell.row >= 0, cell.row < content.rowCount, cell.column >= 0, cell.column < content.columnCount else { return c }
            return CellCursor(cell, TextCursor(NSRange(location: 0, length: textLength(of: cell))))
        }
        cellEditRun = nil
        setCellCursors(after, primary: primary)
    }

    // MARK: Editing at every cursor

    /// The formatting flags typing at any cursor picks up: the primary cursor's, from the
    /// editor (so bold turned on before typing counts at every cursor).
    private var typingFlags: [NSAttributedString.Key: Any] {
        var flags: [NSAttributedString.Key: Any] = [:]
        for key in CellFormatting.keys where key != .attachment { flags[key] = editor.typingAttributes[key] }
        return flags
    }

    /// ⌘E at several cursors: when every one is in inline code, that code turns back into
    /// text; otherwise each selection not in code becomes code, and each caret gets a pair of
    /// backticks to type between.
    func toggleCodeAtCellCursors() {
        let (cursors, primary) = cellCursorsWithPrimary()
        func cellText(_ cell: Cell) -> NSAttributedString {
            cell == active ? (editor.textStorage ?? NSAttributedString()) : content.attributedText(row: cell.row, column: cell.column)
        }
        func span(around c: CellCursor) -> NSRange? {
            let ns = cellText(c.cell).string as NSString
            return CodeParser.inlineSpans(ns, in: NSRange(location: 0, length: ns.length)).first {
                c.range.location >= $0.location && NSMaxRange(c.range) <= NSMaxRange($0)
                    && (c.range.length > 0 || (c.range.location > $0.location && c.range.location < NSMaxRange($0)))
            }
        }
        let spans = cursors.map(span(around:))
        if spans.allSatisfy({ $0 != nil }) {
            // Each cursor takes its span's backticks away; cursors sharing a span do it once.
            var seen = Set<String>()
            let pieces = cursors.enumerated().map { i, c -> (NSRange, NSAttributedString)? in
                let span = spans[i]!
                guard seen.insert("\(c.cell.row),\(c.cell.column),\(span.location)").inserted else { return nil }
                let text = cellText(c.cell)
                var ticks = 0
                while ticks < span.length, (text.string as NSString).character(at: span.location + ticks) == 0x60 { ticks += 1 }
                return (span, text.attributedSubstring(from: NSRange(location: span.location + ticks, length: span.length - 2 * ticks)))
            }
            performCellEdit(pieces, cursors: cursors, primary: primary, kind: .code)
            return
        }
        var inner: [NSRange?] = []
        let pieces = cursors.enumerated().map { i, c -> (NSRange, NSAttributedString)? in
            let text = cellText(c.cell)
            let inCode = spans[i] != nil || CodeParser.inlineSpans(text.string as NSString, in: NSRange(location: 0, length: text.length))
                .contains { NSIntersectionRange($0, c.range).length > 0 }
            guard !inCode else { inner.append(nil); return nil }
            let body = NSMutableAttributedString(attributedString: text.attributedSubstring(from: c.range))
            NoteTextView.clearableKeys.forEach { body.removeAttribute($0, range: NSRange(location: 0, length: body.length)) }
            let fence = body.string.contains("`") ? "``" : "`"
            let wrapped = NSMutableAttributedString(string: fence)
            wrapped.append(body)
            wrapped.append(NSAttributedString(string: fence))
            inner.append(NSRange(location: (fence as NSString).length, length: c.range.length))
            return (c.range, wrapped)
        }
        guard performCellEdit(pieces, cursors: cursors, primary: primary, kind: .code) else { return NSSound.beep() }
        // What's made code stays selected (a caret goes between the backticks).
        let after = cursors.enumerated().map { i, c -> CellCursor in
            guard let (range, _) = pieces[i], let inner = inner[i] else { return c }
            let start = pieces.indices.compactMap { j -> (NSRange, NSAttributedString)? in
                cursors[j].cell == c.cell && (pieces[j]?.0.location ?? .max) < range.location ? pieces[j] : nil
            }.reduce(range.location) { $0 + $1.1.length - $1.0.length }
            return CellCursor(c.cell, TextCursor(NSRange(location: start + inner.location, length: inner.length)))
        }
        setCellCursors(after, primary: primary)
    }

    /// Types `text` at every cursor, replacing their selections.
    func insertAtCellCursors(_ text: String) {
        let (cursors, primary) = cellCursorsWithPrimary()
        let pieces = cursors.enumerated().map { i, c -> (NSRange, NSAttributedString)? in
            (c.range, NSAttributedString(string: text, attributes: typingFlags))
        }
        performCellEdit(pieces, cursors: cursors, primary: primary, kind: .typing)
    }

    /// The text a delete command takes away at `c`.
    private func deletionRange(for c: CellCursor, _ name: String) -> NSRange {
        let range = c.range
        if range.length > 0 { return range }
        let text = content.cells[c.cell.row][c.cell.column] as NSString
        let loc = range.location
        switch name {
        case "deleteBackward:", "deleteBackwardByDecomposingPreviousCharacter:":
            return loc > 0 ? text.rangeOfComposedCharacterSequence(at: loc - 1) : range
        case "deleteForward:":
            return loc < text.length ? text.rangeOfComposedCharacterSequence(at: loc) : range
        case "deleteWordBackward:":
            let start = Self.wordBoundary(in: text, from: loc, forward: false)
            return NSRange(location: start, length: loc - start)
        case "deleteWordForward:":
            return NSRange(location: loc, length: Self.wordBoundary(in: text, from: loc, forward: true) - loc)
        case "deleteToBeginningOfLine:":
            let start = Self.lineBounds(in: text, at: loc).lowerBound
            return NSRange(location: start, length: loc - start)
        case "deleteToEndOfLine:":
            return NSRange(location: loc, length: Self.lineBounds(in: text, at: loc).upperBound - loc)
        case "deleteToBeginningOfParagraph:":
            return NSRange(location: 0, length: loc)
        default:
            return NSRange(location: loc, length: text.length - loc)
        }
    }

    func deleteAtCellCursors(_ name: String) {
        let (cursors, primary) = cellCursorsWithPrimary()
        let empty = NSAttributedString()
        if !performCellEdit(cursors.map { (deletionRange(for: $0, name), empty) }, cursors: cursors, primary: primary,
                            kind: .deleting) {
            NSSound.beep()
        }
    }

    /// Makes the edits as one change to the table. `perCursor[i]` replaces part of the text
    /// in `cursors[i]`'s cell, which then ends up as a caret after it; cursors without one
    /// just move with their cell's text. Overlapping deletions are made once.
    @discardableResult
    func performCellEdit(_ perCursor: [(NSRange, NSAttributedString)?], cursors: [CellCursor], primary: Int,
                         kind: MultiEditKind) -> Bool {
        guard let textView, textView.isEditable else { return false }
        var byCell: [(cell: Cell, edits: [(NSRange, NSAttributedString)])] = []
        for (i, piece) in perCursor.enumerated() {
            guard let piece else { continue }
            let cell = cursors[i].cell
            if let index = byCell.firstIndex(where: { $0.cell == cell }) {
                byCell[index].edits.append(piece)
            } else {
                byCell.append((cell, [piece]))
            }
        }
        var new = content
        var plainEdits: [String: [(NSRange, String)]] = [:]
        func key(_ cell: Cell) -> String { "\(cell.row),\(cell.column)" }
        for (cell, edits) in byCell {
            var merged: [(NSRange, NSAttributedString)] = []
            for (range, string) in edits.sorted(by: { $0.0.location < $1.0.location }) {
                if let last = merged.last, range.location < NSMaxRange(last.0) {
                    if string.length == 0, last.1.length == 0 { merged[merged.count - 1].0 = NSUnionRange(last.0, range) }
                    continue
                }
                merged.append((range, string))
            }
            merged.removeAll { $0.0.length == 0 && $0.1.length == 0 }
            guard !merged.isEmpty else { continue }
            let text = NSMutableAttributedString(attributedString: content.attributedText(row: cell.row, column: cell.column))
            for (range, string) in merged.reversed() { text.replaceCharacters(in: range, with: string) }
            new.setText(text, row: cell.row, column: cell.column)
            plainEdits[key(cell)] = merged.map { ($0.0, $0.1.string) }
        }
        guard !plainEdits.isEmpty else { return false }
        new.normalize()

        let run: CellEditRun
        if let current = cellEditRun, current.kind == kind, kind.coalesces {
            run = current
        } else {
            run = CellEditRun(kind: kind, content: content, cursors: cursors, primary: primary)
        }
        textView.tableStep = (run === cellEditRun ? .joined : .step, kind.actionName)
        let before = coreCursors
        isEditingAtCellCursors = true
        block.content = new
        textView.tableDidChange(block)
        isEditingAtCellCursors = false

        let after = cursors.enumerated().map { i, c -> CellCursor in
            let edits = plainEdits[key(c.cell)] ?? []
            if perCursor.indices.contains(i), let (range, _) = perCursor[i] {
                return CellCursor(c.cell, .caret(NoteTextView.map(NSMaxRange(range), through: edits)))
            }
            return CellCursor(c.cell, TextCursor(anchor: NoteTextView.map(c.cursor.anchor, through: edits),
                                                 head: NoteTextView.map(c.cursor.head, through: edits)))
        }
        setCellCursors(after, primary: primary)
        textView.recordTable(block, cellsBefore: before, cellsAfter: coreCursors)
        commitSession()
        cellEditRun = run
        return true
    }

    // MARK: Copy and paste

    /// What Copy takes: every cursor's selection, in order.
    var cellCopyRanges: [CellCursor] { cellCursorsWithPrimary().cursors.filter { $0.range.length > 0 } }

    /// Copies every cursor's selection, one per line.
    func copyAtCellCursors(to pboard: NSPasteboard) -> Bool {
        let pieces = cellCopyRanges
        guard !pieces.isEmpty else { return false }
        let text = NSMutableAttributedString()
        for (i, c) in pieces.enumerated() {
            if i > 0 { text.append(NSAttributedString(string: "\n")) }
            text.append(content.attributedText(row: c.cell.row, column: c.cell.column).attributedSubstring(from: c.range))
        }
        let plain = NoteDocument.flatteningCellObjects(text).string.replacingOccurrences(of: CellText.softBreak, with: " ")
        pboard.clearContents()
        pboard.declareTypes([.string], owner: nil)
        return pboard.setString(plain, forType: .string)
    }

    func cutAtCellCursors(to pboard: NSPasteboard) {
        guard copyAtCellCursors(to: pboard) else { return NSSound.beep() }
        let (cursors, primary) = cellCursorsWithPrimary()
        let empty = NSAttributedString()
        performCellEdit(cursors.map { $0.range.length > 0 ? ($0.range, empty) : nil }, cursors: cursors, primary: primary,
                        kind: .cut)
    }

    /// Pastes at every cursor, as in a note: text of several lines (or cells copied from a
    /// table) is shared out a line (or cell) per cursor, in order, the last cursor taking any
    /// left over; text of one line goes in at every cursor. Returns false for images, which
    /// are pasted at the primary cursor alone.
    @discardableResult
    func pasteAtCellCursors(from pboard: NSPasteboard) -> Bool {
        guard let clip = TableClip.read(from: pboard) else { return false }
        switch clip {
        case .cells(let cells):
            var pieces: [NSAttributedString] = []
            for row in 0..<cells.rowCount {
                for column in 0..<cells.columnCount {
                    if cells.image(row: row, column: column) != nil { return false }
                    pieces.append(cells.attributedText(row: row, column: column))
                }
            }
            paste(pieces, joiner: " ")
        case .text(let text, let plain):
            if plain { return pasteAtCellCursors(text: text.string) }
            paste(Self.lines(of: text), joiner: " ")
        }
        return true
    }

    /// Pastes plain text at every cursor; addresses become chips.
    @discardableResult
    func pasteAtCellCursors(text: String) -> Bool {
        let lines = Self.lines(of: NSAttributedString(string: text)).map { TableCellEditor.chipping($0.string) }
        paste(lines, joiner: " ")
        lookUpMissing(in: lines.flatMap { NoteDocument.links(in: $0) })
        return true
    }

    /// `text`'s lines, without a final line break, and with tabs as spaces.
    private static func lines(of text: NSAttributedString) -> [NSAttributedString] {
        let ns = text.string as NSString
        var lines: [NSAttributedString] = []
        var loc = 0
        while loc <= ns.length {
            let newline = ns.rangeOfCharacter(from: .newlines, options: [], range: NSRange(location: loc, length: ns.length - loc))
            let end = newline.location == NSNotFound ? ns.length : newline.location
            let line = NSMutableAttributedString(attributedString: text.attributedSubstring(from: NSRange(location: loc, length: end - loc)))
            line.mutableString.replaceOccurrences(of: "\t", with: " ", options: [.literal], range: NSRange(location: 0, length: line.length))
            lines.append(line)
            if newline.location == NSNotFound { break }
            loc = NSMaxRange(newline)
        }
        if lines.count > 1, lines.last?.length == 0 { lines.removeLast() }
        return lines
    }

    private func paste(_ pieces: [NSAttributedString], joiner: String) {
        let (cursors, primary) = cellCursorsWithPrimary()
        var out: [(NSRange, NSAttributedString)?] = []
        for (i, c) in cursors.enumerated() {
            var piece: NSAttributedString
            if pieces.count == 1 {
                piece = pieces[0]
            } else if i < pieces.count {
                let mine = i == cursors.count - 1 ? Array(pieces[i...]) : [pieces[i]]
                let joined = NSMutableAttributedString()
                for (j, p) in mine.enumerated() {
                    if j > 0 { joined.append(NSAttributedString(string: joiner)) }
                    joined.append(p)
                }
                piece = joined
            } else {
                out.append(nil)
                continue
            }
            // Only the formatting flags (and chips) carry over; plain text picks up what typing would.
            let clean = NSMutableAttributedString(attributedString: piece)
            let all = NSRange(location: 0, length: clean.length)
            if CellFormatting(of: piece).isEmpty {
                clean.addAttributes(typingFlags, range: all)
            }
            out.append((c.range, clean))
        }
        performCellEdit(out, cursors: cursors, primary: primary, kind: .paste)
    }
}

/// A change made at several cursors in a table, which may grow as more is typed: the table
/// and its cursors as they were before it, which one undo puts back.
final class CellEditRun: NSObject {
    let kind: MultiEditKind
    let content: TableContent
    let cursors: [CellCursor]
    let primary: Int

    init(kind: MultiEditKind, content: TableContent, cursors: [CellCursor], primary: Int) {
        self.kind = kind
        self.content = content
        self.cursors = cursors
        self.primary = primary
    }
}

extension TableView {
    /// Every cursor as the core has them, the main one first.
    var coreCursors: [CellCaret] {
        let (cursors, primary) = cellCursorsWithPrimary()
        guard cursors.indices.contains(primary) else { return [] }
        return ([cursors[primary]] + cursors.enumerated().filter { $0.offset != primary }.map(\.element)).map {
            CellCaret(row: UInt32($0.cell.row), column: UInt32($0.cell.column), span: $0.range.span)
        }
    }

    /// Puts the cursors where the core says, the main one first.
    func placeCursors(_ cells: [CellCaret]) {
        guard active != nil, !cells.isEmpty else { return }
        setCellCursors(cells.map { CellCursor(Cell(row: Int($0.row), column: Int($0.column)), TextCursor(NSRange($0.span))) }, primary: 0)
        cellEditRun = nil
    }
}
