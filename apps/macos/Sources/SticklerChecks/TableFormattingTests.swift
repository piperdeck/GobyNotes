import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Bold, italic and code in table cells.
@MainActor
struct TableFormattingTests {
    /// An editor in a window, so a cell's editor can be the first responder, as in the app.
    private func editor(_ cells: [[String]], configure: (inout TableContent) -> Void = { _ in }) -> (Editor, NSWindow) {
        let e = Editor()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 320, height: 400), styleMask: [.titled],
                              backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        window.contentView = e.view
        e.loadWithTable("@table", cells: cells, configure: configure)
        return (e, window)
    }

    private func bold(_ spans: [Span]) -> CellFormatting { CellFormatting(["bold": spans]) }

    private func pasteboard() -> NSPasteboard { NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)")) }

    func formattingFollowsItsCells() {
        var t = TableContent(cells: [["ab", "cd"], ["ef", "gh"]],
                             formatting: [[bold([Span(0, 2)]), CellFormatting()], [CellFormatting(), CellFormatting(["italic": [Span(1, 1)]])]])
        t.insertRow(at: 0)
        t.insertColumn(at: 0)
        expect(t.formatting[1][1] == bold([Span(0, 2)]))
        expect(t.formatting[2][2]["italic"] == [Span(1, 1)])
        t.moveRow(2, to: 0)
        t.moveColumn(2, to: 0)
        expect(t.cells[0][0] == "gh" && t.formatting[0][0]["italic"] == [Span(1, 1)])
        t.removeRow(at: 0)
        t.removeColumn(at: 0)
        expect(t.cells == [["", ""], ["", "ab"]])
        expect(t.formatting[1][1] == bold([Span(0, 2)]))
        // Formatting never covers more than the cell's text.
        t.setText("a", formatting: bold([Span(0, 5)]), row: 0, column: 0)
        expect(t.formatting[0][0] == bold([Span(0, 1)]))
        t.cells[1][1] = ""
        t.normalize()
        expect(t.formatting[1][1].isEmpty)
        expect(!TableContent(cells: [["x"]], formatting: [[bold([Span(5, 1)])]]).hasFormatting)
    }

    func savesAndLoadsFormatting() throws {
        let content = TableContent(cells: [["Total", "4"]], formatting: [[bold([Span(0, 5)]), CellFormatting()]])
        let note = Note(version1: Note(text: "\u{FFFC}", tables: [NoteTable(location: 0, content: content)]))
        let data = try JSONEncoder().encode(note)
        let decoded = try JSONDecoder().decode(Note.self, from: data)
        expect(decoded.tables.first?.content.formatting == content.formatting)
        // A table without formatting is saved just as before, and one saved before loads.
        let plain = try JSONEncoder().encode(NoteTable(location: 0, content: TableContent(cells: [["a"]])))
        expect(!(String(data: plain, encoding: .utf8) ?? "").contains("formatting"))
        let old = #"{"location": 0, "cells": [["a", "b"]]}"#.data(using: .utf8)!
        let table = try JSONDecoder().decode(NoteTable.self, from: old)
        expect(table.content.cells == [["a", "b"]] && !table.content.hasFormatting)
        // Kinds this version doesn't know are kept.
        let future = #"{"location": 0, "cells": [["abc"]], "formatting": [[{"glow": [[0, 2]]}]]}"#.data(using: .utf8)!
        let kept = try JSONDecoder().decode(NoteTable.self, from: future)
        expect(kept.content.formatting[0][0]["glow"] == [Span(0, 2)])
        let reencoded = try JSONEncoder().encode(kept)
        expect(String(data: reencoded, encoding: .utf8)?.contains("glow") == true)
    }

    func markdownWritesEmphasis() {
        let t = TableContent(cells: [["Name", "Note"], ["big deal", "a\u{2028}b c"]],
                             formatting: [[bold([Span(0, 4)]), CellFormatting()],
                                          [CellFormatting(["italic": [Span(4, 4)]]), CellFormatting(["bold": [Span(0, 3)], "italic": [Span(4, 1)]])]])
        expect(t.markdown == "| **Name** | Note |\n| --- | --- |\n| big *deal* | **a<br>b** *c* |")
        let note = Note(version1: Note(text: "x\n\u{FFFC}\n", tables: [NoteTable(location: 2, content: t)]))
        expect(NoteDocument.markdown(for: note).contains("| **Name** | Note |"))
    }

    func shortcutsFormatTheCellBeingEdited() throws {
        let (e, window) = editor([["plain words"]])
        defer { window.close() }
        let table = try require(e.table)
        table.activate(e.cell(0, 0), caret: .start)
        expect(e.view.editingTable === table)
        table.editor.setSelectedRange(NSRange(location: 6, length: 5))
        e.event { e.view.toggleBold(nil) }
        expect(table.content.formatting[0][0] == bold([Span(6, 5)]))
        expect(e.view.isActive(.stBold) && !e.view.isActive(.stItalic))
        // The cell is drawn, and measured, in bold.
        let font = table.layout.styledCells[0][0].attribute(.font, at: 7, effectiveRange: nil) as? NSFont
        expect(font?.fontDescriptor.symbolicTraits.contains(.bold) == true)
        let menuItem = NSMenuItem(title: "Bold", action: #selector(NoteTextView.toggleBold(_:)), keyEquivalent: "")
        expect(e.view.validateUserInterfaceItem(menuItem) && menuItem.state == .on)
        // Its own undo step.
        e.undo.undo()
        expect(table.content.formatting[0][0].isEmpty && table.editor.formatting.isEmpty)
        // With nothing selected, it applies to what's typed next.
        table.editor.setSelectedRange(NSRange(location: 11, length: 0))
        e.event { e.view.toggleItalic(nil) }
        e.typeInCell("!")
        expect(e.cells[0][0] == "plain words!")
        expect(table.content.formatting[0][0] == CellFormatting(["italic": [Span(11, 1)]]))
        // Typing after formatted text carries it on.
        e.typeInCell("?")
        expect(table.content.formatting[0][0] == CellFormatting(["italic": [Span(11, 2)]]))
    }

    func codeInCells() throws {
        let (e, window) = editor([["say hello now"]])
        defer { window.close() }
        let table = try require(e.table)
        table.activate(e.cell(0, 0))
        e.event { e.view.toggleBold(nil) }
        table.editor.setSelectedRange(NSRange(location: 4, length: 5))
        e.event { e.view.toggleCode(nil) }
        expect(e.cells[0][0] == "say `hello` now")
        // Code is never bold.
        expect(table.content.formatting[0][0] == bold([Span(0, 4), Span(11, 4)]))
        expect(table.editor.selectedRange() == NSRange(location: 5, length: 5))
        expect(e.view.isSelectionCode && !e.view.canStyleSelection)
        let styled = table.layout.styledCells[0][0]
        expect((styled.attribute(.font, at: 6, effectiveRange: nil) as? NSFont)?.isFixedPitch == true)
        expect(styled.attribute(.stInlineCode, at: 6, effectiveRange: nil) != nil)
        // Bold skips code.
        table.editor.setSelectedRange(NSRange(location: 0, length: 15))
        e.event { e.view.toggleBold(nil) }
        expect(table.content.formatting[0][0].isEmpty)
        // And back to text.
        table.editor.setSelectedRange(NSRange(location: 6, length: 0))
        e.event { e.view.toggleCode(nil) }
        expect(e.cells[0][0] == "say hello now")
        // Typing a backtick with text selected makes it code.
        table.editor.setSelectedRange(NSRange(location: 10, length: 3))
        e.typeInCell("`")
        expect(e.cells[0][0] == "say hello `now`")
    }

    func selectedCellsFormatTogether() throws {
        let (e, window) = editor([["a", "bb"], ["c", "`d`"]])
        defer { window.close() }
        let table = try require(e.table)
        table.selectCells(TableView.CellRange(anchor: e.cell(0, 0), head: e.cell(1, 1)))
        expect(e.view.editingTable === table)
        e.event { e.view.toggleBold(nil) }
        expect(table.content.formatting[0][1] == bold([Span(0, 2)]) && table.content.formatting[1][1].isEmpty)
        expect(e.view.isActive(.stBold))
        e.event { e.view.toggleBold(nil) }
        expect(!table.content.hasFormatting)
        e.event { e.view.toggleCode(nil) }
        expect(e.cells == [["`a`", "`bb`"], ["`c`", "`d`"]])
        e.event { e.view.toggleCode(nil) }
        expect(e.cells == [["a", "bb"], ["c", "d"]])
        e.undo.undo()
        expect(e.cells == [["`a`", "`bb`"], ["`c`", "`d`"]])
    }

    func copyAndPasteKeepFormatting() throws {
        let (e, window) = editor([["big deal", "x"], ["y", "z"]]) {
            $0.formatting[0][0] = CellFormatting(["bold": [Span(0, 3)]])
        }
        defer { window.close() }
        let table = try require(e.table)
        // Text copied within a cell pastes into another with its bold.
        table.activate(e.cell(0, 0))
        table.editor.setSelectedRange(NSRange(location: 0, length: 5))
        let pb = pasteboard()
        pb.declareTypes(table.editor.writablePasteboardTypes, owner: nil)
        for type in table.editor.writablePasteboardTypes { expect(table.editor.writeSelection(to: pb, type: type)) }
        expect(pb.string(forType: .string) == "big d")
        table.activate(e.cell(0, 1))
        table.editor.setSelectedRange(NSRange(location: 0, length: 1))
        e.event { table.editor.paste(from: pb) }
        expect(e.cells[0][1] == "big d" && table.content.formatting[0][1] == bold([Span(0, 3)]))
        // Cells copied together paste as cells.
        table.selectCells(TableView.CellRange(anchor: e.cell(0, 0), head: e.cell(0, 1)))
        let cells = try require(table.selectedCells)
        let pb2 = pasteboard()
        TableClip.write(cells, to: pb2, fontSize: 14)
        expect(pb2.string(forType: .string) == "big deal\tbig d")
        table.activate(e.cell(1, 0))
        e.event { table.editor.paste(from: pb2) }
        expect(e.cells[1] == ["big deal", "big d"])
        expect(table.content.formatting[1][0] == bold([Span(0, 3)]))
        // Into a note, the cells keep their bold.
        let fragment = try require(NoteDocument.read(from: pb2, type: NoteDocument.noteFragmentType))
        expect(fragment.string == "big deal\tbig d" && fragment.attribute(.stBold, at: 0, effectiveRange: nil) != nil)
        // Another app's rich text keeps its bold in a cell.
        let rich = NSAttributedString(string: "Hi there", attributes: [.font: NSFont.boldSystemFont(ofSize: 12)])
        let pb3 = pasteboard()
        pb3.declareTypes([.rtf], owner: nil)
        pb3.setData(try require(rich.rtf(from: NSRange(location: 0, length: rich.length), documentAttributes: [:])), forType: .rtf)
        table.activate(e.cell(1, 1))
        table.editor.setSelectedRange(NSRange(location: 0, length: (e.cells[1][1] as NSString).length))
        e.event { table.editor.paste(from: pb3) }
        expect(e.cells[1][1] == "Hi there" && table.content.formatting[1][1] == bold([Span(0, 8)]))
    }

    func highlightsInCells() throws {
        NoteTextView.highlightDefaults = UserDefaults(suiteName: "stickler-checks-\(UUID().uuidString)")!
        let (e, window) = editor([["mark `code` here", "x"], ["y", "z"]])
        defer { window.close() }
        let table = try require(e.table)
        table.activate(e.cell(0, 0))
        // ⇧⌘H highlights the selection, but never its code.
        e.event { e.view.toggleHighlight(nil) }
        expect(table.content.formatting[0][0] == CellFormatting(["highlight-yellow": [Span(0, 5), Span(11, 5)]]))
        expect(e.view.isActive(.stHighlight))
        let toggle = NSMenuItem(title: "Highlight", action: #selector(NoteTextView.toggleHighlight(_:)), keyEquivalent: "")
        expect(e.view.validateUserInterfaceItem(toggle) && toggle.state == .on)
        // A color recolors it, and becomes the color new highlights get.
        let pink = NSMenuItem(title: "Pink", action: #selector(NoteTextView.setHighlightColor(_:)), keyEquivalent: "")
        pink.representedObject = HighlightColor.pink.rawValue
        e.event { e.view.setHighlightColor(pink) }
        expect(table.content.formatting[0][0]["highlight-pink"] == [Span(0, 5), Span(11, 5)])
        expect(NoteTextView.highlightColor == .pink)
        expect(e.view.validateUserInterfaceItem(pink) && pink.state == .on)
        // With only the caret in it, Remove Highlight takes off the highlight it's in.
        table.editor.setSelectedRange(NSRange(location: 2, length: 0))
        let remove = NSMenuItem(title: "Remove Highlight", action: #selector(NoteTextView.removeHighlight(_:)), keyEquivalent: "")
        expect(e.view.validateUserInterfaceItem(remove))
        e.event { e.view.removeHighlight(nil) }
        expect(table.content.formatting[0][0]["highlight-pink"] == [Span(11, 5)])
        e.undo.undo()
        expect(table.content.formatting[0][0]["highlight-pink"] == [Span(0, 5), Span(11, 5)])
        // It's drawn, and it's written as Markdown's `==`, outside bold.
        expect(table.layout.styledCells[0][0].attribute(.stHighlight, at: 1, effectiveRange: nil) as? String == "pink")
        expect(table.content.markdownCell(row: 0, column: 0) == "==mark== `code` ==here==")
        // With nothing selected, it's for what's typed next.
        table.activate(e.cell(0, 1), caret: .end)
        e.event { e.view.toggleHighlight(nil) }
        e.typeInCell("!")
        expect(table.content.formatting[0][1] == CellFormatting(["highlight-pink": [Span(1, 1)]]))
        // Selected cells are highlighted together.
        table.selectCells(TableView.CellRange(anchor: e.cell(1, 0), head: e.cell(1, 1)))
        e.event { e.view.toggleHighlight(nil) }
        expect(table.content.formatting[1][0] == CellFormatting(["highlight-pink": [Span(0, 1)]]))
        expect(table.content.formatting[1][1] == CellFormatting(["highlight-pink": [Span(0, 1)]]))
        e.event { e.view.toggleHighlight(nil) }
        expect(table.content.formatting[1][0].isEmpty && table.content.formatting[1][1].isEmpty)
        // Copied cells keep their highlights in a note.
        table.selectCells(TableView.CellRange(anchor: e.cell(0, 0), head: e.cell(0, 0)))
        let pb = pasteboard()
        TableClip.write(try require(table.selectedCells), to: pb, fontSize: 14)
        let fragment = try require(NoteDocument.read(from: pb, type: NoteDocument.noteFragmentType))
        expect(fragment.attribute(.stHighlight, at: 0, effectiveRange: nil) as? String == "pink")
    }

    func highlightsSaveWithTheirCells() throws {
        let content = TableContent(cells: [["ab"]], formatting: [[CellFormatting(["highlight-green": [Span(0, 2)]])]])
        let data = try JSONEncoder().encode(NoteTable(location: 0, content: content))
        let decoded = try JSONDecoder().decode(NoteTable.self, from: data)
        expect(decoded.content.attributedText(row: 0, column: 0).attribute(.stHighlight, at: 0, effectiveRange: nil) as? String == "green")
    }

    func strikethroughInCells() throws {
        let (e, window) = editor([["gone `code` here", "x"], ["y", "z"]])
        defer { window.close() }
        let table = try require(e.table)
        table.activate(e.cell(0, 0))
        // ⇧⌘X strikes the selection through, and turns its code back into text.
        let item = NSMenuItem(title: "Strikethrough", action: #selector(NoteTextView.toggleStrikethrough(_:)), keyEquivalent: "")
        expect(e.view.validateUserInterfaceItem(item) && item.state == .off)
        e.event { e.view.toggleStrikethrough(nil) }
        expect(table.content.formatting[0][0] == CellFormatting(["strikethrough": [Span(0, 14)]]))
        expect(e.view.isActive(.stStrikethrough))
        expect(e.view.validateUserInterfaceItem(item) && item.state == .on)
        // It's drawn lined through and quieter, as in a note and written as `~~`.
        let styled = table.layout.styledCells[0][0]
        expect(styled.attribute(.strikethroughStyle, at: 1, effectiveRange: nil) != nil)
        expect(styled.attribute(.foregroundColor, at: 1, effectiveRange: nil) as? NSColor == Theme.struckText)
        expect(table.content.markdownCell(row: 0, column: 0) == "~~gone code here~~")
        // Undo takes it off again.
        e.undo.undo()
        expect(table.content.formatting[0][0].isEmpty)
        // With nothing selected, it's for what's typed next, and the caret shows it.
        table.activate(e.cell(0, 1), caret: .end)
        e.event { e.view.toggleStrikethrough(nil) }
        expect(table.editor.caretShape.strikethrough)
        expect(table.editor.typingAttributes[.strikethroughStyle] != nil)
        e.typeInCell("!")
        expect(table.content.formatting[0][1] == CellFormatting(["strikethrough": [Span(1, 1)]]))
        // Selected cells are struck through together, and back.
        table.selectCells(TableView.CellRange(anchor: e.cell(1, 0), head: e.cell(1, 1)))
        expect(e.view.validateUserInterfaceItem(item))
        e.event { e.view.toggleStrikethrough(nil) }
        expect(table.content.formatting[1][0] == CellFormatting(["strikethrough": [Span(0, 1)]]))
        expect(table.content.formatting[1][1] == CellFormatting(["strikethrough": [Span(0, 1)]]))
        e.event { e.view.toggleStrikethrough(nil) }
        expect(table.content.formatting[1][0].isEmpty && table.content.formatting[1][1].isEmpty)
        // It's saved, and copied cells keep it in a note.
        let data = try JSONEncoder().encode(NoteTable(location: 0, content: table.content))
        let saved = try JSONDecoder().decode(NoteTable.self, from: data)
        expect(saved.content.formatting[0][1]["strikethrough"] == [Span(1, 1)])
        table.selectCells(TableView.CellRange(anchor: e.cell(0, 1), head: e.cell(0, 1)))
        let pb = pasteboard()
        TableClip.write(try require(table.selectedCells), to: pb, fontSize: 14)
        let fragment = try require(NoteDocument.read(from: pb, type: NoteDocument.noteFragmentType))
        expect(fragment.attribute(.stStrikethrough, at: 1, effectiveRange: nil) != nil)
    }

    func clearFormattingInCells() throws {
        NoteTextView.highlightDefaults = UserDefaults(suiteName: "stickler-checks-\(UUID().uuidString)")!
        let (e, window) = editor([["all of it", "b"], ["c", "d"]])
        defer { window.close() }
        let table = try require(e.table)
        let item = MainMenu.clearFormattingItem()
        // In the cell being edited: the selection loses its bold, italic, strikethrough and highlight.
        table.activate(e.cell(0, 0))
        expect(!e.view.validateUserInterfaceItem(item))
        for toggle in [e.view.toggleBold, e.view.toggleItalic, e.view.toggleStrikethrough, e.view.toggleHighlight] {
            e.event { toggle(nil) }
        }
        expect(table.content.formatting[0][0]["strikethrough"] == [Span(0, 9)])
        expect(e.view.validateUserInterfaceItem(item))
        table.editor.setSelectedRange(NSRange(location: 0, length: 3))
        e.event { e.view.clearFormatting(nil) }
        let left = table.content.formatting[0][0]
        expect(left["bold"] == [Span(3, 6)] && left["italic"] == [Span(3, 6)] && left["strikethrough"] == [Span(3, 6)])
        expect(left["highlight-yellow"] == [Span(3, 6)])
        expect(table.content.cells[0][0] == "all of it")
        e.undo.undo()
        expect(table.content.formatting[0][0]["bold"] == [Span(0, 9)])
        // With nothing selected, it's for what's typed next.
        table.activate(e.cell(0, 1), caret: .end)
        e.event { e.view.toggleBold(nil) }
        expect(e.view.validateUserInterfaceItem(item))
        e.event { e.view.clearFormatting(nil) }
        e.typeInCell("!")
        expect(table.content.formatting[0][1].isEmpty)
        // Selected cells lose all of it.
        table.selectCells(TableView.CellRange(anchor: e.cell(0, 0), head: e.cell(1, 1)))
        expect(e.view.validateUserInterfaceItem(item))
        e.event { e.view.clearFormatting(nil) }
        expect(table.content.formatting.allSatisfy { $0.allSatisfy(\.isEmpty) })
        expect(!e.view.validateUserInterfaceItem(item))
        e.undo.undo()
        expect(table.content.formatting[0][0]["italic"] == [Span(0, 9)])
        // It's on the cell's right-click menu, just after Format.
        table.activate(e.cell(0, 0))
        let event = try require(NSEvent.mouseEvent(with: .rightMouseDown, location: .zero, modifierFlags: [], timestamp: 0,
                                                   windowNumber: window.windowNumber, context: nil, eventNumber: 0,
                                                   clickCount: 1, pressure: 1))
        let menu = try require(table.editor.menu(for: event))
        expect(menu.items.prefix(2).map(\.title) == ["Format", "Clear Formatting"])
    }

    func caretShowsFormattingInCells() throws {
        NoteTextView.highlightDefaults = UserDefaults(suiteName: "stickler-checks-\(UUID().uuidString)")!
        let (e, window) = editor([["words"]])
        defer { window.close() }
        let table = try require(e.table)
        table.activate(e.cell(0, 0), caret: .end)
        let rect = NSRect(x: 10, y: 2, width: 2, height: 16)
        let editor = table.editor
        editor.drawInsertionPoint(in: rect, color: .textColor, turnedOn: true)
        expect(editor.caretOverlay.caret == nil)
        e.event { e.view.toggleBold(nil) }
        e.event { e.view.toggleHighlight(nil) }
        editor.drawInsertionPoint(in: rect, color: .textColor, turnedOn: true)
        let caret = try require(editor.caretOverlay.caret)
        expect(caret.bold && !caret.italic && caret.highlight == .yellow)
        // As bold as a bold caret in the note.
        expect(caret.boldening == NoteTextView.caretBoldening)
        // It blinks off, and it's plain again over a selection or in code.
        editor.drawInsertionPoint(in: rect, color: .textColor, turnedOn: false)
        expect(editor.caretOverlay.caret == nil)
        editor.setSelectedRange(NSRange(location: 0, length: 2))
        expect(editor.caretShape == NoteTextView.CaretShape())
    }

    private func style(_ name: String, _ rest: [String: JSONValue] = [:]) -> CellStyle {
        CellStyle(rest.merging(["style": .string(name)]) { $1 })
    }

    /// A cell's line can be a heading, a checklist item or a quote, made as they are in a note.
    func textStylesInCells() throws {
        let (e, window) = editor([["", "b"], ["c", "d"]])
        defer { window.close() }
        let table = try require(e.table)
        func type(_ text: String) { for ch in text { e.typeInCell(String(ch)) } }
        table.activate(e.cell(0, 0))
        let plainHeight = table.layout.rowHeights[0]
        type("# Trip")
        expect(e.cells[0][0] == "Trip" && table.content.styles[0][0] == style("heading", ["level": .int(1)]))
        expect(e.view.currentTextStyle == .h1 && table.layout.rowHeights[0] > plainHeight)
        expect(table.editor.string == "Trip" && table.editor.selectedRange() == NSRange(location: 4, length: 0))
        let font = table.editor.textStorage?.attribute(.font, at: 0, effectiveRange: nil) as? NSFont
        expect(font == e.view.style.headingFont(level: 1, italic: false))
        expect(table.content.headingCells.count == 1)
        // The Format menu and the title bar's picker set them, each an undoable step.
        table.activate(e.cell(0, 1), caret: .end)
        e.event { e.view.applyTextStyle(.checklist) }
        expect(table.content.styles[0][1] == style("checklist", ["checked": .bool(false)]))
        expect(e.undo.undoActionName == "Checklist")
        e.event { e.view.toggleChecked(nil) }
        expect(table.content.styles[0][1].stored.marker == .checked)
        e.undo.undo()
        e.undo.undo()
        expect(table.content.styles[0][1] == CellStyle() && table.content.styles[0][0].stored.heading == 1)
        // A cell can't be a bullet, and typing one leaves it as typed.
        let before = table.content
        e.event { e.view.applyTextStyle(.bullet); e.view.toggleBulletList(nil) }
        expect(table.content == before)
        table.activate(e.cell(1, 0))
        type("- x")
        expect(e.cells[1][0] == "- x" && table.content.styles[1][0] == CellStyle())
        // Selected cells take a style together; deleting at the start of a cell takes it off.
        table.selectCells(TableView.CellRange(anchor: e.cell(1, 0), head: e.cell(1, 1)))
        e.event { e.view.toggleQuote(nil) }
        expect(table.content.styles[1] == [style("quote"), style("quote")])
        expect(e.view.currentTextStyle == .quote)
        table.activate(e.cell(1, 1))
        e.pressInCell(#selector(NSResponder.deleteBackward(_:)))
        e.pressInCell(#selector(NSResponder.deleteBackward(_:)))
        expect(table.content.styles[1][1] == CellStyle())
    }

    func clickingACheckboxTicksItsCell() throws {
        let (e, window) = editor([["a", "b"]]) { $0.styles[0][1] = .checklist(checked: false) }
        defer { window.close() }
        let table = try require(e.table)
        let r = table.rect(of: e.cell(0, 1)), m = table.layout.metrics
        let box = NSPoint(x: r.minX + m.padX + 4, y: r.minY + m.padY + m.lineHeight / 2)
        expect(table.checkbox(at: box) == e.cell(0, 1))
        expect(table.checkbox(at: NSPoint(x: r.maxX - 2, y: box.y)) == nil)
        // The text starts after the box.
        expect(CellText.caretRect(in: table.layout.styledCells[0][1], width: 100, at: 0, fonts: table.fonts).minX > table.fonts.checkboxDiameter)
        e.event { table.toggleChecked(e.cell(0, 1)) }
        expect(table.content.styles[0][1].stored.marker == .checked && table.active == nil)
        e.undo.undo()
        expect(table.content.styles[0][1].stored.marker == .unchecked)
    }

    func textStylesMoveSaveAndExport() throws {
        var t = TableContent(cells: [["Trip", "x"], ["cabin", "said"]],
                             styles: [[style("heading", ["level": .int(2)]), CellStyle()], [.checklist(checked: true), style("quote", ["future": .int(1)])]])
        let saved = try JSONDecoder().decode(NoteTable.self, from: JSONEncoder().encode(NoteTable(location: 0, content: t))).content
        expect(saved == t)
        expect(t.markdown == "| **Trip** | x |\n| --- | --- |\n| [x] cabin | said |")
        let back = try require(TableContent.parseMarkdown(t.markdown.components(separatedBy: "\n")))
        expect(back.cells[1][0] == "cabin" && back.styles[1][0] == .checklist(checked: true))
        // They go with their cells, in and out of the clipboard too.
        t.insertRow(at: 0)
        t.moveColumn(0, to: 1)
        expect(t.styles[2][1] == .checklist(checked: true) && t.styles[0] == [CellStyle(), CellStyle()])
        let (e, window) = editor(saved.cells) { $0.styles = saved.styles }
        defer { window.close() }
        let table = try require(e.table)
        table.selectCells(TableView.CellRange(anchor: e.cell(0, 0), head: e.cell(1, 1)))
        let pb = pasteboard()
        TableClip.write(try require(table.selectedCells), to: pb, fontSize: 14)
        guard case .cells(let cells)? = TableClip.read(from: pb) else { return expect(false) }
        e.event { table.pasteCells(cells, at: e.cell(1, 0)) }
        expect(table.content.styles[2] == saved.styles[1] && table.content.styles[1] == saved.styles[0])
        // Emptied cells are plain again.
        e.event { table.clearSelectedCells() }
        expect(table.content.styles[2] == [CellStyle(), CellStyle()])
    }

    /// The note's typing rules work in a cell, and everything done in it is one undo step.
    func typingInACellFollowsTheNotesRules() throws {
        let (e, window) = editor([["", "b"]])
        defer { window.close() }
        let table = try require(e.table)
        table.activate(e.cell(0, 0))
        e.typeInCell("a")
        e.typeInCell("(")
        expect(e.cells[0][0] == "a()" && table.editor.selectedRange() == NSRange(location: 2, length: 0))
        e.typeInCell("b")
        e.typeInCell(")")
        expect(e.cells[0][0] == "a(b)" && table.editor.selectedRange() == NSRange(location: 4, length: 0))
        e.pressInCell(#selector(NSResponder.deleteBackward(_:)))
        e.typeInCell("!")
        expect(e.cells[0][0] == "a(b!")
        e.undo.undo()
        expect(e.cells[0][0] == "")
        e.undo.redo()
        expect(e.cells[0][0] == "a(b!")
        // So is an accent, composed by the view.
        let none = NSRange(location: NSNotFound, length: 0)
        table.activate(e.cell(0, 1), caret: .end)
        e.typeInCell("c")
        table.editor.setMarkedText("´", selectedRange: NSRange(location: 1, length: 0), replacementRange: none)
        e.event { table.editor.insertText("é", replacementRange: none) }
        e.typeInCell("d")
        expect(e.cells[0][1] == "bcéd" && !table.editor.hasMarkedText())
        expect(table.editor.selectedRange() == NSRange(location: 4, length: 0))
        e.undo.undo()
        expect(e.cells == [["a(b!", "b"]])
    }
}

@MainActor
let tableFormattingChecks: [(String, () throws -> Void)] = [
    ("TableFormattingTests.formattingFollowsItsCells", { TableFormattingTests().formattingFollowsItsCells() }),
    ("TableFormattingTests.savesAndLoadsFormatting", { try TableFormattingTests().savesAndLoadsFormatting() }),
    ("TableFormattingTests.markdownWritesEmphasis", { TableFormattingTests().markdownWritesEmphasis() }),
    ("TableFormattingTests.shortcutsFormatTheCellBeingEdited", { try TableFormattingTests().shortcutsFormatTheCellBeingEdited() }),
    ("TableFormattingTests.codeInCells", { try TableFormattingTests().codeInCells() }),
    ("TableFormattingTests.selectedCellsFormatTogether", { try TableFormattingTests().selectedCellsFormatTogether() }),
    ("TableFormattingTests.copyAndPasteKeepFormatting", { try TableFormattingTests().copyAndPasteKeepFormatting() }),
    ("TableFormattingTests.highlightsInCells", { try TableFormattingTests().highlightsInCells() }),
    ("TableFormattingTests.highlightsSaveWithTheirCells", { try TableFormattingTests().highlightsSaveWithTheirCells() }),
    ("TableFormattingTests.strikethroughInCells", { try TableFormattingTests().strikethroughInCells() }),
    ("TableFormattingTests.clearFormattingInCells", { try TableFormattingTests().clearFormattingInCells() }),
    ("TableFormattingTests.caretShowsFormattingInCells", { try TableFormattingTests().caretShowsFormattingInCells() }),
    ("TableFormattingTests.textStylesInCells", { try TableFormattingTests().textStylesInCells() }),
    ("TableFormattingTests.clickingACheckboxTicksItsCell", { try TableFormattingTests().clickingACheckboxTicksItsCell() }),
    ("TableFormattingTests.textStylesMoveSaveAndExport", { try TableFormattingTests().textStylesMoveSaveAndExport() }),
    ("TableFormattingTests.typingInACellFollowsTheNotesRules", { try TableFormattingTests().typingInACellFollowsTheNotesRules() }),
]
