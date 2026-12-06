import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Changes from elsewhere going into an open note in place (spec, "Live editing").
@MainActor
enum LiveEditTests {
    static func content(_ text: String) -> NSAttributedString { NoteDocument.attributedString(Note(version1: Note(text: text))) }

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

    static func aChangeAboveMovesTheCaretAndClearsUndo() {
        let e = Editor()
        e.view.setContent(content("one\ntwo"))
        e.select(7)
        e.type("!")
        e.view.applyChange(from: content("zero\none\ntwo!"))
        expect(e.text == "zero\none\ntwo!")
        expect(e.caret == 13)
        expect(!e.undo.canUndo)
        // Typing after it is undoable again, on its own.
        e.type("?")
        e.undo.undo()
        expect(e.text == "zero\none\ntwo!")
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

    /// Presence offsets are in the saved text, where a tag is `#name`; on screen it's one character.
    static func presenceOffsetsGoThroughTags() {
        let e = Editor()
        e.view.setContent(content("see #groceries now"))
        let shown = e.view.textStorage!
        expect(e.text.count < "see #groceries now".count)  // the tag became a chip
        let after = NoteDocument.expandedLocation(5, in: shown)
        expect(after == 14)
        expect(NoteDocument.shownLocation(14, in: shown) == 5)
        expect(NoteDocument.shownLocation(8, in: shown) == 4)  // inside the tag: at the tag
        expect(NoteDocument.shownLocation(2, in: shown) == 2)
        for at in 0...shown.length { expect(NoteDocument.shownLocation(NoteDocument.expandedLocation(at, in: shown), in: shown) == at) }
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
}

@MainActor
let liveEditChecks: [(String, () throws -> Void)] = [
    ("LiveEditTests.aChangeBelowKeepsUndoAndTheCaret", { LiveEditTests.aChangeBelowKeepsUndoAndTheCaret() }),
    ("LiveEditTests.aChangeAboveMovesTheCaretAndClearsUndo", { LiveEditTests.aChangeAboveMovesTheCaretAndClearsUndo() }),
    ("LiveEditTests.aChangeInsideTheSelectionKeepsItsEnds", { LiveEditTests.aChangeInsideTheSelectionKeepsItsEnds() }),
    ("LiveEditTests.formattingStaysOnTheTextAround", { LiveEditTests.formattingStaysOnTheTextAround() }),
    ("LiveEditTests.presenceOffsetsGoThroughTags", { LiveEditTests.presenceOffsetsGoThroughTags() }),
    ("LiveEditTests.othersCursorsDraw", { LiveEditTests.othersCursorsDraw() }),
]
