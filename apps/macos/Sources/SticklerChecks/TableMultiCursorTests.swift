import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Several cursors in a table's cells, added with ⌘-click, typed at together.
@MainActor
struct TableMultiCursorTests {
    private func load(_ cells: [[String]]) -> Editor {
        let e = Editor()
        e.loadWithTable("Above\n@table\nBelow", cells: cells)
        return e
    }

    /// Puts cursors at each of `places`, the last one primary, as ⌘-clicks would.
    private func place(_ e: Editor, _ places: [(TableView.Cell, NSRange)]) {
        guard let table = e.table else { return }
        e.event { table.activate(places[0].0, caret: .start) }
        table.setCellCursors(places.map { CellCursor($0.0, TextCursor($0.1)) }, primary: places.count - 1)
    }

    private func caret(_ location: Int) -> NSRange { NSRange(location: location, length: 0) }

    private func cursors(_ e: Editor) -> [String] {
        e.table?.cellCursorsWithPrimary().cursors.map { "\($0.cell.row),\($0.cell.column)@\($0.range.location)+\($0.range.length)" } ?? []
    }

    func typingGoesInAtEveryCursor() throws {
        let e = load([["one", "two"], ["three", "four"]])
        let table = try require(e.table)
        place(e, [(e.cell(0, 0), caret(3)), (e.cell(0, 1), caret(0)), (e.cell(1, 0), caret(5)), (e.cell(1, 0), caret(2))])
        expect(table.hasExtraCursors)
        expect(table.active == e.cell(1, 0))
        e.typeInCell("!")
        e.typeInCell("?")
        expect(e.cells == [["one!?", "!?two"], ["th!?ree!?", "four"]])
        expect(cursors(e) == ["0,0@5+0", "0,1@2+0", "1,0@4+0", "1,0@9+0"])
        // The primary cursor is the one placed last, in the cell being edited.
        expect(table.editor.selectedRange() == caret(4))
        expect(table.editor.string == "th!?ree!?")
        // One undo takes back the run of typing, and puts the cursors back.
        e.undo.undo()
        expect(e.cells == [["one", "two"], ["three", "four"]])
        expect(cursors(e) == ["0,0@3+0", "0,1@0+0", "1,0@2+0", "1,0@5+0"])
        e.undo.redo()
        expect(e.cells == [["one!?", "!?two"], ["th!?ree!?", "four"]])
    }

    func typingReplacesSelectionsAndKeepsBold() throws {
        let e = load([["alpha", "beta"]])
        let table = try require(e.table)
        let bold = NSMutableAttributedString(string: "beta")
        bold.addAttribute(.stBold, value: true, range: NSRange(location: 0, length: 4))
        e.event { table.update("Bold") { $0.formatting[0][1] = CellFormatting(of: bold) } }
        place(e, [(e.cell(0, 0), NSRange(location: 0, length: 2)), (e.cell(0, 1), caret(4))])
        e.typeInCell("X")
        expect(e.cells == [["Xpha", "betaX"]])
        // Typing at the end of bold text is bold too.
        let text = table.content.attributedText(row: 0, column: 1)
        expect(text.attribute(.stBold, at: 4, effectiveRange: nil) != nil)
    }

