import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// `:toc`: a table of contents of the note's headings.
@MainActor
struct TOCTests {
    private func toc(_ e: Editor) -> (Int, WidgetBlock)? {
        e.view.widgetAttachments.first { $0.1.block.kind == .toc }.map { ($0.0, $0.1.block) }
    }

    func typingTocMakesOne() {
        let e = Editor()
        e.load("# Top\n\n## Next")
        e.select(6)
        e.type(":toc ")
        expect(e.widget(at: 6)?.kind == .toc)
        expect(e.text == "# Top\n\u{FFFC}\n\n## Next")
        expect(e.widget(at: 6)?.toc.map(\.text) == ["Top", "Next"])
        // A table is still what `:t` offers first.
        e.select(e.text.utf16.count)
        e.type("\n:t")
        expect(e.view.widgetCompletion?.selectedMacro == .table)
        expect(e.view.widgetCompletion?.matches.contains(.widget(.toc)) == true)
        expect(NoteWidget.parse(":toc")?.0 == .toc && NoteWidget.parse(":toc ↑") == nil)
    }

    func listsHeadingsAndTheOneItIsUnder() throws {
        let e = Editor()
        e.loadWithWidgets(":toc\n# One\ntext\n## Two\n:toc\n```\n# not a heading\n```\n### Three")
        let tocs = e.view.widgetAttachments.map(\.1.block)
        expect(tocs.count == 2)
        let first = try require(tocs.first), second = try require(tocs.last)
        expect(first.toc.map(\.text) == ["One", "Two", "Three"])
        expect(first.toc.map(\.level) == [1, 2, 3])
        // Above every heading it's under none; the second is under "Two".
        expect(first.tocCurrent == nil)
        expect(second.tocCurrent == 1)

        // It follows edits to the headings.
        let two = (e.text as NSString).range(of: "Two")
        e.select(NSMaxRange(two))
        e.type("!")
        expect(first.toc.map(\.text) == ["One", "Two!", "Three"])
        // Made body text, it's off the list.
        let one = (e.text as NSString).range(of: "# One")
        e.select(one.location + 2)
        e.event { e.view.applyHeading(level: 0) }
        expect(first.toc.map(\.text) == ["Two!", "Three"])
        expect(second.tocCurrent == 0)
    }

    func growsToFitItsHeadings() throws {
        let e = Editor()
        e.loadWithWidgets(":toc\n# A")
        let container = try require(e.view.textContainer)
        e.view.layoutManager?.ensureLayout(for: container)
        let short = try require(e.view.tocFrame(at: 0))
        e.select((e.text as NSString).length)
        e.type("\n## A much longer heading than the first")
        e.view.layoutManager?.ensureLayout(for: container)
        let tall = try require(e.view.tocFrame(at: 0))
        expect(tall.height > short.height + 10)
        expect(tall.width > short.width + 40)
        // It never runs past the line.
        expect(tall.maxX <= e.view.bounds.maxX)
        // And the line holding it makes room for it.
        expect(e.view.rect(forCharacterAt: 0).height >= tall.height)
    }

    func frameIsWhereItIsDrawn() throws {
        let e = Editor()
        e.loadWithWidgets("intro\n:toc\n# One\n## Two")
        let container = try require(e.view.textContainer)
        e.view.layoutManager?.ensureLayout(for: container)
        let rep = try require(e.view.bitmapImageRepForCachingDisplay(in: e.view.bounds))
        e.view.cacheDisplay(in: e.view.bounds, to: rep)
        let index = 6
        let cell = try require((e.attribute(.attachment, at: index) as? WidgetAttachment)?.attachmentCell as? WidgetCell)
        let drawn = try require(cell.drawnFrame?.rect)
        let computed = try require(e.view.tocFrame(at: index))
        expect(abs(drawn.minX - computed.minX) < 0.5 && abs(drawn.minY - computed.minY) < 0.5)
        expect(abs(drawn.width - computed.width) < 0.5 && abs(drawn.height - computed.height) < 0.5)
    }

