import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// `:paste` widgets and date stamps in table cells.
@MainActor
struct TableWidgetTests {
    static let obj = "\u{FFFC}"
    static let date = Date(timeIntervalSince1970: 1_795_000_000)

    /// A table whose cell (row, column) holds a `:paste` pointing `direction`, the others the
    /// text given.
    private func table(_ cells: [[String]], paste at: (Int, Int), _ direction: NoteWidget.Direction = .down,
                       overwrite: Bool = false, frozenRows: Int = 0, frozenColumns: Int = 0) -> TableContent {
        var cells = cells
        cells[at.0][at.1] = Self.obj
        var widgets = cells.map { $0.map { _ in [NoteWidget]() } }
        widgets[at.0][at.1] = [NoteWidget(location: 0, kind: .paste, direction: direction,
                                          paste: overwrite ? .init(overwrite: true) : nil)]
        return TableContent(cells: cells, widgets: widgets, frozenRows: frozenRows, frozenColumns: frozenColumns)
    }

    /// The cells' text, with the widget as `<w>`.
    private func shown(_ t: TableContent) -> [[String]] {
        t.cells.map { $0.map { $0.replacingOccurrences(of: Self.obj, with: "<w>") } }
    }

    private func step(_ t: inout TableContent, _ text: String) {
        guard let (cell, index) = t.pasteWidgets.first else { return expect(false) }
        expect(t.pasteStep(TableView.pastePieces(from: NSAttributedString(string: text)), widgetIn: cell, index: index) != nil)
        t.normalize()
    }

    // MARK: Saving

    func savesWidgetsAndStampsWithTheirCells() throws {
        var content = TableContent(cells: [["on \(Self.obj)", Self.obj]],
                                   widgets: [[[], [NoteWidget(location: 0, kind: .paste, direction: .left)]]],
                                   stamps: [[[NoteStamp(location: 3, kind: .today, date: Self.date)], []]])
        expect(content.allStamps.count == 1 && content.pasteWidgets.count == 1)
        let note = Note(version1: Note(text: Self.obj, tables: [NoteTable(location: 0, content: content)]))
        let data = try JSONEncoder().encode(note)
        let decoded = try JSONDecoder().decode(Note.self, from: data)
        expect(decoded.tables == note.tables)
        let json = try require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let saved = try require((json["tables"] as? [[String: Any]])?.first)
        let widgets = try require(saved["widgets"] as? [[String: Any]])
        expect(widgets.first?["row"] as? Int == 0 && widgets.first?["column"] as? Int == 1 && widgets.first?["direction"] as? String == "left")
        expect((saved["stamps"] as? [[String: Any]])?.first?["kind"] as? String == "today")
        // Tables without them are saved as they always were.
        let plain = String(data: try JSONEncoder().encode(NoteTable(location: 0, content: TableContent(cells: [["a"]]))), encoding: .utf8) ?? ""
        expect(!plain.contains("widgets") && !plain.contains("stamps"))
        // A note's stamps include its tables'.
        expect(decoded.latestStamp == Self.date)
        // They move with their rows and columns.
        content.insertColumn(at: 0)
        content.insertRow(at: 0)
        expect(content.widgets[1][2].first?.kind == .paste && content.stamps[1][1].first?.location == 3)
        content.moveColumn(2, to: 0)
        expect(content.widgets[1][0].first?.direction == .left)
        content.removeRow(at: 1)
        expect(content.allStamps.isEmpty && content.pasteWidgets.isEmpty)
        // Widgets other than :paste don't belong in cells; nor does anything without its U+FFFC.
        let stray = TableContent(cells: [[Self.obj, "ab"]], widgets: [[[NoteWidget(location: 0, kind: .sum)], []]],
                                 stamps: [[[], [NoteStamp(location: 1, kind: .now, date: Self.date)]]])
        expect(stray.pasteWidgets.isEmpty && stray.allStamps.isEmpty && stray.widgets[0][0].isEmpty)
    }

