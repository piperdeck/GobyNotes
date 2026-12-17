import AppKit
@testable import SticklerCore
@testable import SticklerKit

extension Editor {
    /// Loads `text`, putting a table with `cells` in place of each `@table` line.
    func loadWithTable(_ text: String, cells: [[String]], configure: (inout TableContent) -> Void = { _ in }) {
        var content = TableContent(cells: cells)
        configure(&content)
        let s = NoteDocument.attributedString(text: text.replacingOccurrences(of: "@table", with: "\u{FFFC}"), bold: [], italic: [])
        let index = (s.string as NSString).range(of: "\u{FFFC}").location
        s.addAttribute(.attachment, value: TableAttachment(TableBlock(content)), range: NSRange(location: index, length: 1))
        view.setContent(s)
    }

    var table: TableView? { view.tableAttachments.first.flatMap { view.tableView(for: $0.1.block) } }
    var cells: [[String]] { table?.content.cells ?? [] }
    var active: TableView.Cell? { table?.active }

    func cell(_ row: Int, _ column: Int) -> TableView.Cell { TableView.Cell(row: row, column: column) }

    /// Types into the cell being edited.
    func typeInCell(_ s: String) {
        guard let editor = table?.editor else { return }
        event { editor.insertText(s, replacementRange: NSRange(location: NSNotFound, length: 0)) }
    }

    func pressInCell(_ selector: Selector) {
        guard let editor = table?.editor else { return }
        event { editor.doCommand(by: selector) }
    }

    /// Presses a key (by key code) in the cell being edited.
    func keyInCell(_ code: UInt16, _ flags: NSEvent.ModifierFlags = []) {
        guard let editor = table?.editor else { return }
        let event = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: 0,
                                     context: nil, characters: " ", charactersIgnoringModifiers: " ", isARepeat: false, keyCode: code)!
        self.event { editor.keyDown(with: event) }
    }
}

enum Key {
    static let returnKey: UInt16 = 36, tab: UInt16 = 48
    static let left: UInt16 = 123, right: UInt16 = 124, down: UInt16 = 125, up: UInt16 = 126
}

/// What a table holds, on its own.
@MainActor
struct TableContentTests {
    func normalizesToARectangle() {
        let t = TableContent(cells: [["a", "b"], ["c"], []], frozenRows: 9, frozenColumns: 9)
        expect(t.cells == [["a", "b"], ["c", ""], ["", ""]])
        expect(t.columnWidths.count == 2 && t.rowHeights.count == 3)
        expect(t.frozenRows == 3 && t.frozenColumns == 2)
        expect(TableContent(cells: []).cells == [[""]])
    }

    func insertsRemovesAndMoves() {
        var t = TableContent(cells: [["a", "b"], ["c", "d"]], frozenRows: 1, frozenColumns: 1)
        t.insertRow(at: 0)
        expect(t.cells == [["", ""], ["a", "b"], ["c", "d"]])
        expect(t.frozenRows == 2)
        t.removeRow(at: 0)
        expect(t.frozenRows == 1)
        t.insertColumn(at: 2)
        expect(t.cells == [["a", "b", ""], ["c", "d", ""]])
        expect(t.frozenColumns == 1)
        t.moveColumn(0, to: 2)
        expect(t.cells == [["b", "", "a"], ["d", "", "c"]])
        t.moveRow(1, to: 0)
        expect(t.cells == [["d", "", "c"], ["b", "", "a"]])
        t.removeColumn(at: 1)
        expect(t.cells == [["d", "c"], ["b", "a"]])
        var one = TableContent()
        one.removeRow(at: 0)
        one.removeColumn(at: 0)
        expect(one.cells == [[""]])
    }

    func readsAndWritesMarkdown() {
        let t = TableContent(cells: [["Name", "Qty"], ["a|b", "2"]])
        expect(t.markdown == "| Name | Qty |\n| --- | --- |\n| a\\|b | 2 |")
        let back = TableContent.parseMarkdown(t.markdown.components(separatedBy: "\n"))
        expect(back?.cells == t.cells)
        expect(TableContent.parseMarkdown(["| a | b |", "| not | rule |"]) == nil)
    }

    func savesAndLoads() throws {
        let content = TableContent(cells: [["a", "b"]], columnWidths: [80, nil], frozenRows: 1)
        let note = Note(version1: Note(text: "x\n\u{FFFC}\n", tables: [NoteTable(location: 2, content: content)]))
        let decoded = try JSONDecoder().decode(Note.self, from: try JSONEncoder().encode(note))
        expect(decoded.tables == note.tables)
        let s = NoteDocument.attributedString(decoded)
        expect(NoteDocument.tables(in: s) == note.tables)
        // Tables are content: searchable, and not blank; but they aren't part of the title.
        expect(decoded.matches(["b"]))
        expect(!Note(version1: Note(text: "\u{FFFC}", tables: [NoteTable(location: 0, content: TableContent())])).isBlank)
        expect(decoded.title == "x")
    }

    func columnsShrinkToFitUpToTheirMaximum() {
        let font = NSFont.systemFont(ofSize: 14)
        let m = TableMetrics(font: font)
        let long = String(repeating: "word ", count: 40)
        var content = TableContent(cells: [["hi", "", long]])
        var layout = TableLayout(content: content, metrics: m)
        let hiWidth = ceil(CellText.size("hi", font: font, width: nil).width) + 2 * m.padX
        expect(layout.columnWidths[0] == max(m.minColumnWidth, hiWidth.rounded()))
        expect(layout.columnWidths[1] == m.minColumnWidth)
        expect(layout.columnWidths[2] == m.defaultMaxColumnWidth)
        // The long cell wraps, so its row is taller than one line.
        expect(layout.rowHeights[0] > m.minRowHeight * 2)
        content.columnWidths[2] = 100
        content.rowHeights[0] = 30
        layout = TableLayout(content: content, metrics: m)
        expect(layout.columnWidths[2] == 100)
        expect(layout.rowHeights[0] == 30)
    }
}

