import AppKit
@testable import SticklerCore
@testable import SticklerKit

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
    ("LiveEditTests.cursorsAreSentInTheSavedText", { LiveEditTests.cursorsAreSentInTheSavedText() }),
    ("LiveEditTests.aChangeBelowKeepsUndoAndTheCaret", { LiveEditTests.aChangeBelowKeepsUndoAndTheCaret() }),
    ("LiveEditTests.aChangeAboveMovesTheCaretAndClearsUndo", { LiveEditTests.aChangeAboveMovesTheCaretAndClearsUndo() }),
    ("LiveEditTests.aChangeInsideTheSelectionKeepsItsEnds", { LiveEditTests.aChangeInsideTheSelectionKeepsItsEnds() }),
    ("LiveEditTests.formattingStaysOnTheTextAround", { LiveEditTests.formattingStaysOnTheTextAround() }),
    ("LiveEditTests.othersCursorsDraw", { LiveEditTests.othersCursorsDraw() }),
]
