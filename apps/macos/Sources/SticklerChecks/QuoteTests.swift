import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Quote lines: "> " at the start of a line.
@MainActor
struct QuoteTests {
    func typingGreaterThanAndSpaceStartsAQuote() {
        let e = Editor()
        e.type("> to be or not")
        expect(e.text == "> to be or not")
        let prefix = LineParser.parse(MarkedText(e.text), paragraphContaining: 0)
        expect(prefix.marker == .quote && prefix.contentStart == 2)
        // The mark isn't in the text (it's drawn as a bar); the text is quieter.
        expect(e.view.string == "to be or not" && e.view.currentTextStyle == .quote)
        expect(e.attribute(.foregroundColor, at: 5) as? NSColor == Theme.quoteText)
        // Without the space, ">" is just a character.
        let f = Editor()
        f.type(">x")
        expect(LineParser.parse(MarkedText(f.text), paragraphContaining: 0).marker == nil)
    }

    func returnContinuesTheQuoteAndAnEmptyLineEndsIt() {
        let e = Editor()
        e.type("> one\ntwo\n")
        expect(e.text == "> one\n> two\n> ")
        // One empty line under text stays in the quote; a second ends it, both lines becoming body text.
        e.returnKey()
        expect(e.text == "> one\n> two\n> \n> ")
        e.returnKey()
        expect(e.text == "> one\n> two\n\n")
        // A nested quote steps out one level at a time.
        let f = Editor()
        f.type("> outer\n")
        f.tab()
        f.type("inner\n")
        expect(f.text == "> outer\n\t> inner\n\t> ")
        f.returnKey()
        expect(f.text == "> outer\n\t> inner\n\t> \n\t> ")
        f.returnKey()
        expect(f.text == "> outer\n\t> inner\n> \n> ")
        f.returnKey()
        expect(f.text == "> outer\n\t> inner\n\n")
    }

    func backspaceAtTheStartRemovesTheMark() {
        let e = Editor()
        e.type("> quoted")
        e.select(2)
        expect(e.caret == 2)
        e.backspace()
        expect(e.text == "quoted")
    }

