import AppKit
@testable import SticklerCore
@testable import SticklerKit

extension Editor {
    /// A note editor with smart checklists on.
    static func smart(_ lines: [String] = []) -> Editor {
        let e = Editor()
        e.view.smartChecklistsEnabled = true
        if !lines.isEmpty { e.load(lines) }
        return e
    }

    /// Replaces the text with `lines` (written as they're saved, `[ ] a`, `\t[x] b`), as a note
    /// is loaded.
    func load(_ lines: [String]) {
        view.setContent(NSAttributedString(string: lines.joined(separator: "\n")))
        view.checklistsConformed = false
        view.smartChecklistsEnabled = view.smartChecklistsEnabled
    }

    /// Each line, with a Done header written as `Done` and a copy as `[~] ` and its item's text.
    var checklist: [String] {
        let ns = text as NSString
        let storage = view.textStorage!
        var lines: [String] = []
        var loc = 0
        while loc < ns.length {
            let para = ns.paragraphRange(for: NSRange(location: loc, length: 0))
            loc = NSMaxRange(para)
            let prefix = LineParser.parse(MarkedText(ns), paragraphRange: para)
            var line = String(repeating: "\t", count: prefix.indent)
            let first = prefix.contentRange.length > 0 ? storage.attribute(.attachment, at: v2(prefix.contentStart), effectiveRange: nil) : nil
            if first is DoneAttachment {
                line += "Done"
            } else if let copy = first as? CopyAttachment {
                line += "[~] " + copy.block.source.string
            } else {
                if let range = prefix.markerRange { line += ns.substring(with: range) }
                line += ns.substring(with: prefix.contentRange)
            }
            lines.append(line)
        }
        if text.hasSuffix("\n") { lines.append("") }
        return lines
    }

    /// Where line `n` starts.
    func lineStart(_ n: Int) -> Int {
        let ns = text as NSString
        var loc = 0
        for _ in 0..<n { loc = NSMaxRange(ns.paragraphRange(for: NSRange(location: loc, length: 0))) }
        return loc
    }

    /// Clicks line `n`'s checkbox (by its menu command, with the caret on the line).
    func check(line n: Int, withChildren: Bool = false) {
        // Only an item that shows can be clicked.
        let line = LineParser.parse(MarkedText(text), paragraphContaining: lineStart(n))
        view.revealFolds(containing: [NSRange(location: line.contentEnd, length: 0)])
        // A caret can't sit on a Done section's items, but their text can be selected.
        select(line.contentStart, line.contentEnd - line.contentStart)
        event { withChildren ? view.toggleCheckedWithChildren(nil) : view.toggleChecked(nil) }
    }

    var doneSections: [SmartChecklists.DoneSection] { SmartChecklists.doneSections(in: view.textStorage!) }
}

/// Smart checklists: checked items move to a Done section at the end of their group.
@MainActor
struct SmartChecklistTests {
    func checkingMovesAnItemToACollapsedDoneSection() throws {
        let e = Editor.smart()
        e.type("-[eggs\nmilk\nflour")
        // No Done section until something's checked.
        expect(e.checklist == ["[ ] eggs", "[ ] milk", "[ ] flour"])
        expect(e.doneSections.isEmpty)
        e.check(line: 0)
        expect(e.checklist == ["[ ] milk", "[ ] flour", "Done", "[x] eggs", ""])
        let section = try require(e.doneSections.first)
        let header = (e.text as NSString).paragraphRange(for: NSRange(location: section.header, length: 0))
        expect(e.view.isCollapsed(header))
        // The checked item is hidden inside it.
        expect(e.foldedRanges.contains { NSLocationInRange(e.lineStart(3), $0) })
        // The caret stays where the item was.
        expect(e.caret < section.header)
        // One undo puts it all back.
        e.undo.undo()
        expect(e.checklist == ["[ ] eggs", "[ ] milk", "[ ] flour"])
    }

