import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Link chips in table cells: pasted or made with ⌘K, edited, saved, copied and exported.
@MainActor
struct TableLinkTests {
    static let chip = "\u{FFFC}"

    private func withPresenter(_ body: (_ shown: () -> (LinkChip, Bool, (LinkChipEditor.Result?) -> Void)?) throws -> Void) rethrows {
        let saved = NoteTextView.presentChipEditor
        defer { NoteTextView.presentChipEditor = saved }
        var shown: (LinkChip, Bool, (LinkChipEditor.Result?) -> Void)?
        NoteTextView.presentChipEditor = { _, chip, isNew, _, finish in shown = (chip, isNew, finish) }
        try body { shown }
    }

    private func pasteboard(_ string: String? = nil) -> NSPasteboard {
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        pb.declareTypes([.string], owner: nil)
        if let string { pb.setString(string, forType: .string) }
        return pb
    }

    private func withClipboard(_ string: String, _ body: () throws -> Void) rethrows {
        let saved = NoteTextView.linkPasteboard
        let pb = pasteboard(string)
        NoteTextView.linkPasteboard = pb
        defer { NoteTextView.linkPasteboard = saved; pb.releaseGlobally() }
        try body()
    }

    private func sample() -> TableContent {
        TableContent(cells: [["see \(Self.chip) now", "b"], ["c", Self.chip]],
                     links: [[[NoteLink(location: 4, url: "https://a.dev/x", title: "Alpha")], []],
                             [[], [NoteLink(location: 0, url: "https://b.dev", title: "")]]])
    }

    func savesLoadsAndKeepsLinksWithTheirCells() throws {
        let content = sample()
        expect(content.allLinks.count == 2)
        let note = Note(version1: Note(text: "\u{FFFC}", tables: [NoteTable(location: 0, content: content)]))
        let data = try JSONEncoder().encode(note)
        let decoded = try JSONDecoder().decode(Note.self, from: data)
        expect(decoded.tables == note.tables)
        // Saved as a flat list, each chip with its cell.
        let json = try require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let tables = try require(json["tables"] as? [[String: Any]])
        let links = try require(tables.first?["links"] as? [[String: Any]])
        expect(links.count == 2)
        expect(links.first?["row"] as? Int == 0 && links.first?["column"] as? Int == 0 && links.first?["location"] as? Int == 4)
        expect(links.first?["url"] as? String == "https://a.dev/x")
        // Tables without chips are saved as they always were.
        let plain = try JSONEncoder().encode(NoteTable(location: 0, content: TableContent(cells: [["a"]])))
        expect(!(String(data: plain, encoding: .utf8) ?? "").contains("links"))
        // Archive search finds chips by title and address.
        expect(decoded.matches(["alpha"]) && decoded.matches(["b.dev"]))

        // Chips move with their rows and columns.
        var t = content
        t.moveRow(1, to: 0)
        t.insertColumn(at: 0)
        expect(t.links[0][2].first?.url == "https://b.dev")
        expect(t.links[1][1].first?.title == "Alpha")
        t.removeRow(at: 0)
        expect(t.allLinks.map(\.url) == ["https://a.dev/x"])
        // A chip with no U+FFFC under it is dropped.
        let stray = TableContent(cells: [["ab"]], links: [[[NoteLink(location: 1, url: "https://c.dev", title: "")]]])
        expect(stray.allLinks.isEmpty)
    }

    func markdownWritesAndReadsChips() {
        let markdown = sample().markdown
        expect(markdown == "| see [Alpha](https://a.dev/x) now | b |\n| --- | --- |\n| c | [b.dev](https://b.dev) |")
        let back = TableContent.parseMarkdown(markdown.components(separatedBy: "\n"))
        expect(back?.cells == [["see \(Self.chip) now", "b"], ["c", Self.chip]])
        expect(back?.links[0][0] == [NoteLink(location: 4, url: "https://a.dev/x", title: "Alpha")])
        expect(back?.links[1][1] == [NoteLink(location: 0, url: "https://b.dev", title: "b.dev")])

        // Exported with the note, and copied to other apps.
        let note = Note(version1: Note(text: "\u{FFFC}", tables: [NoteTable(location: 0, content: sample())]))
        expect(NoteDocument.markdown(for: note).contains("[Alpha](https://a.dev/x)"))
    }

