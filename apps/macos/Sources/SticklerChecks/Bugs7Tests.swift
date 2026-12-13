import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Syntax highlighting, line numbers, the quote and bracket pairs one by one, and smart
/// checklists for one note.
@MainActor
struct Bugs7Tests {
    let app = AppTests()
    let settings = Settings.shared

    func color(_ e: Editor, at index: Int) -> NSColor? { e.attribute(.foregroundColor, at: index) as? NSColor }

    func namedLanguageIsHighlighted() {
        let e = Editor()
        e.load("```swift\nlet x = \"hi\" // note\n```")
        let ns = e.text as NSString
        expect(color(e, at: ns.range(of: "let").location) == SyntaxHighlighter.keyword)
        expect(color(e, at: ns.range(of: "\"hi\"").location + 1) == SyntaxHighlighter.string)
        expect(color(e, at: ns.range(of: "// note").location + 3) == SyntaxHighlighter.comment)
        // Plain names keep the code's own color.
        expect(color(e, at: ns.range(of: "x =").location) == Theme.text)
    }

    func unnamedOrUnknownLanguageIsPlain() {
        for fence in ["```", "```nosuchlanguage"] {
            let e = Editor()
            e.load(fence + "\nlet x = \"hi\"\n```")
            let ns = e.text as NSString
            expect(color(e, at: ns.range(of: "let").location) == Theme.text)
        }
    }

    func editingRecolorsLaterLines() {
        let e = Editor()
        e.view.autoPairsEnabled = false
        e.load("```python\nx = 1\ny = 2\n```")
        let ns = { e.text as NSString }
        expect(color(e, at: ns().range(of: "2").location) == SyntaxHighlighter.number)
        // Opening a triple-quoted string on the first line makes the next line part of it.
        e.select(ns().range(of: "x = 1").location)
        e.type("\"\"\"")
        expect(color(e, at: ns().range(of: "2").location) == SyntaxHighlighter.string)
    }

    func aliasesWork() {
        expect(SyntaxHighlighter.shared.knows("js") && SyntaxHighlighter.shared.knows("py")
               && SyntaxHighlighter.shared.knows("haskell") && !SyntaxHighlighter.shared.knows("nope"))
    }

    func codeBlocksLeaveRoomForLineNumbers() {
        defer { settings.codeLineNumbers = true }
        settings.codeLineNumbers = true
        let numbered = NoteStyle(fontSize: 14)
        settings.codeLineNumbers = false
        let plain = NoteStyle(fontSize: 14)
        let a = numbered.paragraphStyle(indent: 0, hasMarker: false, inCodeBlock: true)
        let b = plain.paragraphStyle(indent: 0, hasMarker: false, inCodeBlock: true)
        expect(plain.codeGutter == 0 && numbered.codeGutter > 0)
        expect(a.firstLineHeadIndent == b.firstLineHeadIndent + numbered.codeGutter)
        // Text outside code isn't moved.
        expect(numbered.paragraphStyle(indent: 0, hasMarker: false).firstLineHeadIndent == 0)
    }

    func emptyCodeLinesAreNumberedOnTheirBaseline() {
        let e = Editor()
        e.load("```\nfoo\n\nbar\n```")
        let layout = e.view.noteLayoutManager
        layout.ensureLayout(for: e.view.textContainer!)
        let numbers = layout.lineNumbers(of: NSRange(location: 0, length: e.view.ns.length))
        expect(numbers.map(\.number) == [1, 2, 3])
        // Each number sits as far down its line as the others.
        let offsets = numbers.map { $0.baseline - $0.line.minY }
        expect(offsets.count == 3 && offsets.allSatisfy { abs($0 - offsets[0]) < 0.5 })
    }