    func clickingAHeadingGoesToIt() throws {
        let e = Editor()
        e.loadWithWidgets(":toc\n# One\ntext\n## Two\nmore")
        let container = try require(e.view.textContainer)
        e.view.layoutManager?.ensureLayout(for: container)
        let frame = try require(e.view.tocFrame(at: 0))
        let cell = try require((e.attribute(.attachment, at: 0) as? WidgetAttachment)?.attachmentCell as? WidgetCell)
        let font = WidgetCell.font(at: 0, in: e.view.layoutManager)
        let row = cell.tocRowRect(1, inCell: frame, font: font, flipped: true)
        let two = (e.text as NSString).range(of: "## Two")
        expect(e.view.tocHeading(at: NSPoint(x: row.minX + 8, y: row.midY)) == e.v2(two.location))
        expect(e.view.isOverClickable(NSPoint(x: row.minX + 8, y: row.midY)))
        expect(e.view.followTOC(at: NSPoint(x: row.minX + 8, y: row.midY)))
        expect(e.caret == NSMaxRange(two))
        // Past the rows, nothing.
        expect(e.view.tocHeading(at: NSPoint(x: frame.maxX + 20, y: row.midY)) == nil)
    }

    func clickingAHeadingInACollapsedSectionOpensIt() throws {
        let e = Editor()
        e.loadWithWidgets(":toc\n# One\ntext\n## Two\nmore")
        let one = (e.text as NSString).range(of: "# One").location
        e.toggleFold(atParagraph: one, recursive: false)
        let container = try require(e.view.textContainer)
        e.view.layoutManager?.ensureLayout(for: container)
        let frame = try require(e.view.tocFrame(at: 0))
        let cell = try require((e.attribute(.attachment, at: 0) as? WidgetAttachment)?.attachmentCell as? WidgetCell)
        let row = cell.tocRowRect(1, inCell: frame, font: WidgetCell.font(at: 0, in: e.view.layoutManager), flipped: true)
        expect(e.view.followTOC(at: NSPoint(x: row.minX + 8, y: row.midY)))
        let two = (e.text as NSString).range(of: "## Two")
        expect(e.caret == NSMaxRange(two))
        expect(!e.view.isCollapsed(e.view.ns.paragraphRange(for: NSRange(location: e.v2(one), length: 0))))
    }

    func savesAndExports() throws {
        let e = Editor()
        e.loadWithWidgets("# Shopping list\n:toc\n## Fruit & veg")
        let saved = e.view.widgets
        expect(saved.count == 1 && saved.first?.kind == .toc)
        var note = Note(version1: Note(text: e.view.plainText, widgets: saved))
        note.frame = NSRect(x: 0, y: 0, width: 300, height: 300)
        let html = NoteHTML.body(for: note)
        expect(html.contains("<nav class=\"widget toc\""))
        expect(html.contains("<li class=\"level-1\"><a href=\"#shopping-list\">Shopping list</a></li>"))
        expect(html.contains("<li class=\"level-2\"><a href=\"#fruit--veg\">Fruit &amp; veg</a></li>")
               || html.contains("<li class=\"level-2\"><a href=\"#fruit-veg\">Fruit &amp; veg</a></li>"))
        expect(NoteWidget(location: 0, kind: .toc).text == ":toc")
    }
}

@MainActor
let tocChecks: [(String, () throws -> Void)] = [
    ("TOCTests.typingTocMakesOne", { TOCTests().typingTocMakesOne() }),
    ("TOCTests.listsHeadingsAndTheOneItIsUnder", { try TOCTests().listsHeadingsAndTheOneItIsUnder() }),
    ("TOCTests.growsToFitItsHeadings", { try TOCTests().growsToFitItsHeadings() }),
    ("TOCTests.frameIsWhereItIsDrawn", { try TOCTests().frameIsWhereItIsDrawn() }),
    ("TOCTests.clickingAHeadingGoesToIt", { try TOCTests().clickingAHeadingGoesToIt() }),
    ("TOCTests.clickingAHeadingInACollapsedSectionOpensIt", { try TOCTests().clickingAHeadingInACollapsedSectionOpensIt() }),
    ("TOCTests.savesAndExports", { try TOCTests().savesAndExports() }),
]
