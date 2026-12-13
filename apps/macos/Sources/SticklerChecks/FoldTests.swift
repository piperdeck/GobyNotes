import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Collapsing paragraphs and headings.
@MainActor
struct FoldTests {
    private func lineHeight(_ e: Editor, at index: Int) -> CGFloat {
        let lm = e.view.layoutManager!
        lm.ensureLayout(for: e.view.textContainer!)
        return lm.lineFragmentRect(forGlyphAt: lm.glyphIndexForCharacter(at: e.v2(index)), effectiveRange: nil).height
    }

    private func spin() { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }

    func collapsingHidesNestedLines() {
        let e = Editor()
        e.load("• A\n\t• a1\n\t\t• a2\n• B")
        let tall = e.view.layoutManager!.usedRect(for: e.view.textContainer!).height
        e.toggleFold(atParagraph: 0)
        expect(e.foldedRanges == [NSRange(location: 4, length: 13)])
        expect(lineHeight(e, at: 5) == 0)
        expect(lineHeight(e, at: 12) == 0)
        expect(lineHeight(e, at: 19) > 0)
        expect(e.view.layoutManager!.usedRect(for: e.view.textContainer!).height < tall)
        expect(e.collapsedParagraphs == [0])
        e.toggleFold(atParagraph: 0)
        expect(e.foldedRanges.isEmpty)
        expect(lineHeight(e, at: 5) > 0)
    }

    func onlyParagraphsWithNestedLinesFold() {
        let e = Editor()
        e.load("• A\n• B\n\n\tplain\n")
        e.toggleFold(atParagraph: 0)
        expect(e.foldedRanges.isEmpty)
        expect(e.collapsedParagraphs.isEmpty)
    }

    func headingsHideTheirSection() {
        let e = Editor()
        e.load("# H\ntext\n## Sub\nmore\n\n# Next\nx")
        e.toggleFold(atParagraph: 0)
        // Up to the next heading as high, keeping the blank line that sets it apart.
        expect(e.foldedRanges == [NSRange(location: 4, length: 17)])
        e.toggleFold(atParagraph: 0)
        e.toggleFold(atParagraph: 9)
        expect(e.foldedRanges == [NSRange(location: 16, length: 5)])
    }

