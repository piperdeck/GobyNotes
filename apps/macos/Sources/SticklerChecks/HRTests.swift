import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Horizontal rules: the `:hr` widget, `---` and Return, and `---` in and out of other apps.
@MainActor
struct HRTests {
    func colonHROffersAndMakesARule() {
        let e = Editor()
        e.type(":h")
        expect(e.view.widgetCompletion?.matches == [.widget(.hr)])
        e.type("r ")
        expect(e.widget(at: 0)?.kind == .hr)
        expect(e.text == "\u{FFFC}\n")
        expect(e.caret == 2)
        expect(NoteWidget.Kind.hr.hasDirection == false)
    }

    func dashesAndReturnMakeARule() {
        let e = Editor()
        e.load("above\n")
        e.select(6)
        e.type("---")
        expect(e.text == "above\n---")
        e.returnKey()
        expect(e.widget(at: 6)?.kind == .hr)
        expect(e.text == "above\n\u{FFFC}\n")
        expect(e.caret == 8)
        // One undo brings back the dashes.
        e.undo.undo()
        expect(e.text == "above\n---")
        e.undo.redo()
        e.type("below")
        expect(e.text == "above\n\u{FFFC}\nbelow")
    }

    func dashesStayInCodeAndMidLine() {
        let e = Editor()
        e.load("```\n\n```")
        e.select(4)
        e.type("---\n")
        expect(e.text == "```\n---\n\n```")
        expect(e.view.widgets.isEmpty)
        let f = Editor()
        f.type("a ---\n")
        expect(f.view.widgets.isEmpty)
        let g = Editor()
        g.type("--\n")
        expect(g.view.widgets.isEmpty)
    }

    func markdownRulesParse() {
        expect(NoteWidget.parse("---")! == (.hr, .down))
        expect(NoteWidget.parse("  *****  ")! == (.hr, .down))
        expect(NoteWidget.parse("___")! == (.hr, .down))
        expect(NoteWidget.parse(":hr")! == (.hr, .down))
        expect(NoteWidget.parse(":hr ↑") == nil)
        expect(NoteWidget.parse("--") == nil)
        expect(NoteWidget.parse("-*-") == nil)
        expect(NoteWidget.parse("--- x") == nil)
    }

    func rulesCopyAndPasteAsDashes() {
        let e = Editor()
        e.loadWithWidgets("one\n:hr\ntwo")
        expect(e.view.widgets.map(\.kind) == [.hr])
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        pb.clearContents()
        e.select(0, (e.text as NSString).length)
        expect(e.view.writeSelection(to: pb, type: .string))
        expect(pb.string(forType: .string) == "one\n---\ntwo")

        let f = Editor()
        var pasted = false
        f.event { pasted = f.view.readSelection(from: pb, type: .string) }
        expect(pasted)
        expect(f.view.widgets.map(\.kind) == [.hr])
        expect(f.text == "one\n\u{FFFC}\ntwo")

        // A `---` in pasted code stays text.
        let code = NSMutableAttributedString(string: "```\n---\n```\n---")
        NoteDocument.makeWidgets(in: code)
        expect(code.string == "```\n---\n```\n\u{FFFC}")
    }

    func rulesExportAsDashes() {
        let note = Note(version1: Note(text: "a\n\u{FFFC}\nb", widgets: [NoteWidget(location: 2, kind: .hr)]))
        expect(NoteDocument.markdown(for: note) == "a\n---\nb\n")
    }

    func rulesAreSeenPastAndSelectable() {
        let e = Editor()
        e.loadWithWidgets(":sum\n1\n---\n2")
        expect(e.view.widgets.map(\.kind) == [.sum, .hr])
        expect(e.widgetValues == ["3", ""])
        // Backspace after a rule selects it; another removes it.
        e.select(6)
        e.backspace()
        expect(e.view.selectedRange() == NSRange(location: 4, length: 1))
        e.backspace()
        expect(e.view.widgets.map(\.kind) == [.sum])
    }

    func ruleIsTallerThanALineAndSpansIt() {
        let font = NSFont.systemFont(ofSize: 14)
        let cell = WidgetCell(block: WidgetBlock(kind: .hr))
        let frame = cell.frame(for: font, lineWidth: 300)
        let lineHeight = ceil(font.ascender - font.descender)
        expect(frame.height >= lineHeight * 1.9)
        expect(frame.width == 299)
        // The rule runs through the middle of where the text would be.
        expect(abs(frame.midY - (font.descender + lineHeight / 2)) <= 1)
    }
}

@MainActor
let hrChecks: [(String, () throws -> Void)] = [
    ("HRTests.colonHROffersAndMakesARule", { HRTests().colonHROffersAndMakesARule() }),
    ("HRTests.dashesAndReturnMakeARule", { HRTests().dashesAndReturnMakeARule() }),
    ("HRTests.dashesStayInCodeAndMidLine", { HRTests().dashesStayInCodeAndMidLine() }),
    ("HRTests.markdownRulesParse", { HRTests().markdownRulesParse() }),
    ("HRTests.rulesCopyAndPasteAsDashes", { HRTests().rulesCopyAndPasteAsDashes() }),
    ("HRTests.rulesExportAsDashes", { HRTests().rulesExportAsDashes() }),
    ("HRTests.rulesAreSeenPastAndSelectable", { HRTests().rulesAreSeenPastAndSelectable() }),
    ("HRTests.ruleIsTallerThanALineAndSpansIt", { HRTests().ruleIsTallerThanALineAndSpansIt() }),
]
