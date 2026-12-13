import AppKit
@testable import SticklerCore
@testable import SticklerKit

extension Editor {
    /// Each numbered item's label, top to bottom.
    var numlistLabels: [String] { view.numlistItems.values.sorted { $0.location < $1.location }.map(\.label) }

    /// Each line, with a numbered item written as `[label]`.
    var numberedLines: [String] {
        let ns = text as NSString
        var lines: [String] = []
        var loc = 0
        while loc < ns.length {
            let para = ns.paragraphRange(for: NSRange(location: loc, length: 0))
            loc = NSMaxRange(para)
            let prefix = LineParser.parse(MarkedText(ns), paragraphRange: para)
            var line = String(repeating: "\t", count: prefix.indent)
            if prefix.marker == .numbered {
                line += "[" + (view.numlistItems[view.v2(prefix.start)]?.label ?? "?") + "] "
            } else if let range = prefix.markerRange {
                line += ns.substring(with: range)
            }
            lines.append(line + ns.substring(with: prefix.contentRange))
        }
        if text.hasSuffix("\n") { lines.append("") }
        return lines
    }

    func numlistItem(onLine n: Int) -> NumberedLists.Item? {
        view.numlistItems.values.sorted { $0.location < $1.location }.dropFirst(n).first
    }
}

/// Numbered list items (`:numlist`): counting, Return, Tab, options, export and paste.
@MainActor
struct NumlistTests {
    private let fmt = NumlistFormat.levelDefaults

    func labels() {
        expect(NumlistFormat.letters(1) == "a")
        expect(NumlistFormat.letters(26) == "z")
        expect(NumlistFormat.letters(27) == "aa")
        expect(NumlistFormat.letters(28) == "ab")
        expect(NumlistFormat.letters(702) == "zz")
        expect(NumlistFormat.letters(703) == "aaa")
        expect(NumlistFormat.roman(1994) == "MCMXCIV")
        expect(NumlistFormat.roman(4000) == nil)
        expect(NumlistFormat(style: .lowerRoman, punctuation: .parentheses).label(4) == "(iv)")
        expect(NumlistFormat(style: .upperLetters, punctuation: .parenthesis).label(28) == "AB)")
        expect(NumlistFormat(style: .numbers, punctuation: .dash).label(3) == "3–")
        expect(NumlistFormat(style: .numbers, punctuation: .circle).label(3) == "3")
        expect(NumlistFormat(style: .numbers, punctuation: .square).label(3) == "3")
    }

    func typingNumlistStartsAListAndReturnCountsOn() {
        let e = Editor()
        e.type(":numlist ")
        expect(e.numberedLines == ["[1.] "])
        e.type("eggs\nmilk\nflour")
        expect(e.numberedLines == ["[1.] eggs", "[2.] milk", "[3.] flour"])
        // Every item is a widget of its own, saved with the note.
        expect(e.view.widgets.map(\.kind) == [.numlist, .numlist, .numlist])
    }

    func tabStartsOverAndShiftTabCarriesOn() {
        let e = Editor()
        e.type(":numlist one\ntwo\nthree")
        e.tab()
        expect(e.numberedLines == ["[1.] one", "[2.] two", "\t[a.] three"])
        e.type("\nfour")
        expect(e.numberedLines == ["[1.] one", "[2.] two", "\t[a.] three", "\t[b.] four"])
        e.backtab()
        expect(e.numberedLines == ["[1.] one", "[2.] two", "\t[a.] three", "[3.] four"])
        // ⇧Tab at the top level ends the item.
        e.backtab()
        expect(e.numberedLines == ["[1.] one", "[2.] two", "\t[a.] three", "four"])
    }

    func returnOnAnEmptyItemOutdentsThenEnds() {
        let e = Editor()
        e.type(":numlist one\n")
        e.tab()
        e.type("sub\n")
        expect(e.numberedLines == ["[1.] one", "\t[a.] sub", "\t[b.] "])
        e.returnKey()
        expect(e.numberedLines == ["[1.] one", "\t[a.] sub", "[2.] "])
        e.returnKey()
        expect(e.numberedLines == ["[1.] one", "\t[a.] sub", ""])
        expect(e.view.widgets.count == 2)
    }

