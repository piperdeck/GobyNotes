import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// A table's `:paste` going back and forth: overwriting along the row so many cells, then back
/// to the column it started in, a row down.
@MainActor
struct BackAndForthTests {
    static let obj = "\u{FFFC}"

    private func table(_ cells: [[String]], paste at: (Int, Int), _ direction: NoteWidget.Direction = .right,
                       across: Int, crossed: Int? = nil) -> TableContent {
        var cells = cells
        cells[at.0][at.1] = Self.obj
        var widgets = cells.map { $0.map { _ in [NoteWidget]() } }
        widgets[at.0][at.1] = [NoteWidget(location: 0, kind: .paste, direction: direction,
                                          paste: .init(backAndForth: across, crossed: crossed))]
        return TableContent(cells: cells, widgets: widgets)
    }

    private func shown(_ t: TableContent) -> [[String]] {
        t.cells.map { $0.map { $0.replacingOccurrences(of: Self.obj, with: "<w>") } }
    }

    private func step(_ t: inout TableContent, _ text: String) {
        guard let (cell, index) = t.pasteWidgets.first else { return expect(false) }
        expect(t.pasteStep(TableView.pastePieces(from: NSAttributedString(string: text)), widgetIn: cell, index: index) != nil)
        t.normalize()
    }

    private func crossed(_ t: TableContent) -> Int? {
        guard let (cell, index) = t.pasteWidgets.first else { return nil }
        return t.pasteWidget(row: cell.row, column: cell.column, index: index)?.paste?.crossedCount
    }

    func optionsSaveAndLoad() throws {
        // Back and forth overwrites too, so older copies of the app overwrite going right.
        let options = NoteWidget.PasteOptions(backAndForth: 4, crossed: 2)
        expect(options.overwrite && options.crossedCount == 2)
        expect(NoteWidget.PasteOptions(backAndForth: 0).backAndForth == 1)
        expect(NoteWidget.PasteOptions(crossed: 3).crossed == nil)
        let data = try JSONEncoder().encode(options)
        let decoded = try JSONDecoder().decode(NoteWidget.PasteOptions.self, from: data)
        expect(decoded == options)
        // Saved before there was such a thing.
        let old = try JSONDecoder().decode(NoteWidget.PasteOptions.self, from: Data(#"{"overwrite":true}"#.utf8))
        expect(old == .init(overwrite: true) && old.backAndForth == nil)
        // Kept with the table.
        let t = table([["", ""]], paste: (0, 0), across: 2, crossed: 1)
        let back = try JSONDecoder().decode(TableContent.self, from: JSONEncoder().encode(t))
        expect(back.widgets[0][0].first?.paste == .init(backAndForth: 2, crossed: 1))
    }

    func goesAlongTheRowThenBackAndDown() {
        var t = table([["", "a", "b", "c"], ["d", "e", "f", "g"]], paste: (0, 0), across: 3)
        step(&t, "1")
        expect(shown(t) == [["1", "<w>", "b", "c"], ["d", "e", "f", "g"]] && crossed(t) == 1)
        step(&t, "2")
        expect(shown(t) == [["1", "2", "<w>", "c"], ["d", "e", "f", "g"]] && crossed(t) == 2)
        // The third goes in the row's last cell, and the widget goes back and down.
        step(&t, "3")
        expect(shown(t) == [["1", "2", "3", "c"], ["<w>", "e", "f", "g"]] && crossed(t) == 0)
        step(&t, "4")
        step(&t, "5")
        step(&t, "6")
        // Below the last row, a row is added.
        expect(shown(t) == [["1", "2", "3", "c"], ["4", "5", "6", "g"], ["<w>", "", "", ""]])
        expect(t.widgets[2][0].first?.paste?.backAndForth == 3)

        // Starting mid-row, it comes back to that column.
        t = table([["x", "", "y"], ["p", "q", "r"]], paste: (0, 1), across: 2)
        step(&t, "1")
        step(&t, "2")
        expect(shown(t) == [["x", "1", "2"], ["p", "<w>", "r"]])

        // One to a row goes straight down.
        t = table([[""], ["x"]], paste: (0, 0), across: 1)
        step(&t, "1")
        step(&t, "2")
        expect(shown(t) == [["1"], ["2"], ["<w>"]])
    }

    func addsColumnsAtTheRightEdge() {
        var t = table([["", "a"], ["b", "c"]], paste: (0, 0), across: 3)
        step(&t, "1")
        step(&t, "2")
        // The row ran out, so a column went in.
        expect(shown(t) == [["1", "2", "<w>"], ["b", "c", ""]])
        step(&t, "3")
        expect(shown(t) == [["1", "2", "3"], ["<w>", "c", ""]])
    }

    func pointingLeftComesBackRight() {
        var t = table([["a", "b", ""], ["c", "d", "e"]], paste: (0, 2), .left, across: 2)
        step(&t, "1")
        step(&t, "2")
        expect(shown(t) == [["a", "2", "1"], ["c", "d", "<w>"]])
        // Past the left edge it adds a column, and still finds its way back.
        t = table([["", "a"], ["b", "c"]], paste: (0, 0), .left, across: 2)
        step(&t, "1")
        expect(shown(t) == [["<w>", "1", "a"], ["", "b", "c"]])
        step(&t, "2")
        expect(shown(t)[0] == ["2", "1", "a"] && t.pasteWidgets.first?.cell == TableView.Cell(row: 1, column: 1))
    }

    func popoverPicksTheCountAndResets() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [[""]]) { content in
            content = TableContent(cells: [[Self.obj, "", ""], ["", "", ""]],
                                   widgets: [[[NoteWidget(location: 0, kind: .paste)], [], []], [[], [], []]])
        }
        let table = try require(e.table)
        let r = table.rect(of: e.cell(0, 0))
        let saved = NoteTextView.presentCellPasteOptions
        defer { NoteTextView.presentCellPasteOptions = saved }
        var next: NoteWidget.PasteOptions = .init(backAndForth: 2)
        NoteTextView.presentCellPasteOptions = { _, _, _, change in change(next) }
        e.event { table.showPasteOptions(in: e.cell(0, 0), at: 0, rect: r) }
        // Pointing down, it turns right to go back and forth.
        var widget = try require(table.widget(in: e.cell(0, 0), at: 0))
        expect(widget.paste == .init(backAndForth: 2) && widget.direction == .right)
        expect(e.undo.undoActionName == "Paste Back and Forth")
        // Its arrow only goes right or left.
        e.event { table.turnWidget(in: e.cell(0, 0), at: 0) }
        expect(table.widget(in: e.cell(0, 0), at: 0)?.direction == .left)
        e.event { table.turnWidget(in: e.cell(0, 0), at: 0) }
        expect(table.widget(in: e.cell(0, 0), at: 0)?.direction == .right)

        // Once it has started, resetting starts the count again where it is.
        e.event { table.update("Step") { content in
            _ = content.pasteStep([.text(NSAttributedString(string: "1"))], widgetIn: e.cell(0, 0), index: 0)
        } }
        widget = try require(table.widget(in: e.cell(0, 1), at: 0))
        expect(widget.paste?.crossedCount == 1)
        var shownOptions: NoteWidget.PasteOptions?
        next = .init(backAndForth: 2)
        NoteTextView.presentCellPasteOptions = { _, options, _, change in
            shownOptions = options
            change(next)
        }
        e.event { table.showPasteOptions(in: e.cell(0, 1), at: 0, rect: r) }
        expect(shownOptions?.crossedCount == 1)
        expect(table.widget(in: e.cell(0, 1), at: 0)?.paste?.crossedCount == 0)
        expect(e.undo.undoActionName == "Reset Paste Position")
        // So the next copy goes along rather than back and down.
        e.event { table.update("Step") { content in
            _ = content.pasteStep([.text(NSAttributedString(string: "2"))], widgetIn: e.cell(0, 1), index: 0)
        } }
        expect(table.widget(in: e.cell(0, 2), at: 0) != nil)

        // The chip says so.
        let cell = WidgetCell(block: WidgetBlock(try require(table.widget(in: e.cell(0, 2), at: 0))))
        expect(cell.label(.systemFont(ofSize: 13)).string.hasSuffix("back and forth"))

        // Inserting again, it stops going back and forth, forgets where it had got to, and saves no options.
        next = .init()
        e.event { table.showPasteOptions(in: e.cell(0, 2), at: 0, rect: r) }
        widget = try require(table.widget(in: e.cell(0, 2), at: 0))
        expect(widget.paste == nil && widget.direction == .right)
        expect(e.undo.undoActionName == "Insert Cells")
    }