    func pastedMarkdownTableKeepsItsLinksAndLooksThemUp() throws {
        LinkChipTests.stubLookups(["https://a.dev/x": "Fetched"])
        defer { LinkChipTests.stubLookups() }
        let e = Editor()
        let pb = pasteboard("| name | link |\n| --- | --- |\n| a | [](https://a.dev/x) |")
        defer { pb.releaseGlobally() }
        e.event { _ = e.view.readSelection(from: pb, type: .string) }
        let table = try require(e.table)
        expect(table.content.cells[1][1] == Self.chip)
        // The empty title is looked up once the table is shown.
        expect(table.content.links[1][1].first?.url == "https://a.dev/x")
        expect(table.content.links[1][1].first?.title == "Fetched")
    }

    func pastingAnAddressInACellMakesAChip() throws {
        LinkChipTests.stubLookups(["https://example.com/a": "Example"])
        defer { LinkChipTests.stubLookups() }
        let e = Editor()
        e.loadWithTable("@table", cells: [["see "]])
        let table = try require(e.table)
        table.activate(e.cell(0, 0), caret: .end)
        e.event { table.editor.paste(text: " https://example.com/a ") }
        expect(e.cells == [["see \(Self.chip)"]])
        expect(table.content.links[0][0] == [NoteLink(location: 4, url: "https://example.com/a", title: "Example")])
        expect(table.editor.chipAttachment(at: 4)?.chip.title == "Example")
        // Typing after it is plain text.
        e.typeInCell("!")
        expect(e.cells == [["see \(Self.chip)!"]])
        expect(table.content.allLinks.count == 1)
        // Markdown links in pasted text become chips too.
        e.event { table.editor.paste(text: " and [Two](https://two.dev)") }
        expect(table.content.allLinks.map(\.title) == ["Example", "Two"])
        // A chip is wider than nothing, and its column grows to fit it.
        expect(table.layout.columnWidths[0] > CellText.size("see !  and ", font: table.font, width: nil).width + 40)
        // Saved with the note.
        expect(e.view.tables.first?.content.allLinks.count == 2)
    }

    /// A plain ⌘V of an address makes a chip, as Paste and Match Style does.
    func pastingALinkWithCommandVMakesAChip() throws {
        LinkChipTests.stubLookups(["https://example.com/a": "Example"])
        defer { LinkChipTests.stubLookups() }
        let e = Editor()
        e.loadWithTable("@table", cells: [["see "]])
        let table = try require(e.table)
        table.activate(e.cell(0, 0), caret: .end)
        let plain = pasteboard("https://example.com/a")
        defer { plain.releaseGlobally() }
        e.event { table.editor.paste(from: plain) }
        expect(e.cells == [["see \(Self.chip)"]])
        expect(table.content.links[0][0] == [NoteLink(location: 4, url: "https://example.com/a", title: "Example")])
        expect(table.editor.selectedRange() == NSRange(location: 5, length: 0))
    }

