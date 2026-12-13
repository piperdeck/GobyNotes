import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// The `:paste` widget: what's copied is written where it points, and it moves on.
@MainActor
struct PasteWidgetTests {
    /// A private clipboard for the check, swapped in for the general one.
    @MainActor private final class Clipboard {
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        let saved = NoteTextView.clipboard
        init() { NoteTextView.clipboard = pb }
        func restore() { NoteTextView.clipboard = saved }

        func copy(_ text: String, into e: Editor) {
            pb.clearContents()
            pb.setString(text, forType: .string)
            e.event { e.view.checkClipboard() }
        }
    }

    /// The editor's text with each widget shown as `<w>`.
    private func shown(_ e: Editor) -> String { e.text.replacingOccurrences(of: "\u{FFFC}", with: "<w>") }

    /// Undoes the last copy written. Each simulated copy leaves an empty undo group in front of
    /// its write (the write is a step of its own), which is skipped.
    private func undoCopy(_ e: Editor) {
        e.undo.undo()
        while e.undo.canUndo, e.undo.undoActionName.isEmpty { e.undo.undo() }
    }

    private func editor(_ text: String, _ clipboard: Clipboard) -> Editor {
        let e = Editor()
        e.loadWithWidgets(text)
        e.view.clipboardWatch.lastChangeCount = clipboard.pb.changeCount
        return e
    }

    func insertsLinesGoingDown() {
        let c = Clipboard()
        defer { c.restore() }
        let e = editor("first\n:paste\nlast", c)
        expect(e.widgetValues == ["insert"])
        c.copy("one", into: e)
        c.copy("two\n", into: e)
        expect(shown(e) == "first\none\ntwo\n<w>\nlast")
        e.undo.undo()
        expect(shown(e) == "first\none\n<w>\nlast")
        // Nothing new on the clipboard: nothing is written.
        e.event { e.view.checkClipboard() }
        expect(shown(e) == "first\none\n<w>\nlast")
    }

    func writesCopiedImages() {
        let c = Clipboard()
        defer { c.restore() }
        let e = editor("first\n:paste\nlast", c)
        // As a browser copies an image: the picture, with a bit of HTML pointing at it.
        c.pb.clearContents()
        c.pb.declareTypes([.png, .html], owner: nil)
        c.pb.setData(ImageTests.png(width: 40, height: 20), forType: .png)
        c.pb.setString("<img src=\"https://example.com/a.png\">", forType: .html)
        var wrote = false
        e.event { wrote = e.view.checkClipboard() }
        expect(wrote)
        expect(shown(e) == "first\n<w>\n<w>\nlast")
        expect(e.view.textStorage!.attribute(.attachment, at: 6, effectiveRange: nil) is ImageAttachment)

        // A browser copying a large image says so before the picture is written, and writing
        // it doesn't count as a new copy: it's looked at again until it's there.
        c.pb.clearContents()
        c.pb.declareTypes([.png, .html], owner: nil)
        c.pb.setString("<img src=\"https://example.com/b.png\">", forType: .html)
        let count = c.pb.changeCount
        e.event { wrote = e.view.checkClipboard() }
        expect(!wrote)
        expect(shown(e) == "first\n<w>\n<w>\nlast")
        c.pb.setData(ImageTests.png(width: 30, height: 30), forType: .png)
        expect(c.pb.changeCount == count)
        e.event { wrote = e.view.checkClipboard() }
        expect(wrote)
        expect(shown(e) == "first\n<w>\n<w>\n<w>\nlast")
        // Once written, it isn't written again.
        e.event { wrote = e.view.checkClipboard() }
        expect(!wrote)
        // Nor is a copy that never has anything to write, once a little while has gone by.
        c.pb.clearContents()
        c.pb.setString("  ", forType: .string)
        e.event { _ = e.view.checkClipboard() }
        expect(e.view.clipboardWatch.retryUntil != nil)
        e.view.clipboardWatch.retryUntil = Date().addingTimeInterval(-1)
        c.pb.setString("late", forType: .string)
        e.event { wrote = e.view.checkClipboard() }
        expect(!wrote)
    }

    func insertsLinesGoingUp() {
        let c = Clipboard()
        defer { c.restore() }
        let e = editor("top\n:paste ↑", c)
        c.copy("one", into: e)
        c.copy("two", into: e)
        expect(shown(e) == "top\n<w>\ntwo\none")
    }

