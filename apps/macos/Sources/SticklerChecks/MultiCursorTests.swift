import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Several cursors, added with ⌘-click, typed at together.
@MainActor
struct MultiCursorTests {
    /// Puts carets (or selections) at each of `ranges`, the last one primary, as ⌘-clicks would.
    private func place(_ e: Editor, _ ranges: [NSRange]) {
        e.select(ranges[0].location, ranges[0].length)
        for range in ranges.dropFirst() {
            e.view.addCursor(TextCursor(e.view.v2(range)), to: e.view.cursorsWithPrimary())
        }
    }

    private func carets(_ e: Editor) -> [NSRange] {
        e.view.cursorsWithPrimary().cursors.map(\.range).map { NSRange(location: e.v1($0.location), length: e.v1(NSMaxRange($0)) - e.v1($0.location)) }
    }

    private func pasteboard(_ string: String) -> NSPasteboard {
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        pb.declareTypes([.string], owner: nil)
        pb.setString(string, forType: .string)
        return pb
    }

    private func caret(_ location: Int) -> NSRange { NSRange(location: location, length: 0) }

    func typingGoesInAtEveryCursor() {
        let e = Editor()
        e.load("one\ntwo\nthree")
        place(e, [caret(3), caret(7), caret(13)])
        expect(e.view.hasExtraCursors)
        e.type("!?")
        expect(e.text == "one!?\ntwo!?\nthree!?")
        expect(carets(e) == [caret(5), caret(11), caret(19)])
        // The primary cursor is the one added last.
        expect(e.view.selectedRange() == caret(19))
        // One undo takes back the whole run of typing, and puts the cursors back.
        e.undo.undo()
        expect(e.text == "one\ntwo\nthree")
        expect(carets(e) == [caret(3), caret(7), caret(13)])
        e.undo.redo()
        expect(e.text == "one!?\ntwo!?\nthree!?")
    }

    func typingReplacesSelections() {
        let e = Editor()
        e.load("cat dog cat")
        place(e, [NSRange(location: 0, length: 3), NSRange(location: 8, length: 3)])
        e.type("cow")
        expect(e.text == "cow dog cow")
        expect(carets(e) == [caret(3), caret(11)])
    }

