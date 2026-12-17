import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Return above nested lines, Tab leaving over-indented lines alone, pasting at the line's
/// level, plain lines nested under items drawn from the item's text, and the Tab key setting.
@MainActor
struct IndentationTests {
    private func x(_ e: Editor, of text: String) -> CGFloat {
        let layout = e.view.layoutManager!
        layout.ensureLayout(for: e.view.textContainer!)
        let g = layout.glyphIndexForCharacter(at: e.v2((e.text as NSString).range(of: text).location))
        return layout.lineFragmentRect(forGlyphAt: g, effectiveRange: nil).minX + layout.location(forGlyphAt: g).x
    }

    /// ⇧⏎ breaks the line within its paragraph: the same bullet, checklist item, heading.
    func shiftReturnBreaksWithinTheParagraph() {
        let e = Editor()
        e.load("• A\nB")
        e.select(3)
        e.press(#selector(NSResponder.insertLineBreak(_:)))
        e.type("more")
        expect(e.text == "• A\u{2028}more\nB")
        expect(e.view.plainText == "• A\u{2028}more\nB")
        // Saved and loaded again, it's still one item.
        let f = Editor()
        f.load(e.view.plainText)
        expect(f.text == e.text)
    }

    /// The title bar's text style picker: it shows the caret line's style, and goes from one to another by way of body text.
    func textStylePicker() {
        let e = Editor()
        e.load("# Title\nplain")
        e.select(2)
        expect(e.view.currentTextStyle == .h1)
        e.event { e.view.applyTextStyle(.bullet) }
        expect(e.text == "• Title\nplain")
        expect(e.view.currentTextStyle == .bullet)
        e.event { e.view.applyTextStyle(.h2) }
        expect(e.text == "## Title\nplain")
        e.event { e.view.applyTextStyle(.body) }
        expect(e.text == "Title\nplain")
        e.select(0, 11)
        e.event { e.view.applyTextStyle(.codeBlock) }
        expect(e.text == "```\nTitle\nplain\n```")
        e.select(5)
        expect(e.view.currentTextStyle == .codeBlock)
        e.event { e.view.applyTextStyle(.checklist) }
        expect(e.text.hasPrefix("[ ] Title\nplain"))
    }

    /// A line has one text style: list commands replace a heading's marks and leave code blocks alone, and lines
    /// made into a code block by the Code command lose their markers.
    func oneTextStylePerLine() {
        let e = Editor()
        e.load("# Title\n```\ncode\n```")
        e.select(2)
        e.event { e.view.toggleBulletList(nil) }
        expect(e.text == "• Title\n```\ncode\n```")
        e.select(15)
        e.event { e.view.toggleChecklist(nil) }
        expect(e.text == "• Title\n```\ncode\n```")
        let f = Editor()
        f.load("plain\n• one\n## two")
        f.select(0, (f.text as NSString).length)
        f.event { f.view.toggleCode(nil) }
        expect(f.text == "```\nplain\none\ntwo\n```")
    }

    /// ⇧⌘V pastes the clipboard's text as it is: no formatting from the caret, no chips or stamps made.
    func pasteAsIs() {
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        pb.clearContents()
        pb.setString("see https://example.com ==now== #tag", forType: .string)
        let e = Editor()
        e.load("x")
        e.select(1)
        e.press(#selector(NoteTextView.toggleBold(_:)))
        e.event { e.view.pasteAsIs(from: pb) }
        expect(e.view.plainText == "xsee https://example.com ==now== #tag")
        expect(e.view.boldSpans.isEmpty && e.view.highlightSpans.isEmpty && e.view.links.isEmpty)
    }

    /// ⇧⌘C copies plain text: no Markdown marks for bold or highlights, tags as their text.
    func plainCopy() {
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        let e = Editor()
        e.load("• one\ntwo")
        e.select(2, 3)
        e.press(#selector(NoteTextView.toggleBold(_:)))
        e.select(0, (e.text as NSString).length)
        e.view.plainCopy(to: pb)
        // Without markers: they're not part of the text.
        expect(pb.string(forType: .string) == "one\ntwo")
        expect(pb.data(forType: .rtf) == nil && pb.data(forType: NoteDocument.noteFragmentType) == nil)
        // Nor checkboxes, quote marks or a numbered item's label.
        let f = Editor()
        f.load("[ ] a\n\t[x] b\n> c\n")
        f.type("1. d")
        f.select(0, (f.text as NSString).length)
        f.view.plainCopy(to: pb)
        expect(pb.string(forType: .string) == "a\n\tb\nc\nd")
    }

    /// ⏎ on an empty list item outdents it or ends the list; after a heading it starts body text; in a quote
    /// an empty line under text carries the quote on, and a second empty one ends it.
    func returnOnEmptyLines() {
        for (text, caret, after) in [("• a\n• ", 6, "• a\n"), ("• a\n\t• ", 7, "• a\n• "), ("[ ] a\n[ ] ", 10, "[ ] a\n"),
                                     ("# Title", 7, "# Title\n"), ("> a", 3, "> a\n> "), ("> a\n> ", 6, "> a\n> \n> "),
                                     ("> a\n> \n> ", 9, "> a\n\n"), ("> ", 2, "")] {
            let e = Editor()
            e.load(text)
            e.select(caret)
            e.returnKey()
            expect(e.text == after)
        }
        let h = Editor()
        h.load("# Title")
        h.select(7)
        h.returnKey()
        h.type("x")
        expect(h.view.currentTextStyle == .body)
        let n = Editor()
        n.type("1. a\n")
        n.returnKey()
        expect(n.view.plainText == "\u{FFFC}\u{2002}a\n" || n.view.plainText.hasSuffix("a\n"))
        expect(n.view.currentTextStyle == .body)
    }

    func returnAboveNestedLinesStartsOneOfThem() {
        let e = Editor()
        e.load("• A\n\t[x] a1\nB")
        e.select(3)
        e.press(#selector(NSResponder.insertNewline(_:)))
        expect(e.text == "• A\n\t[ ] \n\t[x] a1\nB")
        e.load("Plain\n\t\tdeep")
        e.select(5)
        e.press(#selector(NSResponder.insertNewline(_:)))
        expect(e.text == "Plain\n\t\t\n\t\tdeep")
        // Without nested lines, the line's own level and marker as before.
        e.load("• A\nB")
        e.select(3)
        e.press(#selector(NSResponder.insertNewline(_:)))
        expect(e.text == "• A\n• \nB")
    }

    func tabLeavesOverIndentedLinesWhereTheyAre() {
        let e = Editor()
        e.load("A\n\ta1\n\t\t\tdeep\n\t\t\t\tdeeper\n\ta2\n\t\ta2a")
        e.select(0)
        e.press(#selector(NSResponder.insertTab(_:)))
        expect(e.text == "\tA\n\t\ta1\n\t\t\tdeep\n\t\t\t\tdeeper\n\t\ta2\n\t\t\ta2a")
        // Outdenting still takes everything nested.
        e.select(1)
        e.press(#selector(NSResponder.insertBacktab(_:)))
        expect(e.text == "A\n\ta1\n\t\tdeep\n\t\t\tdeeper\n\ta2\n\t\ta2a")
    }

    func pastedLinesGoAtTheLevelOfTheLine() {
        let e = Editor()
        e.load("\t\t• x")
        e.select(e.text.utf16.count)
        e.event { e.view.insertPasted(NSMutableAttributedString(string: "\n\t\tone\n\t\t\ttwo\n\t\tthree")) }
        expect(e.text == "\t\t• x\n\t\tone\n\t\t\ttwo\n\t\tthree")
        e.load("\tP\nQ")
        e.select(0)
        e.event { e.view.insertPasted(NSMutableAttributedString(string: "\t\tone\n\t\t\ttwo\n")) }
        expect(e.text == "\tone\n\t\ttwo\n\tP\nQ")
        e.load("\tx ")
        e.select(3)
        e.event { e.view.insertPasted(NSMutableAttributedString(string: "\t\ta\n\n\t\t\tb")) }
        expect(e.text == "\tx a\n\n\t\tb")
    }

    func plainLinesUnderItemsStartFromTheItemsText() {
        let e = Editor()
        e.load("• A\n\tplain\n\t\tdeeper\n\t• b\nP\n\tunder P")
        let w = e.view.style.indentWidth
        let a = x(e, of: "A")
        expect(abs(x(e, of: "plain") - (a + w)) < 0.5)
        expect(abs(x(e, of: "deeper") - (a + 2 * w)) < 0.5)
        // A nested item stays at the item's text, and a plain line under a plain one is as before.
        expect(abs(x(e, of: "b") - (a + w)) < 0.5)
        expect(abs(x(e, of: "under P") - (x(e, of: "P\n") + w)) < 0.5)
        // Thread lines go between the item's text and the nested line's.
        let lm = e.view.noteLayoutManager
        let deeper = e.v2((e.text as NSString).range(of: "\t\tdeeper").location)
        expect(lm.indentShift(ofParagraphAt: deeper).threadOffset(level: 1) == 1)
        expect(lm.indentShift(ofParagraphAt: deeper).threadOffset(level: 2) == 1)
        // A thread at a level whose parent is plain isn't moved.
        e.load("A\n\t• b\n\t\tz")
        let z = e.v2((e.text as NSString).range(of: "\t\tz").location)
        expect(lm.indentShift(ofParagraphAt: z).threadOffset(level: 1) == 0)
        expect(lm.indentShift(ofParagraphAt: z).threadOffset(level: 2) == 1)
        expect(abs(x(e, of: "z") - (x(e, of: "b") + w)) < 0.5)
    }

    func nestedLinesMoveWhenTheirParentChanges() {
        let e = Editor()
        e.load("A\n\tplain\n\t\tdeeper\nB")
        let w = e.view.style.indentWidth
        let before = x(e, of: "deeper")
        e.select(0)
        e.event { e.view.toggleBulletList(nil) }
        expect(e.text.hasPrefix("• A\n"))
        expect(abs(x(e, of: "plain") - (x(e, of: "A") + w)) < 0.5)
        expect(abs(x(e, of: "deeper") - (before + w)) < 0.5)
        expect(abs(x(e, of: "B") - (x(e, of: "A") - w)) < 0.5)
        e.event { e.view.toggleBulletList(nil) }
        expect(abs(x(e, of: "deeper") - before) < 0.5)
    }

    func shiftsMatchAFullRestyle() {
        let e = Editor()
        e.load("> q\n\tp\n\t\t\tover\n\t• i\n\t\tj\n\t\t\t[ ] k\n\t\t\t\tl\n\nm\n\tn")
        let ns = e.view.ns
        let incremental = ns.paragraphs().map { e.view.noteLayoutManager.indentShift(ofParagraphAt: $0.location) }
        var previous = IndentShift()
        for (i, para) in ns.paragraphs().enumerated() {
            let prefix = LineParser.parse(e.view.ownedStorage, paragraphRange: para)
            previous = IndentShift(indent: prefix.indent, hasMarker: prefix.marker != nil, after: previous)
            expect(incremental[i] == previous)
            expect(IndentShift(raw: previous.raw) == previous)
        }
    }

    func tabCanTypeATab() {
        let settings = Settings.shared
        let saved = settings.tabKey
        defer { settings.tabKey = saved }
        settings.tabKey = .typesTab
        let e = Editor()
        e.load("ab")
        e.select(1)
        e.tab()
        expect(e.text == "a\tb")
        e.backtab()
        expect(e.text == "a\tb")
        let item = NSMenuItem(title: "Indent", action: #selector(NoteTextView.indentLines(_:)), keyEquivalent: "")
        item.tag = MainMenu.arrowIndentTag
        expect(e.view.validateMenuItem(item))
        e.event { e.view.indentLines(nil) }
        expect(e.text == "\ta\tb")
        settings.tabKey = .indents
        expect(!e.view.validateMenuItem(item))
    }
}

@MainActor
let indentationChecks: [(String, () throws -> Void)] = [
    ("IndentationTests.shiftReturnBreaksWithinTheParagraph", { IndentationTests().shiftReturnBreaksWithinTheParagraph() }),
    ("IndentationTests.textStylePicker", { IndentationTests().textStylePicker() }),
    ("IndentationTests.oneTextStylePerLine", { IndentationTests().oneTextStylePerLine() }),
    ("IndentationTests.pasteAsIs", { IndentationTests().pasteAsIs() }),
    ("IndentationTests.plainCopy", { IndentationTests().plainCopy() }),
    ("IndentationTests.returnOnEmptyLines", { IndentationTests().returnOnEmptyLines() }),
    ("IndentationTests.returnAboveNestedLinesStartsOneOfThem", { IndentationTests().returnAboveNestedLinesStartsOneOfThem() }),
    ("IndentationTests.tabLeavesOverIndentedLinesWhereTheyAre", { IndentationTests().tabLeavesOverIndentedLinesWhereTheyAre() }),
    ("IndentationTests.pastedLinesGoAtTheLevelOfTheLine", { IndentationTests().pastedLinesGoAtTheLevelOfTheLine() }),
    ("IndentationTests.plainLinesUnderItemsStartFromTheItemsText", { IndentationTests().plainLinesUnderItemsStartFromTheItemsText() }),
    ("IndentationTests.nestedLinesMoveWhenTheirParentChanges", { IndentationTests().nestedLinesMoveWhenTheirParentChanges() }),
    ("IndentationTests.shiftsMatchAFullRestyle", { IndentationTests().shiftsMatchAFullRestyle() }),
    ("IndentationTests.tabCanTypeATab", { IndentationTests().tabCanTypeATab() }),
]