    func caretSkipsHiddenLines() {
        let e = Editor()
        e.load("• A\n\t• a1\n• B")
        e.toggleFold(atParagraph: 0)
        e.select(3)
        // The first → stops past the ellipsis at the end of the line.
        e.press(#selector(NSResponder.moveRight(_:)))
        expect(e.caret == 3)
        e.press(#selector(NSResponder.moveRight(_:)))
        expect(e.caret == 12)
        e.press(#selector(NSResponder.moveLeft(_:)))
        e.press(#selector(NSResponder.moveLeft(_:)))
        expect(e.caret == 3 && e.view.sectionPastEllipsis == nil)
    }

    func collapsingMovesHiddenCaretToParent() {
        let e = Editor()
        e.load("• A\n\t• a1\n• B")
        e.select(8)
        e.toggleFold(atParagraph: 0)
        expect(e.caret == 3)
    }

    func selectingHiddenTextExpands() {
        let e = Editor()
        e.load("• A\n\t• a1\n• B")
        e.toggleFold(atParagraph: 0)
        e.select(7, 2)  // as Find would
        expect(e.foldedRanges.isEmpty)
        expect(e.view.selectedRange() == e.view.v2(NSRange(location: 7, length: 2)))
    }

    func collapsedStateIsSaved() throws {
        let e = Editor()
        e.load("# H\ntext\n• A\n\t• a1")
        e.toggleFold(atParagraph: 9)
        let note = Note(version1: Note(text: e.view.plainText, collapsed: e.collapsedParagraphs))
        let data = try JSONEncoder().encode(note)
        let back = try JSONDecoder().decode(Note.self, from: data)
        expect(back.version1.collapsed == [9])
        let f = Editor()
        f.view.setContent(NoteDocument.attributedString(back))
        expect(f.foldedRanges == [NSRange(location: 13, length: 5)])
    }

    func returnAtEndOfCollapsedLineAddsLineAfterSection() {
        let e = Editor()
        e.load("• A\n\t• a1\n• B")
        e.toggleFold(atParagraph: 0)
        e.select(3)
        e.returnKey()
        expect(e.text == "• A\n\t• a1\n• \n• B")
        expect(e.caret == 12)
        expect(e.collapsedParagraphs == [0])
    }

    func ellipsisStandsForWhatsHidden() throws {
        let e = Editor()
        e.load("• A\n\t• a1\n\t\t• a2\n• B")
        e.toggleFold(atParagraph: 4)
        e.toggleFold(atParagraph: 0)
        e.view.layoutManager!.ensureLayout(for: e.view.textContainer!)
        // One ellipsis, on A's line, just after its text.
        expect(e.view.ellipsisSections.map(\.paragraph.location) == [0])
        let rect = try require(e.view.ellipsisRect(forParagraph: e.view.ns.paragraphRange(for: NSRange(location: 0, length: 0))))
        // In the room kept for it after the line's last character, so the line wraps with it.
        let room = try require(e.attribute(.stEllipsisRoom, at: 2) as? CGFloat)
        expect(e.attribute(.kern, at: 2) as? CGFloat == room)
        let lineEnd = e.view.caretRect(at: e.v2(3))
        expect(rect.maxX < lineEnd.minX && rect.minX > lineEnd.minX - room)
        expect(rect.midY > lineEnd.minY && rect.midY < lineEnd.maxY)
        // Opened, the room goes.
        e.toggleFold(atParagraph: 0)
        expect(e.attribute(.stEllipsisRoom, at: 2) == nil && e.attribute(.kern, at: 2) == nil)
        e.toggleFold(atParagraph: 0)
        expect(e.view.isOverClickable(NSPoint(x: rect.midX, y: rect.midY)))

        // → from the end of A's text stops past the ellipsis; the caret's place is still the end of the line.
        e.select(3)
        e.press(#selector(NSResponder.moveRight(_:)))
        expect(e.caret == 3 && e.view.sectionPastEllipsis != nil)
        // ← goes back before it, and → twice goes on to B.
        e.press(#selector(NSResponder.moveLeft(_:)))
        expect(e.caret == 3 && e.view.sectionPastEllipsis == nil)
        e.press(#selector(NSResponder.moveRight(_:)))
        e.press(#selector(NSResponder.moveRight(_:)))
        expect(e.caret == 19 && e.view.sectionPastEllipsis == nil)
        // ← from the start of B comes back to just past it.
        e.press(#selector(NSResponder.moveLeft(_:)))
        expect(e.caret == 3 && e.view.sectionPastEllipsis != nil)

        // Before the ellipsis, Backspace deletes from A's own text.
        e.view.placeCaretBeforeEllipsis()
        e.backspace()
        expect(e.text == "• \n\t• a1\n\t\t• a2\n• B" && !e.foldedRanges.isEmpty)
        e.undo.undo()
        // Past it, Backspace opens everything and deletes the last letter of the last line.
        e.select(3)
        e.press(#selector(NSResponder.moveRight(_:)))
        e.backspace()
        expect(e.text == "• A\n\t• a1\n\t\t• a\n• B")
        expect(e.foldedRanges.isEmpty && e.caret == 15)
    }

    func typingPastTheEllipsisGoesAtTheEndOfWhatsHidden() {
        let e = Editor()
        e.load("# Top\nbody\n# Next")
        e.toggleFold(atParagraph: 0)
        e.select(5)
        e.press(#selector(NSResponder.moveRight(_:)))
        e.type("!")
        expect(e.text == "# Top\nbody!\n# Next" && e.foldedRanges.isEmpty)
        // Clicking the ellipsis opens the section too.
        e.toggleFold(atParagraph: 0)
        e.view.layoutManager!.ensureLayout(for: e.view.textContainer!)
        expect(e.view.ellipsisSections.count == 1)
    }

    func returnPastTheEllipsisAddsALineAfterWhatsHidden() {
        let e = Editor()
        e.load("• A\n\t• a1\n• B")
        e.toggleFold(atParagraph: 0)
        e.select(3)
        e.press(#selector(NSResponder.moveRight(_:)))
        e.returnKey()
        expect(e.text == "• A\n\t• a1\n• \n• B" && e.caret == 12 && e.collapsedParagraphs == [0])
        // A line break typed as text does the same.
        e.load("• A\n\t• a1\n• B")
        e.toggleFold(atParagraph: 0)
        e.select(3)
        e.press(#selector(NSResponder.moveRight(_:)))
        e.event { e.view.insertText("\n", replacementRange: NSRange(location: NSNotFound, length: 0)) }
        expect(e.text == "• A\n\t• a1\n• \n• B" && e.collapsedParagraphs == [0])
    }

    func deletingTheEllipsisDeletesWhatsUnderIt() {
        let e = Editor()
        e.load("• A\n\t• a1\n\t\t• a2\n• B")
        e.toggleFold(atParagraph: 0)
        // Just the line's text: what's hidden stays, still collapsed.
        e.select(2, 1)
        e.backspace()
        expect(e.text == "• \n\t• a1\n\t\t• a2\n• B" && e.collapsedParagraphs == [0])
        e.undo.undo()
        // The ellipsis too (the line's break): it all goes.
        e.select(2, 2)
        expect(e.view.selectedRange() == e.view.v2(NSRange(location: 2, length: 15)))
        expect(e.view.isEllipsisSelected(e.view.ellipsisSections[0]))
        e.backspace()
        expect(e.text == "• B")
    }

    func movingCollapsedLineTakesSection() {
        let e = Editor()
        e.load("• A\n\t• a1\n• B")
        e.toggleFold(atParagraph: 0)
        e.select(2)
        e.press(#selector(NoteTextView.moveLinesDown(_:)))
        expect(e.text == "• B\n• A\n\t• a1")
        expect(e.collapsedParagraphs == [4])
        e.press(#selector(NoteTextView.moveLinesUp(_:)))
        expect(e.text == "• A\n\t• a1\n• B")
        expect(e.collapsedParagraphs == [0])
    }

    func movingPastCollapsedSiblingHopsOverIt() {
        let e = Editor()
        e.load("• B\n• A\n\t• a1\n")
        e.toggleFold(atParagraph: 4)
        e.select(2)
        e.press(#selector(NoteTextView.moveLinesDown(_:)))
        expect(e.text == "• A\n\t• a1\n• B\n")
        expect(e.collapsedParagraphs == [0])
        e.press(#selector(NoteTextView.moveLinesUp(_:)))
        expect(e.text == "• B\n• A\n\t• a1\n")
        expect(e.collapsedParagraphs == [4])
    }

    func movingIntoCollapsedSectionExpandsIt() {
        let e = Editor()
        e.load("• A\n\t• a1\n• B\n\t• m")
        e.toggleFold(atParagraph: 0)
        e.select(e.text.utf16.count)
        e.press(#selector(NoteTextView.moveLinesUp(_:)))
        expect(e.text == "• A\n\t• a1\n\t• m\n• B")
        expect(e.collapsedParagraphs.isEmpty)
        expect(e.foldedRanges.isEmpty)

        let f = Editor()
        f.load("\t• m\n• A\n\t• a1")
        f.toggleFold(atParagraph: 5)
        f.select(2)
        f.press(#selector(NoteTextView.moveLinesDown(_:)))
        expect(f.text == "• A\n\t• m\n\t• a1")
        expect(f.collapsedParagraphs.isEmpty)

        let g = Editor()
        g.load("text\n# H\nbody")
        g.toggleFold(atParagraph: 5)
        g.select(1)
        g.press(#selector(NoteTextView.moveLinesDown(_:)))
        expect(g.text == "# H\ntext\nbody")
        expect(g.collapsedParagraphs.isEmpty)
    }

    func typingIntoCollapsedSectionExpandsIt() {
        let e = Editor()
        e.load("# H\ntext\n\n")
        e.toggleFold(atParagraph: 0)
        expect(e.foldedRanges == [NSRange(location: 4, length: 5)])
        e.select(10)
        e.type("x")
        spin()
        expect(e.text == "# H\ntext\n\nx")
        expect(e.collapsedParagraphs.isEmpty)
    }

    func optionTogglesNestedSectionsToo() {
        let e = Editor()
        e.load("# H\n• A\n\t• a1\n\t\t• a2\n• B\n\t• b1\n# Next\n• C\n\t• c1")
        e.toggleFold(atParagraph: 4, recursive: false)   // A on its own first
        e.toggleFold(atParagraph: 0, recursive: true)
        // H, A, a1 and B collapse; the next heading's section is left alone.
        expect(e.collapsedParagraphs == [0, 4, 8, 21])
        e.toggleFold(atParagraph: 0, recursive: true)
        expect(e.collapsedParagraphs.isEmpty)
        expect(e.foldedRanges.isEmpty)
    }

    func chevronSitsLeftOfTheLine() throws {
        let e = Editor()
        e.load("• A\n\t• a1\n• B")
        let rect = try require(e.view.chevronRect(forParagraph: e.view.ns.paragraphRange(for: NSRange(location: 0, length: 0))))
        expect(rect.maxX <= e.view.textContainerOrigin.x)
        expect(rect.minX >= 0)
        expect(e.view.chevronParagraph(at: NSPoint(x: rect.midX, y: rect.midY)) == e.view.ns.paragraphRange(for: NSRange(location: 0, length: 0)))
        // "• B" has nothing under it.
        let b = try require(e.view.chevronRect(forParagraph: e.view.ns.paragraphRange(for: NSRange(location: e.v2(10), length: 0))))
        expect(e.view.chevronParagraph(at: NSPoint(x: b.midX, y: b.midY)) == nil)
    }

    func chevronKeepsItsSizeAtEveryTextSize() throws {
        var sizes: [NSSize] = []
        for fontSize: CGFloat in [10, 14, 36, 72] {
            let e = Editor()
            e.view.style = NoteStyle(fontSize: fontSize)
            e.view.textContainerInset = NSSize(width: NoteWindowController.margin, height: 12)
            e.load("• A\n\t• a1\n• B")
            let rect = try require(e.view.chevronRect(forParagraph: e.view.ns.paragraphRange(for: NSRange(location: 0, length: 0))))
            sizes.append(rect.size)
            expect(rect.minX >= 0)
            expect(rect.maxX <= e.view.textContainerOrigin.x)
        }
        expect(Set(sizes.map(\.width)).count == 1 && Set(sizes.map(\.height)).count == 1)
    }
}

@MainActor
let foldChecks: [(String, () throws -> Void)] = [
    ("FoldTests.collapsingHidesNestedLines", { FoldTests().collapsingHidesNestedLines() }),
    ("FoldTests.onlyParagraphsWithNestedLinesFold", { FoldTests().onlyParagraphsWithNestedLinesFold() }),
    ("FoldTests.headingsHideTheirSection", { FoldTests().headingsHideTheirSection() }),
    ("FoldTests.caretSkipsHiddenLines", { FoldTests().caretSkipsHiddenLines() }),
    ("FoldTests.collapsingMovesHiddenCaretToParent", { FoldTests().collapsingMovesHiddenCaretToParent() }),
    ("FoldTests.selectingHiddenTextExpands", { FoldTests().selectingHiddenTextExpands() }),
    ("FoldTests.collapsedStateIsSaved", { try FoldTests().collapsedStateIsSaved() }),
    ("FoldTests.returnAtEndOfCollapsedLineAddsLineAfterSection", { FoldTests().returnAtEndOfCollapsedLineAddsLineAfterSection() }),
    ("FoldTests.ellipsisStandsForWhatsHidden", { try FoldTests().ellipsisStandsForWhatsHidden() }),
    ("FoldTests.typingPastTheEllipsisGoesAtTheEndOfWhatsHidden", { FoldTests().typingPastTheEllipsisGoesAtTheEndOfWhatsHidden() }),
    ("FoldTests.returnPastTheEllipsisAddsALineAfterWhatsHidden", { FoldTests().returnPastTheEllipsisAddsALineAfterWhatsHidden() }),
    ("FoldTests.deletingTheEllipsisDeletesWhatsUnderIt", { FoldTests().deletingTheEllipsisDeletesWhatsUnderIt() }),
    ("FoldTests.movingCollapsedLineTakesSection", { FoldTests().movingCollapsedLineTakesSection() }),
    ("FoldTests.movingPastCollapsedSiblingHopsOverIt", { FoldTests().movingPastCollapsedSiblingHopsOverIt() }),
    ("FoldTests.movingIntoCollapsedSectionExpandsIt", { FoldTests().movingIntoCollapsedSectionExpandsIt() }),
    ("FoldTests.typingIntoCollapsedSectionExpandsIt", { FoldTests().typingIntoCollapsedSectionExpandsIt() }),
    ("FoldTests.optionTogglesNestedSectionsToo", { FoldTests().optionTogglesNestedSectionsToo() }),
    ("FoldTests.chevronSitsLeftOfTheLine", { try FoldTests().chevronSitsLeftOfTheLine() }),
    ("FoldTests.chevronKeepsItsSizeAtEveryTextSize", { try FoldTests().chevronKeepsItsSizeAtEveryTextSize() }),
]