    func laterItemsGoToTheEndOfTheDoneSection() {
        let e = Editor.smart(["[ ] a", "[ ] b", "[ ] c"])
        e.check(line: 1)
        e.check(line: 0)
        expect(e.checklist == ["[ ] c", "Done", "[x] b", "[x] a", ""])
    }

    func checkingChecksEverythingUnderAnItem() {
        let e = Editor.smart(["[ ] a", "\t[ ] a1", "\t\tnote", "\t[ ] a2", "[ ] b"])
        e.check(line: 0)
        expect(e.checklist == ["[ ] b", "Done", "[x] a", "\t[x] a1", "\t\tnote", "\t[x] a2", ""])
    }

    func aCheckedChildLeavesACopyOfItsParent() throws {
        let e = Editor.smart(["[ ] a", "\t[ ] a1", "\t[ ] a2", "[ ] b"])
        e.check(line: 1)
        expect(e.checklist == ["[ ] a", "\t[ ] a2", "[ ] b", "Done", "[~] a", "\t[x] a1", ""])
        e.check(line: 1)
        expect(e.checklist == ["[ ] a", "[ ] b", "Done", "[~] a", "\t[x] a1", "\t[x] a2", ""])
        // The copy follows its item.
        e.select(LineParser.parse(MarkedText(e.text), paragraphContaining: 0).contentEnd)
        e.type("pple")
        expect(e.checklist == ["[ ] apple", "[ ] b", "Done", "[~] apple", "\t[x] a1", "\t[x] a2", ""])
        // Checking the item itself takes over the copy.
        e.check(line: 0)
        expect(e.checklist == ["[ ] b", "Done", "[x] apple", "\t[x] a1", "\t[x] a2", ""])
    }

    func checkingACopyChecksItsItem() {
        let e = Editor.smart(["[ ] a", "\t[ ] a1", "\t[ ] a2", "[ ] b"])
        e.check(line: 1)
        // The copy is line 4.
        e.check(line: 4)
        expect(e.checklist == ["[ ] b", "Done", "[x] a", "\t[x] a1", "\t[x] a2", ""])
    }

    func uncheckingMovesAnItemBack() {
        let e = Editor.smart(["[ ] a", "\t[ ] a1", "\t[ ] a2", "[ ] b", "[ ] c"])
        e.check(line: 3)
        e.check(line: 1)
        expect(e.checklist == ["[ ] a", "\t[ ] a2", "[ ] c", "Done", "[x] b", "[~] a", "\t[x] a1", ""])
        // A top-level item goes to the end of the group.
        e.check(line: 4)
        expect(e.checklist == ["[ ] a", "\t[ ] a2", "[ ] c", "[ ] b", "Done", "[~] a", "\t[x] a1", ""])
        // One under a copy goes back under its item, and the empty copy goes.
        e.check(line: 6)
        expect(e.checklist == ["[ ] a", "\t[ ] a2", "\t[ ] a1", "[ ] c", "[ ] b", ""])
        expect(e.doneSections.isEmpty)
    }

    func uncheckingUnderACheckedItemUnchecksItToo() {
        let e = Editor.smart(["[ ] a", "\t[ ] a1", "\t[ ] a2", "[ ] b"])
        e.check(line: 0)
        expect(e.checklist == ["[ ] b", "Done", "[x] a", "\t[x] a1", "\t[x] a2", ""])
        e.check(line: 3)
        expect(e.checklist == ["[ ] b", "[ ] a", "\t[ ] a1", "Done", "[~] a", "\t[x] a2", ""])
    }

    func theDoneSectionCanOnlyBeReadAndUnchecked() {
        let e = Editor.smart(["[ ] a", "[ ] b", "[ ] c"])
        e.check(line: 0)
        e.check(line: 0)
        e.toggleFold(atParagraph: e.lineStart(1))
        let before = e.checklist
        // Typing, deleting and Tab over a selection inside it do nothing.
        e.select(e.lineStart(3) + 4, 1)
        e.type("z")
        e.backspace()
        e.tab()
        expect(e.checklist == before)
        // Nor can the header be joined to the line above it.
        e.select(e.lineStart(1))
        e.backspace()
        expect(e.checklist == before)
        // But the selection can be copied.
        e.select(e.lineStart(2), 5)
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.declareTypes([.string], owner: nil)
        expect(e.view.writeSelection(to: pb, type: .string))
        expect(pb.string(forType: .string) == "- [x] a")
        // And the lines around it are edited as usual, all of it deleted along with them.
        e.select(0, e.text.utf16.count)
        e.backspace()
        expect(e.text.isEmpty)
    }