    func writtenOutForOtherAppsAndReadBack() {
        let stamp = NoteStamp(location: 4, kind: .today, date: Self.date)
        let content = TableContent(cells: [["due \(Self.obj)", Self.obj]],
                                   widgets: [[[], [NoteWidget(location: 0, kind: .paste, direction: .up)]]],
                                   stamps: [[[stamp], []]])
        let markdown = content.markdown
        expect(markdown == "| due \(stamp.text) | :paste ↑ |\n| --- | --- |")
        // Read back from Markdown, they're a stamp and a widget again.
        let back = TableContent.parseMarkdown(markdown.components(separatedBy: "\n"))
        expect(back?.cells == content.cells)
        expect(back?.stamps[0][0].first?.kind == .today)
        expect(back?.widgets[0][1].first?.direction == .up)
        // Searched as they're written.
        expect(content.searchText(row: 0, column: 0) == "due " + stamp.text)
        // Every way round is written, and read.
        for direction in [NoteWidget.Direction.down, .up, .left, .right] {
            let text = NoteWidget(location: 0, kind: .paste, direction: direction).text
            expect(NoteWidget.parse(text).map { $0.1 } == direction)
        }
        // Only a :paste looks sideways.
        expect(NoteWidget.parse(":sum ←") == nil)
        // Copied out of a cell, they're text too.
        let cells = TableContent(cells: content.cells, widgets: content.widgets, stamps: content.stamps)
        expect(NoteDocument.flatteningCellObjects(TableClip.text(of: cells, softBreak: " ")).string == "due \(stamp.text)\t:paste ↑")
    }

    // MARK: Stepping through cells

    func insertsRowsAndColumnsEachWay() {
        var t = table([["a", ""], ["b", "c"]], paste: (0, 1))
        step(&t, "one")
        step(&t, "two")
        // A row goes in above the widget's own, which moves down whole.
        expect(shown(t) == [["", "one"], ["", "two"], ["a", "<w>"], ["b", "c"]])

        t = table([["a", ""], ["b", "c"]], paste: (1, 1), .up)
        step(&t, "one")
        step(&t, "two")
        expect(shown(t) == [["a", ""], ["b", "<w>"], ["", "two"], ["", "one"]])

        t = table([["", "a"], ["b", "c"]], paste: (0, 0), .right)
        step(&t, "one")
        step(&t, "two")
        expect(shown(t) == [["one", "two", "<w>", "a"], ["", "", "b", "c"]])

        t = table([["a", ""], ["b", "c"]], paste: (0, 1), .left)
        step(&t, "one")
        step(&t, "two")
        expect(shown(t) == [["a", "<w>", "two", "one"], ["b", "c", "", ""]])
    }

    func overwritesAndAddsRowsAndColumnsAtTheEdges() {
        var t = table([[""], ["x"], ["y"]], paste: (0, 0), overwrite: true)
        step(&t, "one")
        expect(shown(t) == [["one"], ["<w>"], ["y"]])
        step(&t, "two")
        step(&t, "three")
        // Past the last row, a row is added, and it carries on overwriting.
        expect(shown(t) == [["one"], ["two"], ["three"], ["<w>"]])
        expect(t.widgets[3][0].first?.paste?.overwrite == true)
        step(&t, "four")
        expect(shown(t) == [["one"], ["two"], ["three"], ["four"], ["<w>"]])

        // Up from the top, and left from the left edge, a row or column goes in past the widget.
        t = table([["x"], [""]], paste: (1, 0), .up, overwrite: true)
        step(&t, "one")
        step(&t, "two")
        expect(shown(t) == [["<w>"], ["two"], ["one"]])
        t = table([["x", "", "z"]], paste: (0, 1), .left, overwrite: true)
        step(&t, "one")
        step(&t, "two")
        expect(shown(t) == [["<w>", "two", "one", "z"]])
        t = table([["", "x"]], paste: (0, 0), .right, overwrite: true)
        step(&t, "one")
        step(&t, "two")
        expect(shown(t) == [["one", "two", "<w>"]])
    }

