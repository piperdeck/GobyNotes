import AppKit
import GobyRust
@testable import GobyCore
@testable import GobyKit

/// Changes from elsewhere going into an open note in place (spec, "Live editing").
@MainActor
enum LiveEditTests {
    static func content(_ text: String) -> NSAttributedString { NoteDocument.attributedString(Note(version1: Note(text: text))) }

    /// The cursor others see is placed in the saved text, which doesn't have typing not yet sent.
    static func cursorsAreSentInTheSavedText() {
        let k = { (now: String, saved: String, at: Int) in NoteWindowController.keptOffset(now as NSString, saved as NSString, at) }
        expect(k("I'm typing more", "I'm typ", 15) == 7)   // after typing not yet sent: at the end of what was sent
        expect(k("ab typed cd", "ab cd", 10) == 4)         // after it: moved back by it
        expect(k("ab typed cd", "ab cd", 1) == 1)          // before it: unchanged
        expect(k("same", "same", 2) == 2)
    }

    static func aChangeBelowKeepsUndoAndTheCaret() {
        let e = Editor()
        e.view.setContent(content("one\ntwo"))
        e.select(3)
        e.type("!")
        e.view.applyChange(from: content("one!\ntwo and more"))
        expect(e.text == "one!\ntwo and more")
        expect(e.caret == 4)
        expect(e.undo.canUndo)
        e.undo.undo()
        expect(e.text == "one\ntwo and more")
    }

    static func aChangeAboveMovesTheCaretAndUndo() {
        let e = Editor()
        e.view.setContent(content("one\ntwo"))
        e.select(7)
        e.type("!")
        e.view.applyChange(from: content("zero\none\ntwo!"))
        expect(e.text == "zero\none\ntwo!")
        expect(e.caret == 13)
        e.type("?")
        e.undo.undo()
        // Undo takes back only what was typed here.
        expect(e.text == "zero\none\ntwo")
    }

    static func aChangeInsideTheSelectionKeepsItsEnds() {
        let e = Editor()
        e.view.setContent(content("alpha beta gamma"))
        e.select(6, 4)
        e.view.applyChange(from: content("alpha bexta gamma"))
        expect(e.view.selectedRange() == NSRange(location: 6, length: 5))
    }