    func overwritesUntilEndThenInserts() {
        let c = Clipboard()
        defer { c.restore() }
        let e = editor(":paste\n[ ] a\n\t# b\n:end\nc", c)
        e.event { e.view.setPasteOptions(.init(overwrite: true), forWidgetAt: 0) }
        expect(e.widgetValues == ["overwrite", ""])
        c.copy("X", into: e)
        expect(shown(e) == "[ ] X\n<w>\n\t# b\n<w>\nc")
        expect(e.widgetValues == ["overwrite", ""])
        // The line keeps its indentation and heading marks, and reaching the `:end` makes the
        // widget insert lines from then on.
        c.copy("Y", into: e)
        expect(shown(e) == "[ ] X\n\t# Y\n<w>\n<w>\nc")
        expect(e.widgetValues == ["insert", ""])
        c.copy("Z", into: e)
        expect(shown(e) == "[ ] X\n\t# Y\nZ\n<w>\n<w>\nc")
        // Undoing the write that reached the `:end` makes it overwrite again.
        undoCopy(e)
        undoCopy(e)
        expect(shown(e) == "[ ] X\n<w>\n\t# b\n<w>\nc")
        expect(e.widgetValues == ["overwrite", ""])
    }

    func overwritingAgainstAnEndInserts() {
        let c = Clipboard()
        defer { c.restore() }
        let e = editor("a\n:end\n:paste ↑\nb", c)
        e.event { e.view.setPasteOptions(.init(overwrite: true), forWidgetAt: 4) }
        expect(e.widgetValues == ["", "overwrite"])
        c.copy("X", into: e)
        expect(shown(e) == "a\n<w>\n<w>\nX\nb")
        expect(e.widgetValues == ["", "insert"])
        undoCopy(e)
        expect(shown(e) == "a\n<w>\n<w>\nb")
        expect(e.widgetValues == ["", "overwrite"])
    }

    func overwritingHopsOverBlocksAndAddsLinesAtTheEnd() {
        let c = Clipboard()
        defer { c.restore() }
        let e = editor("a\n:sum\nb\n:paste ↑", c)
        e.event { e.view.setPasteOptions(.init(overwrite: true), forWidgetAt: 6) }
        c.copy("X", into: e)
        expect(shown(e) == "a\n<w>\n<w>\nX")
        // The sum is hopped over, not overwritten.
        c.copy("Y", into: e)
        expect(shown(e) == "<w>\nY\n<w>\nX")
        expect(e.view.widgets.map(\.kind) == [.paste, .sum])
        // Nothing left above: a line is added.
        c.copy("Z", into: e)
        expect(shown(e) == "<w>\nZ\nY\n<w>\nX")
    }

    func writesCopiesFromTheSameNote() {
        let c = Clipboard()
        defer { c.restore() }
        let e = editor(":paste\nhello", c)
        e.select(2, 5)
        c.pb.clearContents()
        expect(e.view.writeSelection(to: c.pb, types: [.string]))
        var wrote = false
        e.event { wrote = e.view.checkClipboard() }
        expect(wrote && shown(e) == "hello\n<w>\nhello")
        // The copied text stays selected where it was.
        expect(e.view.selectedRange() == NSRange(location: 8, length: 5))
    }