    func nestedLinesDontBreakTheCount() {
        let e = Editor()
        e.type(":numlist one\n")
        e.tab()
        e.type("note\n")
        e.backtab()
        e.type("two")
        // The empty item turned into a plain nested line, then back to a numbered one.
        expect(e.numberedLines.first == "[1.] one")
        expect(e.numberedLines.last == "[2.] two")
    }

    func anythingElseBetweenStartsOver() {
        let e = Editor()
        e.type(":numlist one\ntwo\n\n\nbreak\n:numlist again")
        expect(e.numberedLines == ["[1.] one", "[2.] two", "", "break", "[1.] again"])
        let item = e.numlistItem(onLine: 2)
        expect(item?.canResume == true)
        expect(item?.continues == false)
    }

    func choosingToContinueOrRestart() throws {
        let e = Editor()
        e.type(":numlist one\ntwo\n\n\nbreak\n:numlist again\nmore")
        let again = try require(e.numlistItem(onLine: 2))
        var shown: NumberedLists.Item?
        var change: NumlistOptionsEditor.OnChange?
        let saved = NoteTextView.presentNumlistOptions
        NoteTextView.presentNumlistOptions = { _, item, _, onChange in shown = item; change = onChange }
        defer { NoteTextView.presentNumlistOptions = saved }
        e.view.showNumlistOptions(at: again.location, rect: .zero)
        expect(shown?.label == "1.")
        e.event { _ = change?(.continues(true)) }
        expect(e.numberedLines == ["[1.] one", "[2.] two", "", "break", "[3.] again", "[4.] more"])
        // Restarting the second item of a list splits it.
        let two = try require(e.numlistItem(onLine: 1))
        e.event { e.view.setNumlistContinues(false, at: two.location) }
        expect(e.numberedLines == ["[1.] one", "[1.] two", "", "break", "[2.] again", "[3.] more"])
        e.undo.undo()
        expect(e.numberedLines == ["[1.] one", "[2.] two", "", "break", "[3.] again", "[4.] more"])
        e.undo.undo()
        expect(e.numberedLines == ["[1.] one", "[2.] two", "", "break", "[1.] again", "[2.] more"])
    }

    func typingAFirstLabelStartsAList() {
        let e = Editor()
        e.type("1. eggs\nmilk")
        expect(e.numberedLines == ["[1.] eggs", "[2.] milk"])
        expect(e.view.widgets.map { $0.numlist?.format } == [nil, nil])
        let f = Editor()
        f.type("a) one\ntwo")
        expect(f.numberedLines == ["[a)] one", "[b)] two"])
        let g = Editor()
        g.type("(i) one\ntwo")
        expect(g.numberedLines == ["[(i)] one", "[(ii)] two"])
        let h = Editor()
        // Return twice ends the list; a label typed right under it starts a list of its own.
        h.type("I. one\n\nA. ")
        expect(h.numberedLines == ["[I.] one", "[A.] "])
        expect(h.numlistItem(onLine: 1)?.continues == false)
        // Undo gives back what was typed.
        h.undo.undo()
        expect(h.numberedLines == ["[I.] one", "A. "])
        // Only at the start of a line, and only a first label.
        let i = Editor()
        i.type("see 1. and 2. here\n")
        i.type("b. no")
        expect(i.numberedLines == ["see 1. and 2. here", "b. no"])
        expect(i.view.widgets.isEmpty)
    }

    func popoverFollowsTheListWhenContinuingOrStartingOver() throws {
        let e = Editor()
        e.type(":numlist one\ntwo\n\n\nbreak\n:numlist again")
        let one = try require(e.numlistItem(onLine: 0))
        let roman = NumlistFormat(style: .upperRoman, punctuation: .parenthesis, background: false)
        e.event { e.view.setNumlistFormat(roman, at: one.location) }
        let again = try require(e.numlistItem(onLine: 2))
        var change: NumlistOptionsEditor.OnChange?
        let saved = NoteTextView.presentNumlistOptions
        NoteTextView.presentNumlistOptions = { _, _, _, onChange in change = onChange }
        defer { NoteTextView.presentNumlistOptions = saved }
        e.view.showNumlistOptions(at: again.location, rect: .zero)
        var updated: NumberedLists.Item?
        e.event { updated = change?(.continues(true)) }
        expect(updated?.format == roman)
        expect(updated?.label == "III)")
        e.event { updated = change?(.continues(false)) }
        expect(updated?.format == fmt[0])
        expect(updated?.label == "1.")
    }