    func pastedCellsMakeChips() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a"]])
        let table = try require(e.table)
        table.activate(e.cell(0, 0))
        e.event { table.editor.paste(text: "https://one.dev\tx\n[Two](https://two.dev)\ty") }
        expect(e.cells == [[Self.chip, "x"], [Self.chip, "y"]])
        expect(table.content.links[0][0].first?.url == "https://one.dev")
        expect(table.content.links[1][0].first?.title == "Two")
        // Copied as cells, chips are Markdown links, which paste back as chips.
        expect(table.selectedCellsText == "[one.dev](https://one.dev)\tx\n[Two](https://two.dev)\ty")
        // Clearing cells takes their chips too.
        e.event { table.clearSelectedCells() }
        expect(table.content.allLinks.isEmpty)
    }

    func copyingFromACellGivesAddresses() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["x"]]) { $0 = self.sample() }
        let table = try require(e.table)
        table.activate(e.cell(0, 0))
        let pb = pasteboard()
        defer { pb.releaseGlobally() }
        expect(table.editor.writeSelection(to: pb, types: [.string]))
        expect(pb.string(forType: .string) == "see [Alpha](https://a.dev/x) now")
        table.editor.setSelectedRange(NSRange(location: 4, length: 1))
        expect(table.editor.writeSelection(to: pb, types: [.string]))
        expect(pb.string(forType: .string) == "https://a.dev/x")
    }

    func commandKInACellMakesAChip() throws {
        LinkChipTests.stubLookups(["https://found.dev": "Found It"])
        defer { LinkChipTests.stubLookups() }
        try withClipboard("https://found.dev") {
            try withPresenter { shown in
                let e = Editor()
                let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 320, height: 400), styleMask: [.titled],
                                      backing: .buffered, defer: true)
                window.contentView = e.view
                defer { window.close() }
                e.loadWithTable("@table", cells: [["a"]])
                let table = try require(e.table)
                table.activate(e.cell(0, 0), caret: .end)
                expect(table.editor.validateUserInterfaceItem(NSMenuItem(title: "", action: #selector(TableCellEditor.insertLink(_:)), keyEquivalent: "")))
                e.event { table.editor.insertLink(nil) }
                let (chip, isNew, finish) = try require(shown())
                expect(isNew && chip.url == "https://found.dev")
                expect(e.cells == [["a" + Self.chip]])
                // Wherever the editor leaves the keyboard, it comes back to the cell, just after the chip.
                e.view.window?.makeFirstResponder(e.view)
                finish(LinkChipEditor.Result(url: "https://found.dev", title: "", icon: nil, iconEdited: false))
                expect(table.active == e.cell(0, 0) && e.view.window?.firstResponder === table.editor)
                expect(table.editor.selectedRange() == NSRange(location: 2, length: 0))
                expect(table.content.links[0][0].first?.title == "Found It")
                expect(table.editor.chipAttachment(at: 1)?.chip.title == "Found It")
                // One undo takes the whole chip away.
                e.undo.undo()
                expect(e.cells == [["a"]])
                expect(table.content.allLinks.isEmpty)
            }
        }
    }

    func commandKCancelledInACellLeavesNothing() throws {
        try withClipboard("not a link") {
            try withPresenter { shown in
                let e = Editor()
                e.loadWithTable("@table", cells: [["word"]])
                let table = try require(e.table)
                table.activate(e.cell(0, 0))
                e.event { table.editor.insertLink(nil) }
                let (chip, _, finish) = try require(shown())
                // The selected text became its title.
                expect(chip.title == "word" && chip.url.isEmpty)
                finish(nil)
                expect(e.cells == [["word"]])
                expect(table.content.allLinks.isEmpty)
            }
        }
    }

    func commandKWithCellsSelectedLinksTheFirst() throws {
        try withClipboard("https://first.dev") {
            try withPresenter { shown in
                let e = Editor()
                e.loadWithTable("@table", cells: [["one", "two"]])
                let table = try require(e.table)
                table.selectCells(TableView.CellRange(anchor: e.cell(0, 0), head: e.cell(0, 1)))
                e.event { table.insertLink(nil) }
                let (chip, isNew, finish) = try require(shown())
                expect(isNew && chip.title == "one" && chip.url == "https://first.dev")
                expect(e.active == e.cell(0, 0) && e.cells == [[Self.chip, "two"]])
                finish(LinkChipEditor.Result(url: "https://first.dev", title: "one", icon: nil, iconEdited: false))
                expect(table.content.links[0][0].first?.title == "one")
                // Nothing went into the note's own text.
                expect(e.text == "\u{FFFC}")
            }
        }
    }

    func editingAChipInACellIsUndoable() throws {
        LinkChipTests.stubLookups()
        try withPresenter { shown in
            let e = Editor()
            e.loadWithTable("@table", cells: [["x"]]) { $0 = self.sample() }
            let table = try require(e.table)
            table.activate(e.cell(0, 0))
            table.editor.setSelectedRange(NSRange(location: 4, length: 1))
            // ⌘K with just a chip selected edits it.
            e.event { table.editor.insertLink(nil) }
            let (chip, isNew, finish) = try require(shown())
            expect(!isNew && chip.title == "Alpha")
            e.event { finish(LinkChipEditor.Result(url: "https://a.dev/x", title: "Renamed", icon: nil, iconEdited: false)) }
            expect(table.content.links[0][0].first?.title == "Renamed")
            expect(e.undo.undoActionName == "Edit Link")
            e.undo.undo()
            expect(table.content.links[0][0].first?.title == "Alpha")
            expect(table.editor.chipAttachment(at: 4)?.chip.title == "Alpha")
        }
    }

    func chipsInCellsCanBeFoundUnderThePointer() throws {
        try withPresenter { shown in
            let e = Editor()
            e.loadWithTable("@table", cells: [["x"]]) { $0 = self.sample() }
            let table = try require(e.table)
            let r = table.rect(of: e.cell(1, 1))
            let m = table.layout.metrics
            let found = try require(table.chip(at: NSPoint(x: r.minX + m.padX + 4, y: r.midY)))
            expect(found.cell == e.cell(1, 1) && found.index == 0)
            expect(table.link(in: found.cell, at: found.index)?.url == "https://b.dev")
            // Beside the chip, there's none.
            expect(table.chip(at: NSPoint(x: r.maxX - 2, y: r.midY)) == nil || r.width < 60)
            // Editing it from there enters the cell and opens the editor on it.
            table.editChip(in: found.cell, at: found.index, isNew: false)
            expect(e.active == e.cell(1, 1))
            expect(shown()?.0.url == "https://b.dev")
            // In the cell being edited, chips are the editor's to find.
            expect(table.chip(at: NSPoint(x: r.minX + m.padX + 4, y: r.midY)) == nil)
        }
    }
}

