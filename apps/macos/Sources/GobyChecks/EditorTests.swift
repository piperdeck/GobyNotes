import AppKit
@testable import GobyCore
@testable import GobyKit

/// Each part of what an editor saves, in formatVersion 1's form, for checks. (The app reads them all at once, with
/// `savedContent`.)
extension NoteTextView {
    var v1Content: Note { savedContent.version1 }
    /// The saved text, with each tag spelled out as `#name`.
    var plainText: String { v1Content.textWithTags }
    var boldSpans: [Span] { v1Content.bold }
    var italicSpans: [Span] { v1Content.italic }
    var strikethroughSpans: [Span] { v1Content.strikethrough }
    var highlightSpans: [Highlight] { v1Content.highlights }
    var links: [NoteLink] { v1Content.links }
    var images: [NoteImage] { v1Content.images }
    var widgets: [NoteWidget] { v1Content.widgets }
    var tables: [NoteTable] { v1Content.tables }
    var stamps: [NoteStamp] { v1Content.stamps }
    var anchors: [NoteAnchor] { v1Content.anchors }
}

extension Note {
    /// `text` with each tag written out as `#name` (other offsets aren't moved).
    var textWithTags: String {
        let out = NSMutableString(string: text)
        for tag in tagObjects.sorted(by: { $0.location > $1.location })
        where tag.location < out.length && out.character(at: tag.location) == 0xFFFC {
            out.replaceCharacters(in: NSRange(location: tag.location, length: 1), with: "#" + tag.name)
        }
        return out as String
    }

    /// `note`, in formatVersion 1's form with its tags as `#name` text, as a file saved before tags were objects is read.
    init(taggedVersion1 note: Note) {
        self.init(version1: note)
        makeTagsFromText()
    }
}

/// For checks written against formatVersion 1's text, with marks and markers in it.
extension NoteDocument {
    /// `s` in formatVersion 1's form: each moved style written into the text as its marker or heading marks, and no
    /// `.stLineStyle`.
    static func markedUp(_ s: NSAttributedString) -> NSMutableAttributedString {
        let out = NSMutableAttributedString(attributedString: s)
        let ns = s.string as NSString
        for (at, text, style) in marks(of: s).reversed() {
            var attrs = at < ns.length ? s.attributes(at: at, effectiveRange: nil) : [:]
            for key in [NSAttributedString.Key.attachment, .stBold, .stItalic, .stStrikethrough, .stHighlight, .link] { attrs[key] = nil }
            out.insert(NSAttributedString(string: text, attributes: attrs), at: at)
            // A numbered item's options go back into its widget.
            if style.stored.marker == .numbered {
                out.addAttribute(.attachment, value: NumlistAttachment(style.numlistBlock), range: NSRange(location: at, length: 1))
            }
        }
        out.removeAttribute(.stLineStyle, range: NSRange(location: 0, length: out.length))
        return out
    }

    /// Where `markedUp` writes each moved style into `s`'s text, in order: past the line's tabs.
    static func marks(of s: NSAttributedString) -> [(at: Int, text: String, style: LineStyleValue)] {
        let ns = s.string as NSString
        var starts = Array(ns.paragraphs()).map(\.location)
        if ns.length == 0 || LineParser.isNewline(ns.character(at: ns.length - 1)) { starts.append(ns.length) }
        return starts.compactMap { start in
            guard let value = s.lineStyle(atParagraph: start) else { return nil }
            let stored = value.stored
            let text: String
            if stored.heading > 0 {
                text = String(repeating: "#", count: stored.heading) + " "
            } else if let marker = stored.marker {
                text = marker.text
            } else {
                return nil
            }
            var at = start
            while at < ns.length, ns.character(at: at) == 0x09 { at += 1 }
            return (at, text, value)
        }
    }
}

extension NoteTextView {
    var markedText: String { NoteDocument.markedUp(ownedStorage).string }

    /// `location` in the editor's text, counted in `markedText`.
    func v1(_ location: Int) -> Int {
        NoteDocument.marks(of: ownedStorage).reduce(location) { $1.at <= location ? $0 + ($1.text as NSString).length : $0 }
    }

    /// `location` in `markedText`, where it starts something (a paragraph, a range): before the marks there.
    func v1Start(_ location: Int) -> Int {
        NoteDocument.marks(of: ownedStorage).reduce(location) { $1.at < location ? $0 + ($1.text as NSString).length : $0 }
    }

    /// `range` in `markedText`: from before any marks at its start to before any at its end.
    func v1(_ range: NSRange) -> NSRange {
        let start = v1Start(range.location)
        return NSRange(location: start, length: v1Start(NSMaxRange(range)) - start)
    }

    /// `location` in `markedText`, counted in the editor's text (inside marks, where they'd be).
    func v2(_ location: Int) -> Int {
        var shift = 0
        for mark in NoteDocument.marks(of: ownedStorage) {
            let at = mark.at + shift, n = (mark.text as NSString).length
            if location >= at + n { shift += n } else if location > at { return mark.at } else { break }
        }
        return location - shift
    }

    /// The marker's box on the line holding `location` (counted in `markedText`).
    func markerBox(at location: Int) -> NSRect? {
        noteLayoutManager.markerRect(for: LineParser.parse(ownedStorage, paragraphContaining: v2(location)))
    }

    /// `range` in `markedText`, counted in the editor's text.
    func v2(_ range: NSRange) -> NSRange {
        let start = v2(range.location)
        return NSRange(location: start, length: v2(NSMaxRange(range)) - start)
    }
}

/// Drives a NoteTextView the way the keyboard would, one "event" (undo group) per keystroke.
@MainActor
final class Editor: NSObject, NSTextViewDelegate {
    var undo: UndoManager { view.undoManager! }
    let view = NoteTextView(frame: NSRect(x: 0, y: 0, width: 320, height: 400))

    override init() {
        super.init()
        view.delegate = self
    }


    /// The text in formatVersion 1's form (headings' marks and markers written in), as most checks were written for;
    /// `caret`, `select` and `attribute` count in it too.
    var text: String { view.markedText }
    var caret: Int { v1(view.selectedRange().location) }
    func v1(_ location: Int) -> Int { view.v1(location) }
    func v2(_ location: Int) -> Int { view.v2(location) }

    // Folding, counted in `text`.
    func toggleFold(atParagraph location: Int, recursive: Bool = false) {
        view.toggleFold(atParagraph: v2(location), recursive: recursive)
    }
    var foldedRanges: [NSRange] { view.foldedRanges.map(view.v1) }
    var collapsedParagraphs: [Int] { view.collapsedParagraphs.map(view.v1Start) }