    func deletingAtEveryCursor() {
        let e = Editor()
        e.load("abc\ndef")
        place(e, [caret(2), caret(6)])
        e.backspace()
        expect(e.text == "ac\ndf")
        expect(carets(e) == [caret(1), caret(4)])
        e.backspace()
        expect(e.text == "c\nf")
        e.press(#selector(NSResponder.deleteForward(_:)))
        expect(e.text == "\n")
        // Deleting is undone as one step too.
        e.undo.undo()
        expect(e.text == "abc\ndef")
        expect(carets(e) == [caret(2), caret(6)])
    }

    func overlappingDeletionsHappenOnce() {
        let e = Editor()
        e.load("ab")
        place(e, [caret(1), caret(2)])
        e.press(#selector(NSResponder.deleteWordBackward(_:)))
        expect(e.text == "")
        expect(carets(e) == [caret(0)])
        expect(!e.view.hasExtraCursors)
    }

    func backspaceTakesOffMarkers() {
        let e = Editor()
        e.load("• a\n• b")
        place(e, [caret(2), caret(6)])
        e.backspace()
        expect(e.text == "a\nb")
    }

    func arrowsMoveEveryCursor() {
        let e = Editor()
        e.load("one\ntwo")
        place(e, [caret(1), caret(5)])
        e.press(#selector(NSResponder.moveRight(_:)))
        expect(carets(e) == [caret(2), caret(6)])
        e.press(#selector(NSResponder.moveToEndOfParagraph(_:)))
        expect(carets(e) == [caret(3), caret(7)])
        // Shift and an arrow extend each cursor's selection.
        e.press(#selector(NSResponder.moveLeftAndModifySelection(_:)))
        e.press(#selector(NSResponder.moveLeftAndModifySelection(_:)))
        expect(carets(e) == [NSRange(location: 1, length: 2), NSRange(location: 5, length: 2)])
        e.press(#selector(NSResponder.moveRightAndModifySelection(_:)))
        expect(carets(e) == [NSRange(location: 2, length: 1), NSRange(location: 6, length: 1)])
        // Cursors that meet become one.
        e.press(#selector(NSResponder.moveToBeginningOfDocument(_:)))
        expect(carets(e) == [caret(0)])
        expect(!e.view.hasExtraCursors)
    }

    func returnAndTabAtEveryCursor() {
        let e = Editor()
        e.load("• a\n• b")
        place(e, [caret(3), caret(7)])
        e.returnKey()
        expect(e.text == "• a\n• \n• b\n• ")
        e.tab()
        expect(e.text == "• a\n\t• \n• b\n\t• ")
        expect(carets(e) == [caret(7), caret(15)])
    }

    func copyJoinsSelectionsWithNewlines() {
        let e = Editor()
        e.load("alpha beta gamma")
        place(e, [NSRange(location: 0, length: 5), caret(7), NSRange(location: 11, length: 5)])
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        expect(e.view.copyAtCursors(to: pb))
        expect(pb.string(forType: .string) == "alpha\ngamma")
        // Cut takes them all out, as one step.
        e.event { e.view.cutAtCursors(to: pb) }
        expect(e.text == " beta ")
        e.undo.undo()
        expect(e.text == "alpha beta gamma")
    }

    func pasteSharesLinesOut() {
        let e = Editor()
        e.load("a\nb\nc")
        place(e, [caret(1), caret(3), caret(5)])
        let pb = pasteboard("1\n2")
        defer { pb.releaseGlobally() }
        e.event { _ = e.view.pasteAtCursors(from: pb) }
        // More cursors than lines: the extra cursor gets nothing.
        expect(e.text == "a1\nb2\nc")
        expect(carets(e) == [caret(2), caret(5), caret(7)])
        e.undo.undo()
        expect(e.text == "a\nb\nc")
    }

    func pasteGivesLeftoverLinesToLastCursor() {
        let e = Editor()
        e.load("a\nb")
        place(e, [caret(1), caret(3)])
        let pb = pasteboard("1\n2\n3\n4\n")
        defer { pb.releaseGlobally() }
        e.event { _ = e.view.pasteAtCursors(from: pb) }
        expect(e.text == "a1\nb2\n3\n4")
    }

    func pasteOfOneLineGoesEverywhere() {
        let e = Editor()
        e.load("a\nb")
        place(e, [caret(1), caret(3)])
        let pb = pasteboard("xy")
        defer { pb.releaseGlobally() }
        e.event { _ = e.view.pasteAtCursors(from: pb) }
        expect(e.text == "axy\nbxy")
        expect(carets(e) == [caret(3), caret(7)])
    }

    func escapeAndClickLeaveOneCursor() {
        let e = Editor()
        e.load("one two")
        place(e, [caret(1), caret(5)])
        e.press(#selector(NSResponder.cancelOperation(_:)))
        expect(!e.view.hasExtraCursors)
        expect(e.view.selectedRange() == caret(5))
        place(e, [caret(1), caret(5)])
        e.select(3)  // as a click would
        expect(!e.view.hasExtraCursors)
        e.type("x")
        expect(e.text == "onex two")
    }

    func commandClickOnCaretRemovesIt() {
        let e = Editor()
        e.load("one two three")
        place(e, [caret(1), caret(5), caret(9)])
        e.view.toggleOffCursor(at: 5, in: e.view.cursorsWithPrimary())
        expect(carets(e) == [caret(1), caret(9)])
        // Adding a caret where one already is changes nothing.
        e.view.addCursor(.caret(1), to: e.view.cursorsWithPrimary())
        expect(carets(e) == [caret(1), caret(9)])
    }

    func commandClickInSelectionPlacesCaret() {
        let e = Editor()
        e.load("one two three")
        place(e, [NSRange(location: 0, length: 3), NSRange(location: 8, length: 5)])
        // A ⌘-click inside a selection puts a caret there in its place.
        e.view.addCursor(.caret(10), to: NoteTextView.removingSelection(at: 10, from: e.view.cursorsWithPrimary()))
        expect(carets(e) == [NSRange(location: 0, length: 3), caret(10)])
        e.view.addCursor(.caret(1), to: NoteTextView.removingSelection(at: 1, from: e.view.cursorsWithPrimary()))
        expect(carets(e) == [caret(1), caret(10)])
        // With a single selection, too.
        e.select(4, 3)
        e.view.addCursor(.caret(5), to: NoteTextView.removingSelection(at: 5, from: e.view.cursorsWithPrimary()))
        expect(carets(e) == [caret(5)])
    }

    func extraCursorsFollowOtherEdits() {
        let e = Editor()
        e.load("abc def")
        place(e, [caret(5), caret(1)])
        // A change elsewhere (here, at the primary cursor by the text view itself) moves them along.
        e.event { e.view.textStorage!.replaceCharacters(in: NSRange(location: 0, length: 0), with: "xx") }
        expect(e.view.extraCursors == [.caret(7)])
    }

    func extraCaretsAreDrawn() {
        let e = Editor()
        e.load("one\ntwo")
        place(e, [NSRange(location: 0, length: 2), caret(5), caret(3)])
        // The primary caret is the text view's own; the extra one is drawn on the second line,
        // and the extra selection is highlighted.
        expect(e.view.extraCaretsView.rects.count == 1)
        let rect = e.view.extraCaretsView.rects.first ?? .zero
        expect(rect.height > 0 && rect.minY > e.view.extraCaretRect(at: 1).minY)
        // It's where, and as tall as, the text view's own caret would be: centred on a whole
        // point so it's as crisp, and in the text's color rather than the caret's.
        var count = 0
        let lm0 = e.view.layoutManager!
        let own = lm0.rectArray(forCharacterRange: caret(5), withinSelectedCharacterRange: caret(5),
                                in: e.view.textContainer!, rectCount: &count)![0]
        expect(rect.height == own.height && rect.minY == own.minY + e.view.textContainerOrigin.y)
        expect((rect.midX).rounded() == rect.midX)
        expect(e.view.extraCaretsView.color == Theme.text)
        let lm = e.view.layoutManager!
        expect(lm.temporaryAttribute(.backgroundColor, atCharacterIndex: 1, effectiveRange: nil) != nil)
        expect(lm.temporaryAttribute(.backgroundColor, atCharacterIndex: 2, effectiveRange: nil) == nil)
        e.press(#selector(NSResponder.cancelOperation(_:)))
        expect(e.view.extraCaretsView.rects.isEmpty)
        expect(lm.temporaryAttribute(.backgroundColor, atCharacterIndex: 1, effectiveRange: nil) == nil)
    }
}

@MainActor
let multiCursorChecks: [(String, () throws -> Void)] = [
    ("MultiCursorTests.typingGoesInAtEveryCursor", { MultiCursorTests().typingGoesInAtEveryCursor() }),
    ("MultiCursorTests.typingReplacesSelections", { MultiCursorTests().typingReplacesSelections() }),
    ("MultiCursorTests.deletingAtEveryCursor", { MultiCursorTests().deletingAtEveryCursor() }),
    ("MultiCursorTests.overlappingDeletionsHappenOnce", { MultiCursorTests().overlappingDeletionsHappenOnce() }),
    ("MultiCursorTests.backspaceTakesOffMarkers", { MultiCursorTests().backspaceTakesOffMarkers() }),
    ("MultiCursorTests.arrowsMoveEveryCursor", { MultiCursorTests().arrowsMoveEveryCursor() }),
    ("MultiCursorTests.returnAndTabAtEveryCursor", { MultiCursorTests().returnAndTabAtEveryCursor() }),
    ("MultiCursorTests.copyJoinsSelectionsWithNewlines", { MultiCursorTests().copyJoinsSelectionsWithNewlines() }),
    ("MultiCursorTests.pasteSharesLinesOut", { MultiCursorTests().pasteSharesLinesOut() }),
    ("MultiCursorTests.pasteGivesLeftoverLinesToLastCursor", { MultiCursorTests().pasteGivesLeftoverLinesToLastCursor() }),
    ("MultiCursorTests.pasteOfOneLineGoesEverywhere", { MultiCursorTests().pasteOfOneLineGoesEverywhere() }),
    ("MultiCursorTests.escapeAndClickLeaveOneCursor", { MultiCursorTests().escapeAndClickLeaveOneCursor() }),
    ("MultiCursorTests.commandClickOnCaretRemovesIt", { MultiCursorTests().commandClickOnCaretRemovesIt() }),
    ("MultiCursorTests.commandClickInSelectionPlacesCaret", { MultiCursorTests().commandClickInSelectionPlacesCaret() }),
    ("MultiCursorTests.extraCursorsFollowOtherEdits", { MultiCursorTests().extraCursorsFollowOtherEdits() }),
    ("MultiCursorTests.extraCaretsAreDrawn", { MultiCursorTests().extraCaretsAreDrawn() }),
]