    func backgroundColorIsSaved() throws {
        let e = Editor()
        e.type(":numlist one")
        let blue = NumlistFormat(style: .numbers, backgroundColor: 1)
        e.event { e.view.setNumlistFormat(blue, at: e.numlistItem(onLine: 0)!.location) }
        let data = try JSONEncoder().encode(Note(version1: Note(text: e.text, widgets: e.view.widgets)))
        let loaded = try JSONDecoder().decode(Note.self, from: data)
        expect(loaded.version1.widgets.first?.numlist?.format?.backgroundColor == 1)
        // Older notes, without one, are grey.
        let old = try JSONDecoder().decode(NumlistFormat.self, from: Data(#"{"style":"numbers","punctuation":"period","background":true}"#.utf8))
        expect(old.backgroundColor == nil)
    }

    func nothingIsSeenPastAnEnd() throws {
        let e = Editor()
        e.type(":numlist one\ntwo\n\n")
        e.type(":end ")
        e.type(":numlist after")
        let after = try require(e.numlistItem(onLine: 2))
        expect(after.label == "1.")
        expect(!after.canResume)
        e.event { e.view.setNumlistContinues(true, at: after.location) }
        expect(e.numlistItem(onLine: 2)?.label == "1.")
    }

    func lookChangesTheWholeListOnly() throws {
        let e = Editor()
        e.type(":numlist one\ntwo\n\n\n:numlist other")
        let two = try require(e.numlistItem(onLine: 1))
        let roman = NumlistFormat(style: .upperRoman, punctuation: .parenthesis, background: false)
        e.event { e.view.setNumlistFormat(roman, at: two.location) }
        expect(e.numlistLabels == ["I)", "II)", "1."])
        // Saved with each item of the list.
        expect(e.view.widgets.map { $0.numlist?.format } == [roman, roman, nil])
        // The next item takes after the list.
        e.select(e.numlistItem(onLine: 1)!.location + 5)
        e.type("\nthree")
        expect(e.numlistLabels == ["I)", "II)", "III)", "1."])
    }

    func savedAndLoaded() {
        let e = Editor()
        e.type(":numlist one\ntwo")
        e.event { e.view.setNumlistFormat(NumlistFormat(style: .lowerLetters), at: e.numlistItem(onLine: 0)!.location) }
        let note = Note(version1: Note(text: e.text, widgets: e.view.widgets))
        let data = try! JSONEncoder().encode(note)
        let loaded = try! JSONDecoder().decode(Note.self, from: data)
        let f = Editor()
        f.view.setContent(NoteDocument.attributedString(loaded))
        expect(f.numberedLines == ["[a.] one", "[b.] two"])
        expect(loaded.title == "one")
    }

    func exportsAsAnOrderedList() {
        let e = Editor()
        e.type(":numlist one\ntwo\n")
        e.tab()
        e.type("sub")
        e.event { e.view.setNumlistFormat(NumlistFormat(style: .upperRoman), at: e.numlistItem(onLine: 0)!.location) }
        let note = Note(version1: Note(text: e.text, widgets: e.view.widgets))
        expect(NoteDocument.markdown(for: note) == "1. one\n2. two\n\t1. sub\n")
        // Copied to another app, from the middle of the list, numbers are kept.
        let ns = e.text as NSString
        let second = ns.paragraphRange(for: NSRange(location: e.view.v1Start(e.numlistItem(onLine: 1)!.location), length: 0))
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        e.select(second.location, ns.length - second.location)
        pb.declareTypes([.string], owner: nil)
        _ = e.view.writeSelection(to: pb, type: .string)
        expect(pb.string(forType: .string) == "2. two\n\t1. sub")
    }

    func pastedOrderedListsBecomeNumbered() {
        let e = Editor()
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.declareTypes([.string], owner: nil)
        pb.setString("1. one\n2. two\n   1. sub\n3) three", forType: .string)
        e.event { _ = e.view.readSelection(from: pb, type: .string) }
        expect(e.numberedLines == ["[1.] one", "[2.] two", "\t[a.] sub", "[3.] three"])
        expect(e.view.widgets.count == 4)
    }

    func numberedListMenuToggles() {
        let e = Editor()
        e.type("one\ntwo")
        e.select(0, (e.text as NSString).length)
        e.event { e.view.toggleNumberedList(nil) }
        expect(e.numberedLines == ["[1.] one", "[2.] two"])
        e.event { e.view.toggleNumberedList(nil) }
        expect(e.numberedLines == ["one", "two"])
    }

    func widgetsDontCountTheMarkers() {
        let e = Editor()
        e.type(":count ")
        e.type(":numlist one two\nthree")
        expect(e.widgetValues == ["3"])
    }

    func longLabelsPushTheTextAlong() throws {
        let e = Editor()
        e.type(":numlist one")
        let first = try require(e.numlistItem(onLine: 0))
        expect(first.slot == e.view.style.markerWidth)
        e.event { e.view.setNumlistFormat(NumlistFormat(style: .upperRoman), at: first.location) }
        for _ in 0..<7 { e.type("\nx") }
        // VIII. is wider than a marker: the whole list moves its text along, wrapped lines too.
        let roman = try require(e.numlistItem(onLine: 0))
        expect(roman.slot > e.view.style.markerWidth)
        let style = e.view.ownedStorage.attribute(.paragraphStyle, at: roman.location, effectiveRange: nil) as? NSParagraphStyle
        expect(style?.firstLineHeadIndent == roman.slot && style?.headIndent == roman.slot)
    }
}

@MainActor
let numlistChecks: [(String, () throws -> Void)] = [
    ("NumlistTests.labels", { NumlistTests().labels() }),
    ("NumlistTests.typingNumlistStartsAListAndReturnCountsOn", { NumlistTests().typingNumlistStartsAListAndReturnCountsOn() }),
    ("NumlistTests.tabStartsOverAndShiftTabCarriesOn", { NumlistTests().tabStartsOverAndShiftTabCarriesOn() }),
    ("NumlistTests.returnOnAnEmptyItemOutdentsThenEnds", { NumlistTests().returnOnAnEmptyItemOutdentsThenEnds() }),
    ("NumlistTests.nestedLinesDontBreakTheCount", { NumlistTests().nestedLinesDontBreakTheCount() }),
    ("NumlistTests.anythingElseBetweenStartsOver", { NumlistTests().anythingElseBetweenStartsOver() }),
    ("NumlistTests.choosingToContinueOrRestart", { try NumlistTests().choosingToContinueOrRestart() }),
    ("NumlistTests.typingAFirstLabelStartsAList", { NumlistTests().typingAFirstLabelStartsAList() }),
    ("NumlistTests.popoverFollowsTheListWhenContinuingOrStartingOver", { try NumlistTests().popoverFollowsTheListWhenContinuingOrStartingOver() }),
    ("NumlistTests.backgroundColorIsSaved", { try NumlistTests().backgroundColorIsSaved() }),
    ("NumlistTests.nothingIsSeenPastAnEnd", { try NumlistTests().nothingIsSeenPastAnEnd() }),
    ("NumlistTests.lookChangesTheWholeListOnly", { try NumlistTests().lookChangesTheWholeListOnly() }),
    ("NumlistTests.savedAndLoaded", { NumlistTests().savedAndLoaded() }),
    ("NumlistTests.exportsAsAnOrderedList", { NumlistTests().exportsAsAnOrderedList() }),
    ("NumlistTests.pastedOrderedListsBecomeNumbered", { NumlistTests().pastedOrderedListsBecomeNumbered() }),
    ("NumlistTests.numberedListMenuToggles", { NumlistTests().numberedListMenuToggles() }),
    ("NumlistTests.widgetsDontCountTheMarkers", { NumlistTests().widgetsDontCountTheMarkers() }),
    ("NumlistTests.longLabelsPushTheTextAlong", { try NumlistTests().longLabelsPushTheTextAlong() }),
]