@MainActor
let tableLinkChecks: [(String, () throws -> Void)] = [
    ("TableLinkTests.savesLoadsAndKeepsLinksWithTheirCells", { try TableLinkTests().savesLoadsAndKeepsLinksWithTheirCells() }),
    ("TableLinkTests.markdownWritesAndReadsChips", { TableLinkTests().markdownWritesAndReadsChips() }),
    ("TableLinkTests.pastedMarkdownTableKeepsItsLinksAndLooksThemUp", { try TableLinkTests().pastedMarkdownTableKeepsItsLinksAndLooksThemUp() }),
    ("TableLinkTests.pastingAnAddressInACellMakesAChip", { try TableLinkTests().pastingAnAddressInACellMakesAChip() }),
    ("TableLinkTests.pastingALinkWithCommandVMakesAChip", { try TableLinkTests().pastingALinkWithCommandVMakesAChip() }),
    ("TableLinkTests.pastedCellsMakeChips", { try TableLinkTests().pastedCellsMakeChips() }),
    ("TableLinkTests.copyingFromACellGivesAddresses", { try TableLinkTests().copyingFromACellGivesAddresses() }),
    ("TableLinkTests.commandKInACellMakesAChip", { try TableLinkTests().commandKInACellMakesAChip() }),
    ("TableLinkTests.commandKCancelledInACellLeavesNothing", { try TableLinkTests().commandKCancelledInACellLeavesNothing() }),
    ("TableLinkTests.commandKWithCellsSelectedLinksTheFirst", { try TableLinkTests().commandKWithCellsSelectedLinksTheFirst() }),
    ("TableLinkTests.editingAChipInACellIsUndoable", { try TableLinkTests().editingAChipInACellIsUndoable() }),
    ("TableLinkTests.chipsInCellsCanBeFoundUnderThePointer", { try TableLinkTests().chipsInCellsCanBeFoundUnderThePointer() }),
]
