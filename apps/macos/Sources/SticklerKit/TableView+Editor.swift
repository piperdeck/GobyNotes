import AppKit
import SticklerCore
import SticklerRust

// What's typed, deleted, pasted and formatted in a table's cells is the core's to decide, as in the note's text
// (`NoteTextView+Editor`): the cells with cursors in them are one editor of the core's (`CellCursorsEditor`), whether
// there's one cursor or several, and what it gives back is a change to the table. Text an input method is composing,
// and what AppKit does to the cell's text itself, goes to the core once it's made (`editorTextDidChange`).
//
// Everything done in a cell until it's left is one undo step, but for `alone` inputs; with several cursors, each run of
// typing or deleting is.

extension TableView {
    /// Does `input` at every cursor (or with the main one at `range`). `alone`: an undo step of its own. False when nothing came of it.
    @discardableResult
    func perform(_ input: EditInput, at range: NSRange? = nil, ranges: [CellCaret]? = nil, name: String = "Typing", alone: Bool = false) -> Bool {
        guard let textView, textView.isEditable, active != nil, textView.location(of: block) != nil else { return false }
        textView.settleNativeEdits()
        textView.updateCoreSettings()
        guard let index = textView.location(of: block) else { return false }
        if alone { commitSession() }
        var cursors = ranges ?? coreCursors
        if let range { cursors[0].span = range.span }
        let cells = cursors.map { Cell(row: Int($0.row), column: Int($0.column)) }
        if cellsEditor?.cells != cells {
            guard let editor = textView.core.cellCursors(at: UInt32(index), cursors: cursors) else { return false }
            cellsEditor = (cells, editor)
        }
        let before = Int(textView.core.undoCount())
        let done = textView.core.inputAtCells(many: cellsEditor!.editor, input: input, cursors: cursors,
                                              selection: [NSRange(location: index, length: 0).span])
        let edited = !done.edit.changes.isEmpty
        var edit = done.edit
        // The note's own cursor stays where it is.
        edit.selection = []
        isEditingCells = true
        textView.apply(edit)
        isEditingCells = false
        if edited {
            sessionRegistered = true
            textView.noteUndo.edited(from: before, name: name)
        }
        if edited || done.cursors != coreCursors { placeCursors(done.cursors) }
        if alone { commitSession() }
        if edited {
            editor.takeTypingAttributes()
            editor.refreshFormattingControls()
        }
        editor.updateCellCompletion()
        return edited || done.cursors != cursors
    }

    /// Formats the selected cells: all of each one's text, or its style.
    func formatSelectedCells(_ input: EditInput, name: String) {
        guard let s = cellSelection else { return }
        formatCells(s, input, name: name)
    }

    func formatCells(_ cells: CellRange, _ input: EditInput, name: String) {
        edit(name: name) { $0.formatCells(at: $1, range: cells.area, input: input, selection: $2) }
        editor.refreshFormattingControls()
    }

    /// Changes the table through the core, as an undoable step of its own.
    func edit(name: String, _ change: (NoteEditor, UInt32, [TextSpan]) -> EditResult) {
        guard let textView, textView.isEditable else { return }
        commitSession()
        textView.settleNativeEdits()
        textView.updateCoreSettings()
        guard let index = textView.location(of: block) else { return }
        let before = Int(textView.core.undoCount())
        var result = change(textView.core, UInt32(index), [NSRange(location: index, length: 0).span])
        result.selection = []
        textView.apply(result)
        textView.noteUndo.edited(from: before, name: name)
        commitSession()
        needsDisplay = true
    }

    // MARK: Text styles

    /// Gives the cell being edited, or the selected ones, a text style (or checks them).
    func setStyle(_ input: EditInput, name: String) {
        if active != nil { perform(input, name: name, alone: true) } else { formatSelectedCells(input, name: name) }
    }

    /// The text style of the cell being edited, or of the first selected.
    var currentStyle: StoredLineStyle {
        guard let cell = active ?? cellSelection?.topLeft, cell.row < content.rowCount, cell.column < content.columnCount else { return StoredLineStyle() }
        return content.styles[cell.row][cell.column].stored
    }