    func deletingAtEveryCursor() throws {
        let e = load([["one", "two"], ["three", ""]])
        place(e, [(e.cell(0, 0), caret(3)), (e.cell(0, 1), caret(0)), (e.cell(1, 0), caret(5))])
        e.pressInCell(#selector(NSResponder.deleteBackward(_:)))
        // A caret at the start of its text has nothing to take away; the others take a character.
        expect(e.cells == [["on", "two"], ["thre", ""]])
        e.pressInCell(#selector(NSResponder.deleteForward(_:)))
        expect(e.cells == [["on", "wo"], ["thre", ""]])
        e.pressInCell(#selector(NSResponder.deleteWordBackward(_:)))
        expect(e.cells == [["", "wo"], ["", ""]])
        // The deletes were one run, undone together.
        e.undo.undo()
        expect(e.cells == [["one", "two"], ["three", ""]])
    }

    func arrowsMoveEveryCursor() throws {
        let e = load([["ab", "cd"], ["ef", "gh"]])
        place(e, [(e.cell(0, 0), caret(1)), (e.cell(1, 1), caret(2))])
        e.pressInCell(#selector(NSResponder.moveRight(_:)))
        // At the end of its text, a caret goes on to the start of the next cell; at the end of
        // the last cell, it stays.
        expect(cursors(e) == ["0,0@2+0", "1,1@2+0"])
        e.pressInCell(#selector(NSResponder.moveRight(_:)))
        expect(cursors(e) == ["0,1@0+0", "1,1@2+0"])
        e.pressInCell(#selector(NSResponder.moveLeftAndModifySelection(_:)))
        expect(cursors(e) == ["0,1@0+0", "1,1@1+1"])
        e.pressInCell(#selector(NSResponder.moveUp(_:)))
        // Up from a cell goes to the end of the one above; from the top row it stays.
        expect(cursors(e) == ["0,1@0+0", "0,1@2+0"] || cursors(e) == ["0,1@0+0", "0,1@2+0"].reversed())
        expect(e.table?.hasExtraCursors == true)
        e.pressInCell(#selector(NSResponder.moveToBeginningOfLine(_:)))
        // Cursors that meet become one.
        expect(cursors(e) == ["0,1@0+0"])
        expect(e.table?.hasExtraCursors == false)
    }

    func tabAndReturnMoveEveryCursorToTheNextCell() throws {
        let e = load([["a", "b", "c"], ["d", "e", "f"]])
        place(e, [(e.cell(0, 0), caret(0)), (e.cell(1, 1), caret(1))])
        e.pressInCell(#selector(NSResponder.insertTab(_:)))
        expect(cursors(e) == ["0,1@0+1", "1,2@0+1"])
        e.pressInCell(#selector(NSResponder.insertTab(_:)))
        // At the table's edge a cursor stays, and no column is added.
        expect(cursors(e) == ["0,2@0+1", "1,2@0+1"])
        expect(e.cells[0].count == 3)
        e.pressInCell(#selector(NSResponder.insertNewline(_:)))
        // The two meet in the bottom row, and become one.
        expect(cursors(e) == ["1,2@0+1"])
        expect(e.cells.count == 2)
    }

    func shiftReturnBreaksTheLineAtEveryCursor() throws {
        let e = load([["ab", "cd"]])
        place(e, [(e.cell(0, 0), caret(1)), (e.cell(0, 1), caret(1))])
        e.keyInCell(36, [.shift])
        expect(e.cells == [["a" + CellText.softBreak + "b", "c" + CellText.softBreak + "d"]])
    }

    func copyAndPasteShareOutLines() throws {
        let e = load([["one", "two", "three"]])
        let table = try require(e.table)
        place(e, [(e.cell(0, 0), NSRange(location: 0, length: 3)), (e.cell(0, 2), NSRange(location: 0, length: 2))])
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        expect(table.copyAtCellCursors(to: pb))
        expect(pb.string(forType: .string) == "one\nth")
        // Lines are shared out a line per cursor.
        place(e, [(e.cell(0, 0), caret(0)), (e.cell(0, 1), caret(0)), (e.cell(0, 2), caret(0))])
        pb.clearContents()
        pb.setString("A\nB\nC\nD", forType: .string)
        e.event { _ = table.pasteAtCellCursors(from: pb) }
        // The lines left over go in as they would at the last one alone: over its cell and those below, in new rows.
        expect(e.cells == [["Aone", "Btwo", "C"], ["", "", "D"]])
        expect(cursors(e) == ["0,0@1+0", "0,1@1+0", "1,2@1+0"])
        // A single line goes in at every cursor.
        pb.clearContents()
        pb.setString("x", forType: .string)
        e.event { _ = table.pasteAtCellCursors(from: pb) }
        expect(e.cells == [["Axone", "Bxtwo", "C"], ["", "", "Dx"]])
        e.undo.undo()
        e.undo.undo()
        expect(e.cells == [["one", "two", "three"]] && cursors(e) == ["0,0@0+0", "0,1@0+0", "0,2@0+0"])
    }

    func escapeAndLeavingGoBackToOneCursor() throws {
        let e = load([["a", "b"]])
        let table = try require(e.table)
        place(e, [(e.cell(0, 0), caret(0)), (e.cell(0, 1), caret(1))])
        e.pressInCell(#selector(NSResponder.cancelOperation(_:)))
        expect(!table.hasExtraCursors)
        expect(table.active == e.cell(0, 1))
        place(e, [(e.cell(0, 0), caret(0)), (e.cell(0, 1), caret(1))])
        table.deactivate()
        expect(!table.hasExtraCursors)
    }

    func emptyEdgeCellsWithCursorsAreKept() throws {
        let e = load([["a", "b"], ["c", "d"]])
        let table = try require(e.table)
        place(e, [(e.cell(1, 1), caret(1)), (e.cell(0, 0), caret(1))])
        expect(table.active == e.cell(0, 0))
        e.pressInCell(#selector(NSResponder.deleteBackward(_:)))
        // The bottom-right cell is empty now, but a cursor is in it, so its row and column stay.
        expect(e.cells == [["", "b"], ["c", ""]])
        e.typeInCell("z")
        expect(e.cells == [["z", "b"], ["c", "z"]])
    }

    func commandClickSelectsANewCellOrPlacesACaret() throws {
        let e = load([["one", "two"], ["three", "four"]])
        let table = try require(e.table)
        place(e, [(e.cell(0, 0), caret(1))])
        // ⌘-clicking another cell selects all its text, as clicking into a cell does.
        table.commandClick(in: e.cell(1, 1), at: 2)
        expect(cursors(e) == ["0,0@1+0", "1,1@0+4"])
        // ⌘-clicking in that selection puts a caret there in its place.
        table.commandClick(in: e.cell(1, 1), at: 2)
        expect(cursors(e) == ["0,0@1+0", "1,1@2+0"])
        // ⌘-clicking a cell that already has a cursor adds a caret.
        table.commandClick(in: e.cell(0, 0), at: 3)
        expect(cursors(e) == ["0,0@1+0", "0,0@3+0", "1,1@2+0"])
        expect(table.active == e.cell(0, 0) && table.editor.selectedRange() == caret(3))
        // With just one cursor, a selected cell, ⌘-clicking in it places the caret too.
        e.pressInCell(#selector(NSResponder.cancelOperation(_:)))
        e.event { table.activate(e.cell(1, 0)) }
        expect(table.editor.selectedRange() == NSRange(location: 0, length: 5))
        table.commandClick(in: e.cell(1, 0), at: 2)
        expect(cursors(e) == ["1,0@2+0"])
    }

    func extraCaretsAreDrawn() throws {
        let e = load([["one", "two"], ["three", "four"]])
        let table = try require(e.table)
        place(e, [(e.cell(0, 0), caret(1)), (e.cell(1, 1), NSRange(location: 0, length: 2)), (e.cell(0, 1), caret(2))])
        // The extra caret in the first cell is drawn there; the selection has no caret.
        expect(table.extraCaretsView.rects.count == 1)
        let rect = table.extraCaretsView.rects.first ?? .zero
        let cellRect = table.rect(of: e.cell(0, 0))
        expect(cellRect.contains(NSPoint(x: rect.midX, y: rect.midY)))
        expect((rect.midX).rounded() == rect.midX)
        e.pressInCell(#selector(NSResponder.cancelOperation(_:)))
        expect(table.extraCaretsView.rects.isEmpty)
    }
}

@MainActor
let tableMultiCursorChecks: [(String, () throws -> Void)] = [
    ("TableMultiCursorTests.typingGoesInAtEveryCursor", { try TableMultiCursorTests().typingGoesInAtEveryCursor() }),
    ("TableMultiCursorTests.typingReplacesSelectionsAndKeepsBold", { try TableMultiCursorTests().typingReplacesSelectionsAndKeepsBold() }),
    ("TableMultiCursorTests.deletingAtEveryCursor", { try TableMultiCursorTests().deletingAtEveryCursor() }),
    ("TableMultiCursorTests.arrowsMoveEveryCursor", { try TableMultiCursorTests().arrowsMoveEveryCursor() }),
    ("TableMultiCursorTests.tabAndReturnMoveEveryCursorToTheNextCell", { try TableMultiCursorTests().tabAndReturnMoveEveryCursorToTheNextCell() }),
    ("TableMultiCursorTests.shiftReturnBreaksTheLineAtEveryCursor", { try TableMultiCursorTests().shiftReturnBreaksTheLineAtEveryCursor() }),
    ("TableMultiCursorTests.copyAndPasteShareOutLines", { try TableMultiCursorTests().copyAndPasteShareOutLines() }),
    ("TableMultiCursorTests.escapeAndLeavingGoBackToOneCursor", { try TableMultiCursorTests().escapeAndLeavingGoBackToOneCursor() }),
    ("TableMultiCursorTests.emptyEdgeCellsWithCursorsAreKept", { try TableMultiCursorTests().emptyEdgeCellsWithCursorsAreKept() }),
    ("TableMultiCursorTests.commandClickSelectsANewCellOrPlacesACaret", { try TableMultiCursorTests().commandClickSelectsANewCellOrPlacesACaret() }),
    ("TableMultiCursorTests.extraCaretsAreDrawn", { try TableMultiCursorTests().extraCaretsAreDrawn() }),
]