    func frozenRowsAndColumnsAreTheEdgeUnlessItStartsInThem() {
        // Overwriting up into a frozen header row: the header stays, and rows are added below it.
        var t = table([["Head"], ["a"], [""]], paste: (2, 0), .up, overwrite: true, frozenRows: 1)
        step(&t, "one")
        expect(shown(t) == [["Head"], ["<w>"], ["one"]])
        step(&t, "two")
        expect(shown(t) == [["Head"], ["<w>"], ["two"], ["one"]])
        expect(t.frozenRows == 1)
        // Left into a frozen column, likewise.
        t = table([["Key", "a", ""]], paste: (0, 2), .left, overwrite: true, frozenColumns: 1)
        step(&t, "one")
        step(&t, "two")
        expect(shown(t) == [["Key", "<w>", "two", "one"]])
        // Starting in a frozen row, it goes on through them.
        t = table([["x"], [""], ["y"]], paste: (1, 0), .up, overwrite: true, frozenRows: 2)
        step(&t, "one")
        expect(shown(t) == [["<w>"], ["one"], ["y"]])
        // And down out of them, into the rest.
        t = table([[""], ["x"], ["y"]], paste: (0, 0), overwrite: true, frozenRows: 1)
        step(&t, "one")
        step(&t, "two")
        expect(shown(t) == [["one"], ["two"], ["<w>"]])
        expect(t.frozenRows == 1)
        // Inserting, from the last frozen row into the rest: the widget isn't frozen with it.
        t = table([["Head"], [""], ["x"]], paste: (1, 0), frozenRows: 2)
        step(&t, "one")
        expect(shown(t) == [["Head"], ["one"], ["<w>"], ["x"]])
        expect(t.frozenRows == 2)
        step(&t, "two")
        expect(shown(t) == [["Head"], ["one"], ["two"], ["<w>"], ["x"]] && t.frozenRows == 2)
        // Likewise from the last frozen column.
        t = table([["Key", "", "x"]], paste: (0, 1), .right, frozenColumns: 2)
        step(&t, "one")
        expect(shown(t) == [["Key", "one", "<w>", "x"]] && t.frozenColumns == 2)
        // Further in, the frozen ones are kept frozen as a row goes in among them.
        t = table([[""], ["Head"], ["x"]], paste: (0, 0), frozenRows: 2)
        step(&t, "one")
        expect(shown(t) == [["one"], ["<w>"], ["Head"], ["x"]] && t.frozenRows == 3)
    }

    func overwritingWritesOverWhateverIsThere() {
        var t = table([[""], [""], ["x"], ["y"]], paste: (0, 0), overwrite: true)
        t.widgets[1][0] = [NoteWidget(location: 0, kind: .paste)]
        t.cells[1][0] = Self.obj
        t.setImage(TableImage(file: "a.png"), row: 2, column: 0)
        t.normalize()
        // Another widget is written over, as any cell is.
        step(&t, "one")
        expect(shown(t) == [["one"], ["<w>"], [""], ["y"]])
        expect(t.pasteWidgets.count == 1 && t.widgets[1][0].first?.paste?.overwrite == true)
        // And so is an image.
        step(&t, "two")
        expect(shown(t) == [["one"], ["two"], ["<w>"], ["y"]])
        expect(t.image(row: 2, column: 0) == nil)
    }

    func linesGoAcrossTheWidgetsWay() {
        // Pointing down, a copy's lines go along the row, adding columns as they need.
        var t = table([["", "x"], ["y", "z"]], paste: (0, 0))
        step(&t, "a\nb\nc")
        expect(shown(t) == [["a", "b", "c"], ["<w>", "x", ""], ["y", "z", ""]])
        // Pointing right, down the column, adding rows.
        t = table([["", "x"]], paste: (0, 0), .right, overwrite: true)
        step(&t, "a\n\tb")
        expect(shown(t) == [["a", "<w>"], ["b", ""]])
        // Pointing up while overwriting, they write over the cells beside the widget's.
        t = table([["p", "q"], ["", "r"]], paste: (1, 0), .up, overwrite: true)
        step(&t, "a\nb")
        expect(shown(t) == [["<w>", "q"], ["a", "b"]])
        // Pointing left, inserting: down the new column.
        t = table([["x", ""], ["y", "z"]], paste: (0, 1), .left)
        step(&t, "a\nb")
        expect(shown(t) == [["x", "<w>", "a"], ["y", "z", "b"]])
    }