    /// The box of the checkbox, or the quote's bar, beside a cell's text starting at `origin`, `height` tall.
    private func markerRect(_ marker: Marker, at origin: NSPoint, height: CGFloat) -> NSRect {
        let font = fonts.regular, d = fonts.checkboxDiameter
        if marker == .quote { return NSRect(x: origin.x + (d * 0.3).rounded(), y: origin.y, width: max(2, (font.pointSize * 0.2).rounded()), height: height) }
        return NSRect(x: origin.x, y: (origin.y + font.ascender - font.capHeight / 2 - d / 2).rounded(), width: d, height: d)
    }

    /// Draws the marker beside a cell's text, which starts at `origin` (the text has room for it).
    func drawMarker(of cell: Cell, at origin: NSPoint, height: CGFloat) {
        guard cell.row < content.rowCount, cell.column < content.columnCount, content.image(row: cell.row, column: cell.column) == nil,
              let marker = content.styles[cell.row][cell.column].stored.marker else { return }
        let box = markerRect(marker, at: origin, height: height)
        if marker == .quote {
            Theme.quoteBar.setFill()
            box.fill()
        } else {
            NoteLayoutManager.drawCheckbox(checked: marker == .checked, paper: textView?.palette.paper ?? Theme.paper, in: box)
        }
    }

    /// The cell whose checkbox is at `point`.
    func checkbox(at point: NSPoint) -> Cell? {
        guard case .cell(let cell)? = hit(at: point), content.image(row: cell.row, column: cell.column) == nil,
              let marker = content.styles[cell.row][cell.column].stored.marker, marker.isCheckbox else { return nil }
        let r = rect(of: cell), m = layout.metrics
        let origin = NSPoint(x: r.minX + m.padX, y: r.minY + m.padY + contentShift(of: cell))
        return markerRect(marker, at: origin, height: 0).insetBy(dx: -3, dy: -3).contains(point) ? cell : nil
    }

    /// Ticks the checkbox clicked, without going into its cell.
    func handleCheckboxClick(at point: NSPoint, event: NSEvent) -> Bool {
        guard textView?.isEditable == true, event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty,
              let cell = checkbox(at: point) else { return false }
        toggleChecked(cell)
        return true
    }

    func toggleChecked(_ cell: Cell) {
        let checking = content.styles[cell.row][cell.column].stored.marker == .unchecked
        formatCells(CellRange(anchor: cell, head: cell), .toggleChecked(nested: false, at: nil), name: checking ? "Check" : "Uncheck")
    }
}

extension TableContent {
    /// The cells that are headings, which widgets that ignore headings skip.
    var headingCells: [CellSpot] {
        styles.enumerated().flatMap { r, row in
            row.indices.filter { row[$0].stored.heading > 0 }.map { CellSpot(row: UInt32(r), column: UInt32($0)) }
        }
    }
}

extension TableView.CellRange {
    var area: CellArea {
        CellArea(top: UInt32(rows.lowerBound), left: UInt32(columns.lowerBound), bottom: UInt32(rows.upperBound), right: UInt32(columns.upperBound))
    }
}

extension TableCellEditor {
    /// What's typed next is formatted like the text before the caret.
    func takeTypingAttributes() {
        let sel = selectedRange()
        guard sel.length == 0, let storage = textStorage else { return }
        typingAttributes = sel.location > 0 && sel.location <= storage.length ? storage.attributes(at: sel.location - 1, effectiveRange: nil) : [:]
    }

    /// Whether carets at `a` and `b` are on the same line, as it's drawn.
    func isOnSameLine(_ a: Int, _ b: Int) -> Bool {
        let length = (string as NSString).length
        guard length > 0, let layoutManager, let container = textContainer else { return true }
        layoutManager.ensureLayout(for: container)
        func y(_ at: Int) -> CGFloat {
            if at == length, string.hasSuffix(CellText.softBreak) { return layoutManager.extraLineFragmentRect.minY }
            return layoutManager.lineFragmentRect(forGlyphAt: layoutManager.glyphIndexForCharacter(at: min(at, length - 1)), effectiveRange: nil).minY
        }
        return y(a) == y(b)
    }

    /// The formatting typed next, as the core names it.
    var typingKinds: [String] {
        let attrs = typingAttributes
        return CellFormatting.kinds.filter { $0.matches(attrs[$0.key]) }.map(\.name)
    }
}