    func doneMenuUnchecksOrDeletesEverything() throws {
        let e = Editor.smart(["[ ] a", "\t[ ] a1", "[ ] b", "[ ] c"])
        e.check(line: 1)
        e.check(line: 1)
        expect(e.checklist == ["[ ] a", "[ ] c", "Done", "[~] a", "\t[x] a1", "[x] b", ""])
        e.event { e.view.uncheckAll(in: e.doneSections[0]) }
        expect(e.checklist == ["[ ] a", "\t[ ] a1", "[ ] c", "[ ] b", ""])
        e.check(line: 1)
        e.check(line: 2)
        expect(e.checklist == ["[ ] a", "[ ] c", "Done", "[~] a", "\t[x] a1", "[x] b", ""])
        e.event { e.view.deleteChecked(in: e.doneSections[0]) }
        expect(e.checklist == ["[ ] a", "[ ] c", ""])
        expect(e.view.checklistMarks.isEmpty)
    }

    func aDoneSectionStaysWithTheSecondHalfOfASplitGroup() {
        let e = Editor.smart(["[ ] a", "[ ] b", "[ ] c"])
        e.check(line: 2)
        expect(e.checklist == ["[ ] a", "[ ] b", "Done", "[x] c", ""])
        e.select(LineParser.parse(MarkedText(e.text), paragraphContaining: 0).contentEnd)
        e.event { e.view.insertText("\nnot a list", replacementRange: NSRange(location: NSNotFound, length: 0)) }
        expect(e.checklist == ["[ ] a", "not a list", "[ ] b", "Done", "[x] c", ""])
        e.check(line: 0)
        expect(e.checklist == ["Done", "[x] a", "not a list", "[ ] b", "Done", "[x] c", ""])
    }

    func groupsThatMeetShareOneDoneSection() {
        let e = Editor.smart(["[ ] a", "[ ] b", "", "[ ] c", "[ ] d"])
        e.check(line: 0)
        e.check(line: 5)
        expect(e.checklist == ["[ ] b", "Done", "[x] a", "", "[ ] c", "Done", "[x] d", ""])
        // Deleting the blank line between them joins them up.
        e.select(e.lineStart(3), 1)
        e.backspace()
        expect(e.checklist == ["[ ] b", "[ ] c", "Done", "[x] a", "[x] d", ""])
        expect(e.doneSections.count == 1)
    }

    func itemsUnderPlainTextHaveTheirOwnIndentedDoneSection() {
        let e = Editor.smart(["Shopping", "\t[ ] eggs", "\t[ ] milk", "Chores", "\t[ ] sweep"])
        e.check(line: 1)
        expect(e.checklist == ["Shopping", "\t[ ] milk", "\tDone", "\t[x] eggs", "Chores", "\t[ ] sweep"])
    }