    func whatsCopiedBecomesACell() {
        // Each line a cell's worth, without its indentation; formatting and chips stay.
        let entry = NSMutableAttributedString(string: "one two\n\ttwo \(Self.obj)\n")
        entry.addAttribute(.attachment, value: LinkChipAttachment(LinkChip(url: "https://a.dev", title: "A")),
                           range: NSRange(location: 13, length: 1))
        entry.addAttribute(.stBold, value: true, range: NSRange(location: 0, length: 3))
        let lines = TableView.pastePieces(from: entry)
        expect(lines.count == 2)
        guard case .text(let first)? = lines.first, case .text(let s)? = lines.last else { return expect(false) }
        expect(first.string == "one two" && !CellFormatting(of: first).isEmpty)
        expect(s.string == "two \(Self.obj)")
        var t = TableContent(cells: [[""]])
        t.setText(s, row: 0, column: 0)
        expect(t.links[0][0].first?.url == "https://a.dev")
        expect(t.links[0][0].count == 1)
        // A table copied in is written out as Markdown, a line to a cell.
        let markdown = NSMutableAttributedString(string: "| a | b |\n| --- | --- |\n| 1 | 2 |")
        NoteDocument.makeTables(in: markdown)
        let rows = TableView.pastePieces(from: markdown)
        expect(rows.count == 3)
        guard case .text(let flat)? = rows.first else { return expect(false) }
        expect(flat.string == "| a | b |")
        // Images go in a cell each.
        let images = NSMutableAttributedString(attributedString: ImageAttachment.string(for: ImageBlock(file: "a.png")))
        images.append(NSAttributedString(string: "\n"))
        images.append(ImageAttachment.string(for: ImageBlock(file: "b.png")))
        let pieces = TableView.pastePieces(from: images)
        expect(pieces.count == 2)
        if case .image(let image)? = pieces.last { expect(image.file == "b.png") } else { expect(false) }
    }

    // MARK: In a note

    @MainActor private final class Clipboard {
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        let saved = NoteTextView.clipboard
        init() { NoteTextView.clipboard = pb }
        func restore() {
            NoteTextView.clipboard = saved
            pb.releaseGlobally()
        }

        @discardableResult
        func copy(_ text: String, into e: Editor) -> Bool {
            pb.clearContents()
            pb.setString(text, forType: .string)
            var wrote = false
            e.event { wrote = e.view.checkClipboard() }
            return wrote
        }
    }

    private func editor(_ content: TableContent, _ clipboard: Clipboard) -> Editor {
        let e = Editor()
        e.loadWithTable("before\n@table\nafter", cells: [[""]]) { $0 = content }
        e.view.clipboardWatch.lastChangeCount = clipboard.pb.changeCount
        return e
    }