    static func formattingStaysOnTheTextAround() {
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(Note(version1: Note(text: "bold plain", bold: [Span(0, 4)]))))
        e.view.applyChange(from: NoteDocument.attributedString(Note(version1: Note(text: "bold plain text", bold: [Span(0, 4)]))))
        expect(e.view.boldSpans == [Span(0, 4)])
        expect(e.view.plainText == "bold plain text")
    }

    /// Text being composed is the view's until it's finished, and then typed, as one undoable edit.
    static func composedTextIsTyped() {
        let none = NSRange(location: NSNotFound, length: 0)
        let e = Editor()
        e.type("- ab")
        e.view.setSelectedRange(NSRange(location: 0, length: 1))
        e.view.setMarkedText("´", selectedRange: NSRange(location: 1, length: 0), replacementRange: none)
        expect(e.view.string == "´b" && e.view.core.whole().text == "ab")
        e.event { e.view.insertText("é", replacementRange: none) }
        expect(e.text == "• éb" && !e.view.hasMarkedText())
        expect(e.view.selectedRange() == NSRange(location: 1, length: 0))
        e.undo.undo()
        expect(e.text == "• ab")
        // Left unfinished (a click elsewhere, say), it stays as typed.
        e.view.setSelectedRange(NSRange(location: 2, length: 0))
        e.view.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0), replacementRange: none)
        e.view.setMarkedText("かな", selectedRange: NSRange(location: 2, length: 0), replacementRange: none)
        e.view.unmarkText()
        expect(e.text == "• abかな")
        // At several cursors, it goes in at each.
        e.view.setCursors([.caret(0), .caret(4)], primary: 1)
        e.view.setMarkedText("¨", selectedRange: NSRange(location: 1, length: 0), replacementRange: none)
        e.event { e.view.insertText("ü", replacementRange: none) }
        expect(e.text == "• üabかなü")
    }

    /// What AppKit does to the text itself (a correction, Transpose) is the core's too, and undone like the rest.
    static func theViewsOwnEditsAreUndone() {
        let e = Editor()
        e.type("teh cat")
        e.event { e.view.insertText("the", replacementRange: NSRange(location: 0, length: 3)) }
        expect(e.text == "the cat" && e.view.core.whole().text == "the cat")
        e.view.setSelectedRange(NSRange(location: 1, length: 0))
        e.press(#selector(NSResponder.transpose(_:)))
        expect(e.text == "hte cat" && e.view.core.whole().text == "hte cat")
        e.undo.undo()
        expect(e.text == "the cat")
        e.select(3)
        e.press(#selector(NSResponder.deleteToEndOfParagraph(_:)))
        expect(e.text == "the")
        e.undo.undo()
        e.undo.undo()
        expect(e.text == "teh cat")
    }

    /// A change from elsewhere to an open note of any kind goes in place in its window: what was typed here can still be
    /// undone, and only that.
    static func undoOutlivesChangesInAWindow() throws {
        let app = AppTests()
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        for name in ["text", "checklist", "objects", "table", "styles", "unknown", "window"] {
            let file = FormatConformanceTests.directory.appendingPathComponent("\(name).json")
            var note = try NoteStore.decoder.decode(Note.self, from: Data(contentsOf: file))
            note.trashedAt = nil
            note.archivedAt = nil
            notes.store.save(note)
            expect(notes.open(note.id))
            let controller = try require(notes.controllers[note.id])
            let view = controller.textView
            view.setSelectedRange(NSRange(location: (view.string as NSString).length, length: 0))
            app.type("here", into: view)
            controller.saveNow()
            // Typed elsewhere: into the note's documents, as a change from another device reaches them.
            let other = try notes.store.library.open(id: note.id.uuidString, settings: NoteTextView.blankSettings)
            _ = other.input(input: .type(text: "Elsewhere ", kinds: nil), selection: [TextSpan(location: 0, length: 0)])
            let incoming = try require(NoteStore.decoder.decode(Note.self, from: Data(try require(notes.store.library.note(id: note.id.uuidString)).utf8)))
            controller.receive(incoming)
            if !(view.string.hasPrefix("Elsewhere ") && view.string.contains("here")) { fail("\(currentCheck): \(name) reads \(view.string.debugDescription)") }
            guard view.undoManager!.canUndo else { fail("\(currentCheck): undo is gone in \(name)"); continue }
            view.undoManager!.undo()
            expect(view.string.contains("Elsewhere ") && !view.string.contains("here", after: "Elsewhere "))
        }
    }

    /// Typing as a person does, with the window's own saves and the library's notices coming in between the keys: every
    /// character goes where it was typed, and the caret stays after it.
    static func typingBetweenSavesKeepsEveryCharacter() throws {
        let app = AppTests()
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        // As when signed in to sync (paused or not): the library's notices reach the window.
        notes.store.arrived = { notes.noteDidArrive($0) }
        notes.store.load()
        let note = Note(text: "Start")
        notes.store.save(note)
        expect(notes.open(note.id))
        let controller = try require(notes.controllers[note.id])
        let view = controller.textView
        view.setSelectedRange(NSRange(location: 5, length: 0))
        let typed = " the quick brown fox jumps over the lazy dog"
        // In bursts over a few seconds, so the window's own saves (each with a new `modifiedAt`) come in between, and
        // the keys of a burst are handled before the library's notices of the ones before them, as real typing can be.
        for (i, ch) in typed.enumerated() {
            app.type(String(ch), into: view)
            if i % 4 == 3 { app.wait(0.8) } else { Thread.sleep(forTimeInterval: 0.03) }
        }
        app.wait(1)
        let want = "Start" + typed
        if view.string != want { fail("\(currentCheck): reads \(view.string.debugDescription)") }
        expect(view.selectedRange() == NSRange(location: (want as NSString).length, length: 0))
        expect(notes.store.library.note(id: note.id.uuidString)?.contains(want) == true)
    }

    /// Someone else typing in the note while you type: your caret stays after what you type, on another line or at the
    /// same spot, and both people's text is all there.
    static func typingTogetherKeepsTheCaret() throws {
        for sameSpot in [false, true] {
            let app = AppTests()
            defer { app.cleanUp() }
            let notes = app.makeNotes()
            notes.store.arrived = { notes.noteDidArrive($0) }
            notes.store.load()
            let note = Note(text: "Hello\nWorld")
            notes.store.save(note)
            expect(notes.open(note.id))
            let controller = try require(notes.controllers[note.id])
            let view = controller.textView
            view.setSelectedRange(NSRange(location: 5, length: 0))
            // The other person: an editor of their own on the note's documents, as their changes reach them.
            let other = try notes.store.library.open(id: note.id.uuidString, settings: NoteTextView.blankSettings)
            var theirs = [TextSpan(location: sameSpot ? 5 : 11, length: 0)]
            let mine = "abcdefgh", typedThere = "12345678"
            var jumps: [String] = []
            for (i, (a, b)) in zip(mine, typedThere).enumerated() {
                let caught = try other.catchUp(selection: theirs, table: nil, cells: [])
                if !caught.selection.isEmpty { theirs = caught.selection }
                let typed = other.input(input: .type(text: String(b), kinds: nil), selection: theirs)
                if !typed.selection.isEmpty { theirs = typed.selection }
                // The library's notice of their key is read, and reaches the window after ours: a key behind it.
                let incoming = notes.store.library.note(id: note.id.uuidString).flatMap { try? NoteStore.decoder.decode(Note.self, from: Data($0.utf8)) }
                app.type(String(a), into: view)
                if let incoming { controller.receive(incoming) }
                app.wait(0.05)
                let ns = view.string as NSString
                let mineSoFar = String(mine.prefix(i + 1))
                let at = ns.range(of: mineSoFar)
                if at.location == NSNotFound || view.selectedRange() != NSRange(location: NSMaxRange(at), length: 0) {
                    jumps.append("\(i): \(view.string.debugDescription) caret \(view.selectedRange().location)")
                }
            }
            app.wait(0.5)
            expect(jumps.isEmpty, "\(sameSpot ? "same spot" : "other line"): \(jumps)")
            // Others are told where the caret is in the note's documents, which have every key already, saved or not.
            app.type("!", into: view)
            expect(controller.presenceRanges == [view.selectedRange()], "\(controller.presenceRanges) for \(view.selectedRange())")
            expect(view.string.contains(mine) && view.string.contains(typedThere), view.string.debugDescription)
        }
    }

    /// Making a table while someone else types: the list of widgets offers it, choosing it makes it and goes into its
    /// first cell, and typing there stays there.
    static func makingATableWhileSomeoneTypes() throws {
        for ending in ["choose", "space"] {
            let app = AppTests()
            defer { app.cleanUp() }
            let notes = app.makeNotes()
            notes.store.arrived = { notes.noteDidArrive($0) }
            notes.store.load()
            let note = Note(text: "Hello\nWorld")
            notes.store.save(note)
            expect(notes.open(note.id))
            let controller = try require(notes.controllers[note.id])
            let view = controller.textView
            view.setSelectedRange(NSRange(location: 5, length: 0))
            let other = try notes.store.library.open(id: note.id.uuidString, settings: NoteTextView.blankSettings)
            var theirs = [TextSpan(location: 11, length: 0)]
            var n = 0
            // They type a key, and the library's notice of it is read; it reaches the window after what's done here next.
            func theyType(then here: () -> Void) {
                n += 1
                if let caught = try? other.catchUp(selection: theirs, table: nil, cells: []), !caught.selection.isEmpty { theirs = caught.selection }
                let typed = other.input(input: .type(text: String(n % 10), kinds: nil), selection: theirs)
                if !typed.selection.isEmpty { theirs = typed.selection }
                let incoming = notes.store.library.note(id: note.id.uuidString).flatMap { try? NoteStore.decoder.decode(Note.self, from: Data($0.utf8)) }
                here()
                if let incoming { controller.receive(incoming) }
                app.wait(0.05)
            }
            for ch in "\n:table" {
                theyType { if ch == "\n" { view.doCommand(by: #selector(NSResponder.insertNewline(_:))) } else { app.type(String(ch), into: view) } }
            }
            theyType {
                if ending == "choose" {
                    expect(view.widgetCompletion?.selectedMacro == .table, "\(ending): \(String(describing: view.widgetCompletion?.matches))")
                    view.doCommand(by: #selector(NSResponder.insertNewline(_:)))
                } else {
                    app.type(" ", into: view)
                }
            }
            let table = try require(view.tableAttachments.first.flatMap { view.tableView(for: $0.attachment.block) })
            expect(table.active == TableView.Cell(row: 0, column: 0), "\(ending): \(String(describing: table.active))")
            for ch in "abc" {
                guard table.active != nil else { fail("\(currentCheck): \(ending): left the cell"); break }
                theyType { table.editor.insertText(String(ch), replacementRange: NSRange(location: NSNotFound, length: 0)) }
            }
            theyType {}
            expect(view.tableAttachments.first?.attachment.block.content.cells == [["abc"]],
                   "\(ending): \(String(describing: view.tableAttachments.first?.attachment.block.content.cells)) in \(view.string.debugDescription)")
            expect(table.active == TableView.Cell(row: 0, column: 0), "\(ending): \(String(describing: table.active))")
        }
    }

    /// An image someone else added comes before its file does: it shows once sync writes the file, in the text and in a
    /// table's cell.
    static func imagesShowWhenTheirFileArrives() throws {
        let data = ImageTests.png(width: 40, height: 30)
        let file = "\(UUID().uuidString).png"
        var table = TableContent(cells: [["a", "b"]])
        table.images = [[TableImage(file: file), nil]]
        let note = Note(text: "x\u{FFFC}\n\u{FFFC}", images: [NoteImage(location: 1, file: file)], tables: [NoteTable(location: 3, content: table)])
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(note))
        let image = try require(e.view.ownedStorage.attachments(ImageAttachment.self).first?.attachment)
        expect(image.block.size == nil)
        try FileManager.default.createDirectory(at: ImageStore.shared.directory, withIntermediateDirectories: true)
        try data.write(to: ImageStore.shared.url(for: file))
        NotificationCenter.default.post(name: .noteImageDidArrive, object: file)
        expect(image.block.size == NSSize(width: 40, height: 30))
        let tableBlock = try require(e.view.tableAttachments.first?.attachment.block)
        expect(tableBlock.content.images[0][0]?.block.size == NSSize(width: 40, height: 30))
    }

    static func othersCursorsDraw() {
        let e = Editor()
        e.view.setContent(content("one\ntwo"))
        e.view.remoteCursorsView.cursors = [.init(id: "d", color: .red, label: "Alex", ranges: [NSRange(location: 1, length: 4), NSRange(location: 99, length: 0)], movedAt: Date())]
        let image = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 320, pixelsHigh: 400, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
                                     isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        e.view.remoteCursorsView.cacheDisplay(in: e.view.remoteCursorsView.bounds, to: image)
        var red = false
        for x in 0..<320 { for y in 0..<400 {
            if let c = image.colorAt(x: x, y: y), c.alphaComponent > 0.5, c.redComponent > 0.8, c.greenComponent < 0.3 { red = true }
        } }
        expect(red)
    }

    /// Someone's caret on an indented line (a list's or a checklist's) is drawn at its character, not an indent further on.
    static func othersCaretsSitOnTheirCharacter() {
        let e = Editor()
        e.view.setContent(content("one\ntwo three"))
        let indent = NSMutableParagraphStyle()
        indent.firstLineHeadIndent = 60
        indent.headIndent = 60
        e.view.textStorage!.addAttribute(.paragraphStyle, value: indent, range: NSRange(location: 4, length: 9))
        let (layout, container) = (e.view.layoutManager!, e.view.textContainer!)
        layout.ensureLayout(for: container)
        for index in [4, 8] {
            let glyph = layout.glyphIndexForCharacter(at: index)
            let want = layout.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).minX
            let caret = e.view.remoteCursorsView.caretRect(at: index, layout, container, e.view.textStorage!.length)
            expect(abs(caret.midX - want) < 2, "caret at \(index): \(caret.midX), its character at \(want)")
        }
    }

    /// A change from elsewhere going into an open window isn't stamped as edited here or saved again: that sent the other
    /// device a change back for each of its own.
    static func aChangeFromElsewhereIsNotStampedHere() throws {
        let app = AppTests()
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.arrived = { notes.noteDidArrive($0) }
        notes.store.load()
        var note = Note(text: "Start")
        note.modifiedAt = Date(timeIntervalSince1970: 1_000_000)
        notes.store.save(note)
        expect(notes.open(note.id))
        let controller = try require(notes.controllers[note.id])
        let other = try notes.store.library.open(id: note.id.uuidString, settings: NoteTextView.blankSettings)
        _ = other.input(input: .type(text: "Elsewhere ", kinds: nil), selection: [TextSpan(location: 0, length: 0)])
        let incoming = try require(NoteStore.decoder.decode(Note.self, from: Data(try require(notes.store.library.note(id: note.id.uuidString)).utf8)))
        controller.receive(incoming)
        app.wait(1.5)
        expect(controller.textView.string.hasPrefix("Elsewhere "), controller.textView.string.debugDescription)
        let saved = try require(NoteStore.decoder.decode(Note.self, from: Data(try require(notes.store.library.note(id: note.id.uuidString)).utf8)))
        expect(saved.modifiedAt == incoming.modifiedAt && controller.note.modifiedAt == incoming.modifiedAt,
               "modified \(saved.modifiedAt), window \(controller.note.modifiedAt), sent \(incoming.modifiedAt)")
    }

    /// Opening a note whose checklists are in order (Done sections, smart checklists on) writes nothing into its documents:
    /// opened with blank settings, its Done sections were taken apart and put back, and two devices opening it at once
    /// doubled every line that moved.
    static func openingANoteWritesNothing() throws {
        let app = AppTests()
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let file = FormatConformanceTests.directory.appendingPathComponent("checklist.json")
        var note = try NoteStore.decoder.decode(Note.self, from: Data(contentsOf: file))
        note.trashedAt = nil
        note.archivedAt = nil
        // The note leaves it to the setting, which is on.
        note.smartChecklists = nil
        let was = Settings.shared.smartChecklists
        Settings.shared.smartChecklists = true
        defer { Settings.shared.smartChecklists = was }
        notes.store.save(note)
        let shared = notes.store.fileURL(for: note.id).appendingPathComponent("shared")
        let chunks = { (FileManager.default.enumerator(atPath: shared.path)?.allObjects.count) ?? 0 }
        let before = (chunks(), notes.store.library.note(id: note.id.uuidString))
        expect(notes.open(note.id))
        app.wait(1)
        expect(chunks() == before.0, "\(chunks() - before.0) chunks written on opening")
        let after = notes.store.library.note(id: note.id.uuidString)
        if after != before.1, let a = try? JSONSerialization.jsonObject(with: Data((before.1 ?? "").utf8)) as? [String: Any],
           let b = try? JSONSerialization.jsonObject(with: Data((after ?? "").utf8)) as? [String: Any] {
            let keys = Set(a.keys).union(b.keys).filter { !((a[$0] as AnyObject?)?.isEqual(b[$0]) ?? (b[$0] == nil)) }
            fail("\(currentCheck): opening changed \(keys.sorted()): \(keys.sorted().map { "\($0): \(String(describing: a[$0]).prefix(200)) -> \(String(describing: b[$0]).prefix(200))" })")
        }
    }
}

@MainActor
let liveEditChecks: [(String, () throws -> Void)] = [
    ("LiveEditTests.typingBetweenSavesKeepsEveryCharacter", { try LiveEditTests.typingBetweenSavesKeepsEveryCharacter() }),
    ("LiveEditTests.cursorsAreSentInTheSavedText", { LiveEditTests.cursorsAreSentInTheSavedText() }),
    ("LiveEditTests.aChangeBelowKeepsUndoAndTheCaret", { LiveEditTests.aChangeBelowKeepsUndoAndTheCaret() }),
    ("LiveEditTests.aChangeAboveMovesTheCaretAndUndo", { LiveEditTests.aChangeAboveMovesTheCaretAndUndo() }),
    ("LiveEditTests.aChangeInsideTheSelectionKeepsItsEnds", { LiveEditTests.aChangeInsideTheSelectionKeepsItsEnds() }),
    ("LiveEditTests.formattingStaysOnTheTextAround", { LiveEditTests.formattingStaysOnTheTextAround() }),
    ("LiveEditTests.composedTextIsTyped", { LiveEditTests.composedTextIsTyped() }),
    ("LiveEditTests.theViewsOwnEditsAreUndone", { LiveEditTests.theViewsOwnEditsAreUndone() }),
    ("LiveEditTests.undoOutlivesChangesInAWindow", { try LiveEditTests.undoOutlivesChangesInAWindow() }),
    ("LiveEditTests.typingTogetherKeepsTheCaret", { try LiveEditTests.typingTogetherKeepsTheCaret() }),
    ("LiveEditTests.makingATableWhileSomeoneTypes", { try LiveEditTests.makingATableWhileSomeoneTypes() }),
    ("LiveEditTests.imagesShowWhenTheirFileArrives", { try LiveEditTests.imagesShowWhenTheirFileArrives() }),
    ("LiveEditTests.othersCursorsDraw", { LiveEditTests.othersCursorsDraw() }),
    ("LiveEditTests.othersCaretsSitOnTheirCharacter", { LiveEditTests.othersCaretsSitOnTheirCharacter() }),
    ("LiveEditTests.aChangeFromElsewhereIsNotStampedHere", { try LiveEditTests.aChangeFromElsewhereIsNotStampedHere() }),
    ("LiveEditTests.openingANoteWritesNothing", { try LiveEditTests.openingANoteWritesNothing() }),
]

private extension String {
    func contains(_ part: String, after start: String) -> Bool { range(of: start).map { self[$0.upperBound...].contains(part) } ?? false }
}
