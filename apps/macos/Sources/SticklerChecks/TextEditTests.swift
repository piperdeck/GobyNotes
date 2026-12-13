import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Text edits (`NoteTextView+TextEdits`): typing inside a line's text restyles only that line and
/// keeps what follows from the starts of lines, moving it along, rather than working it all out again.
@MainActor
struct TextEditTests {
    func typingInALineIsATextEditAndReturnIsNot() {
        let e = Editor.smart(["intro", "[ ] a"])
        e.select(5)
        e.type("x")
        expect(e.view.lastEditWasText)
        e.returnKey()
        expect(!e.view.lastEditWasText)
    }

    /// Text that changes the start of its line (making a quote of it, or emptying it) is
    /// worked out as any other edit.
    func changingALinesShapeIsStructural() {
        let e = Editor()
        e.view.setContent(NSAttributedString(string: ">a\nb"))
        e.select(1, 1)
        e.type(" ")
        expect(e.text == "> \nb")
        expect(!e.view.lastEditWasText)
        expect(LineParser.parse(MarkedText(e.text), paragraphContaining: 0).marker == .quote)
        e.select(4)
        e.backspace()
        expect(!e.view.lastEditWasText)
    }

    /// The Done sections and headings worked out before typing above them move along with it.
    func whatsBelowATextEditMovesAlong() {
        let e = Editor.smart(["intro", "# Heading", "[ ] milk", "[ ] eggs"])
        e.check(line: 3)
        expect(e.checklist == ["intro", "# Heading", "[ ] milk", "Done", "[x] eggs", ""])
        _ = e.view.headings
        _ = e.view.doneSections
        e.select(5)
        e.type("duction")
        expect(e.view.lastEditWasText)
        let fresh = SmartChecklists.doneSections(in: e.view.textStorage!)
        expect(e.view.doneSections.map(\.header) == fresh.map(\.header))
        expect(e.view.doneSections.map(\.range) == fresh.map(\.range))
        expect(e.view.headings == HeadingLinks.headings(in: e.view.textStorage!))
        // And a Done section still can't be typed in.
        let before = e.text
        e.view.insertText("z", replacementRange: NSRange(location: NSMaxRange(fresh[0].range) - 1, length: 0))
        expect(e.text == before)
    }
}

@MainActor let textEditChecks: [(String, () throws -> Void)] = [
    ("TextEditTests.typingInALineIsATextEditAndReturnIsNot", { TextEditTests().typingInALineIsATextEditAndReturnIsNot() }),
    ("TextEditTests.changingALinesShapeIsStructural", { TextEditTests().changingALinesShapeIsStructural() }),
    ("TextEditTests.whatsBelowATextEditMovesAlong", { TextEditTests().whatsBelowATextEditMovesAlong() }),
]