    func popoverShowsThePickerOrTheResetButton() throws {
        func editor(_ options: NoteWidget.PasteOptions) -> PasteOptionsEditor {
            let editor = PasteOptionsEditor(options: options, inTable: true) { _ in }
            _ = editor.view
            return editor
        }
        func visible(_ editor: PasteOptionsEditor) -> (picker: Bool, reset: Bool) {
            let buttons = editor.view.allSubviews.compactMap { $0 as? NSButton }
            let steppers = editor.view.allSubviews.compactMap { $0 as? NSStepper }
            let reset = buttons.first { $0.title == "Reset Position" }
            return (steppers.contains { !$0.isHiddenOrHasHiddenAncestor }, reset.map { !$0.isHiddenOrHasHiddenAncestor } ?? false)
        }
        expect(visible(editor(.init(overwrite: true))) == (false, false))
        expect(visible(editor(.init(backAndForth: 3))) == (true, false))
        expect(visible(editor(.init(backAndForth: 3, crossed: 1))) == (false, true))
        // In a note's text there's no back and forth.
        let note = PasteOptionsEditor(options: .init(), inTable: false) { _ in }
        _ = note.view
        let segments = note.view.allSubviews.compactMap { $0 as? NSSegmentedControl }.first
        expect(segments?.segmentCount == 2)
    }
}

private extension NSView {
    var allSubviews: [NSView] { subviews + subviews.flatMap(\.allSubviews) }
}

@MainActor
let backAndForthChecks: [(String, () throws -> Void)] = [
    ("BackAndForthTests.optionsSaveAndLoad", { try BackAndForthTests().optionsSaveAndLoad() }),
    ("BackAndForthTests.goesAlongTheRowThenBackAndDown", { BackAndForthTests().goesAlongTheRowThenBackAndDown() }),
    ("BackAndForthTests.addsColumnsAtTheRightEdge", { BackAndForthTests().addsColumnsAtTheRightEdge() }),
    ("BackAndForthTests.pointingLeftComesBackRight", { BackAndForthTests().pointingLeftComesBackRight() }),
    ("BackAndForthTests.popoverPicksTheCountAndResets", { try BackAndForthTests().popoverPicksTheCountAndResets() }),
    ("BackAndForthTests.popoverShowsThePickerOrTheResetButton", { try BackAndForthTests().popoverShowsThePickerOrTheResetButton() }),
]