    func copiesGoIntoCellsAndUndoOneAtATime() throws {
        let c = Clipboard()
        defer { c.restore() }
        let e = editor(table([["Name"], [""]], paste: (1, 0)), c)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 320, height: 400), styleMask: [.titled],
                              backing: .buffered, defer: true)
        window.contentView = e.view
        defer { window.close() }
        e.view.updateClipboardWatch()
        // The watch runs for a widget in a cell, as for one in the note's text.
        expect(e.view.pasteWidgetCount == 1 && e.view.clipboardWatch.isRunning)
        expect(c.copy("alpha", into: e))
        expect(c.copy("https://b.dev", into: e))
        let content = try require(e.table).content
        // (The address became a chip, which shows as `<w>` here too.)
        expect(shown(content) == [["Name"], ["alpha"], ["<w>"], ["<w>"]])
        expect(content.cells[1][0] == "alpha" && content.links[2][0].first?.url == "https://b.dev")
        expect(content.pasteWidgets.first?.cell == e.cell(3, 0))
        // Saved with the note.
        expect(e.view.tables.first?.content.cells.count == 4)
        // Each copy undoes on its own.
        let table = try require(e.table)
        e.undo.undo()
        expect(shown(table.content) == [["Name"], ["alpha"], ["<w>"]])
        e.undo.undo()
        expect(shown(table.content) == [["Name"], ["<w>"]])
        // Deleting the widget stops the watch.
        e.event { table.update("Clear") { $0.setText("", row: 1, column: 0) } }
        expect(e.view.pasteWidgetCount == 0 && !e.view.clipboardWatch.isRunning)
    }

    func severalWidgetsInATableEachWrite() throws {
        let c = Clipboard()
        defer { c.restore() }
        // One down the first column, one along the last row.
        var content = table([["", "x"], ["y", ""]], paste: (0, 0))
        content.cells[1][1] = Self.obj
        content.widgets[1][1] = [NoteWidget(location: 0, kind: .paste, direction: .right)]
        content.normalize()
        let e = editor(content, c)
        expect(c.copy("one", into: e))
        let t = try require(e.table).content
        // The first added a row above both; the second, found again a row lower, a column.
        expect(shown(t) == [["one", "", ""], ["<w>", "", "x"], ["y", "one", "<w>"]])
    }

    func cellBeingEditedStaysPutAsRowsGoIn() throws {
        let c = Clipboard()
        defer { c.restore() }
        let e = editor(table([[""], ["edit me"]], paste: (0, 0)), c)
        let table = try require(e.table)
        table.activate(e.cell(1, 0), caret: .end)
        expect(c.copy("one", into: e))
        expect(table.active == e.cell(2, 0))
        expect(table.editor.string == "edit me")
        e.typeInCell("!")
        expect(table.content.cells[2][0] == "edit me!")
    }

    // MARK: Typing them

    func typingMakesStampsAndPasteWidgets() throws {
        let saved = TableCellEditor.presentCompletionMenu
        defer { TableCellEditor.presentCompletionMenu = saved }
        var shownRows: [String]?
        TableCellEditor.presentCompletionMenu = { _, content in shownRows = content?.rows.map(\.title) }
        let e = Editor()
        e.loadWithTable("@table", cells: [["due "], ["x"]])
        let table = try require(e.table)
        table.activate(e.cell(0, 0), caret: .end)
        // A key at a time, as typed.
        func type(_ text: String) { for ch in text { e.typeInCell(String(ch)) } }
        type(":no")
        expect(shownRows == [":now"])
        type("w ")
        expect(table.content.cells[0][0] == "due \(Self.obj) ")
        expect(table.content.stamps[0][0].first?.kind == .now)
        expect(shownRows == nil)
        // An undoable step of its own.
        e.undo.undo()
        expect(table.content.cells[0][0] == "due :now")
        // In an empty cell, :paste is offered too, first; mid-text it isn't.
        table.activate(e.cell(1, 0))
        type(":")
        expect(shownRows == [":paste", ":now", ":today"])
        type("paste ")
        expect(table.content.cells[1][0] == Self.obj && table.content.pasteWidgets.first?.cell == e.cell(1, 0))
        table.activate(e.cell(0, 0), caret: .end)
        type(" :pas")
        expect(shownRows == nil)
        // Return takes the highlighted row.
        type(" :to")
        expect(shownRows == [":today"])
        e.pressInCell(#selector(NSResponder.insertNewline(_:)))
        expect(table.content.stamps[0][0].last?.kind == .today && table.active == e.cell(0, 0))
        // Escape puts the list away.
        type(":n")
        expect(shownRows == [":now"])
        e.keyInCell(53)
        expect(shownRows == nil)
        expect(table.active == e.cell(0, 0))
    }

    // MARK: Clicking them

    func clickingTurnsAndChangesThem() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [[""]]) { content in
            content = TableContent(cells: [[Self.obj, "on \(Self.obj)"]],
                                   widgets: [[[NoteWidget(location: 0, kind: .paste)], []]],
                                   stamps: [[[], [NoteStamp(location: 3, kind: .now, date: Self.date)]]])
        }
        let table = try require(e.table)
        // The arrow turns it clockwise, round all four directions.
        var seen: [NoteWidget.Direction] = []
        for _ in 0..<4 {
            e.event { table.turnWidget(in: e.cell(0, 0), at: 0) }
            seen.append(try require(table.widget(in: e.cell(0, 0), at: 0)).direction)
        }
        expect(seen == [.left, .up, .right, .down])
        e.undo.undo()
        expect(table.widget(in: e.cell(0, 0), at: 0)?.direction == .right)

        // Found under the pointer: the arrow, the chip, and the stamp.
        let r = table.rect(of: e.cell(0, 0))
        let hits = stride(from: r.minX, to: r.maxX, by: 2).compactMap { table.cellObject(at: NSPoint(x: $0, y: r.midY))?.kind }
        expect(hits.contains(.widget(arrow: true)) && hits.contains(.widget(arrow: false)))
        let s = table.rect(of: e.cell(0, 1))
        let stampHits = stride(from: s.minX, to: s.maxX, by: 2).compactMap { table.cellObject(at: NSPoint(x: $0, y: s.midY)) }
        expect(stampHits.contains { $0.kind == .stamp && $0.index == 3 })

        // Its options switch it to overwriting.
        let savedOptions = NoteTextView.presentCellPasteOptions
        defer { NoteTextView.presentCellPasteOptions = savedOptions }
        NoteTextView.presentCellPasteOptions = { _, options, _, change in
            expect(!options.overwrite)
            change(.init(overwrite: true))
        }
        e.event { table.showPasteOptions(in: e.cell(0, 0), at: 0, rect: r) }
        expect(table.widget(in: e.cell(0, 0), at: 0)?.paste?.overwrite == true)

        // The stamp's picker changes it.
        let savedStamp = NoteTextView.presentStampEditor
        defer { NoteTextView.presentStampEditor = savedStamp }
        let later = Self.date.addingTimeInterval(86_400)
        NoteTextView.presentStampEditor = { _, value, _, change in
            expect(value.kind == .now)
            change(.init(kind: .today, date: later))
        }
        e.event { table.showStampEditor(in: e.cell(0, 1), at: 3, rect: s) }
        expect(table.stamp(in: e.cell(0, 1), at: 3) == NoteStamp(location: 3, kind: .today, date: later))
        // And its menu, as in a note.
        // (Found again: the widget's wider now, and its column with it.)
        let moved = table.rect(of: e.cell(0, 1))
        let point = try require(stride(from: moved.minX, to: moved.maxX, by: 2)
            .compactMap { table.cellObject(at: NSPoint(x: $0, y: moved.midY)) }.first { $0.kind == .stamp }).rect
        let menu = try require(table.stampMenu(at: NSPoint(x: point.midX, y: point.midY)))
        expect(menu.items.first?.title == "Change Date…")
        let toNow = try require(menu.items.first { $0.title.hasPrefix("Change to :now") })
        e.event { _ = toNow.target?.perform(toNow.action, with: toNow) }
        expect(table.stamp(in: e.cell(0, 1), at: 3)?.kind == .now)
    }
}