    func tabsInCodeLineUpWithTheCode() {
        let e = Editor()
        e.load("```\nfoo\nbar\n```")
        let ns = e.view.ns
        e.view.setSelectedRange(NSRange(location: ns.range(of: "foo").location, length: 0))
        e.press(#selector(NSResponder.insertTab(_:)))
        let tab = ns.range(of: "\tfoo").location
        expect(tab != NSNotFound)
        let style = e.view.style
        // The tab is code, in code's font, so its line is no taller than the others.
        expect((e.attribute(.font, at: tab) as? NSFont) == style.monoFont(bold: false, italic: false))
        let layout = e.view.layoutManager!
        layout.ensureLayout(for: e.view.textContainer!)
        func x(_ i: Int) -> CGFloat {
            let g = layout.glyphIndexForCharacter(at: i)
            return layout.lineFragmentRect(forGlyphAt: g, effectiveRange: nil).minX + layout.location(forGlyphAt: g).x
        }
        func height(_ i: Int) -> CGFloat { layout.lineFragmentRect(forGlyphAt: layout.glyphIndexForCharacter(at: i), effectiveRange: nil).height }
        let bar = ns.range(of: "bar").location
        // Four of code's spaces in from where the other lines start.
        expect(abs(x(tab + 1) - x(bar) - style.codeTabWidth) < 0.5)
        expect(height(tab) == height(bar))
    }

    func pairsTurnOffOneByOne() {
        defer { settings.autoPairsOff = [] }
        settings.autoPairsOff = [.parentheses, .angleBrackets]
        expect(!settings.autoPairs(.parentheses) && settings.autoPairs(.brackets))
        let e = Editor()
        e.view.autoPairOpeners = settings.autoPairOpeners
        e.type("(")
        expect(e.text == "(")
        e.type(" [")
        expect(e.text == "( []")
        e.type("] <")
        expect(e.text == "( [] <")
        settings.autoPairs = false
        expect(settings.autoPairOpeners.isEmpty)
        settings.autoPairs = true
    }

    func angleBracketsPair() {
        let e = Editor()
        e.type("<")
        expect(e.text == "<>" && e.caret == 1)
        e.type("b>")
        expect(e.text == "<b>" && e.caret == 3)
    }

    func mathDeclaresWithColonEquals() {
        let text = NSMutableAttributedString(string: ":math\nfoo, bar, baz := 1, 2, 3\nfoo + bar * baz =\nw, h := 1,200, 2 * foo\nw / h =\nx, y := y, x =\na, b := 1, 2, 3\nq = 5\nq =\nc, d := 1,2 =\ne := □\nf, g := 4, \n")
        NoteDocument.makeWidgets(in: text)
        let found = NoteDocument.widgets(in: text).map {
            WidgetEngine.Widget(location: $0.location, kind: $0.kind, direction: $0.direction)
        }
        let s = text.string as NSString
        let results = WidgetEngine.evaluate(MarkedText(s), widgets: found)
        // Only `:=` sets a variable: `q = 5` is neither set nor worked out, so `q =` can't be.
        // More values than names is `err`; a slot or a value still to type isn't, yet.
        expect(results.answers.map(\.text) == ["7", "600", "err", "err", "err", "1, 2"])
        // A name whose value is there is set while the rest are still being typed.
        expect(results.variables.map(\.name) == ["foo", "bar", "baz", "w", "h", "c", "d", "f"])
        // The names being set and the values' numbers are all Tabbed to.
        let line = s.range(of: "foo, bar, baz := 1, 2, 3")
        for (offset, length) in [(0, 3), (5, 3), (10, 3), (17, 1), (20, 1), (23, 1)] {
            expect(results.terms.contains { $0.range == NSRange(location: line.location + offset, length: length) && !$0.isPlaceholder })
        }
        // Commas group digits only between digits, and not inside parentheses.
        let values = "x, y := 1,200, max(1, 2)" as NSString
        let parsed = MathLine(values, LineParser.parse(MarkedText(values), paragraphContaining: 0))
        expect(parsed.isDeclaration && parsed.names.count == 2 && !parsed.asks)
        expect(parsed.values.map { values.substring(with: $0) } == ["1,200", "max(1, 2)"])
    }

    /// The math line after `:math`, and what's selected on it.
    private func mathLine(_ e: Editor) -> (String, String) {
        let ns = e.text as NSString
        let line = ns.substring(from: ns.range(of: "\n").location + 1)
        return (line, ns.substring(with: e.view.selectedRange()))
    }

    func colonEqualsPutsInASlotForEachName() {
        let e = Editor()
        e.loadWithWidgets(":math\n")
        e.type("width, height :=")
        // One slot per name, the first selected to be typed over.
        expect(mathLine(e) == ("width, height := □, □", "□"))
        e.type("3")
        // A comma before the next value goes on to it, and the space after it is already there.
        e.type(", ")
        expect(mathLine(e) == ("width, height := 3, □", "□"))
        e.type("4")
        expect(e.view.widgetResults.variables.map(\.name) == ["width", "height"])
        // Tab visits the names and values like any other numbers.
        e.select((e.text as NSString).range(of: "width").location, 5)
        e.tab()
        expect(mathLine(e).1 == "height")
        e.tab()
        expect(mathLine(e).1 == "3")
        // Not after a line with more on it, nor with no name before it.
        let f = Editor()
        f.loadWithWidgets(":math\nx : 5\n:=")
        f.select((f.text as NSString).range(of: ":").location + 1)
        f.type("=")
        expect(f.text.hasSuffix("x := 5\n:="))
        f.select((f.text as NSString).length)
        f.type("=")
        expect(f.text.hasSuffix(":=="))
    }

    func commasAmongTheNamesKeepTheValuesInStep() {
        let e = Editor()
        e.loadWithWidgets(":math\na, b := 1, 2")
        let ns = { e.text as NSString }
        // A comma after a name adds a name slot, selected, and a value slot after its value.
        e.select(ns().range(of: "a,").location + 1)
        e.type(",")
        expect(mathLine(e) == ("a, □, b := 1, □, 2", "□"))
        e.type(" c")
        expect(mathLine(e).0 == "a, c, b := 1, □, 2")
        // Deleting that comma puts the names together and takes the empty value slot away.
        e.select(ns().range(of: "a,").location + 2)
        e.backspace()
        expect(mathLine(e).0 == "a c, b := 1, 2")
        // With both values filled in, both stay, and the line says so.
        e.select(ns().range(of: "c,").location + 2)
        e.backspace()
        expect(mathLine(e).0 == "a c b := 1, 2")
        expect(e.view.widgetResults.answers.map(\.text) == ["err"])
        // As does a value typed after the last one.
        let f = Editor()
        f.loadWithWidgets(":math\nx := 1")
        f.select((f.text as NSString).length)
        f.type(", 2")
        expect(mathLine(f).0 == "x := 1, 2")
        expect(f.view.widgetResults.answers.map(\.text) == ["err"])
        // Backspace on an empty name slot takes it, its comma and its value slot away.
        let g = Editor()
        g.loadWithWidgets(":math\nx := 1")
        g.select((g.text as NSString).range(of: "x").location + 1)
        g.type(",")
        expect(mathLine(g) == ("x, □ := 1, □", "□"))
        g.backspace()
        expect(mathLine(g).0 == "x := 1")
        // In one step each.
        g.undo.undo()
        expect(mathLine(g).0 == "x, □ := 1, □")
        // Fewer values than names, or none yet, is no trouble.
        for text in ["a, b :=", "a, b, c := 1", "a, b, c :="] {
            let h = Editor()
            h.loadWithWidgets(":math\n" + text)
            let ns = h.text as NSString
            h.select(ns.range(of: ",", options: .backwards).location + 1)
            h.backspace()
            h.select(ns.range(of: "a").location, 4)
            h.press(#selector(NSText.cut(_:)))
        }
    }

    func optionCommandDeleteTakesLineAndChildren() {
        let e = Editor()
        e.load("• a\n\t• b\n\t\t• c\n• d")
        e.select(4)  // in b
        e.event { e.view.deleteLinesWithChildren(nil) }
        expect(e.text == "• a\n• d" && e.caret == 6)  // after the bullet
        e.undo.undo()
        expect(e.text == "• a\n\t• b\n\t\t• c\n• d")
        e.select(1)  // in a: everything under it goes too
        e.event { e.view.deleteLinesWithChildren(nil) }
        expect(e.text == "• d" && e.caret == 2)
        // The last line takes the line break before it.
        let f = Editor()
        f.load("one\ntwo")
        f.select(5)
        f.event { f.view.deleteLinesWithChildren(nil) }
        expect(f.text == "one" && f.caret == 3)
        // A selection takes every line it touches.
        let g = Editor()
        g.load("one\ntwo\nthree\nfour")
        g.select(1, 5)
        g.event { g.view.deleteLinesWithChildren(nil) }
        expect(g.text == "three\nfour")
    }

    func notesScrollPastTheirEnd() {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        defer { controller.window?.close() }
        let view = controller.textView
        let clip = try! require(view.enclosingScrollView?.contentView)
        controller.window?.setContentSize(NSSize(width: 420, height: 375))
        expect(view.scrollPastEndSpace == NoteTextView.scrollPastEnd)
        // Types lines until the note scrolls, and gives the gap left below the caret once the
        // scroll has eased to a stop.
        func gapAfterScrolling() -> CGFloat? {
            for i in 1...80 {
                let before = clip.bounds.minY
                app.type("line \(i)\n", into: view)
                app.wait(0.02)
                if clip.bounds.minY != before {
                    app.wait(NoteTextView.caretScrollDuration + 0.2)
                    return clip.bounds.maxY - view.caretRect(at: view.selectedRange().location).maxY
                }
            }
            return nil
        }
        let gap = try! require(gapAfterScrolling())
        expect(abs(gap - NoteTextView.scrollPastEnd) < 2)
        view.layoutManager?.ensureLayout(for: view.textContainer!)
        // There's always room below the last line.
        let used = view.layoutManager!.usedRect(for: view.textContainer!).height + view.textContainerInset.height
        expect(view.frame.height >= used + NoteTextView.scrollPastEnd - 1)

        // In a window shorter than that, the caret is left at the middle (its middle at the
        // window's).
        controller.window?.setContentSize(NSSize(width: 300, height: 90))
        view.selectAll(nil)
        view.insertText("", replacementRange: NSRange(location: NSNotFound, length: 0))
        expect(view.scrollPastEndSpace == (clip.bounds.height / 2).rounded())
        let half = try! require(gapAfterScrolling())
        let caret = view.caretRect(at: view.selectedRange().location)
        expect(abs(half + caret.height / 2 - clip.bounds.height / 2) < 2)
    }

    func typingScrollsAsArrowKeysDo() {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        defer { controller.window?.close() }
        let view = controller.textView
        let clip = try! require(view.enclosingScrollView?.contentView)
        controller.window?.setContentSize(NSSize(width: 420, height: 300))
        view.setContent(NSAttributedString(string: (1...60).map { "line \($0)" }.joined(separator: "\n")))
        app.wait(0.1)
        // Puts the caret at the end of the last line wholly in view, at the top of the note.
        func caretOnLastLineInView() {
            clip.scroll(to: .zero)
            view.enclosingScrollView?.reflectScrolledClipView(clip)
            let layout = view.layoutManager!
            let glyphs = layout.glyphRange(forBoundingRect: clip.bounds.insetBy(dx: 0, dy: 15), in: view.textContainer!)
            let last = layout.characterIndexForGlyph(at: NSMaxRange(glyphs) - 1)
            let line = view.ns.paragraphRange(for: NSRange(location: last, length: 0))
            view.setSelectedRange(NSRange(location: NSMaxRange(line) - 1, length: 0))
            app.wait(0.05)
        }
        func settledTop() -> CGFloat { app.wait(NoteTextView.caretScrollDuration + 0.2); return clip.bounds.minY }
        caretOnLastLineInView()
        view.moveDown(nil)
        let arrowTop = settledTop()
        expect(arrowTop > 0)
        caretOnLastLineInView()
        view.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        // It eases there rather than jumping…
        app.wait(0.02)
        expect(clip.bounds.minY < arrowTop - 1)
        // …to the same place.
        expect(abs(settledTop() - arrowTop) < 1)
    }

    func cropKeepsShapeAndCenterWithModifiers() {
        let full = NSRect(x: 0, y: 0, width: 400, height: 200)
        let crop = NSRect(x: 0.25, y: 0.25, width: 0.5, height: 0.5)  // 200 × 100 points, centered
        func points(_ c: NSRect) -> NSRect { ImageCrop.rect(of: c, in: full) }
        func near(_ a: NSRect, _ b: NSRect) -> Bool {
            abs(a.minX - b.minX) < 0.01 && abs(a.minY - b.minY) < 0.01 && abs(a.width - b.width) < 0.01 && abs(a.height - b.height) < 0.01
        }
        let corner = ImageEdge(horizontal: 1, vertical: 1), right = ImageEdge(horizontal: 1, vertical: 0)
        // Neither: as before.
        expect(ImageCrop.dragged(crop, edge: corner, by: NSPoint(x: 20, y: 30), in: full, keepAspect: false, fromCenter: false)
               == ImageCrop.dragged(crop, edge: corner, by: NSPoint(x: 20, y: 30), in: full))
        // ⇧: the shape stays 2:1, following the axis the pointer went further along.
        let shifted = points(ImageCrop.dragged(crop, edge: corner, by: NSPoint(x: 40, y: 5), in: full, keepAspect: true, fromCenter: false))
        expect(near(shifted, NSRect(x: 100, y: 50, width: 240, height: 120)))
        // An edge with ⇧ grows the other way on both sides.
        let side = points(ImageCrop.dragged(crop, edge: right, by: NSPoint(x: 20, y: 0), in: full, keepAspect: true, fromCenter: false))
        expect(near(side, NSRect(x: 100, y: 45, width: 220, height: 110)))
        // ⌥: the center stays put, the opposite edge moving the other way.
        let centered = points(ImageCrop.dragged(crop, edge: corner, by: NSPoint(x: 20, y: 10), in: full, keepAspect: false, fromCenter: true))
        expect(near(centered, NSRect(x: 80, y: 40, width: 240, height: 120)))
        // Both: centered and still 2:1.
        let both = points(ImageCrop.dragged(crop, edge: corner, by: NSPoint(x: 20, y: 0), in: full, keepAspect: true, fromCenter: true))
        expect(near(both, NSRect(x: 80, y: 40, width: 240, height: 120)))
        // It never leaves the image: with ⌥ it stops when the nearest edge reaches the image's.
        let big = points(ImageCrop.dragged(crop, edge: corner, by: NSPoint(x: 500, y: 500), in: full, keepAspect: true, fromCenter: true))
        expect(near(big, NSRect(x: 0, y: 0, width: 400, height: 200)))
        let wide = points(ImageCrop.dragged(crop, edge: right, by: NSPoint(x: 500, y: 0), in: full, keepAspect: false, fromCenter: true))
        expect(near(wide, NSRect(x: 0, y: 50, width: 400, height: 100)))
        // Nor gets smaller than the smallest crop.
        let tiny = points(ImageCrop.dragged(crop, edge: corner, by: NSPoint(x: -500, y: -500), in: full, keepAspect: true, fromCenter: false))
        expect(tiny.height >= ImageCrop.minSize - 0.01 && abs(tiny.width / tiny.height - 2) < 0.01)
    }

    /// Each group with its own Done section (the lines are the same once checked), the groups
    /// between are joined by deleting the blank line between them, then that's undone.
    func undoingJoinedGroupsPutsThemBack(_ lines: [String] = ["[ ] a", "[ ] b", "", "[ ] c", "[ ] d"], checking: [Int] = [0, 5]) {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        defer { controller.window?.close() }
        // In a real note, whose undo manager groups by event, as typing does.
        let view = controller.textView
        // For this note alone, so a change to Settings by another check can't turn them off.
        controller.setSmartChecklists(true)
        view.setContent(NSAttributedString(string: lines.joined(separator: "\n")))
        view.checklistsConformed = false
        view.smartChecklistsEnabled = true
        func lineStart(_ n: Int) -> Int {
            var loc = 0
            for _ in 0..<n { loc = NSMaxRange(view.ns.paragraphRange(for: NSRange(location: loc, length: 0))) }
            return loc
        }
        func check(_ n: Int) {
            let line = LineParser.parse(view.textStorage!, paragraphContaining: lineStart(n))
            view.revealFolds(containing: [NSRange(location: line.contentEnd, length: 0)])
            view.setSelectedRange(NSRange(location: line.contentStart, length: line.contentEnd - line.contentStart))
            view.toggleChecked(nil)
            app.wait(0.05)
        }
        for n in checking { check(n) }
        let before = view.string
        expect(SmartChecklists.doneSections(in: view.textStorage!).count == 2)
        let collapsedBefore = view.foldedRanges
        expect(collapsedBefore.count == 2)
        // Deleting the blank line between the groups joins them, Done sections and all.
        view.setSelectedRange(NSRange(location: lineStart(3), length: 1))
        view.doCommand(by: #selector(NSResponder.deleteBackward(_:)))
        app.wait(0.05)
        expect(SmartChecklists.doneSections(in: view.textStorage!).count == 1)
        // One ⌘Z parts them again, as they were.
        let undo = try! require(view.undoManager)
        undo.undo()
        app.wait(0.05)
        expect(view.string == before)
        // Collapsed as they were.
        expect(view.foldedRanges == collapsedBefore)
        let sections = SmartChecklists.doneSections(in: view.textStorage!)
        expect(sections.count == 2)
        // Every line outside the Done sections can be edited.
        for n in [0, 3, 4] {
            let start = lineStart(n)
            expect(!sections.contains { NSLocationInRange(start, $0.range) })
            expect(view.allowsChecklistEdit([NSRange(location: start, length: 0)], ["z"]))
        }
        // And ⇧⌘Z joins them again.
        undo.redo()
        app.wait(0.05)
        expect(SmartChecklists.doneSections(in: view.textStorage!).count == 1)
    }

    func smartChecklistsForOneNote() {
        defer { settings.smartChecklists = false; app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        settings.smartChecklists = false
        controller.applySettings()
        expect(!controller.textView.smartChecklistsEnabled)
        controller.setSmartChecklists(true)
        expect(controller.textView.smartChecklistsEnabled && controller.note.smartChecklists == true)
        // Settings no longer decide for this note…
        settings.smartChecklists = false
        controller.applySettings()
        expect(controller.textView.smartChecklistsEnabled)
        controller.setSmartChecklists(false)
        settings.smartChecklists = true
        controller.applySettings()
        expect(!controller.textView.smartChecklistsEnabled)
        // …until it goes back to them.
        controller.setSmartChecklists(nil)
        expect(controller.textView.smartChecklistsEnabled)
        let menu = controller.smartChecklistsMenu()
        expect(menu.items.first?.state == .on && menu.items.first?.title == "Use Global Setting (On)")
        // The choice is saved with the note.
        controller.setSmartChecklists(false)
        let data = try! JSONEncoder().encode(controller.note)
        expect(try! JSONDecoder().decode(Note.self, from: data).smartChecklists == false)
        controller.window?.close()
    }
}

@MainActor
let bugs7Checks: [(String, () throws -> Void)] = [
    ("Bugs7Tests.namedLanguageIsHighlighted", { Bugs7Tests().namedLanguageIsHighlighted() }),
    ("Bugs7Tests.unnamedOrUnknownLanguageIsPlain", { Bugs7Tests().unnamedOrUnknownLanguageIsPlain() }),
    ("Bugs7Tests.editingRecolorsLaterLines", { Bugs7Tests().editingRecolorsLaterLines() }),
    ("Bugs7Tests.aliasesWork", { Bugs7Tests().aliasesWork() }),
    ("Bugs7Tests.codeBlocksLeaveRoomForLineNumbers", { Bugs7Tests().codeBlocksLeaveRoomForLineNumbers() }),
    ("Bugs7Tests.pairsTurnOffOneByOne", { Bugs7Tests().pairsTurnOffOneByOne() }),
    ("Bugs7Tests.angleBracketsPair", { Bugs7Tests().angleBracketsPair() }),
    ("Bugs7Tests.mathDeclaresWithColonEquals", { Bugs7Tests().mathDeclaresWithColonEquals() }),
    ("Bugs7Tests.optionCommandDeleteTakesLineAndChildren", { Bugs7Tests().optionCommandDeleteTakesLineAndChildren() }),
    ("Bugs7Tests.notesScrollPastTheirEnd", { Bugs7Tests().notesScrollPastTheirEnd() }),
    ("Bugs7Tests.cropKeepsShapeAndCenterWithModifiers", { Bugs7Tests().cropKeepsShapeAndCenterWithModifiers() }),
    ("Bugs7Tests.emptyCodeLinesAreNumberedOnTheirBaseline", { Bugs7Tests().emptyCodeLinesAreNumberedOnTheirBaseline() }),
    ("Bugs7Tests.tabsInCodeLineUpWithTheCode", { Bugs7Tests().tabsInCodeLineUpWithTheCode() }),
    ("Bugs7Tests.colonEqualsPutsInASlotForEachName", { Bugs7Tests().colonEqualsPutsInASlotForEachName() }),
    ("Bugs7Tests.commasAmongTheNamesKeepTheValuesInStep", { Bugs7Tests().commasAmongTheNamesKeepTheValuesInStep() }),
    ("Bugs7Tests.typingScrollsAsArrowKeysDo", { Bugs7Tests().typingScrollsAsArrowKeysDo() }),
    ("Bugs7Tests.undoingJoinedGroupsPutsThemBack", { Bugs7Tests().undoingJoinedGroupsPutsThemBack() }),
    // Items with the same text, the second of each checked.
    ("Bugs7Tests.undoingJoinedGroupsOfLikeItemsPutsThemBack", {
        Bugs7Tests().undoingJoinedGroupsPutsThemBack(["[ ] foo", "[ ] foo", "", "[ ] bar", "[ ] bar"], checking: [1, 5])
    }),
    ("Bugs7Tests.smartChecklistsForOneNote", { Bugs7Tests().smartChecklistsForOneNote() }),
]