/// Tables in the editor.
@MainActor
struct TableEditorTests {
    func typingMacroMakesTableAndEditsIt() {
        let e = Editor()
        e.type(":ta")
        expect(e.view.widgetCompletion?.matches == [.table])
        e.type("ble ")
        expect(e.text == "\u{FFFC}\n")
        expect(e.view.tables.count == 1)
        expect(e.active == e.cell(0, 0))
        e.typeInCell("Fruit")
        expect(e.cells == [["Fruit"]])
        expect(e.view.tables.first?.content.cells == [["Fruit"]])
        // Undo takes back the cell's edit, then the table.
        e.undo.undo()
        expect(e.cells == [[""]])
        e.undo.undo()
        expect(e.text == ":table")
    }

    func tabAndReturnMoveAndGrow() {
        let e = Editor()
        e.type(":table ")
        e.typeInCell("a")
        e.pressInCell(#selector(NSResponder.insertTab(_:)))
        expect(e.cells == [["a", ""]])
        expect(e.active == e.cell(0, 1))
        e.typeInCell("b")
        // Return goes to the next row in the column the Tabs started from.
        e.pressInCell(#selector(NSResponder.insertNewline(_:)))
        expect(e.cells == [["a", "b"], ["", ""]])
        expect(e.active == e.cell(1, 0))
        // Undo takes back the new row, then the typing.
        e.undo.undo()
        expect(e.cells == [["a", "b"]])
        expect(e.active == e.cell(0, 0))
        e.undo.redo()
        expect(e.cells == [["a", "b"], ["", ""]])
        e.table?.activate(e.cell(1, 1))
        e.pressInCell(#selector(NSResponder.insertBacktab(_:)))
        expect(e.active == e.cell(1, 0))
        // Nothing to the left of the first column.
        e.pressInCell(#selector(NSResponder.insertBacktab(_:)))
        expect(e.active == e.cell(1, 0))
        // ⌘↑ goes up, and the empty row it leaves is pruned. Tab moves right without
        // adding a column while there is one.
        e.keyInCell(Key.up, .command)
        expect(e.active == e.cell(0, 0))
        expect(e.cells == [["a", "b"]])
        e.pressInCell(#selector(NSResponder.insertTab(_:)))
        expect(e.active == e.cell(0, 1))
        expect(e.cells == [["a", "b"]])
    }

    func emptyEdgesArePrunedUnlessTheCursorIsThere() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "", ""], ["", "", ""], ["", "", ""]])
        let table = try require(e.table)
        // Someone else's cursor is in the table: nothing goes while it is.
        let index = try require(e.view.location(of: table.block))
        e.view.remoteCursorsView.cursors = [.init(id: "d", color: .red, label: "Alex", ranges: [NSRange(location: index, length: 1)], movedAt: Date())]
        table.activate(e.cell(0, 0))
        table.deactivate()
        expect(e.cells == [["a", "", ""], ["", "", ""], ["", "", ""]])
        e.view.remoteCursorsView.cursors = []
        // Going into a cell prunes what nobody is in.
        table.activate(e.cell(0, 0))
        expect(e.cells == [["a"]])
        e.pressInCell(#selector(NSResponder.insertTab(_:)))
        table.activate(e.cell(0, 1))
        e.pressInCell(#selector(NSResponder.insertNewline(_:)))
        // The new column and row hold the cursor, so they stay.
        expect(e.cells == [["a", ""], ["", ""]])
        expect(e.active == e.cell(1, 1))
        e.typeInCell("x")
        e.keyInCell(Key.up, .command)
        expect(e.cells == [["a", ""], ["", "x"]])
        // Emptied again and left, the column and row go.
        e.keyInCell(Key.down, .command)
        e.table?.editor.selectAll(nil)
        e.typeInCell("")
        e.event { e.table?.editor.deleteBackward(nil) }
        e.pressInCell(#selector(NSResponder.insertBacktab(_:)))
        expect(e.cells == [["a"], [""]])
        expect(e.active == e.cell(1, 0))
        e.event { e.table?.deactivate() }
        expect(e.cells == [["a"]])
        // Undo goes back to the edit before (the "x" being deleted), not to the pruning.
        // (Skipping the harness's empty undo groups from moving between cells, which AppKit drops.)
        while e.undo.canUndo, e.cells == [["a"]] { e.undo.undo() }
        expect(e.cells == [["a", ""], ["", "x"]])
        // Interior empty rows and columns stay.
        var content = TableContent(cells: [["a", "", "b"], ["", "", ""], ["c", "", ""], ["", "", ""]])
        content.pruneEmptyEdges(keepingRow: nil, keepingColumn: nil)
        expect(content.cells == [["a", "", "b"], ["", "", ""], ["c", "", ""]])
        var single = TableContent()
        expect(!single.pruneEmptyEdges())
    }

    func insertingAtTheEdgeTakesTheCursor() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"]])
        let table = try require(e.table)
        let item = NSMenuItem()
        item.tag = 1
        e.event { table.insertColumnRight(item) }
        expect(e.cells == [["a", "b", ""]])
        expect(e.active == e.cell(0, 2))
        item.tag = 0
        e.event { table.insertRowBelow(item) }
        expect(e.cells == [["a", "b", ""], ["", "", ""]])
        expect(e.active == e.cell(1, 2))
    }

    func enteringACellSelectsItsText() {
        let e = Editor()
        e.loadWithTable("@table", cells: [["one", "two"]])
        e.table?.activate(e.cell(0, 1))
        expect(e.table?.editor.selectedRange() == NSRange(location: 0, length: 3))
        e.typeInCell("2")
        expect(e.cells == [["one", "2"]])
        e.pressInCell(#selector(NSResponder.insertBacktab(_:)))
        expect(e.table?.editor.selectedRange() == NSRange(location: 0, length: 3))
    }

    func upFromTopRowGoesToLineAbove() {
        let e = Editor()
        e.loadWithTable("above\n@table\nbelow", cells: [["a"], ["b"]])
        e.table?.activate(e.cell(0, 0))
        e.keyInCell(Key.up, .command)
        expect(e.active == nil)
        expect(e.view.selectedRange() == NSRange(location: 5, length: 0))
        // With nothing above, a line is made.
        let f = Editor()
        f.loadWithTable("@table", cells: [["a"]])
        f.table?.activate(f.cell(0, 0))
        f.keyInCell(Key.up, .command)
        expect(f.text == "\n\u{FFFC}")
        expect(f.view.selectedRange() == NSRange(location: 0, length: 0))
    }

    func shiftReturnBreaksTheLineInACell() {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"]])
        e.table?.activate(e.cell(0, 0), caret: .end)
        e.keyInCell(Key.returnKey, .shift)
        e.typeInCell("c")
        expect(e.cells == [["a\u{2028}c", "b"]])
        expect(e.active == e.cell(0, 0))
        // The row grows to fit both lines.
        let layout = e.table!.layout
        expect(layout.rowHeights[0] > layout.metrics.lineHeight + 2 * layout.metrics.padY)
        // In Markdown it's a <br>, and comes back as a line break.
        let markdown = e.table!.content.markdown
        expect(markdown.hasPrefix("| a<br>c | b |"))
        expect(TableContent.parseMarkdown(markdown.components(separatedBy: "\n"))?.cells == [["a\u{2028}c", "b"]])
    }

    func optionReturnAndTabInsertThenMove() {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"], ["c", "d"]])
        e.table?.activate(e.cell(0, 0))
        // Tab to b, then ⌥Return adds a row under the first and goes to the starting column.
        e.pressInCell(#selector(NSResponder.insertTab(_:)))
        e.keyInCell(Key.returnKey, .option)
        expect(e.cells == [["a", "b"], ["", ""], ["c", "d"]])
        expect(e.active == e.cell(1, 0))
        // ⌥Tab adds a column to the right and moves into it.
        e.keyInCell(Key.tab, .option)
        expect(e.cells == [["a", "", "b"], ["", "", ""], ["c", "", "d"]])
        expect(e.active == e.cell(1, 1))
        // Each is one undoable step.
        e.undo.undo()
        expect(e.cells.first?.count == 2)
    }

    func commandReturnAndDownGoBelow() {
        let e = Editor()
        e.loadWithTable("@table\nbelow", cells: [["a"], ["b"]])
        e.table?.activate(e.cell(0, 0))
        e.keyInCell(Key.down, .command)
        expect(e.active == e.cell(1, 0))
        e.keyInCell(Key.down, .command)
        expect(e.active == nil)
        expect(e.view.selectedRange() == NSRange(location: 2, length: 0))
        expect(e.cells == [["a"], ["b"]])
        e.table?.activate(e.cell(0, 0))
        e.keyInCell(Key.returnKey, .command)
        expect(e.view.selectedRange() == NSRange(location: 2, length: 0))
        // At the end of the note, a line is made.
        let f = Editor()
        f.loadWithTable("x\n@table", cells: [["a"]])
        f.table?.activate(f.cell(0, 0))
        f.keyInCell(Key.returnKey, .command)
        expect(f.text == "x\n\u{FFFC}\n")
        expect(f.view.selectedRange() == NSRange(location: 4, length: 0))
    }

    func arrowsGoIntoTables() {
        let e = Editor()
        e.loadWithTable("above\n@table\nbelow", cells: [["a"], ["b"]])
        e.select(2)
        e.press(#selector(NSResponder.moveDown(_:)))
        expect(e.active == e.cell(0, 0))
        e.table?.deactivate()
        e.select(10)
        e.press(#selector(NSResponder.moveUp(_:)))
        expect(e.active == e.cell(1, 0))
    }

    func leftAndRightGoIntoTables() throws {
        let e = Editor()
        e.loadWithTable("above\n@table\n\tbelow", cells: [["ab", "cd"], ["ef", "gh"]])
        let table = try require(e.table)
        e.select(5)
        e.press(#selector(NSResponder.moveRight(_:)))
        expect(e.active == e.cell(0, 0))
        expect(table.editor.selectedRange() == NSRange(location: 0, length: 0))
        table.deactivate()
        // From the start of the (indented) line after it, left goes to the end of the last cell.
        e.select(9)
        e.press(#selector(NSResponder.moveLeft(_:)))
        expect(e.active == e.cell(1, 1))
        expect(table.editor.selectedRange() == NSRange(location: 2, length: 0))
        table.deactivate()
        // Elsewhere on those lines, the arrows move as usual.
        e.select(4)
        e.press(#selector(NSResponder.moveRight(_:)))
        expect(e.active == nil && e.caret == 5)
        e.select(10)
        e.press(#selector(NSResponder.moveLeft(_:)))
        expect(e.active == nil && e.caret == 9)
    }

    func controlOptionCommandArrowsMoveRowsAndColumns() {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"], ["c", "d"]])
        e.table?.activate(e.cell(0, 0))
        let move: NSEvent.ModifierFlags = [.control, .option, .command]
        e.keyInCell(Key.down, move)
        expect(e.cells == [["c", "d"], ["a", "b"]])
        expect(e.active == e.cell(1, 0))
        e.keyInCell(Key.right, move)
        expect(e.cells == [["d", "c"], ["b", "a"]])
        expect(e.active == e.cell(1, 1))
        e.undo.undo()
        expect(e.cells == [["c", "d"], ["a", "b"]])
        // ⌥ and an arrow is left to the text.
        e.keyInCell(Key.up, .option)
        expect(e.cells == [["c", "d"], ["a", "b"]])
        expect(e.active == e.cell(1, 1))
    }

    func arrowsAtTheEdgeOfTextMoveBetweenCells() throws {
        let e = Editor()
        e.loadWithTable("above\n@table\nbelow", cells: [["ab", "cd"], ["ef", "gh"]])
        let table = try require(e.table)
        table.activate(e.cell(0, 0), caret: .end)
        // Right from the end goes to the start of the next cell…
        e.keyInCell(Key.right)
        expect(e.active == e.cell(0, 1))
        expect(table.editor.selectedRange() == NSRange(location: 0, length: 0))
        // …but not from the middle of the text.
        table.activate(e.cell(0, 1), caret: .end)
        table.editor.setSelectedRange(NSRange(location: 1, length: 0))
        expect(!table.arrowOutOfText(.right))
        // Down and up go through a cell's own lines first.
        e.event { table.update("Text") { $0.setText("ab" + CellText.softBreak + "cd", row: 0, column: 1) } }
        table.editor.setSelectedRange(NSRange(location: 1, length: 0))
        expect(!table.arrowOutOfText(.down))
        table.editor.setSelectedRange(NSRange(location: 4, length: 0))
        expect(!table.arrowOutOfText(.up))
        // Down from anywhere on the last one goes to the start of the cell below; left from the start to the end of the cell before.
        e.keyInCell(Key.down)
        expect(e.active == e.cell(1, 1))
        expect(table.editor.selectedRange() == NSRange(location: 0, length: 0))
        e.keyInCell(Key.left)
        expect(e.active == e.cell(1, 0))
        expect(table.editor.selectedRange() == NSRange(location: 2, length: 0))
        // Up from anywhere on the first goes to the end of the cell above.
        table.editor.setSelectedRange(NSRange(location: 1, length: 0))
        e.keyInCell(Key.up)
        expect(e.active == e.cell(0, 0))
        expect(table.editor.selectedRange() == NSRange(location: 2, length: 0))
        // Out of the top row: the end of the line above. Out of the bottom row: the start of the line below.
        table.editor.setSelectedRange(NSRange(location: 0, length: 0))
        e.keyInCell(Key.up)
        expect(e.active == nil)
        expect(e.view.selectedRange() == NSRange(location: 5, length: 0))
        table.activate(e.cell(1, 0), caret: .end)
        e.keyInCell(Key.down)
        expect(e.view.selectedRange() == NSRange(location: 8, length: 0))
        expect(e.text == "above\n\u{FFFC}\nbelow")
    }

    func leftAndRightWrapBetweenRows() throws {
        let e = Editor()
        e.loadWithTable("above\n@table\nbelow", cells: [["ab", "cd"], ["ef", "gh"]])
        let table = try require(e.table)
        table.activate(e.cell(0, 1), caret: .end)
        e.keyInCell(Key.right)
        expect(e.active == e.cell(1, 0))
        expect(table.editor.selectedRange() == NSRange(location: 0, length: 0))
        e.keyInCell(Key.left)
        expect(e.active == e.cell(0, 1))
        expect(table.editor.selectedRange() == NSRange(location: 2, length: 0))
        // From the last cell, right leaves below; from the first, left leaves above.
        table.activate(e.cell(1, 1), caret: .end)
        e.keyInCell(Key.right)
        expect(e.active == nil)
        expect(e.view.selectedRange() == NSRange(location: 8, length: 0))
        table.activate(e.cell(0, 0), caret: .start)
        e.keyInCell(Key.left)
        expect(e.active == nil)
        expect(e.view.selectedRange() == NSRange(location: 5, length: 0))
    }

    func leavingWithNowhereToGoMakesALine() {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a"]])
        e.table?.activate(e.cell(0, 0), caret: .end)
        e.keyInCell(Key.down)
        expect(e.text == "\u{FFFC}\n")
        expect(e.view.selectedRange() == NSRange(location: 2, length: 0))
        e.table?.activate(e.cell(0, 0), caret: .start)
        e.keyInCell(Key.up)
        expect(e.text == "\n\u{FFFC}\n")
        expect(e.view.selectedRange() == NSRange(location: 0, length: 0))
        // A widget's line isn't somewhere the caret can go either.
        let f = Editor()
        f.loadWithTable("@table\n:count", cells: [["a"]])
        NoteDocument.makeWidgets(in: f.view.textStorage!)
        f.table?.activate(f.cell(0, 0), caret: .end)
        f.keyInCell(Key.down)
        expect(f.text == "\u{FFFC}\n\n\u{FFFC}")
        expect(f.view.selectedRange() == NSRange(location: 2, length: 0))
    }

    func arrowsGoStraightIntoAnAdjacentTable() throws {
        let e = Editor()
        let s = NoteDocument.attributedString(text: "\u{FFFC}\n\u{FFFC}", bold: [], italic: [])
        s.addAttribute(.attachment, value: TableAttachment(TableBlock(TableContent(cells: [["a", "b"]]))), range: NSRange(location: 0, length: 1))
        s.addAttribute(.attachment, value: TableAttachment(TableBlock(TableContent(cells: [["c", "d"], ["e", "f"]]))), range: NSRange(location: 2, length: 1))
        e.view.setContent(s)
        let first = try require(e.view.tableView(at: 0)), second = try require(e.view.tableView(at: 2))
        first.activate(e.cell(0, 1), caret: .end)
        e.event { _ = first.arrowOutOfText(.down) }
        expect(second.active == e.cell(0, 1))
        expect(second.editor.selectedRange() == NSRange(location: 0, length: 0))
        second.activate(e.cell(0, 1), caret: .start)
        e.event { _ = second.arrowOutOfText(.up) }
        expect(first.active == e.cell(0, 1))
        expect(first.editor.selectedRange() == NSRange(location: 1, length: 0))
        // Return-based ways out make a line between them instead.
        first.activate(e.cell(0, 0))
        e.event { first.navigate(.down, via: .arrow) }
        expect(second.active == e.cell(0, 0))
        e.event { e.view.leaveTable(second, below: false) }
        expect(e.text == "\u{FFFC}\n\n\u{FFFC}")
        expect(e.view.selectedRange() == NSRange(location: 2, length: 0))
    }

    func controlCommandArrowsResize() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a long cell", "b"]])
        let table = try require(e.table)
        table.activate(e.cell(0, 0))
        let width = table.layout.columnWidths[0]
        e.keyInCell(Key.left, [.control, .command])
        expect(table.content.columnWidths[0] == Double(width - TableView.resizeStep))
        expect(table.layout.columnWidths[0] == width - TableView.resizeStep)
        let height = table.layout.rowHeights[0]
        e.keyInCell(Key.down, [.control, .command])
        expect(table.content.rowHeights[0] == Double(height + TableView.resizeStep))
    }

    func escapeSelectsTableAndReturnGoesBack() {
        let e = Editor()
        e.loadWithTable("x\n@table\ny", cells: [["a"]])
        e.table?.activate(e.cell(0, 0))
        e.pressInCell(#selector(NSResponder.cancelOperation(_:)))
        expect(e.active == nil)
        expect(e.view.selectedRange() == NSRange(location: 2, length: 1))
        expect(e.table?.isSelectedAsObject == true)
        e.returnKey()
        expect(e.active == e.cell(0, 0))
        expect(e.text == "x\n\u{FFFC}\ny")
    }

    func backspaceAfterTableSelectsIt() {
        let e = Editor()
        e.loadWithTable("@table\nhello", cells: [["a"]])
        e.select(2)
        e.backspace()
        expect(e.view.selectedRange() == NSRange(location: 0, length: 1))
        expect(e.text == "\u{FFFC}\nhello")
    }

    func typingBesideTableStartsNewLine() {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a"]])
        e.select(1)
        e.type("hi")
        expect(e.text == "\u{FFFC}\nhi")
    }

    func deletingAndUndoKeepTheTable() {
        let e = Editor()
        e.loadWithTable("x\n@table\ny", cells: [["a", "b"]])
        e.event { e.table.map(e.view.deleteTable) }
        expect(e.text == "x\ny")
        expect(e.table == nil)
        e.undo.undo()
        expect(e.text == "x\n\u{FFFC}\ny")
        expect(e.cells == [["a", "b"]])
    }

    func menuFreezesAndInserts() {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"], ["c", "d"]])
        let table = e.table!
        func item(_ tag: Int) -> NSMenuItem { let i = NSMenuItem(); i.tag = tag; return i }
        e.event { table.freezeRows(item(0)) }
        expect(table.content.frozenRows == 1)
        e.event { table.freezeRows(item(0)) }
        expect(table.content.frozenRows == 0)
        e.event { table.freezeColumns(item(1)) }
        expect(table.content.frozenColumns == 2)
        e.event { table.insertColumnRight(item(0)) }
        expect(e.cells == [["a", "", "b"], ["c", "", "d"]])
        e.event { table.deleteRow(item(0)) }
        expect(e.cells == [["c", "", "d"]])
        e.undo.undo()
        expect(e.cells == [["a", "", "b"], ["c", "", "d"]])
    }

    func wideTablesScrollUnderFrozenColumns() throws {
        let e = Editor()
        let wide = Array(repeating: String(repeating: "x", count: 30), count: 5)
        e.loadWithTable("@table\nafter", cells: [wide, wide]) { $0.frozenColumns = 1 }
        let table = try require(e.table)
        expect(table.frame.width == e.view.bounds.width)
        expect(table.maxScrollX > 0)
        let frozen = table.element(row: 0, column: 0).rect
        let moving = table.element(row: 0, column: 2).rect
        table.setScrollX(50)
        expect(table.element(row: 0, column: 0).rect == frozen)
        expect(table.element(row: 0, column: 2).rect == moving.offsetBy(dx: -50, dy: 0))
        // Scrolled cells are drawn only to the right of the frozen column.
        expect(table.element(row: 0, column: 2).clip.minX == frozen.maxX)
        table.setScrollX(100_000)
        expect(table.scrollX == table.maxScrollX)
        // The rest of the note sits below the table.
        let below = e.view.rect(forCharacterAt: 2)
        expect(below.minY >= table.frame.maxY - 1)
    }

    func copyGivesMarkdownAndPasteMakesTable() {
        let e = Editor()
        e.loadWithTable("x\n@table\n", cells: [["a", "b"], ["1", "2"]])
        let fragment = e.view.textStorage!.attributedSubstring(from: NSRange(location: 0, length: 4))
        expect(NoteDocument.forOtherApps(fragment).string == "x\n| a | b |\n| --- | --- |\n| 1 | 2 |\n")
        let pasted = NSMutableAttributedString(string: "before\n| a | b |\n|---|:-:|\n| 1 | 2 |\nafter")
        let made = e.view.imported(pasted, firstLine: .convert)
        expect(made.string == "before\n\u{FFFC}\nafter")
        expect(NoteDocument.tables(in: made).first?.content.cells == [["a", "b"], ["1", "2"]])
    }

    func editsReachTheNote() {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a"]])
        var changes = 0
        let token = NotificationCenter.default.addObserver(forName: NSText.didChangeNotification, object: e.view, queue: nil) { _ in
            changes += 1
        }
        defer { NotificationCenter.default.removeObserver(token) }
        e.table?.activate(e.cell(0, 0))
        e.typeInCell("z")
        expect(changes >= 1)
        expect(e.view.tables.first?.content.cells == [["z"]])
    }

    func pastedLineBreaksBecomeSpaces() {
        expect(TableCellEditor.singleLine("a\nb\tc\n\nd") == "a b c d")
    }

    func returnGoesBackToTheStartingColumn() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b", "c"], ["d", "e", "f"]])
        let table = try require(e.table)
        table.activate(e.cell(0, 1))
        e.pressInCell(#selector(NSResponder.insertTab(_:)))
        expect(e.active == e.cell(0, 2) && table.startCell == e.cell(0, 1))
        // Return: the next row, in the column the run started in.
        e.pressInCell(#selector(NSResponder.insertNewline(_:)))
        expect(e.active == e.cell(1, 1) && table.startCell == e.cell(0, 1))
        e.pressInCell(#selector(NSResponder.insertTab(_:)))
        // Past the last row, a row is added, still in that column.
        e.pressInCell(#selector(NSResponder.insertNewline(_:)))
        expect(e.cells.count == 3 && e.active == e.cell(2, 1))
        // Entering a cell any other way starts a new run there.
        e.keyInCell(Key.right, .command)
        expect(e.active == e.cell(2, 2) && table.startCell == e.cell(2, 2))
        table.activate(e.cell(0, 0))
        expect(table.startCell == e.cell(0, 0))
        table.deactivate()
        expect(table.startCell == nil)
    }

        func pastedTabsAndLinesFillCells() throws {
        expect(TableView.grid(from: "plain text") == nil)
        expect(TableView.grid(from: "one line\n") == nil)
        expect(TableView.grid(from: "a\tb\r\nc\n") == [["a", "b"], ["c", ""]])
        let e = Editor()
        e.loadWithTable("@table", cells: [["x", "y"], ["z", "w"]])
        let table = try require(e.table)
        table.activate(e.cell(1, 1))
        e.event { table.editor.paste(text: "1\t2\n3\t4\n") }
        // It runs past the edge, so a row and a column are added.
        expect(e.cells == [["x", "y", ""], ["z", "1", "2"], ["", "3", "4"]])
        expect(table.cellSelection == TableView.CellRange(anchor: e.cell(1, 1), head: e.cell(2, 2)))
        e.undo.undo()
        expect(e.cells == [["x", "y"], ["z", "w"]])
        // Text without tabs or line breaks stays in the cell.
        table.activate(e.cell(0, 0))
        e.event { table.editor.paste(text: "just this") }
        expect(e.cells[0][0] == "just this" && e.active == e.cell(0, 0))
    }
}

/// Selecting several cells, rows or columns at once.
@MainActor
struct TableSelectionTests {
    typealias Range = TableView.CellRange

    func deleteClearsSelectedCells() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b", "c"], ["d", "e", "f"], ["g", "h", "i"]])
        let table = try require(e.table)
        table.activate(e.cell(0, 0))
        table.selectCells(Range(anchor: e.cell(0, 1), head: e.cell(1, 2)))
        expect(e.active == nil)
        expect(table.selectedCellsText == "b\tc\ne\tf")
        e.event { table.doCommand(by: #selector(NSResponder.deleteBackward(_:))) }
        expect(e.cells == [["a", "", ""], ["d", "", ""], ["g", "h", "i"]])
        // Still selected, and the emptied column isn't pruned while it is.
        expect(table.cellSelection == Range(anchor: e.cell(0, 1), head: e.cell(1, 2)))
        e.undo.undo()
        expect(e.cells == [["a", "b", "c"], ["d", "e", "f"], ["g", "h", "i"]])
    }

    func commandDeleteDeletesSelectedRowsAndColumns() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b", "c"], ["d", "e", "f"], ["g", "h", "i"]])
        let table = try require(e.table)
        let commandDelete = #selector(NSResponder.deleteToBeginningOfLine(_:))
        // Two whole rows.
        table.selectCells(Range(anchor: e.cell(0, 0), head: e.cell(1, 2)))
        e.event { table.doCommand(by: commandDelete) }
        expect(e.cells == [["g", "h", "i"]])
        e.undo.undo()
        expect(e.cells == [["a", "b", "c"], ["d", "e", "f"], ["g", "h", "i"]])
        // A whole column.
        table.selectCells(Range(anchor: e.cell(0, 1), head: e.cell(2, 1)))
        e.event { table.doCommand(by: commandDelete) }
        expect(e.cells == [["a", "c"], ["d", "f"], ["g", "i"]])
        // Part of a row only empties the cells.
        table.selectCells(Range(anchor: e.cell(0, 0), head: e.cell(0, 0)))
        e.event { table.doCommand(by: commandDelete) }
        expect(e.cells == [["", "c"], ["d", "f"], ["g", "i"]])
        // All of it deletes the table.
        table.selectCells(Range(anchor: e.cell(0, 0), head: e.cell(2, 1)))
        e.event { table.doCommand(by: commandDelete) }
        expect(e.table == nil)
    }

    func shiftArrowsSelectFromACell() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"], ["c", "d"]])
        let table = try require(e.table)
        table.activate(e.cell(0, 0))
        // All of the cell's text is selected, so Shift-→ selects cells.
        e.keyInCell(Key.right, .shift)
        expect(table.cellSelection == Range(anchor: e.cell(0, 0), head: e.cell(0, 1)))
        e.event { table.doCommand(by: #selector(NSResponder.moveDownAndModifySelection(_:))) }
        expect(table.selectedCellsText == "a\tb\nc\td")
        // An arrow on its own goes back to editing a cell.
        e.event { table.doCommand(by: #selector(NSResponder.moveLeft(_:))) }
        expect(table.cellSelection == nil && e.active == e.cell(1, 0))
        // With the caret inside the text, Shift-→ selects text as usual.
        table.activate(e.cell(0, 0), caret: .start)
        e.keyInCell(Key.right, .shift)
        expect(table.cellSelection == nil)
    }

    func deleteInALoneEmptyCellDeletesTheTable() throws {
        let e = Editor()
        e.loadWithTable("before\n@table\nafter", cells: [["a"]])
        let table = try require(e.table)
        table.activate(e.cell(0, 0))
        e.event { table.editor.doCommand(by: #selector(NSResponder.deleteBackward(_:))) }
        // Emptying it leaves the table…
        expect(e.table != nil && e.cells == [[""]])
        // …and deleting again in the empty cell takes it away.
        e.event { table.editor.doCommand(by: #selector(NSResponder.deleteBackward(_:))) }
        expect(e.table == nil)
        // With more than one cell, an empty one just stays empty.
        let f = Editor()
        f.loadWithTable("@table", cells: [["", "b"]])
        let other = try require(f.table)
        other.activate(f.cell(0, 0))
        f.event { other.editor.doCommand(by: #selector(NSResponder.deleteBackward(_:))) }
        expect(f.table != nil)
    }

    func shiftArrowsCarryOnOutOfTheText() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["abc", "x"], ["y", "z"]])
        let table = try require(e.table)
        table.activate(e.cell(0, 1), caret: .start)
        table.activate(e.cell(0, 0), caret: .start)
        let editor = table.editor
        editor.setSelectedRange(NSRange(location: 1, length: 0))
        // From the middle, Shift-← selects the text before the caret…
        e.keyInCell(Key.left, .shift)
        expect(table.cellSelection == nil && editor.selectedRange() == NSRange(location: 0, length: 1))
        // …and once it can go no further, carries on into the cells.
        e.keyInCell(Key.down, .shift)
        e.keyInCell(Key.down, .shift)
        expect(table.cellSelection == Range(anchor: e.cell(0, 0), head: e.cell(1, 0)))
    }

    func rowsAndColumnsSelectWhole() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b", "c"], ["d", "e", "f"]])
        let table = try require(e.table)
        table.selectLine(isColumn: true, index: 2, extending: false)
        expect(table.cellSelection == Range(anchor: e.cell(0, 2), head: e.cell(1, 2)))
        table.selectLine(isColumn: true, index: 1, extending: true)
        expect(table.selectedCellsText == "b\tc\ne\tf")
        table.selectLine(isColumn: false, index: 1, extending: false)
        expect(table.selectedCellsText == "d\te\tf")
        e.event { table.doCommand(by: #selector(NSResponder.deleteForward(_:))) }
        expect(e.cells == [["a", "b", "c"], ["", "", ""]])
        // Once the selection goes, the emptied last row is pruned.
        table.clearCellSelection()
        expect(e.cells == [["a", "b", "c"]])
    }

    func sizesApplyToEverySelectedLine() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b", "c"], ["d", "e", "f"]]) {
            $0.columnWidths = [nil, 90, nil]
            $0.rowHeights = [nil, 60]
        }
        let table = try require(e.table)
        func menu(atHandle row: Int, _ column: Int) throws -> NSMenu {
            let rect = table.element(row: row, column: column).rect
            let p = table.convert(NSPoint(x: rect.midX, y: rect.midY), to: nil)
            let event = NSEvent.mouseEvent(with: .rightMouseDown, location: p, modifierFlags: [], timestamp: 0, windowNumber: 0,
                                           context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
            return try require(table.menu(for: event))
        }
        func item(_ menu: NSMenu, _ title: String) throws -> NSMenuItem { try require(menu.item(withPlainTitle: title)) }
        // Column 0 alone has no maximum width to reset.
        let alone = try item(menu(atHandle: -1, 0), "Reset Maximum Width")
        expect(!alone.isEnabled)
        // With columns 0 and 1 selected, one of them has a maximum, so they can be reset together.
        table.selectLine(isColumn: true, index: 0, extending: false)
        table.selectLine(isColumn: true, index: 1, extending: true)
        let reset = try item(menu(atHandle: -1, 0), "Reset Maximum Width")
        expect(reset.isEnabled)
        e.event { _ = NSApp.sendAction(reset.action!, to: reset.target, from: reset) }
        expect(table.content.columnWidths == [nil, nil, nil])
        // A column outside the selection is just itself.
        expect(table.selectedLines(isColumn: true, including: 2) == [2])
        // Rows likewise.
        table.selectLine(isColumn: false, index: 0, extending: false)
        table.selectLine(isColumn: false, index: 1, extending: true)
        let resetRows = try item(menu(atHandle: 0, -1), "Reset Maximum Height")
        expect(resetRows.isEnabled)
        e.event { _ = NSApp.sendAction(resetRows.action!, to: resetRows.target, from: resetRows) }
        expect(table.content.rowHeights == [nil, nil])
    }

    func doubleClickingABorderResetsTheSize() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"], ["c", "d"]]) {
            $0.columnWidths = [90, 70]
            $0.rowHeights = [nil, 60]
        }
        let table = try require(e.table)
        func doubleClick(_ point: NSPoint) {
            let p = table.convert(point, to: nil)
            let event = NSEvent.mouseEvent(with: .leftMouseDown, location: p, modifierFlags: [], timestamp: 0, windowNumber: 0,
                                           context: nil, eventNumber: 0, clickCount: 2, pressure: 1)!
            e.event { table.mouseDown(with: event) }
        }
        let column = table.element(row: -1, column: 0).rect
        let edge = NSPoint(x: column.maxX, y: column.midY)
        expect(table.hit(at: edge) == .columnEdge(0))
        doubleClick(edge)
        expect(table.content.columnWidths == [nil, 70])
        e.undo.undo()
        expect(table.content.columnWidths == [90, 70])
        let row = table.element(row: 1, column: -1).rect
        let rowEdge = NSPoint(x: row.midX, y: row.maxY)
        expect(table.hit(at: rowEdge) == .rowEdge(1))
        doubleClick(rowEdge)
        expect(table.content.rowHeights == [nil, nil])
    }

    func typingReplacesTheFirstCell() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"], ["c", "d"]])
        let table = try require(e.table)
        table.selectCells(Range(anchor: e.cell(1, 1), head: e.cell(0, 0)))
        e.event { table.insertText("z") }
        expect(e.cells == [["z", "b"], ["c", "d"]])
        expect(table.cellSelection == nil && e.active == e.cell(0, 0))
    }
}

@MainActor
let tableChecks: [(String, () throws -> Void)] = [
    ("TableSelectionTests.doubleClickingABorderResetsTheSize", { try TableSelectionTests().doubleClickingABorderResetsTheSize() }),
    ("TableSelectionTests.sizesApplyToEverySelectedLine", { try TableSelectionTests().sizesApplyToEverySelectedLine() }),
    ("TableEditorTests.returnGoesBackToTheStartingColumn", { try TableEditorTests().returnGoesBackToTheStartingColumn() }),
    ("TableEditorTests.pastedTabsAndLinesFillCells", { try TableEditorTests().pastedTabsAndLinesFillCells() }),
    ("TableSelectionTests.deleteClearsSelectedCells", { try TableSelectionTests().deleteClearsSelectedCells() }),
    ("TableSelectionTests.commandDeleteDeletesSelectedRowsAndColumns", { try TableSelectionTests().commandDeleteDeletesSelectedRowsAndColumns() }),
    ("TableSelectionTests.deleteInALoneEmptyCellDeletesTheTable", { try TableSelectionTests().deleteInALoneEmptyCellDeletesTheTable() }),
    ("TableSelectionTests.shiftArrowsCarryOnOutOfTheText", { try TableSelectionTests().shiftArrowsCarryOnOutOfTheText() }),
    ("TableSelectionTests.shiftArrowsSelectFromACell", { try TableSelectionTests().shiftArrowsSelectFromACell() }),
    ("TableSelectionTests.rowsAndColumnsSelectWhole", { try TableSelectionTests().rowsAndColumnsSelectWhole() }),
    ("TableSelectionTests.typingReplacesTheFirstCell", { try TableSelectionTests().typingReplacesTheFirstCell() }),
    ("TableContentTests.normalizesToARectangle", { TableContentTests().normalizesToARectangle() }),
    ("TableContentTests.insertsRemovesAndMoves", { TableContentTests().insertsRemovesAndMoves() }),
    ("TableContentTests.readsAndWritesMarkdown", { TableContentTests().readsAndWritesMarkdown() }),
    ("TableContentTests.savesAndLoads", { try TableContentTests().savesAndLoads() }),
    ("TableContentTests.columnsShrinkToFitUpToTheirMaximum", { TableContentTests().columnsShrinkToFitUpToTheirMaximum() }),
    ("TableEditorTests.typingMacroMakesTableAndEditsIt", { TableEditorTests().typingMacroMakesTableAndEditsIt() }),
    ("TableEditorTests.tabAndReturnMoveAndGrow", { TableEditorTests().tabAndReturnMoveAndGrow() }),
    ("TableEditorTests.emptyEdgesArePrunedUnlessTheCursorIsThere", { try TableEditorTests().emptyEdgesArePrunedUnlessTheCursorIsThere() }),
    ("TableEditorTests.insertingAtTheEdgeTakesTheCursor", { try TableEditorTests().insertingAtTheEdgeTakesTheCursor() }),
    ("TableEditorTests.enteringACellSelectsItsText", { TableEditorTests().enteringACellSelectsItsText() }),
    ("TableEditorTests.upFromTopRowGoesToLineAbove", { TableEditorTests().upFromTopRowGoesToLineAbove() }),
    ("TableEditorTests.shiftReturnBreaksTheLineInACell", { TableEditorTests().shiftReturnBreaksTheLineInACell() }),
    ("TableEditorTests.optionReturnAndTabInsertThenMove", { TableEditorTests().optionReturnAndTabInsertThenMove() }),
    ("TableEditorTests.commandReturnAndDownGoBelow", { TableEditorTests().commandReturnAndDownGoBelow() }),
    ("TableEditorTests.leftAndRightGoIntoTables", { try TableEditorTests().leftAndRightGoIntoTables() }),
    ("TableEditorTests.arrowsGoIntoTables", { TableEditorTests().arrowsGoIntoTables() }),
    ("TableEditorTests.controlOptionCommandArrowsMoveRowsAndColumns", { TableEditorTests().controlOptionCommandArrowsMoveRowsAndColumns() }),
    ("TableEditorTests.arrowsAtTheEdgeOfTextMoveBetweenCells", { try TableEditorTests().arrowsAtTheEdgeOfTextMoveBetweenCells() }),
    ("TableEditorTests.leftAndRightWrapBetweenRows", { try TableEditorTests().leftAndRightWrapBetweenRows() }),
    ("TableEditorTests.leavingWithNowhereToGoMakesALine", { TableEditorTests().leavingWithNowhereToGoMakesALine() }),
    ("TableEditorTests.arrowsGoStraightIntoAnAdjacentTable", { try TableEditorTests().arrowsGoStraightIntoAnAdjacentTable() }),
    ("TableEditorTests.controlCommandArrowsResize", { try TableEditorTests().controlCommandArrowsResize() }),
    ("TableEditorTests.escapeSelectsTableAndReturnGoesBack", { TableEditorTests().escapeSelectsTableAndReturnGoesBack() }),
    ("TableEditorTests.backspaceAfterTableSelectsIt", { TableEditorTests().backspaceAfterTableSelectsIt() }),
    ("TableEditorTests.typingBesideTableStartsNewLine", { TableEditorTests().typingBesideTableStartsNewLine() }),
    ("TableEditorTests.deletingAndUndoKeepTheTable", { TableEditorTests().deletingAndUndoKeepTheTable() }),
    ("TableEditorTests.menuFreezesAndInserts", { TableEditorTests().menuFreezesAndInserts() }),
    ("TableEditorTests.wideTablesScrollUnderFrozenColumns", { try TableEditorTests().wideTablesScrollUnderFrozenColumns() }),
    ("TableEditorTests.copyGivesMarkdownAndPasteMakesTable", { TableEditorTests().copyGivesMarkdownAndPasteMakesTable() }),
    ("TableEditorTests.editsReachTheNote", { TableEditorTests().editsReachTheNote() }),
    ("TableEditorTests.pastedLineBreaksBecomeSpaces", { TableEditorTests().pastedLineBreaksBecomeSpaces() }),
]
