import AppKit
@testable import GobyCore
@testable import GobyKit

/// Text edits (`NoteTextView+TextEdits`): typing inside a line's text restyles only that line and
/// keeps what follows from the starts of lines, moving it along, rather than working it all out again.
@MainActor
struct TextEditTests {
    func typingInALineIsATextEditAndReturnIsNot() {
        let e = Editor()
        e.view.setContent(NSAttributedString(string: "intro\n[ ] a"))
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

    /// The headings worked out before typing above them move along with it.
    func whatsBelowATextEditMovesAlong() {
        let e = Editor()
        e.view.setContent(NSAttributedString(string: "intro\n# Heading\n[ ] milk"))
        _ = e.view.headings
        e.select(5)
        e.type("duction")
        expect(e.view.lastEditWasText)
        expect(e.view.headings == HeadingLinks.headings(in: e.view.textStorage!))
    }
}

@MainActor let textEditChecks: [(String, () throws -> Void)] = [
    ("TextEditTests.typingInALineIsATextEditAndReturnIsNot", { TextEditTests().typingInALineIsATextEditAndReturnIsNot() }),
    ("TextEditTests.changingALinesShapeIsStructural", { TextEditTests().changingALinesShapeIsStructural() }),
    ("TextEditTests.whatsBelowATextEditMovesAlong", { TextEditTests().whatsBelowATextEditMovesAlong() }),
]