    func movingLinesKeepsTheDoneSectionWithItsGroup() {
        let e = Editor.smart(["top", "[ ] a", "[ ] b", "[ ] c", "after"])
        e.check(line: 3)
        let grouped = ["top", "[ ] a", "[ ] b", "Done", "[x] c", "after"]
        expect(e.checklist == grouped)
        // The last item moving down leaves the checklist, hopping over the Done section and the
        // line after it (an item just under the Done section would still be in the group), and
        // can come back up the same way.
        e.select(e.lineStart(2))
        e.press(#selector(NoteTextView.moveLinesDown(_:)))
        expect(e.checklist == ["top", "[ ] a", "Done", "[x] c", "after", "[ ] b"])
        e.press(#selector(NoteTextView.moveLinesUp(_:)))
        expect(e.checklist == grouped)
        expect(e.caret >= e.lineStart(2) && e.caret < e.lineStart(3))
        // A nested item can't move into the Done section.
        let f = Editor.smart(["[ ] a", "\t[ ] a1", "[ ] b", "after"])
        f.check(line: 2)
        expect(f.checklist == ["[ ] a", "\t[ ] a1", "Done", "[x] b", "after"])
        f.select(f.lineStart(1))
        f.press(#selector(NoteTextView.moveLinesDown(_:)))
        expect(f.checklist == ["[ ] a", "\t[ ] a1", "Done", "[x] b", "after"])
        // With nothing after the checklist, there's nowhere out to go.
        let g = Editor.smart(["[ ] a", "[ ] b", "[ ] c"])
        g.check(line: 2)
        let end = g.checklist
        g.select(g.lineStart(1))
        g.press(#selector(NoteTextView.moveLinesDown(_:)))
        expect(g.checklist == end)
        // A line below hops over the whole group.
        e.select(e.lineStart(5))
        e.press(#selector(NoteTextView.moveLinesUp(_:)))
        expect(e.checklist == ["top", "after", "[ ] a", "[ ] b", "Done", "[x] c", ""])
        // The whole group moving takes its Done section along.
        e.select(e.lineStart(2), e.lineStart(4) - e.lineStart(2))
        e.press(#selector(NoteTextView.moveLinesUp(_:)))
        expect(e.checklist == ["top", "[ ] a", "[ ] b", "Done", "[x] c", "after", ""])
    }

    func aDoneSectionOnItsOwnCanBeMoved() {
        let e = Editor.smart(["top", "[ ] a", "after"])
        e.check(line: 1)
        expect(e.checklist == ["top", "Done", "[x] a", "after"])
        e.select(e.lineStart(3))
        e.press(#selector(NoteTextView.moveLinesUp(_:)))
        expect(e.checklist == ["top", "after", "Done", "[x] a", ""])
        e.select(e.lineStart(2))
        e.press(#selector(NoteTextView.moveLinesUp(_:)))
        expect(e.checklist == ["top", "Done", "[x] a", "after", ""])
    }

    func doneSectionsAreSavedAndLoaded() throws {
        let e = Editor.smart(["[ ] a", "\t[ ] a1", "\t[ ] a2"])
        e.check(line: 1)
        let note = Note(version1: Note(text: e.view.plainText, widgets: e.view.widgets, collapsed: e.collapsedParagraphs,
                        checklist: e.view.checklistMarks))
        let data = try JSONEncoder().encode(note)
        let loaded = try JSONDecoder().decode(Note.self, from: data)
        expect(loaded.checklist.map(\.kind) == [.item, .done, .copy])
        expect(loaded.displayText.contains("Done"))
        let f = Editor.smart()
        f.view.setContent(NoteDocument.attributedString(loaded))
        f.view.checklistsConformed = false
        f.view.smartChecklistsEnabled = true
        expect(f.checklist == e.checklist)
        // Still linked: checking the copy checks its item.
        f.check(line: 3)
        expect(f.checklist == ["Done", "[x] a", "\t[x] a1", "\t[x] a2", ""])
        // Exported, the copy is its item's text and the header a line saying Done.
        let markdown = NoteDocument.markdown(for: note)
        expect(markdown == "- [ ] a\n\t- [ ] a2\nDone\n- [ ] a\n\t- [x] a1\n")
    }

    func turningItOffTakesDoneSectionsApart() {
        let e = Editor.smart(["[ ] a", "\t[ ] a1", "\t[ ] a2", "[ ] b", "[ ] c"])
        e.check(line: 1)
        e.check(line: 2)
        expect(e.checklist == ["[ ] a", "\t[ ] a2", "[ ] c", "Done", "[~] a", "\t[x] a1", "[x] b", ""])
        e.view.smartChecklistsEnabled = false
        expect(e.checklist == ["[ ] a", "\t[ ] a2", "\t[x] a1", "[ ] c", "[x] b", ""])
        expect(e.view.checklistMarks.isEmpty)
        // And on again puts checked items away.
        e.view.smartChecklistsEnabled = true
        expect(e.checklist == ["[ ] a", "\t[ ] a2", "[ ] c", "Done", "[~] a", "\t[x] a1", "[x] b", ""])
    }

    func turningItOnPutsCheckedItemsAway() {
        let e = Editor()
        e.load(["[x] a", "[ ] b", "[ ] c", "\t[x] c1"])
        e.view.smartChecklistsEnabled = true
        expect(e.checklist == ["[ ] b", "[ ] c", "Done", "[x] a", "[~] c", "\t[x] c1", ""])
    }

    func pastedCopiesGetTheirOwnIDs() throws {
        let e = Editor.smart(["[ ] a", "\t[ ] a1", "\t[ ] a2"])
        e.check(line: 1)
        e.select(0, e.text.utf16.count)
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.declareTypes([NoteDocument.noteFragmentType], owner: nil)
        expect(e.view.writeSelection(to: pb, type: NoteDocument.noteFragmentType))
        e.select(e.text.utf16.count)
        e.event { _ = e.view.readSelection(from: pb, type: NoteDocument.noteFragmentType) }
        let ids = e.view.checklistMarks.filter { $0.kind == .item }.compactMap(\.id)
        expect(ids.count == 2 && Set(ids).count == 2)
        // Each copy still stands for its own item.
        let copies = e.view.checklistMarks.filter { $0.kind == .copy }.compactMap(\.id)
        expect(Set(copies) == Set(ids))
    }

    func typingACheckedItemPutsItAway() {
        let e = Editor.smart(["[ ] a"])
        e.select(e.text.utf16.count)
        e.type("\nb")
        // (Typing an "x" into its box, when markers were text.) Now it's checked by its menu command.
        e.check(line: 1)
        expect(e.checklist == ["[ ] a", "Done", "[x] b", ""])
    }

    func checkedItemsStayPutWithTheSettingOff() {
        let e = Editor()
        e.type("-[a\nb")
        e.check(line: 0)
        expect(e.checklist == ["[x] a", "[ ] b"])
    }

    func theCaretStaysOffDoneItems() {
        let e = Editor.smart(["[ ] a", "[ ] b", "[ ] c", "after"])
        e.check(line: 1)
        e.check(line: 1)
        expect(e.checklist == ["[ ] a", "Done", "[x] b", "[x] c", "after"])
        e.toggleFold(atParagraph: e.lineStart(1))
        let headerEnd = e.lineStart(2) - 1
        // Going down onto one goes past the section; going up stops at the end of the header.
        e.select(headerEnd)
        e.select(e.lineStart(3) + 5)
        expect(e.caret == e.lineStart(4))
        e.select(e.lineStart(2) + 4)
        expect(e.caret == headerEnd)
        // Selecting text there, in one piece or several, still works.
        e.select(e.lineStart(2) + 4, 5)
        expect(e.view.selectedRange() == e.view.v2(NSRange(location: e.lineStart(2) + 4, length: 5)))
        let pieces = [NSRange(location: e.lineStart(2) + 4, length: 1), NSRange(location: e.lineStart(3) + 4, length: 1)].map(e.view.v2)
        e.view.setSelectedRanges(pieces.map { NSValue(range: $0) }, affinity: .downstream, stillSelecting: false)
        expect(e.view.selectedRanges.map(\.rangeValue) == pieces)
    }

    /// Typing on the line after a Done section that ends the note: the caret moves on past what's typed.
    func typingAfterADoneSectionAtTheEndOfTheNote() {
        let e = Editor.smart()
        e.type("-[eggs\nmilk")
        e.check(line: 0)
        expect(e.checklist == ["[ ] milk", "Done", "[x] eggs", ""])
        let end = (e.text as NSString).length
        e.select(end)
        e.type("xy")
        expect(e.checklist == ["[ ] milk", "Done", "[x] eggs", "xy"])
        expect(e.caret == end + 2)
        // And it can be put anywhere in that line.
        e.select(end + 1)
        expect(e.caret == end + 1)
        e.event { e.view.moveRight(nil) }
        expect(e.caret == end + 2)
    }

    /// ⌥→ before what's left of the last item's line (a full stop, say) goes to the end of the
    /// line, not on into the Done section below.
    func wordRightStopsBeforeTheDoneSection() {
        let e = Editor.smart(["[ ] a", "[ ] milk.", "[ ] c", "after"])
        e.check(line: 2)
        expect(e.checklist == ["[ ] a", "[ ] milk.", "Done", "[x] c", "after"])
        let lineEnd = e.lineStart(2) - 1
        e.select(lineEnd - 1)
        e.event { e.view.moveWordRight(nil) }
        expect(e.caret == lineEnd)
        // From the end of the line, it goes on as before.
        e.event { e.view.moveWordRight(nil) }
        expect(e.caret > lineEnd)
        // Elsewhere, words are words.
        e.select(e.lineStart(1) + 4)
        e.event { e.view.moveWordRight(nil) }
        expect(e.caret == lineEnd - 1)
        // Other items too: before a full stop, it goes past it, not into the next item.
        let f = Editor.smart(["[ ] eggs.", "[ ] milk", "after"])
        let end = f.lineStart(1) - 1
        f.select(end - 1)
        f.event { f.view.moveWordRight(nil) }
        expect(f.caret == end)
        f.event { f.view.moveWordRight(nil) }
        expect(f.caret > end)
    }

    func deleteAtTheEndOfTheHeaderDeletesTheSection() {
        let e = Editor.smart(["[ ] a", "[ ] b", "after"])
        e.check(line: 1)
        expect(e.checklist == ["[ ] a", "Done", "[x] b", "after"])
        e.select(e.lineStart(2) - 1)
        e.backspace()
        expect(e.checklist == ["[ ] a", "after"])
        expect(e.caret == e.lineStart(1) - 1)
        e.undo.undo()
        expect(e.checklist == ["[ ] a", "Done", "[x] b", "after"])
    }

    func deleteOnTheEmptyLineAfterADoneSectionGoesToItsHeader() {
        let e = Editor.smart(["[ ] a", "[ ] b", "", "after"])
        e.check(line: 1)
        expect(e.checklist == ["[ ] a", "Done", "[x] b", "", "after"])
        e.select(e.lineStart(3))
        e.backspace()
        expect(e.checklist == ["[ ] a", "Done", "[x] b", "after"])
        expect(e.caret == e.lineStart(2) - 1)
        // At the very end of the note the line stays, and the caret still goes up.
        let f = Editor.smart(["[ ] a", "[ ] b"])
        f.check(line: 1)
        expect(f.checklist == ["[ ] a", "Done", "[x] b", ""])
        f.select(f.text.utf16.count)
        f.backspace()
        expect(f.checklist == ["[ ] a", "Done", "[x] b", ""])
        expect(f.caret == f.lineStart(2) - 1)
    }

    func theDeleteButtonDeletesAnItemAndWhatsUnderIt() {
        let e = Editor.smart(["[ ] a", "\t[ ] a1", "[ ] b", "[ ] c"])
        e.check(line: 0)
        e.check(line: 0)
        expect(e.checklist == ["[ ] c", "Done", "[x] a", "\t[x] a1", "[x] b", ""])
        e.event { e.view.deleteDoneItem(at: e.v2(e.lineStart(2))) }
        expect(e.checklist == ["[ ] c", "Done", "[x] b", ""])
        e.event { e.view.deleteDoneItem(at: e.v2(e.lineStart(2))) }
        expect(e.checklist == ["[ ] c", ""])
        e.undo.undo()
        expect(e.checklist == ["[ ] c", "Done", "[x] b", ""])
    }

    func returnAtTheEndOfADoneHeaderStartsALineBelowTheSection() {
        let e = Editor.smart(["[ ] a", "[ ] b", "", "after"])
        e.check(line: 0)
        e.select(LineParser.parse(MarkedText(e.text), paragraphContaining: e.lineStart(1)).contentEnd)
        e.returnKey()
        e.type("x")
        expect(e.checklist == ["[ ] b", "Done", "[x] a", "x", "", "after"])
        // Open, too.
        let f = Editor.smart(["[ ] a", "[ ] b"])
        f.check(line: 0)
        f.toggleFold(atParagraph: f.lineStart(1))
        f.select(LineParser.parse(MarkedText(f.text), paragraphContaining: f.lineStart(1)).contentEnd)
        f.returnKey()
        f.type("x")
        expect(f.checklist == ["[ ] b", "Done", "[x] a", "x", ""])
    }

    func indentingTheLineAfterADoneSectionKeepsItOut() {
        let e = Editor.smart(["[ ] a", "[ ] b", "after"])
        e.check(line: 0)
        e.select(e.lineStart(3) + 2)
        e.tab()
        expect(e.checklist == ["[ ] b", "Done", "[x] a", "", "\tafter"])
        expect(e.doneSections.count == 1 && NSMaxRange(e.view.v1(e.doneSections[0].range)) == e.lineStart(3))
        // The section stays collapsed, and the caret stays in the text.
        expect(e.foldedRanges.contains { NSLocationInRange(e.lineStart(2), $0) })
        expect(e.caret == e.lineStart(4) + 3)
    }

    func clickingADoneItemLeavesTheCaretBe() {
        let e = Editor.smart(["[ ] a", "[ ] b", "after"])
        e.check(line: 0)
        e.toggleFold(atParagraph: e.lineStart(1))
        e.select(e.lineStart(3) + 2)
        // While the button is down, and when it comes up, the caret doesn't go onto the item.
        e.view.isTrackingClick = true
        e.view.setSelectedRanges([NSValue(range: e.view.v2(NSRange(location: e.lineStart(2) + 5, length: 0)))], affinity: .downstream, stillSelecting: true)
        expect(e.caret == e.lineStart(3) + 2)
        e.view.setSelectedRanges([NSValue(range: e.view.v2(NSRange(location: e.lineStart(2) + 5, length: 0)))], affinity: .downstream, stillSelecting: false)
        expect(e.caret == e.lineStart(3) + 2)
        // Dragging across its text still selects it.
        e.view.setSelectedRanges([NSValue(range: e.view.v2(NSRange(location: e.lineStart(2) + 4, length: 1)))], affinity: .downstream, stillSelecting: true)
        expect(e.view.selectedRange() == e.view.v2(NSRange(location: e.lineStart(2) + 4, length: 1)))
        e.view.isTrackingClick = false
    }
}

@MainActor let smartChecklistChecks: [(String, () throws -> Void)] = [
    ("SmartChecklistTests.returnAtTheEndOfADoneHeaderStartsALineBelowTheSection", { SmartChecklistTests().returnAtTheEndOfADoneHeaderStartsALineBelowTheSection() }),
    ("SmartChecklistTests.indentingTheLineAfterADoneSectionKeepsItOut", { SmartChecklistTests().indentingTheLineAfterADoneSectionKeepsItOut() }),
    ("SmartChecklistTests.clickingADoneItemLeavesTheCaretBe", { SmartChecklistTests().clickingADoneItemLeavesTheCaretBe() }),
    ("SmartChecklistTests.checkingMovesAnItemToACollapsedDoneSection", { try SmartChecklistTests().checkingMovesAnItemToACollapsedDoneSection() }),
    ("SmartChecklistTests.laterItemsGoToTheEndOfTheDoneSection", { SmartChecklistTests().laterItemsGoToTheEndOfTheDoneSection() }),
    ("SmartChecklistTests.checkingChecksEverythingUnderAnItem", { SmartChecklistTests().checkingChecksEverythingUnderAnItem() }),
    ("SmartChecklistTests.aCheckedChildLeavesACopyOfItsParent", { try SmartChecklistTests().aCheckedChildLeavesACopyOfItsParent() }),
    ("SmartChecklistTests.checkingACopyChecksItsItem", { SmartChecklistTests().checkingACopyChecksItsItem() }),
    ("SmartChecklistTests.uncheckingMovesAnItemBack", { SmartChecklistTests().uncheckingMovesAnItemBack() }),
    ("SmartChecklistTests.uncheckingUnderACheckedItemUnchecksItToo", { SmartChecklistTests().uncheckingUnderACheckedItemUnchecksItToo() }),
    ("SmartChecklistTests.theDoneSectionCanOnlyBeReadAndUnchecked", { SmartChecklistTests().theDoneSectionCanOnlyBeReadAndUnchecked() }),
    ("SmartChecklistTests.doneMenuUnchecksOrDeletesEverything", { try SmartChecklistTests().doneMenuUnchecksOrDeletesEverything() }),
    ("SmartChecklistTests.aDoneSectionStaysWithTheSecondHalfOfASplitGroup", { SmartChecklistTests().aDoneSectionStaysWithTheSecondHalfOfASplitGroup() }),
    ("SmartChecklistTests.groupsThatMeetShareOneDoneSection", { SmartChecklistTests().groupsThatMeetShareOneDoneSection() }),
    ("SmartChecklistTests.itemsUnderPlainTextHaveTheirOwnIndentedDoneSection", { SmartChecklistTests().itemsUnderPlainTextHaveTheirOwnIndentedDoneSection() }),
    ("SmartChecklistTests.movingLinesKeepsTheDoneSectionWithItsGroup", { SmartChecklistTests().movingLinesKeepsTheDoneSectionWithItsGroup() }),
    ("SmartChecklistTests.aDoneSectionOnItsOwnCanBeMoved", { SmartChecklistTests().aDoneSectionOnItsOwnCanBeMoved() }),
    ("SmartChecklistTests.doneSectionsAreSavedAndLoaded", { try SmartChecklistTests().doneSectionsAreSavedAndLoaded() }),
    ("SmartChecklistTests.turningItOffTakesDoneSectionsApart", { SmartChecklistTests().turningItOffTakesDoneSectionsApart() }),
    ("SmartChecklistTests.turningItOnPutsCheckedItemsAway", { SmartChecklistTests().turningItOnPutsCheckedItemsAway() }),
    ("SmartChecklistTests.pastedCopiesGetTheirOwnIDs", { try SmartChecklistTests().pastedCopiesGetTheirOwnIDs() }),
    ("SmartChecklistTests.typingACheckedItemPutsItAway", { SmartChecklistTests().typingACheckedItemPutsItAway() }),
    ("SmartChecklistTests.typingAfterADoneSectionAtTheEndOfTheNote", { SmartChecklistTests().typingAfterADoneSectionAtTheEndOfTheNote() }),
    ("SmartChecklistTests.wordRightStopsBeforeTheDoneSection", { SmartChecklistTests().wordRightStopsBeforeTheDoneSection() }),
    ("SmartChecklistTests.theCaretStaysOffDoneItems", { SmartChecklistTests().theCaretStaysOffDoneItems() }),
    ("SmartChecklistTests.deleteAtTheEndOfTheHeaderDeletesTheSection", { SmartChecklistTests().deleteAtTheEndOfTheHeaderDeletesTheSection() }),
    ("SmartChecklistTests.deleteOnTheEmptyLineAfterADoneSectionGoesToItsHeader", { SmartChecklistTests().deleteOnTheEmptyLineAfterADoneSectionGoesToItsHeader() }),
    ("SmartChecklistTests.theDeleteButtonDeletesAnItemAndWhatsUnderIt", { SmartChecklistTests().theDeleteButtonDeletesAnItemAndWhatsUnderIt() }),
    ("SmartChecklistTests.checkedItemsStayPutWithTheSettingOff", { SmartChecklistTests().checkedItemsStayPutWithTheSettingOff() }),
]