    func toggleQuoteMakesAndUnmakesQuotes() {
        let e = Editor()
        e.type("a\n* b\nc")
        e.select(0, e.text.utf16.count)
        e.event { e.view.toggleQuote(nil) }
        expect(e.text == "> a\n> b\n> c")
        e.event { e.view.toggleQuote(nil) }
        expect(e.text == "a\nb\nc")
        e.undo.undo()
        expect(e.text == "> a\n> b\n> c")
        let item = NSMenuItem(title: "Quote", action: #selector(NoteTextView.toggleQuote(_:)), keyEquivalent: "")
        expect(e.view.validateMenuItem(item) && item.state == .on)
        // It's in the Format menu, on ⌘'.
        let format = MainMenu.build().items.first { $0.submenu?.title == "Format" }?.submenu
        let menuItem = format?.items.first { $0.action == #selector(NoteTextView.toggleQuote(_:)) }
        expect(menuItem?.keyEquivalent == "'" && menuItem?.keyEquivalentModifierMask == [.command])
    }

    func listShortcutsStayTextInAQuoteAndQuoteTurnsAnItemIntoOne() {
        let e = Editor()
        e.type("> - not a list")
        expect(e.text == "> - not a list")
        let f = Editor()
        f.type("* > now a quote")
        expect(f.text == "> now a quote")
    }

    func quoteMarksInCodeAreText() {
        let e = Editor()
        e.event { e.view.insertText("```\n> ls\n```", replacementRange: NSRange(location: 0, length: 0)) }
        expect(e.text == "```\n> ls\n```")
        expect(e.attribute(.stLineMarker, at: 4) == nil)
        e.select(8)
        e.returnKey()
        expect(e.text == "```\n> ls\n\n```")
        e.select(0, e.text.utf16.count)
        e.event { e.view.toggleQuote(nil) }
        expect(e.text == "```\n> ls\n\n```")
    }

    func markdownExportNestsWithMarks() {
        let note = Note(version1: Note(text: "> a\n\t> b\n> c\n\n\t> d\n```\n\t> e\n```"))
        expect(NoteDocument.markdown(for: note) == "> a\n> > b\n> c\n\n\t> d\n```\n\t> e\n```\n")
        // A quote that starts deeper still nests inside the shallowest line of its run.
        let deep = Note(version1: Note(text: "\t> inner\n> outer"))
        expect(NoteDocument.markdown(for: deep) == "> > inner\n> outer\n")
    }

    func pastedMarkdownQuotesBecomeQuoteLines() {
        let e = Editor()
        let s = NSMutableAttributedString(string: "> a\n>b\n> > c\n>\n  > d\n```\n> code\n```\nx > y")
        e.event { e.view.insertPasted(s) }
        expect(e.text == "> a\n> b\n\t> c\n> \n\t> d\n```\n> code\n```\nx > y")
    }

    func copyAndPasteRoundTrips() throws {
        let e = Editor()
        e.type("> said\n")
        e.tab()
        e.type("nested")
        e.select(0, e.text.utf16.count)
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.declareTypes([.rtf, .string], owner: nil)
        expect(e.view.writeSelection(to: pb, type: .string))
        expect(pb.string(forType: .string) == "> said\n> > nested")
        let f = Editor()
        f.event { f.view.insertPasted(try! require(NoteDocument.read(from: pb, type: .string))) }
        expect(f.text == e.text)
    }

    func consecutiveQuoteLinesMakeOneRun() {
        let ns = "intro\n> a\n\t> b\n> c\nafter\n> d" as NSString
        let core = coreNote(of: MarkedText(ns))
        let runs = core.quoteRuns(touching: NSRange(location: 8, length: 0), in: MarkedText(ns))
        expect(runs.count == 1)
        expect(runs.first?.lines.count == 3 && runs.first?.base == 0)
        let all = core.quoteRuns(touching: NSRange(location: 0, length: ns.length), in: MarkedText(ns))
        expect(all.map(\.lines.count) == [3, 1])
    }
}

@MainActor
let quoteChecks: [(String, () throws -> Void)] = [
    ("QuoteTests.typingGreaterThanAndSpaceStartsAQuote", { QuoteTests().typingGreaterThanAndSpaceStartsAQuote() }),
    ("QuoteTests.returnContinuesTheQuoteAndAnEmptyLineEndsIt", { QuoteTests().returnContinuesTheQuoteAndAnEmptyLineEndsIt() }),
    ("QuoteTests.backspaceAtTheStartRemovesTheMark", { QuoteTests().backspaceAtTheStartRemovesTheMark() }),
    ("QuoteTests.toggleQuoteMakesAndUnmakesQuotes", { QuoteTests().toggleQuoteMakesAndUnmakesQuotes() }),
    ("QuoteTests.listShortcutsStayTextInAQuoteAndQuoteTurnsAnItemIntoOne", { QuoteTests().listShortcutsStayTextInAQuoteAndQuoteTurnsAnItemIntoOne() }),
    ("QuoteTests.quoteMarksInCodeAreText", { QuoteTests().quoteMarksInCodeAreText() }),
    ("QuoteTests.markdownExportNestsWithMarks", { QuoteTests().markdownExportNestsWithMarks() }),
    ("QuoteTests.pastedMarkdownQuotesBecomeQuoteLines", { QuoteTests().pastedMarkdownQuotesBecomeQuoteLines() }),
    ("QuoteTests.copyAndPasteRoundTrips", { try QuoteTests().copyAndPasteRoundTrips() }),
    ("QuoteTests.consecutiveQuoteLinesMakeOneRun", { QuoteTests().consecutiveQuoteLinesMakeOneRun() }),
]
