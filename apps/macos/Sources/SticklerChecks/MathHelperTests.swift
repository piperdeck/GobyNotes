import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Math helpers: the numbers math works with, picking an operation, and its empty slots.
@MainActor
struct MathHelperTests {
    private func termTexts(_ e: Editor) -> [String] {
        e.view.widgetResults.terms.map { (e.text as NSString).substring(with: $0.range) }
    }

    func findsTheNumbersMathWorksWith() {
        let text = ":math\nx := 2 + 1,200.5\nnote 5 here\nmeeting at 3 = fun\nx * 4 =\n□ + 7 =\n:end\n8 + 9 ="
        let s = NSMutableAttributedString(string: text)
        NoteDocument.makeWidgets(in: s)
        let found = NoteDocument.widgets(in: s).map {
            WidgetEngine.Widget(location: $0.location, kind: $0.kind, direction: $0.direction)
        }
        let ns = s.string as NSString
        let results = WidgetEngine.evaluate(MarkedText(ns), widgets: found)
        // The name being set too, but not a line math doesn't work out, or past the `:end`.
        expect(results.terms.map { ns.substring(with: $0.range) } == ["x", "2", "1,200.5", "x", "4", "□", "7"])
        expect(results.terms.map(\.isPlaceholder) == [false, false, false, false, false, true, false])
        // A line with an empty slot waits for it before answering.
        expect(results.answers.map(\.text) == ["4,810"])
        expect(results.mathAreas.count == 1)
        expect(MathExpression.numberRanges(in: "x2 + €3.5 ÷ (10)") == [NSRange(location: 6, length: 3), NSRange(location: 13, length: 2)])
    }

    func variablesAreTermsToo() {
        let e = Editor()
        e.loadWithWidgets(":math\nhourly rate := 20\nx := 3\nx := x + 1\nHourly Rate * x2 + sqrt(x) + pi + y =\n")
        // A variable used is one, by its longest name, once it's been set, and so is one being
        // set; functions, constants and names never set aren't.
        // (`x2` is a name of its own.)
        expect(termTexts(e) == ["hourly rate", "20", "x", "3", "x", "x", "1", "Hourly Rate", "x"])
        let x = (e.text as NSString).range(of: "x + 1").location
        expect(e.mathTerm(at: x) as? Bool == false)
    }

    func termsAreMarkedForDrawing() {
        let e = Editor()
        e.loadWithWidgets(":math\n12 + 3 =\n")
        let twelve = (e.text as NSString).range(of: "12").location
        expect(e.mathTerm(at: twelve) as? Bool == false)
        expect(e.mathTerm(at: twelve + 2) == nil)
        expect(termTexts(e) == ["12", "3"])
    }

    func atOffersOperationsInMathAreas() {
        let e = Editor()
        e.loadWithWidgets("outside\n:math\n")
        e.type("@")
        expect(e.view.operationCompletion?.matches == MathOperation.all)
        expect(e.view.completionMenuContent?.rows.first == CompletionMenu.Row(title: "□ + □", detail: "Add"))
        e.type("sq")
        expect(e.view.operationCompletion?.matches.map(\.name) == ["Square", "Square root"])
        e.type("x")
        expect(e.view.operationCompletion == nil)

        // Not outside a math area, nor in an email address.
        let f = Editor()
        f.loadWithWidgets("outside\n:math ↓\n")
        f.select(7)
        f.type(" @")
        expect(f.view.operationCompletion == nil)
        let g = Editor()
        g.loadWithWidgets(":math\n")
        g.type("me@")
        expect(g.view.operationCompletion == nil)
    }

    func choosingAnOperationFillsInItsSlots() {
        let e = Editor()
        e.loadWithWidgets(":math\n")
        let start = e.caret
        e.type("@")
        e.returnKey()
        expect(e.text.hasSuffix("\n□ + □ ="))
        expect(e.view.operationCompletion == nil)
        expect(e.view.selectedRange() == NSRange(location: start, length: 1))
        // Waiting for numbers: no answer yet.
        expect(e.view.widgetResults.answers.isEmpty)
        e.type("3")
        e.tab()
        expect(e.view.selectedRange() == NSRange(location: start + 4, length: 1))
        e.type("4")
        expect(e.text.hasSuffix("\n3 + 4 ="))
        expect(e.mathAnswer(at: (e.text as NSString).length - 1) as? String == "7")
        // With no slots left, Tab goes round the numbers.
        e.tab()
        expect(e.view.selectedRange() == NSRange(location: start, length: 1))
        e.backtab()
        expect(e.view.selectedRange() == NSRange(location: start + 4, length: 1))
        // One undo takes the operation back out.
    }