@MainActor
let tableWidgetChecks: [(String, () throws -> Void)] = [
    ("TableWidgetTests.savesWidgetsAndStampsWithTheirCells", { try TableWidgetTests().savesWidgetsAndStampsWithTheirCells() }),
    ("TableWidgetTests.writtenOutForOtherAppsAndReadBack", { TableWidgetTests().writtenOutForOtherAppsAndReadBack() }),
    ("TableWidgetTests.insertsRowsAndColumnsEachWay", { TableWidgetTests().insertsRowsAndColumnsEachWay() }),
    ("TableWidgetTests.overwritesAndAddsRowsAndColumnsAtTheEdges", { TableWidgetTests().overwritesAndAddsRowsAndColumnsAtTheEdges() }),
    ("TableWidgetTests.frozenRowsAndColumnsAreTheEdgeUnlessItStartsInThem", { TableWidgetTests().frozenRowsAndColumnsAreTheEdgeUnlessItStartsInThem() }),
    ("TableWidgetTests.overwritingWritesOverWhateverIsThere", { TableWidgetTests().overwritingWritesOverWhateverIsThere() }),
    ("TableWidgetTests.linesGoAcrossTheWidgetsWay", { TableWidgetTests().linesGoAcrossTheWidgetsWay() }),
    ("TableWidgetTests.whatsCopiedBecomesACell", { TableWidgetTests().whatsCopiedBecomesACell() }),
    ("TableWidgetTests.copiesGoIntoCellsAndUndoOneAtATime", { try TableWidgetTests().copiesGoIntoCellsAndUndoOneAtATime() }),
    ("TableWidgetTests.severalWidgetsInATableEachWrite", { try TableWidgetTests().severalWidgetsInATableEachWrite() }),
    ("TableWidgetTests.cellBeingEditedStaysPutAsRowsGoIn", { try TableWidgetTests().cellBeingEditedStaysPutAsRowsGoIn() }),
    ("TableWidgetTests.typingMakesStampsAndPasteWidgets", { try TableWidgetTests().typingMakesStampsAndPasteWidgets() }),
    ("TableWidgetTests.clickingTurnsAndChangesThem", { try TableWidgetTests().clickingTurnsAndChangesThem() }),
]