    func event(_ body: () -> Void) {
        undo.beginUndoGrouping()
        body()
        // An edit of the view's own settles just after it in the app.
        if view.settlingScheduled { view.settleNativeEdits() }
        undo.endUndoGrouping()
    }

    func type(_ s: String) {
        for ch in s {
            if ch == "\n" { press(#selector(NSResponder.insertNewline(_:))); continue }
            event { view.insertText(String(ch), replacementRange: NSRange(location: NSNotFound, length: 0)) }
        }
    }

    func press(_ selector: Selector) {
        event { view.doCommand(by: selector) }
    }

    func tab() { press(#selector(NSResponder.insertTab(_:))) }
    func backtab() { press(#selector(NSResponder.insertBacktab(_:))) }
    func backspace() { press(#selector(NSResponder.deleteBackward(_:))) }
    func returnKey() { press(#selector(NSResponder.insertNewline(_:))) }

    func select(_ location: Int, _ length: Int = 0) {
        let start = v2(location)
        view.setSelectedRange(NSRange(location: start, length: v2(location + length) - start))
    }

    func attribute(_ key: NSAttributedString.Key, at index: Int) -> Any? {
        view.textStorage!.attribute(key, at: v2(index), effectiveRange: nil)
    }

    // What widgets show, kept by the layout manager beside the text (as `Any?`, like `attribute`).
    func numberHighlight(at index: Int) -> Any? {
        view.noteLayoutManager.numberHighlights.first { NSLocationInRange(index, $0.range) }?.sums
    }
    func mathTerm(at index: Int) -> Any? {
        view.noteLayoutManager.mathTerms.first { NSLocationInRange(index, $0.range) }?.isPlaceholder
    }
    func mathAnswer(at index: Int) -> Any? { view.noteLayoutManager.mathAnswers[index] }
}

@MainActor
struct ListShortcutTests {
    func asteriskSpaceStartsBullet() {
        let e = Editor()
        e.type("* hello")
        expect(e.text == "• hello")
    }

    func dashBracketStartsChecklist() {
        let e = Editor()
        e.type("-[buy milk")
        expect(e.text == "[ ] buy milk")
    }

    func dashSpaceBracketStartsChecklist() {
        let e = Editor()
        e.type("- [eggs")
        expect(e.text == "[ ] eggs")
    }

    /// An empty line given a checkbox (by `-[`, or Return after an item) is laid out with its text past the box straight
    /// away, and its box doesn't move once something's typed there.
    func emptyItemIsLaidOutAtOnce() {
        for typed in ["note\n-[", "-[task\n"] {
            let e = Editor()
            e.type(typed)
            let lm = e.view.layoutManager!, container = e.view.textContainer!
            lm.ensureLayout(for: container)
            let shown = lm.extraLineFragmentUsedRect.minX
            lm.invalidateLayout(forCharacterRange: NSRange(location: 0, length: e.view.string.utf16.count), actualCharacterRange: nil)
            lm.ensureLayout(for: container)
            expect(shown == lm.extraLineFragmentUsedRect.minX && shown > 0)
            // And its box stays put once something's typed.
            let empty = e.view.noteLayoutManager.trailingMarkerRect()
            e.type("x")
            lm.ensureLayout(for: container)
            let typed = e.view.noteLayoutManager.markerRect(for: e.view.linePrefix(containing: e.view.string.utf16.count))
            expect(empty != nil && empty == typed)
        }
        // On an empty line with lines after it, too: its box doesn't move up once typed into.
        for (typed, next) in [("note", "more"), ("-[task", "more"), ("# Title", "more"), ("note", "## Heading")] {
            let e = Editor()
            e.type(typed + "\n" + next)
            let nextText = next.replacingOccurrences(of: "## ", with: "")
            e.view.setSelectedRange(NSRange(location: (e.view.string as NSString).range(of: nextText).location, length: 0))
            e.returnKey()
            e.view.setSelectedRange(NSRange(location: e.view.selectedRange().location - 1, length: 0))
            e.type("-[")
            let lm = e.view.noteLayoutManager
            let line = { e.view.linePrefix(containing: e.view.selectedRange().location) }
            lm.ensureLayout(for: e.view.textContainer!)
            let empty = lm.markerRect(for: line())
            e.type("x")
            lm.ensureLayout(for: e.view.textContainer!)
            expect(empty != nil && empty == lm.markerRect(for: line()))
        }
        // Made by Return at the end of the line above a heading.
        for heading in ["# Big", "## Heading"] {
            let e = Editor()
            e.type("note\n" + heading)
            e.view.setSelectedRange(NSRange(location: 4, length: 0))
            e.returnKey()
            e.type("-[")
            let lm = e.view.noteLayoutManager
            let line = { e.view.linePrefix(containing: e.view.selectedRange().location) }
            lm.ensureLayout(for: e.view.textContainer!)
            let empty = lm.markerRect(for: line())
            e.type("x")
            lm.ensureLayout(for: e.view.textContainer!)
            expect(empty != nil && empty == lm.markerRect(for: line()))
        }
    }

    func markdownHabitsAreForgiven() {
        let e = Editor()
        e.type("-[ ] task")
        expect(e.text == "[ ] task")
        let f = Editor()
        f.type("-[] task")
        expect(f.text == "[ ] task")
        let g = Editor()
        g.type("-[x] done")
        expect(g.text == "[ ] x] done")
    }

    func shortcutsOnlyApplyAtLineStart() {
        let e = Editor()
        e.type("a * b -[c")
        expect(e.text == "a * b -[c]")  // the "[" closes itself, but no checklist
    }

    func undoRestoresTypedShortcut() {
        let e = Editor()
        e.type("* ")
        expect(e.text == "• ")
        e.undo.undo()
        expect(e.text == "* ")
    }

    func bulletCanBecomeChecklist() {
        let e = Editor()
        e.type("* -[x")
        expect(e.text == "[ ] x")
    }
}

@MainActor
struct ReturnKeyTests {
    func returnContinuesBullets() {
        let e = Editor()
        e.type("* a\nb")
        expect(e.text == "• a\n• b")
    }

    func returnAfterCheckedItemAddsUncheckedItem() {
        let e = Editor()
        e.type("-[done")
        e.event { e.view.toggleChecked(nil) }
        e.type("\nnext")
        expect(e.text == "[x] done\n[ ] next")
    }

    func returnOnEmptyItemEndsList() {
        let e = Editor()
        e.type("* a\n\nplain")
        expect(e.text == "• a\nplain")
    }

    func returnOnEmptyNestedItemOutdents() {
        let e = Editor()
        e.type("* a\n")
        e.tab()
        expect(e.text == "• a\n\t• ")
        e.returnKey()
        expect(e.text == "• a\n• ")
    }

    func returnKeepsIndentOfPlainLines() {
        let e = Editor()
        e.type("x")
        e.tab()
        e.type("\ny")
        expect(e.text == "\tx\n\ty")
    }

    func returnSplitsItemInTheMiddle() {
        let e = Editor()
        e.type("* abcd")
        e.select(4)
        e.returnKey()
        expect(e.text == "• ab\n• cd")
        expect(e.caret == 7)
    }
}

@MainActor
struct CaretTests {
    func typingMidLineKeepsCaretInPlace() {
        let e = Editor()
        e.type("hello world")
        e.select(2)
        e.type("X")
        expect(e.text == "heXllo world")
        expect(e.caret == 3)
        e.backspace()
        expect(e.text == "hello world")
        expect(e.caret == 2)
    }

    func typingMidItemKeepsCaretInPlace() {
        let e = Editor()
        e.type("* one\ntwo\nthree")
        e.select(9)
        e.type("X")
        expect(e.text == "• one\n• tXwo\n• three")
        expect(e.caret == 10)
    }
}

@MainActor
struct MoveLineTests {
    func optionArrowsMoveCaretLine() {
        let e = Editor()
        e.load("a\nbb\nc")
        e.select(4)
        e.press(#selector(NoteTextView.moveLinesUp(_:)))
        expect(e.text == "bb\na\nc")
        expect(e.caret == 2)
        e.press(#selector(NoteTextView.moveLinesDown(_:)))
        e.press(#selector(NoteTextView.moveLinesDown(_:)))
        expect(e.text == "a\nc\nbb")
        expect(e.caret == 6)
        e.undo.undo()
        expect(e.text == "a\nbb\nc")
        e.undo.redo()
        e.press(#selector(NoteTextView.moveLinesDown(_:)))
        expect(e.text == "a\nc\nbb")
    }

    func movesEverySelectedLineAndKeepsFormatting() {
        let e = Editor()
        e.load("x\na\nb\ny")
        e.select(2, 1)
        e.press(#selector(NoteTextView.toggleBold(_:)))
        e.select(2, 4)          // "a\nb\n": the trailing newline doesn't take "y" along
        e.press(#selector(NoteTextView.moveLinesUp(_:)))
        expect(e.text == "a\nb\nx\ny")
        expect(e.view.selectedRange() == NSRange(location: 0, length: 4))
        expect(e.attribute(.stBold, at: 0) != nil)
        e.press(#selector(NoteTextView.moveLinesDown(_:)))
        e.press(#selector(NoteTextView.moveLinesDown(_:)))
        expect(e.text == "x\ny\na\nb")
        expect(e.view.selectedRange() == NSRange(location: 4, length: 3))
        expect(e.attribute(.stBold, at: 4) != nil)
    }

    private func up(_ e: Editor) { e.press(#selector(NoteTextView.moveLinesUp(_:))) }
    private func down(_ e: Editor) { e.press(#selector(NoteTextView.moveLinesDown(_:))) }

    func movingALineTakesItsNestedLines() {
        let e = Editor()
        e.load("A\n\ta1\n\t\ta2\nB")
        e.select(0)
        down(e)
        expect(e.text == "B\nA\n\ta1\n\t\ta2")
        expect(e.caret == 2)
        up(e)
        expect(e.text == "A\n\ta1\n\t\ta2\nB")
        expect(e.caret == 0)
    }

    func movingNeverLandsBetweenASiblingAndItsNestedLines() {
        let e = Editor()
        e.load("A\n\ta1\nB\nC\n\tc1")
        // B goes up over A and a1 together, not between them.
        e.select((e.text as NSString).range(of: "B").location)
        up(e)
        expect(e.text == "B\nA\n\ta1\nC\n\tc1")
        // And back down over them again, then over C and c1.
        down(e)
        expect(e.text == "A\n\ta1\nB\nC\n\tc1")
        down(e)
        expect(e.text == "A\n\ta1\nC\n\tc1\nB")
        e.undo.undo()
        expect(e.text == "A\n\ta1\nB\nC\n\tc1")
    }

    func nestedLinesHopOverDeeperSiblingsOfTheirOwn() {
        let e = Editor()
        e.load("P\n\tp1\n\t\tp1a\n\tp2")
        e.select((e.text as NSString).range(of: "p2").location)
        up(e)
        expect(e.text == "P\n\tp2\n\tp1\n\t\tp1a")
        down(e)
        expect(e.text == "P\n\tp1\n\t\tp1a\n\tp2")
    }

    func indentingTakesNestedLines() {
        let e = Editor()
        e.load("• A\n\t• a1\n\t\t• a2\n• B")
        e.select(2)
        e.press(#selector(NSResponder.insertTab(_:)))
        expect(e.text == "\t• A\n\t\t• a1\n\t\t\t• a2\n• B")
        e.press(#selector(NSResponder.insertBacktab(_:)))
        expect(e.text == "• A\n\t• a1\n\t\t• a2\n• B")
        // Outdenting a nested line takes its own nested lines, not its siblings.
        e.load("A\n\ta1\n\t\ta2\n\ta3")
        e.select((e.text as NSString).range(of: "a1").location)
        e.press(#selector(NSResponder.insertBacktab(_:)))
        expect(e.text == "A\na1\n\ta2\n\ta3")
    }

    func indentingStopsWhenANestedLineIsAsDeepAsItGoes() {
        let e = Editor()
        // Each line nested one level under the one before, down to the deepest level.
        let chain = (0...LineParser.maxIndent).map { String(repeating: "\t", count: $0) + "a\($0)" }.joined(separator: "\n")
        e.load(chain)
        e.select(0)
        e.press(#selector(NSResponder.insertTab(_:)))
        expect(e.text == chain)
    }
}

@MainActor
struct IndentTests {
    func tabIndentsAndShiftTabOutdents() {
        let e = Editor()
        e.type("* a")
        e.tab()
        expect(e.text == "\t• a")
        expect(e.caret == 4)
        e.tab()
        expect(e.text == "\t\t• a")
        e.backtab()
        e.backtab()
        expect(e.text == "• a")
        expect(e.caret == 3)
    }

    func tabIndentsEverySelectedLine() {
        let e = Editor()
        e.type("* a\nb\nc")
        e.select(0, e.text.utf16.count)
        e.tab()
        expect(e.text == "\t• a\n\t• b\n\t• c")
    }

    func tabWorksAnywhereInTheLine() {
        let e = Editor()
        e.type("hello")
        e.select(2)
        e.tab()
        expect(e.text == "\thello")
        expect(e.caret == 3)
    }
}

@MainActor
struct DeleteAndCaretTests {
    func backspaceAtItemStartRemovesIndentThenMarker() {
        let e = Editor()
        e.type("* a")
        e.tab()
        e.select(1)  // inside "\t• "
        expect(e.caret == 3)  // snapped to content start
        e.backspace()
        expect(e.text == "• a")
        e.backspace()
        expect(e.text == "a")
    }

    func caretCannotLandInsideMarker() {
        let e = Editor()
        e.type("-[task")
        e.select(0)
        expect(e.caret == 4)
        e.select(2)
        expect(e.caret == 4)
    }

    func moveLeftFromItemStartGoesToPreviousLine() {
        let e = Editor()
        e.type("ab\n* c")
        e.select(5)
        e.press(#selector(NSResponder.moveLeft(_:)))
        expect(e.caret == 2)
    }

    func forwardDeleteJoinsWithoutMarker() {
        let e = Editor()
        e.type("a\n* b")
        e.select(1)
        e.press(#selector(NSResponder.deleteForward(_:)))
        expect(e.text == "ab")
    }
}

@MainActor
struct FormattingTests {
    func boldSelection() {
        let e = Editor()
        e.type("hello world")
        e.select(0, 5)
        e.event { e.view.toggleBold(nil) }
        expect(e.view.boldSpans == [Span(0, 5)])
        let font = e.attribute(.font, at: 0) as! NSFont
        expect(font.fontDescriptor.symbolicTraits.contains(.bold))
        let plain = e.attribute(.font, at: 6) as! NSFont
        expect(!plain.fontDescriptor.symbolicTraits.contains(.bold))
        e.event { e.view.toggleBold(nil) }
        expect(e.view.boldSpans.isEmpty)
    }

    func typingWithItalicOn() {
        let e = Editor()
        e.type("a")
        e.event { e.view.toggleItalic(nil) }
        e.type("bc")
        expect(e.view.italicSpans == [Span(1, 2)])
        let font = e.attribute(.font, at: 2) as! NSFont
        expect(font.fontDescriptor.symbolicTraits.contains(.italic))
    }

    func returnEndsBoldAndItalic() {
        let e = Editor()
        e.event { e.view.toggleBold(nil) }
        e.event { e.view.toggleItalic(nil) }
        e.type("* loud\nquiet")
        expect(e.text == "• loud\n• quiet")
        expect(e.view.boldSpans == [Span(2, 4)])
        expect(e.view.italicSpans == [Span(2, 4)])
        let font = e.attribute(.font, at: 10) as! NSFont
        expect(font.fontDescriptor.symbolicTraits.intersection([.bold, .italic]).isEmpty)
    }

    func boldToggleIgnoresMarkers() {
        let e = Editor()
        e.type("* item")
        e.select(2, 4)
        e.event { e.view.toggleBold(nil) }
        // Selecting the whole line including the marker should read as "already bold".
        expect(e.view.isApplied(.stBold, in: [NSRange(location: 0, length: 6)]))
        e.select(0, 6)
        e.event { e.view.toggleBold(nil) }
        expect(e.view.boldSpans.isEmpty)
    }

    func fontSizeChangeKeepsBold() {
        let e = Editor()
        e.type("hi there")
        e.select(0, 2)
        e.event { e.view.toggleBold(nil) }
        e.view.style = NoteStyle(fontSize: 24)
        let bold = e.attribute(.font, at: 0) as! NSFont
        let plain = e.attribute(.font, at: 4) as! NSFont
        expect(bold.pointSize == 24 && bold.fontDescriptor.symbolicTraits.contains(.bold))
        expect(plain.pointSize == 24 && !plain.fontDescriptor.symbolicTraits.contains(.bold))
    }

    /// The archive preview swaps notes of different sizes in one view. The view must end up
    /// sized to the new note in the new style, or the old note's last line can linger.
    func replacingContentWithNewStyleResizesAndRepaints() {
        let e = Editor()
        let long = (1...30).map { "• long line \($0)" }.joined(separator: "\n")
        e.view.setContent(NoteDocument.attributedString(text: long, bold: [], italic: []), style: NoteStyle(fontSize: 14))
        let tallHeight = e.view.frame.height
        e.view.display()
        e.view.setContent(NoteDocument.attributedString(text: "short\nnote", bold: [], italic: []), style: NoteStyle(fontSize: 16))
        let lm = e.view.layoutManager!, tc = e.view.textContainer!
        let used = lm.usedRect(for: tc).height + e.view.textContainerInset.height * 2
        expect(e.view.frame.height < tallHeight)
        expect(abs(e.view.frame.height - used) < 1)
        expect((e.attribute(.font, at: 0) as! NSFont).pointSize == 16)
    }

    func checkedItemsAreDimmedAndMarkersHidden() {
        let e = Editor()
        e.type("-[done")
        e.event { e.view.toggleChecked(nil) }
        // The marker isn't in the text: it's drawn before it.
        expect(e.view.string == "done")
        expect(e.attribute(.stLineMarker, at: 4) as? Int == Marker.checked.rawValue)
        expect(e.attribute(.foregroundColor, at: 5) as? NSColor == Theme.checkedText)
    }

    func splitOffParagraphIsRestyled() {
        let e = Editor()
        e.type("* abcd")
        e.select(4)
        e.event { e.view.insertText("\n", replacementRange: NSRange(location: NSNotFound, length: 0)) }
        expect(e.text == "• ab\ncd")
        expect(e.caret == 5)
        let para = e.attribute(.paragraphStyle, at: 5) as! NSParagraphStyle
        expect(para.headIndent == 0)
        let first = e.attribute(.paragraphStyle, at: 2) as! NSParagraphStyle
        expect(first.headIndent == e.view.style.markerWidth)
    }

    func undoRestoresStyling() {
        let e = Editor()
        e.type("-[task")
        e.select(0, e.text.utf16.count)
        e.event { e.view.toggleBold(nil) }
        e.view.style = NoteStyle(fontSize: 20)
        e.undo.undo()
        let font = e.attribute(.font, at: 5) as! NSFont
        expect(font.pointSize == 20 && !font.fontDescriptor.symbolicTraits.contains(.bold))
        expect(e.view.boldSpans.isEmpty)
        expect(e.attribute(.stLineMarker, at: 4) != nil)
    }

    func nestedItemsHangIndent() {
        let e = Editor()
        e.type("* a")
        e.tab()
        let para = e.attribute(.paragraphStyle, at: 3) as! NSParagraphStyle
        let style = e.view.style
        expect(para.headIndent == style.indentWidth + style.markerWidth)
    }

    func toggleCheckedFromMenu() {
        let e = Editor()
        e.type("-[a\nb")
        e.select(0, e.text.utf16.count)
        e.event { e.view.toggleChecked(nil) }
        expect(e.text == "[x] a\n[x] b")
        e.event { e.view.toggleChecked(nil) }
        expect(e.text == "[ ] a\n[ ] b")
    }

    func toggleCheckedWithChildrenSetsNestedBoxes() {
        let e = Editor()
        let start = "[ ] a\n\t[ ] b\n\t\t[x] c\n\t• d\n\t\t[ ] e\n[ ] f\n\t[ ] g"
        e.load(start)
        e.select(0)
        e.event { e.view.toggleCheckedWithChildren(nil) }
        expect(e.text == "[x] a\n\t[x] b\n\t\t[x] c\n\t• d\n\t\t[x] e\n[ ] f\n\t[ ] g")
        // From a nested item: only its own subtree changes.
        e.select(7)
        e.event { e.view.toggleCheckedWithChildren(nil) }
        expect(e.text == "[x] a\n\t[ ] b\n\t\t[ ] c\n\t• d\n\t\t[x] e\n[ ] f\n\t[ ] g")
        e.undo.undo()
        expect(e.text == "[x] a\n\t[x] b\n\t\t[x] c\n\t• d\n\t\t[x] e\n[ ] f\n\t[ ] g")
    }

    func checklistMenuToggles() {
        let e = Editor()
        e.type("a\nb")
        e.select(0, 3)
        e.event { e.view.toggleChecklist(nil) }
        expect(e.text == "[ ] a\n[ ] b")
        e.event { e.view.toggleBulletList(nil) }
        expect(e.text == "• a\n• b")
        e.event { e.view.toggleBulletList(nil) }
        expect(e.text == "a\nb")
    }
}

@MainActor
struct PasteTests {
    func markdownListsBecomeMarkers() {
        let e = Editor()
        e.event { e.view.insertPasted(NSMutableAttributedString(string: "- a\n  - b\n    * c\n- [ ] d\n* [x] e\nplain - text")) }
        expect(e.text == "• a\n\t• b\n\t\t• c\n[ ] d\n[x] e\nplain - text")
    }

    func pasteIntoListItemStripsDuplicateMarker() {
        let e = Editor()
        e.type("* ")
        e.event { e.view.insertPasted(NSMutableAttributedString(string: "- one\n- two")) }
        expect(e.text == "• one\n• two")
    }

    func pasteMidLineKeepsFirstLineLiteral() {
        let e = Editor()
        e.type("x ")
        e.event { e.view.insertPasted(NSMutableAttributedString(string: "- one")) }
        expect(e.text == "x - one")
    }

    func richTextIsReducedToBoldAndItalic() {
        let bold = NSFont.boldSystemFont(ofSize: 30)
        let source = NSMutableAttributedString(string: "Big", attributes: [
            .font: bold, .foregroundColor: NSColor.red, .underlineStyle: 1, .link: URL(string: "https://example.com")!,
        ])
        source.append(NSAttributedString(string: "\r\nnext\u{FFFC}"))
        let clean = NoteDocument.sanitized(source)
        expect(clean.string == "Big\nnext")
        let attrs = clean.attributes(at: 0, effectiveRange: nil)
        expect(attrs[.stBold] != nil)
        expect(attrs[.foregroundColor] == nil && attrs[.link] == nil && attrs[.underlineStyle] == nil)
        expect(attrs[.font] == nil)
    }

    func copyIsMarkdown() throws {
        let e = Editor()
        e.type("Trip\n-[book cabin")
        e.event { e.view.toggleChecked(nil) }
        e.type("\ncall sam\n")
        e.tab()
        e.type("* bring map")
        e.select(0, e.text.utf16.count)
        let pb = NSPasteboard(name: NSPasteboard.Name("goby-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.declareTypes([.rtf, .string], owner: nil)
        expect(e.view.writeSelection(to: pb, type: .string))
        expect(e.view.writeSelection(to: pb, type: .rtf))
        expect(pb.string(forType: .string) == "Trip\n- [x] book cabin\n- [ ] call sam\n\t- bring map")
        // Pasting the Markdown back gives the same note.
        let f = Editor()
        f.event { f.view.insertPasted(try! require(NoteDocument.read(from: pb, type: .rtf))) }
        expect(f.text == e.text)
        // A selection inside a line has no marker to rewrite.
        e.select(9, 4)
        expect(e.view.writeSelection(to: pb, type: .string))
        expect(pb.string(forType: .string) == "book")
    }

    func undoingAPasteGivesItsPlainTextFirst() {
        let markdown = "**one** and [two](https://example.com)"
        let e = Editor()
        e.event { e.view.insertPasted(NSMutableAttributedString(string: markdown), isPlain: true) }
        expect(e.text == "one and \u{FFFC}")
        expect(e.undo.undoActionName == "Paste Formatting")
        e.undo.undo()
        expect(e.text == markdown)
        expect(e.undo.undoActionName == "Paste")
        e.undo.undo()
        expect(e.text == "")
        e.undo.redo()
        e.undo.redo()
        expect(e.text == "one and \u{FFFC}")
        // Text with nothing to format is one step.
        let f = Editor()
        f.event { f.view.insertPasted(NSMutableAttributedString(string: "one"), isPlain: true) }
        f.undo.undo()
        expect(f.text == "")
    }

    func copyRoundTripsBold() throws {
        let e = Editor()
        e.type("hello")
        e.select(0, 5)
        e.event { e.view.toggleBold(nil) }
        let pb = NSPasteboard(name: NSPasteboard.Name("goby-test-\(UUID().uuidString)"))
        pb.declareTypes([.rtf, .string], owner: nil)
        expect(e.view.writeSelection(to: pb, type: .rtf))
        expect(e.view.writeSelection(to: pb, type: .string))
        expect(pb.string(forType: .string) == "hello")
        let back = try require(NoteDocument.read(from: pb, type: .rtf))
        expect(NoteDocument.spans(of: .stBold, in: back) == [Span(0, 5)])
        pb.releaseGlobally()
    }
}

struct ModelTests {
    func paragraphStarts() {
        let s = "a\nb\nc" as NSString
        expect(LineParser.paragraphStarts(s, covering: NSRange(location: 0, length: 0)) == [0])
        expect(LineParser.paragraphStarts(s, covering: NSRange(location: 0, length: 5)) == [0, 2, 4])
        expect(LineParser.paragraphStarts(s, covering: NSRange(location: 0, length: 2)) == [0])
        let t = "a\n" as NSString
        expect(LineParser.paragraphStarts(t, covering: NSRange(location: 2, length: 0)) == [2])
        expect(LineParser.paragraphStarts(s, covering: NSRange(location: 5, length: 0)) == [4])
        expect(LineParser.paragraphStarts(t, covering: NSRange(location: 0, length: 2)) == [0])
        expect(LineParser.paragraphStarts("" as NSString, covering: NSRange(location: 0, length: 0)) == [0])
    }

    func titlesSkipMarkersAndBlankLines() {
        let note = Note(version1: Note(text: "\n\t• Groceries\n[ ] milk\n[x] eggs"))
        expect(note.title == "Groceries")
        expect(note.previewText == "Groceries  milk  eggs")
        expect(Note(version1: Note(text: "• \n\t\n")).isBlank)
    }

    func storeRoundTrip() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("goby-tests-\(UUID().uuidString)")
        defer { removeLibrary(dir) }
        let store = noteStore(dir)
        store.load()
        expect(store.isFirstLaunch)
        var note = Note(version1: Note(text: "hello", bold: [Span(0, 2)], fontSize: 18, frame: CGRect(x: 10, y: 20, width: 200, height: 150)))
        store.save(note)
        note.archivedAt = Date()
        let archived = Note(version1: Note(text: "old", archivedAt: Date()))
        store.save(archived)

        let reloaded = noteStore(dir)
        reloaded.load()
        expect(!reloaded.isFirstLaunch)
        expect(reloaded.openNotes.count == 1)
        expect(reloaded.archivedNotes.map(\.text) == ["old"])
        let loaded = try require(reloaded.note(note.id))
        expect(loaded.bold == [Span(0, 2)] && loaded.fontSize == 18 && loaded.frame?.width == 200)
        reloaded.delete(archived.id)
        let again = noteStore(dir)
        again.load()
        expect(again.archivedNotes.isEmpty)
    }
}

@MainActor
struct DashBulletTests {
    func dashSpaceStartsBullet() {
        let e = Editor()
        e.type("- milk\neggs")
        expect(e.text == "• milk\n• eggs")
    }

    func dashSpaceBracketStillStartsChecklist() {
        let e = Editor()
        e.type("- [ ] task")
        expect(e.text == "[ ] task")
        let f = Editor()
        f.type("- [x] done")
        // An item is never checked by typing (Piper, 2026-12-16).
        expect(f.text == "[ ] x] done")
    }

    func bracketLaterInDashBulletIsLiteral() {
        let e = Editor()
        e.type("- ")
        e.type("a")
        e.backspace()
        e.type("[")
        expect(e.text == "• []")
    }

    func undoRestoresDash() {
        let e = Editor()
        e.type("- ")
        e.undo.undo()
        expect(e.text == "- ")
    }
}

@MainActor
struct PairTests {
    func bracketsAndQuotesClose() {
        let e = Editor()
        e.type("f(")
        expect(e.text == "f()")
        expect(e.caret == 2)
        e.type("x")
        expect(e.text == "f(x)")
    }

    func typingCloserStepsOver() {
        let e = Editor()
        e.type("(a)")
        expect(e.text == "(a)")
        expect(e.caret == 3)
        e.type(")")
        expect(e.text == "(a))")  // a closer that wasn't auto-inserted is typed normally
    }

    /// With macOS's Smart Quotes on, quotes pair as curly ones, so macOS has nothing to replace
    /// (which used to leave the caret outside the pair).
    func smartQuotesPairCurly() {
        let e = Editor()
        e.view.isAutomaticQuoteSubstitutionEnabled = true
        let locale = Locale.current
        let open = locale.quotationBeginDelimiter ?? "“", close = locale.quotationEndDelimiter ?? "”"
        e.type("say \"")
        expect(e.text == "say \(open)\(close)" && e.caret == 5)
        expect(e.view.isAutomaticQuoteSubstitutionEnabled)
        e.type("hi\"")
        expect(e.text == "say \(open)hi\(close)" && e.caret == 8)
        // An empty pair goes with one Delete.
        e.type(" \"")
        e.backspace()
        expect(e.text == "say \(open)hi\(close) ")
        // Selected text is wrapped in them.
        e.select(5, 2)
        e.type("'")
        let single = (locale.alternateQuotationBeginDelimiter ?? "‘") + "hi" + (locale.alternateQuotationEndDelimiter ?? "’")
        expect(e.text.contains(single))
        // Code keeps straight ones.
        let f = Editor()
        f.view.isAutomaticQuoteSubstitutionEnabled = true
        f.type("`x ")
        f.type("\"")
        expect(f.text.contains("\"\""))
    }

    func quotesDontPairAfterLetters() {
        let e = Editor()
        e.type("don't say \"hi\"")
        expect(e.text == "don't say \"hi\"")
    }

    func noPairBeforeText() {
        let e = Editor()
        e.type("word")
        e.select(0)
        e.type("(")
        expect(e.text == "(word")
    }

    func selectionIsWrapped() {
        let e = Editor()
        e.type("hello world")
        e.select(6, 5)
        e.type("\"")
        expect(e.text == "hello \"world\"")
        expect(e.view.selectedRange() == NSRange(location: 7, length: 5))
        e.type("(")
        expect(e.text == "hello \"(world)\"")
    }

    func backspaceDeletesEmptyPair() {
        let e = Editor()
        e.type("a{")
        e.backspace()
        expect(e.text == "a")
    }

    func undoRemovesPair() {
        let e = Editor()
        e.type("x ")
        e.type("[")
        e.undo.undo()
        expect(e.text == "x ")
    }

    func canBeTurnedOff() {
        let e = Editor()
        e.view.autoPairsEnabled = false
        e.type("(\"")
        expect(e.text == "(\"")
    }
}

@MainActor
struct CodeTests {
    func backticksPairAndStepOver() {
        let e = Editor()
        e.type("run `ls`")
        expect(e.text == "run `ls`")
        expect(e.caret == 8)
    }

    func inlineCodeIsMonospaced() throws {
        let e = Editor()
        e.type("run `ls -la` now")
        let font = try require(e.attribute(.font, at: 6) as? NSFont)
        expect(font.isFixedPitch)
        expect(e.attribute(.stInlineCode, at: 4) != nil)
        expect(e.attribute(.stInlineCode, at: 13) == nil)
        let plain = try require(e.attribute(.font, at: 14) as? NSFont)
        expect(!plain.isFixedPitch)
    }

    func typingFenceAndReturnClosesBlock() {
        let e = Editor()
        e.type("```")
        expect(e.text == "```")
        e.returnKey()
        expect(e.text == "```\n\n```")
        expect(e.caret == 4)
        e.type("* not a bullet\nx")
        expect(e.text == "```\n* not a bullet\nx\n```")
        expect(e.attribute(.stCodeBlock, at: 5) != nil)
        expect((e.attribute(.font, at: 5) as? NSFont)?.isFixedPitch == true)
    }

    func unterminatedFenceIsPlainText() {
        let e = Editor()
        e.view.autoPairsEnabled = false
        e.event { e.view.insertText("```\nhello", replacementRange: NSRange(location: NSNotFound, length: 0)) }
        expect(e.attribute(.stCodeBlock, at: 5) == nil)
        e.type("\n```")
        expect(e.attribute(.stCodeBlock, at: 5) != nil)
        // Deleting the closing fence turns the block back into text.
        e.backspace(); e.backspace(); e.backspace()
        expect(e.attribute(.stCodeBlock, at: 5) == nil)
    }

    func backtickAroundLinesMakesBlock() {
        let e = Editor()
        e.view.autoPairsEnabled = false
        e.type("a\nb")
        e.view.autoPairsEnabled = true
        e.select(0, 3)
        e.type("`")
        expect(e.text == "```\na\nb\n```")
        expect(e.view.selectedRange() == NSRange(location: 4, length: 3))
    }

    /// The caret beside inline code mustn't pick up its monospaced font: deleting the code
    /// would leave an empty line (and caret) shorter than a normal one.
    func inlineCodeLeavesNoTrace() {
        let e = Editor()
        e.type("`x")
        e.press(#selector(NSResponder.moveToEndOfParagraph(_:)))
        expect((e.view.typingAttributes[.font] as? NSFont) == e.view.style.regular)
        e.view.selectAll(nil)
        e.backspace()
        expect(e.text.isEmpty)
        expect((e.view.typingAttributes[.font] as? NSFont) == e.view.style.regular)
        let lm = e.view.layoutManager!
        lm.ensureLayout(for: e.view.textContainer!)
        expect(lm.extraLineFragmentRect.height == lm.defaultLineHeight(for: e.view.style.regular))
    }

    func emptyLineAfterHeadingHasNoHeadingSpacing() {
        let e = Editor()
        e.type("# Head\n")
        // NSTextView copies typing attributes from the character before the caret: here the heading's newline.
        e.view.typingAttributes = e.view.textStorage!.attributes(at: e.view.selectedRange().location - 1, effectiveRange: nil)
        let style = e.view.typingAttributes[.paragraphStyle] as? NSParagraphStyle
        expect(style?.paragraphSpacingBefore == 0)
    }

    func lineOfOnlyInlineCodeIsFullHeight() {
        let e = Editor()
        e.type("plain\n`code")
        let lm = e.view.layoutManager!
        lm.ensureLayout(for: e.view.textContainer!)
        var heights: [CGFloat] = []
        lm.enumerateLineFragments(forGlyphRange: NSRange(location: 0, length: lm.numberOfGlyphs)) { _, used, _, _, _ in
            heights.append(used.height)
        }
        expect(heights.count == 2)
        expect(heights.last == heights.first.map { $0 - e.view.style.lineSpacing })
    }
}

// MARK: - Registry (generated)

@MainActor
let allChecks: [(String, () throws -> Void)] = [
    ("MoveLineTests.movingALineTakesItsNestedLines", { MoveLineTests().movingALineTakesItsNestedLines() }),
    ("MoveLineTests.movingNeverLandsBetweenASiblingAndItsNestedLines", { MoveLineTests().movingNeverLandsBetweenASiblingAndItsNestedLines() }),
    ("MoveLineTests.nestedLinesHopOverDeeperSiblingsOfTheirOwn", { MoveLineTests().nestedLinesHopOverDeeperSiblingsOfTheirOwn() }),
    ("MoveLineTests.indentingTakesNestedLines", { MoveLineTests().indentingTakesNestedLines() }),
    ("MoveLineTests.indentingStopsWhenANestedLineIsAsDeepAsItGoes", { MoveLineTests().indentingStopsWhenANestedLineIsAsDeepAsItGoes() }),
    ("DashBulletTests.dashSpaceStartsBullet", { DashBulletTests().dashSpaceStartsBullet() }),
    ("DashBulletTests.dashSpaceBracketStillStartsChecklist", { DashBulletTests().dashSpaceBracketStillStartsChecklist() }),
    ("DashBulletTests.bracketLaterInDashBulletIsLiteral", { DashBulletTests().bracketLaterInDashBulletIsLiteral() }),
    ("DashBulletTests.undoRestoresDash", { DashBulletTests().undoRestoresDash() }),
    ("PairTests.bracketsAndQuotesClose", { PairTests().bracketsAndQuotesClose() }),
    ("PairTests.typingCloserStepsOver", { PairTests().typingCloserStepsOver() }),
    ("PairTests.smartQuotesPairCurly", { PairTests().smartQuotesPairCurly() }),
    ("PairTests.quotesDontPairAfterLetters", { PairTests().quotesDontPairAfterLetters() }),
    ("PairTests.noPairBeforeText", { PairTests().noPairBeforeText() }),
    ("PairTests.selectionIsWrapped", { PairTests().selectionIsWrapped() }),
    ("PairTests.backspaceDeletesEmptyPair", { PairTests().backspaceDeletesEmptyPair() }),
    ("PairTests.undoRemovesPair", { PairTests().undoRemovesPair() }),
    ("PairTests.canBeTurnedOff", { PairTests().canBeTurnedOff() }),
    ("CodeTests.backticksPairAndStepOver", { CodeTests().backticksPairAndStepOver() }),
    ("CodeTests.inlineCodeIsMonospaced", { try CodeTests().inlineCodeIsMonospaced() }),
    ("CodeTests.typingFenceAndReturnClosesBlock", { CodeTests().typingFenceAndReturnClosesBlock() }),
    ("CodeTests.unterminatedFenceIsPlainText", { CodeTests().unterminatedFenceIsPlainText() }),
    ("CodeTests.backtickAroundLinesMakesBlock", { CodeTests().backtickAroundLinesMakesBlock() }),
    ("CodeTests.inlineCodeLeavesNoTrace", { CodeTests().inlineCodeLeavesNoTrace() }),
    ("CodeTests.emptyLineAfterHeadingHasNoHeadingSpacing", { CodeTests().emptyLineAfterHeadingHasNoHeadingSpacing() }),
    ("CodeTests.lineOfOnlyInlineCodeIsFullHeight", { CodeTests().lineOfOnlyInlineCodeIsFullHeight() }),
    ("ListShortcutTests.asteriskSpaceStartsBullet", { ListShortcutTests().asteriskSpaceStartsBullet() }),
    ("ListShortcutTests.dashBracketStartsChecklist", { ListShortcutTests().dashBracketStartsChecklist() }),
    ("ListShortcutTests.dashSpaceBracketStartsChecklist", { ListShortcutTests().dashSpaceBracketStartsChecklist() }),
    ("ListShortcutTests.emptyItemIsLaidOutAtOnce", { ListShortcutTests().emptyItemIsLaidOutAtOnce() }),
    ("ListShortcutTests.markdownHabitsAreForgiven", { ListShortcutTests().markdownHabitsAreForgiven() }),
    ("ListShortcutTests.shortcutsOnlyApplyAtLineStart", { ListShortcutTests().shortcutsOnlyApplyAtLineStart() }),
    ("ListShortcutTests.undoRestoresTypedShortcut", { ListShortcutTests().undoRestoresTypedShortcut() }),
    ("ListShortcutTests.bulletCanBecomeChecklist", { ListShortcutTests().bulletCanBecomeChecklist() }),
    ("ReturnKeyTests.returnContinuesBullets", { ReturnKeyTests().returnContinuesBullets() }),
    ("ReturnKeyTests.returnAfterCheckedItemAddsUncheckedItem", { ReturnKeyTests().returnAfterCheckedItemAddsUncheckedItem() }),
    ("ReturnKeyTests.returnOnEmptyItemEndsList", { ReturnKeyTests().returnOnEmptyItemEndsList() }),
    ("ReturnKeyTests.returnOnEmptyNestedItemOutdents", { ReturnKeyTests().returnOnEmptyNestedItemOutdents() }),
    ("ReturnKeyTests.returnKeepsIndentOfPlainLines", { ReturnKeyTests().returnKeepsIndentOfPlainLines() }),
    ("ReturnKeyTests.returnSplitsItemInTheMiddle", { ReturnKeyTests().returnSplitsItemInTheMiddle() }),
    ("CaretTests.typingMidLineKeepsCaretInPlace", { CaretTests().typingMidLineKeepsCaretInPlace() }),
    ("CaretTests.typingMidItemKeepsCaretInPlace", { CaretTests().typingMidItemKeepsCaretInPlace() }),
    ("MoveLineTests.optionArrowsMoveCaretLine", { MoveLineTests().optionArrowsMoveCaretLine() }),
    ("MoveLineTests.movesEverySelectedLineAndKeepsFormatting", { MoveLineTests().movesEverySelectedLineAndKeepsFormatting() }),
    ("IndentTests.tabIndentsAndShiftTabOutdents", { IndentTests().tabIndentsAndShiftTabOutdents() }),
    ("IndentTests.tabIndentsEverySelectedLine", { IndentTests().tabIndentsEverySelectedLine() }),
    ("IndentTests.tabWorksAnywhereInTheLine", { IndentTests().tabWorksAnywhereInTheLine() }),
    ("DeleteAndCaretTests.backspaceAtItemStartRemovesIndentThenMarker", { DeleteAndCaretTests().backspaceAtItemStartRemovesIndentThenMarker() }),
    ("DeleteAndCaretTests.caretCannotLandInsideMarker", { DeleteAndCaretTests().caretCannotLandInsideMarker() }),
    ("DeleteAndCaretTests.moveLeftFromItemStartGoesToPreviousLine", { DeleteAndCaretTests().moveLeftFromItemStartGoesToPreviousLine() }),
    ("DeleteAndCaretTests.forwardDeleteJoinsWithoutMarker", { DeleteAndCaretTests().forwardDeleteJoinsWithoutMarker() }),
    ("FormattingTests.boldSelection", { FormattingTests().boldSelection() }),
    ("FormattingTests.typingWithItalicOn", { FormattingTests().typingWithItalicOn() }),
    ("FormattingTests.returnEndsBoldAndItalic", { FormattingTests().returnEndsBoldAndItalic() }),
    ("FormattingTests.boldToggleIgnoresMarkers", { FormattingTests().boldToggleIgnoresMarkers() }),
    ("FormattingTests.fontSizeChangeKeepsBold", { FormattingTests().fontSizeChangeKeepsBold() }),
    ("FormattingTests.checkedItemsAreDimmedAndMarkersHidden", { FormattingTests().checkedItemsAreDimmedAndMarkersHidden() }),
    ("FormattingTests.splitOffParagraphIsRestyled", { FormattingTests().splitOffParagraphIsRestyled() }),
    ("FormattingTests.undoRestoresStyling", { FormattingTests().undoRestoresStyling() }),
    ("FormattingTests.nestedItemsHangIndent", { FormattingTests().nestedItemsHangIndent() }),
    ("FormattingTests.toggleCheckedFromMenu", { FormattingTests().toggleCheckedFromMenu() }),
    ("FormattingTests.toggleCheckedWithChildrenSetsNestedBoxes", { FormattingTests().toggleCheckedWithChildrenSetsNestedBoxes() }),
    ("FormattingTests.checklistMenuToggles", { FormattingTests().checklistMenuToggles() }),
    ("PasteTests.markdownListsBecomeMarkers", { PasteTests().markdownListsBecomeMarkers() }),
    ("PasteTests.pasteIntoListItemStripsDuplicateMarker", { PasteTests().pasteIntoListItemStripsDuplicateMarker() }),
    ("PasteTests.pasteMidLineKeepsFirstLineLiteral", { PasteTests().pasteMidLineKeepsFirstLineLiteral() }),
    ("PasteTests.richTextIsReducedToBoldAndItalic", { PasteTests().richTextIsReducedToBoldAndItalic() }),
    ("FormattingTests.replacingContentWithNewStyleResizesAndRepaints", { FormattingTests().replacingContentWithNewStyleResizesAndRepaints() }),
    ("PasteTests.copyIsMarkdown", { try PasteTests().copyIsMarkdown() }),
    ("PasteTests.undoingAPasteGivesItsPlainTextFirst", { PasteTests().undoingAPasteGivesItsPlainTextFirst() }),
    ("PasteTests.copyRoundTripsBold", { try PasteTests().copyRoundTripsBold() }),
    ("ModelTests.paragraphStarts", { ModelTests().paragraphStarts() }),
    ("ModelTests.titlesSkipMarkersAndBlankLines", { ModelTests().titlesSkipMarkersAndBlankLines() }),
    ("ModelTests.storeRoundTrip", { try ModelTests().storeRoundTrip() }),
]