    func aNumberBeforeTakesTheFirstSlot() {
        let e = Editor()
        e.loadWithWidgets(":math\n")
        e.type("12 @plu")
        e.returnKey()
        expect(e.text.hasSuffix("\n12 + □ ="))
        // One undo takes the operation back out.
        e.undo.undo()
        expect(e.text.hasSuffix("\n12 @plu"))
        e.undo.redo()
        expect(e.text.hasSuffix("\n12 + □ ="))
        e.select((e.text as NSString).range(of: "□").location, 1)
        e.type("5")
        expect(e.mathAnswer(at: (e.text as NSString).length - 1) as? String == "17")

        let f = Editor()
        f.loadWithWidgets(":math\n")
        f.type("5 @fact")
        f.returnKey()
        expect(f.text.hasSuffix("\n5! ="))
        expect(f.mathAnswer(at: (f.text as NSString).length - 1) as? String == "120")

        // A function after a number multiplies it; nothing is added after an existing `=`.
        let g = Editor()
        g.loadWithWidgets(":math\n")
        g.type("x := 2 @sqrt")
        g.returnKey()
        expect(g.text.hasSuffix("\nx := 2 × sqrt(□)"))
    }

    func escapePutsTheListAway() {
        let e = Editor()
        e.loadWithWidgets(":math\n")
        e.type("@")
        e.press(#selector(NSResponder.cancelOperation(_:)))
        expect(e.view.operationCompletion == nil)
        e.type("a")
        expect(e.view.operationCompletion == nil)
        e.type(" @")
        expect(e.view.operationCompletion != nil)
    }

    func shortcutWrapsTheSelection() {
        let e = Editor()
        e.loadWithWidgets(":math\n9 =")
        let nine = (e.text as NSString).range(of: "9")
        e.select(nine.location, 1)
        expect(e.view.validateMenuItem(NSMenuItem(title: "", action: #selector(NoteTextView.showMathOperations(_:)), keyEquivalent: "")))
        e.view.showMathOperations(nil)
        expect(e.view.operationCompletion?.matches == MathOperation.all)
        expect(e.view.completionMenuContent != nil)
        let sqrt = MathOperation.all.firstIndex { $0.name == "Square root" }!
        for _ in 0..<sqrt { e.press(#selector(NSResponder.moveDown(_:))) }
        expect(e.view.operationCompletion?.selectedOperation.name == "Square root")
        e.returnKey()
        expect(e.text.hasSuffix("\nsqrt(9) ="))
        expect(e.mathAnswer(at: (e.text as NSString).length - 1) as? String == "3")

        // Not outside a math area.
        let f = Editor()
        f.load("plain")
        expect(!f.view.validateMenuItem(NSMenuItem(title: "", action: #selector(NoteTextView.showMathOperations(_:)), keyEquivalent: "")))
    }

    /// Typing with the ⌘. list open finds an operation by name, without typing into the note.
    func typingNarrowsTheShortcutList() {
        let e = Editor()
        e.loadWithWidgets(":math\n9 =")
        let nine = (e.text as NSString).range(of: "9")
        e.select(nine.location, 1)
        e.view.showMathOperations(nil)
        expect(e.view.completionMenuContent?.filter == "")
        e.type("sq")
        expect(e.text.hasSuffix("\n9 ="))
        expect(e.view.operationCompletion?.matches.map(\.name) == ["Square", "Square root"])
        expect(e.view.completionMenuContent?.filter == "sq")
        e.type("uare r")
        expect(e.view.operationCompletion?.matches.map(\.name) == ["Square root"])
        // Delete takes the typing back first.
        for _ in 0..<5 { e.backspace() }
        expect(e.view.operationCompletion?.query == "squ" && e.text.hasSuffix("\n9 ="))
        // Nothing matches: nothing changes.
        e.type("z")
        expect(e.view.operationCompletion?.query == "squ")
        e.type("are r")
        e.returnKey()
        expect(e.text.hasSuffix("\nsqrt(9) ="))
        expect(e.view.operationCompletion == nil)

        // A number typed first goes into the note, as usual.
        let f = Editor()
        f.loadWithWidgets(":math\n")
        f.view.showMathOperations(nil)
        f.type("5")
        expect(f.text.hasSuffix("\n5") && f.view.operationCompletion == nil)
    }

    func choosingAnOperationPutsTheListAway() {
        let present = NoteTextView.presentCompletionMenu
        defer { NoteTextView.presentCompletionMenu = present }
        var shown: CompletionMenu.Content??
        NoteTextView.presentCompletionMenu = { _, content in shown = .some(content) }

        // Opened with ⌘.
        let e = Editor()
        e.loadWithWidgets(":math\n")
        e.view.showMathOperations(nil)
        expect(shown??.rows.isEmpty == false)
        e.returnKey()
        expect(shown == .some(nil))

        // Opened by typing `@`.
        shown = nil
        let f = Editor()
        f.loadWithWidgets(":math\n")
        f.type("@")
        expect(shown??.rows.isEmpty == false)
        f.returnKey()
        expect(shown == .some(nil))
    }

    func operationsKeepTheirPlaceInTheExpression() {
        /// `line` with the first `selected` in it selected and `name` chosen from the list ⌘.
        /// opens: the line it makes.
        func choose(_ name: String, in line: String, selecting selected: String) -> String {
            let e = Editor()
            e.loadWithWidgets(":math\n" + line)
            let start = (e.text as NSString).range(of: "\n").location + 1
            let found = (e.text as NSString).range(of: selected, options: [], range: NSRange(location: start, length: (e.text as NSString).length - start))
            e.select(found.location, found.length)
            e.view.showMathOperations(nil)
            for _ in 0..<MathOperation.all.firstIndex(where: { $0.name == name })! { e.press(#selector(NSResponder.moveDown(_:))) }
            e.returnKey()
            return (e.text as NSString).substring(from: start)
        }
        expect(choose("Add", in: "□ ^ 2 =", selecting: "□") == "(□ + □) ^ 2 =")
        expect(choose("Add", in: "4 ^ 2 =", selecting: "4") == "(4 + □) ^ 2 =")
        expect(choose("Power", in: "□ ^ 2 =", selecting: "□") == "(□^□) ^ 2 =")
        expect(choose("Square root", in: "□ ^ 2 =", selecting: "□") == "sqrt(□) ^ 2 =")
        expect(choose("Factorial", in: "□ ^ 2 =", selecting: "□") == "□! ^ 2 =")
        expect(choose("Add", in: "10 − □ =", selecting: "□") == "10 − (□ + □) =")
        expect(choose("Multiply", in: "10 − □ =", selecting: "□") == "10 − □ × □ =")
        expect(choose("Add", in: "10 + □ =", selecting: "□") == "10 + □ + □ =")
        expect(choose("Multiply", in: "8 ÷ □ =", selecting: "□") == "8 ÷ (□ × □) =")
        expect(choose("Subtract", in: "2 × □ + 1 =", selecting: "□") == "2 × (□ − □) + 1 =")
        expect(choose("Add", in: "□! =", selecting: "□") == "(□ + □)! =")
        expect(choose("Add", in: "x = □ × 3", selecting: "□") == "x = (□ + □) × 3")
        expect(choose("Add", in: "(□) × 3 =", selecting: "□") == "(□ + □) × 3 =")
        expect(choose("Add", in: "sqrt(□) =", selecting: "□") == "sqrt(□ + □) =")
        expect(choose("Add", in: "□ =", selecting: "□") == "□ + □ =")

        // The first empty slot is still selected, inside the parentheses.
        let e = Editor()
        e.loadWithWidgets(":math\n□ ^ 2 =")
        let slot = (e.text as NSString).range(of: "□")
        e.select(slot.location, 1)
        e.view.showMathOperations(nil)
        e.returnKey()
        expect(e.view.selectedRange() == NSRange(location: slot.location + 1, length: 1))

        // Typed `@` after an operator gets them too.
        let f = Editor()
        f.loadWithWidgets(":math\n")
        f.type("2 × @")
        f.returnKey()
        expect(f.text.hasSuffix("\n2 × (□ + □) ="))
    }

    func clickingANumberSelectsIt() throws {
        let e = Editor()
        e.loadWithWidgets(":math\n120 + 3 =\n")
        e.view.layoutManager?.ensureLayout(for: e.view.textContainer!)
        let term = try require(e.view.widgetResults.terms.first)
        let glyphs = e.view.layoutManager!.glyphRange(forCharacterRange: term.range, actualCharacterRange: nil)
        let rect = e.view.layoutManager!.boundingRect(forGlyphRange: glyphs, in: e.view.textContainer!)
            .offsetBy(dx: e.view.textContainerOrigin.x, dy: e.view.textContainerOrigin.y)
        expect(e.view.mathTerm(at: NSPoint(x: rect.midX, y: rect.midY)) == term)
        expect(e.view.mathTerm(at: NSPoint(x: rect.maxX + 40, y: rect.midY)) == nil)
        // A plain click leaves the caret in it, which then selects the whole number.
        e.select(term.range.location + 1)
        e.view.selectClickedTerm(term, selectionBefore: NSRange(location: 0, length: 0))
        expect(e.view.selectedRange() == term.range)
        // Clicking it again places the caret.
        e.select(term.range.location + 1)
        e.view.selectClickedTerm(term, selectionBefore: term.range)
        expect(e.view.selectedRange() == NSRange(location: term.range.location + 1, length: 0))
        // Typing replaces it.
        e.select(term.range.location, term.range.length)
        e.type("7")
        expect(e.text.hasSuffix("\n7 + 3 =\n"))
    }

    func selectingAVariableWhereItsSetSelectsItEverywhere() {
        let e = Editor()
        e.loadWithWidgets(":math\nrate := 5\nunit price := 2\ntotal := rate * unit price =\nrate := rate + 1\nrate + 1 =\n:end\nrate := 9\nrate =")
        let ns = e.text as NSString
        func ranges(of word: String) -> [NSRange] {
            var found: [NSRange] = []
            var search = NSRange(location: 0, length: ns.length)
            while case let r = ns.range(of: word, range: search), r.location != NSNotFound {
                found.append(r)
                search = NSRange(location: NSMaxRange(r), length: ns.length - NSMaxRange(r))
            }
            return found
        }
        let rates = ranges(of: "rate")
        // The name, where it's set: every rate in the math area, not the ones after its :end.
        e.select(rates[0].location, rates[0].length)
        e.view.selectVariableEverywhere()
        let all = ([e.view.selectedRange()] + e.view.extraCursors.map(\.range)).sorted { $0.location < $1.location }
        expect(all == Array(rates.prefix(5)))
        expect(e.view.selectedRange() == rates[0])
        // Typing renames it everywhere.
        e.type("r")
        expect(e.text.hasPrefix("\u{FFFC}\nr := 5\nunit price := 2\ntotal := r * unit price =\nr := r + 1\nr + 1 =\n"))
        // A plain click goes back to one cursor.
        e.select(2)
        expect(!e.view.hasExtraCursors)

        // Part of a name, or a use of it, doesn't.
        let f = Editor()
        f.loadWithWidgets(":math\nunit price := 2\nunit price * 2 =")
        f.select(6, 4)
        f.view.selectVariableEverywhere()
        expect(!f.view.hasExtraCursors)
        let use = (f.text as NSString).range(of: "unit price", options: .backwards)
        f.select(use.location, use.length)
        f.view.selectVariableEverywhere()
        expect(!f.view.hasExtraCursors)
        f.select(2, 10)
        f.view.selectVariableEverywhere()
        expect(f.view.extraCursors.map(\.range) == [use])
    }

    func tabStillIndentsElsewhere() {
        let e = Editor()
        e.loadWithWidgets(":math\n2 + 2 =\nwords")
        e.tab()
        expect(e.text.hasSuffix("\n\twords"))
        let f = Editor()
        f.load("1 + 2 =")
        f.tab()
        expect(f.text == "\t1 + 2 =")
    }
}

@MainActor
let mathHelperChecks: [(String, () throws -> Void)] = [
    ("MathHelperTests.findsTheNumbersMathWorksWith", { MathHelperTests().findsTheNumbersMathWorksWith() }),
    ("MathHelperTests.variablesAreTermsToo", { MathHelperTests().variablesAreTermsToo() }),
    ("MathHelperTests.termsAreMarkedForDrawing", { MathHelperTests().termsAreMarkedForDrawing() }),
    ("MathHelperTests.atOffersOperationsInMathAreas", { MathHelperTests().atOffersOperationsInMathAreas() }),
    ("MathHelperTests.choosingAnOperationFillsInItsSlots", { MathHelperTests().choosingAnOperationFillsInItsSlots() }),
    ("MathHelperTests.aNumberBeforeTakesTheFirstSlot", { MathHelperTests().aNumberBeforeTakesTheFirstSlot() }),
    ("MathHelperTests.escapePutsTheListAway", { MathHelperTests().escapePutsTheListAway() }),
    ("MathHelperTests.shortcutWrapsTheSelection", { MathHelperTests().shortcutWrapsTheSelection() }),
    ("MathHelperTests.typingNarrowsTheShortcutList", { MathHelperTests().typingNarrowsTheShortcutList() }),
    ("MathHelperTests.choosingAnOperationPutsTheListAway", { MathHelperTests().choosingAnOperationPutsTheListAway() }),
    ("MathHelperTests.operationsKeepTheirPlaceInTheExpression", { MathHelperTests().operationsKeepTheirPlaceInTheExpression() }),
    ("MathHelperTests.clickingANumberSelectsIt", { try MathHelperTests().clickingANumberSelectsIt() }),
    ("MathHelperTests.selectingAVariableWhereItsSetSelectsItEverywhere", { MathHelperTests().selectingAVariableWhereItsSetSelectsItEverywhere() }),
    ("MathHelperTests.tabStillIndentsElsewhere", { MathHelperTests().tabStillIndentsElsewhere() }),
]