    func optionsSaveAndOpenOnClick() throws {
        let c = Clipboard()
        defer { c.restore() }
        let e = editor(":paste ↑\nx", c)
        var shownOptions: NoteWidget.PasteOptions?
        var change: ((NoteWidget.PasteOptions) -> Void)?
        let saved = NoteTextView.presentPasteOptions
        NoteTextView.presentPasteOptions = { _, options, _, onChange in shownOptions = options; change = onChange }
        defer { NoteTextView.presentPasteOptions = saved }
        e.view.layoutManager?.ensureLayout(for: e.view.textContainer!)
        let hit = try require(e.view.widgetChip(at: NSPoint(x: e.view.textContainerOrigin.x + 6, y: e.view.rect(forCharacterAt: 0).midY)))
        let chip = try require(e.view.optionsChip(at: NSPoint(x: hit.rect.minX + 4, y: hit.rect.midY)))
        expect(chip.kind == .paste)
        e.view.showWidgetOptions(at: chip.index, rect: chip.rect)
        expect(shownOptions == .init())
        e.event { change?(.init(overwrite: true)) }
        let widget = try require(e.view.widgets.first)
        expect(widget.paste == .init(overwrite: true) && widget.direction == .up && widget.text == ":paste ↑")
        let decoded = try JSONDecoder().decode(Note.self, from: JSONEncoder().encode(Note(version1: Note(text: e.view.plainText, widgets: e.view.widgets))))
        expect(decoded.widgets.first?.paste?.overwrite == true)
        e.undo.undo()
        expect(e.view.widgets.first?.paste == nil)
    }
    func menuBarIconFollowsWatchingWidgets() {
        let app = AppTests()
        defer { app.cleanUp() }
        let bar = PasteMenuBar.shared
        let notes = app.makeNotes()
        notes.store.load()
        let first = notes.newNote()
        // Making a widget by typing its name and a space goes on to the next line.
        app.type("a\n:paste b", into: first.textView)
        expect(first.textView.string == "a\n\u{FFFC}\nb")
        expect(bar.isShowingIcon && bar.activeCount == 1)
        let second = notes.newNote()
        app.type(":paste :paste ", into: second.textView)
        expect(bar.activeCount == 3)
        expect(PasteMenuBar.summary(count: bar.activeCount) == "There are 3 paste widgets watching your clipboard")
        expect(PasteMenuBar.summary(count: 1) == "There is 1 paste widget watching your clipboard")

        // Deleting them all takes their lines too, and can be undone in each note.
        bar.deleteAll(nil)
        expect(first.textView.string == "a\nb")
        expect(second.textView.string.isEmpty)
        expect(!bar.isShowingIcon && bar.activeCount == 0)
        first.textView.undoManager?.undo()
        expect(first.textView.string == "a\n\u{FFFC}\nb")
        expect(bar.isShowingIcon && bar.activeCount == 1)

        // Out of sight (the app hidden, say) it keeps watching.
        first.window?.orderOut(nil)
        app.wait(NoteTextView.clipboardPollInterval * 2.5)
        expect(first.textView.clipboardWatch.isRunning && bar.activeCount == 1)
        first.window?.orderFront(nil)

        // Closing the note stops it watching, and the icon goes.
        _ = first.windowShouldClose(first.window!)
        first.window?.close()
        second.window?.close()
        app.wait(NoteTextView.clipboardPollInterval * 2.5)
        expect(!bar.isShowingIcon && bar.activeCount == 0)
    }

    func dotPulsesWhileWatching() {
        let a = WidgetCell.pulseAlpha(at: 0)
        let b = WidgetCell.pulseAlpha(at: WidgetCell.pulsePeriod / 2)
        expect(a > 0.95 && b < 0.35)
        // The dot makes room for itself before the label.
        let block = WidgetBlock(kind: .paste)
        let font = NSFont.systemFont(ofSize: 14)
        expect(WidgetCell(block: block).leading(font) > 0)
        expect(WidgetCell(block: WidgetBlock(kind: .sum)).leading(font) == 0)
    }

}

@MainActor
let pasteChecks: [(String, () throws -> Void)] = [
    ("PasteWidgetTests.menuBarIconFollowsWatchingWidgets", { PasteWidgetTests().menuBarIconFollowsWatchingWidgets() }),
    ("PasteWidgetTests.dotPulsesWhileWatching", { PasteWidgetTests().dotPulsesWhileWatching() }),
    ("PasteWidgetTests.insertsLinesGoingDown", { PasteWidgetTests().insertsLinesGoingDown() }),
    ("PasteWidgetTests.writesCopiedImages", { PasteWidgetTests().writesCopiedImages() }),
    ("PasteWidgetTests.insertsLinesGoingUp", { PasteWidgetTests().insertsLinesGoingUp() }),
    ("PasteWidgetTests.overwritesUntilEndThenInserts", { PasteWidgetTests().overwritesUntilEndThenInserts() }),
    ("PasteWidgetTests.overwritingAgainstAnEndInserts", { PasteWidgetTests().overwritingAgainstAnEndInserts() }),
    ("PasteWidgetTests.overwritingHopsOverBlocksAndAddsLinesAtTheEnd", { PasteWidgetTests().overwritingHopsOverBlocksAndAddsLinesAtTheEnd() }),
    ("PasteWidgetTests.writesCopiesFromTheSameNote", { PasteWidgetTests().writesCopiesFromTheSameNote() }),
    ("PasteWidgetTests.optionsSaveAndOpenOnClick", { try PasteWidgetTests().optionsSaveAndOpenOnClick() }),
]
