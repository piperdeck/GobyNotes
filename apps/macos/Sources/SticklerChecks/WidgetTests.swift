import AppKit
@testable import SticklerCore
@testable import SticklerKit

extension Editor {
    /// Loads `text` with a widget in place of each `:sum`, `:count`, `:math` or `:end` line.
    func loadWithWidgets(_ text: String) {
        let s = NoteDocument.attributedString(text: text, bold: [], italic: [])
        NoteDocument.makeWidgets(in: s)
        view.setContent(s)
    }

    func widget(at index: Int) -> WidgetBlock? {
        (attribute(.attachment, at: index) as? WidgetAttachment)?.block
    }

    var widgetValues: [String] { view.widgetAttachments.map(\.1.block.value) }
}

/// The widget engine on its own: sightlines, sums, word counts and math.
@MainActor
struct WidgetEngineTests {
    private func widgets(_ text: String) -> (NSString, [WidgetEngine.Widget]) { Self.widgets(text) }

    static func widgets(_ text: String) -> (NSString, [WidgetEngine.Widget]) {
        let s = NSMutableAttributedString(string: text)
        NoteDocument.makeWidgets(in: s)
        let found = NoteDocument.widgets(in: s).map {
            WidgetEngine.Widget(location: $0.location, kind: $0.kind, direction: $0.direction)
        }
        return (s.string as NSString, found)
    }

    func findsStandaloneNumbers() {
        let s = "rent 1,200.50 and 10-5, H2O v2 -3 .5 3kg" as NSString
        let values = Numbers.find(in: s, range: NSRange(location: 0, length: s.length)).map(\.value)
        expect(values == [1200.5, 10, 5, -3, 0.5, 3])
    }

    func sumLooksDownToEnd() {
        let (s, found) = widgets("above 100\n:sum ↓\n1\n2.5\n:end\n1000")
        let results = WidgetEngine.evaluate(MarkedText(s), widgets: found)
        expect(results.values[found[0].location] == "3.5")
        expect(results.highlights.count == 2)
    }

    func sumLooksUp() {
        let (s, found) = widgets("4\n:end\n1\n2\n:sum ↑\n100")
        let results = WidgetEngine.evaluate(MarkedText(s), widgets: found)
        expect(found[1].direction == .up)
        expect(results.values[found[1].location] == "3")
    }

    func numbersKnowWhichSumsSawThem() {
        let (s, found) = widgets("5\n:sum ↑\n:sum ↓\n7\n:sum ↑")
        let results = WidgetEngine.evaluate(MarkedText(s), widgets: found)
        let sums = found.map(\.location)
        expect(results.values[found[2].location] == "12")
        let seven = results.highlights.first { s.substring(with: $0.range) == "7" }
        expect(seven?.sums == [sums[1], sums[2]])
        let five = results.highlights.first { s.substring(with: $0.range) == "5" }
        expect(five?.sums == [sums[0], sums[2]])
    }

    func sumsCountMathAnswersAsNumbers() {
        func evaluate(_ text: String, _ options: NoteWidget.SumOptions = .init()) -> (NSString, [WidgetEngine.Widget], WidgetEngine.Results) {
            let (s, found) = widgets(text)
            let withOptions = found.map { w -> WidgetEngine.Widget in var w = w; if w.kind == .sum { w.sum = options }; return w }
            return (s, withOptions, WidgetEngine.evaluate(MarkedText(s), widgets: withOptions))
        }
        let text = ":sum\n:math\n2 + 3 =\n10\n4 / 0 =\n1 + □ =\nx = 6\n7 * 2 ="
        // Everything: every number on each line, answers included: 2 + 3 + 5, 10, 4 + 0 (err), 1, 6, 7 + 2 + 14.
        let (s, found, results) = evaluate(text)
        expect(results.values[found[0].location] == "54")
        let numbers = results.highlights.map { s.substring(with: $0.range) }
        expect(numbers.contains("2") && numbers.contains("3") && numbers.contains("10"))
        let answer = results.answers.first { $0.text == "5" }
        expect(answer.map { results.answerSums[$0.location] == [found[0].location] } == true)
        // End of line: an answer ends its line, so it's what counts there: 5, 10, 6, 14.
        let (_, endFound, endResults) = evaluate(text, .init(endOfLine: true))
        expect(endResults.values[endFound[0].location] == "35")
        // Answers count wherever the sum sees them, whichever way the math looks.
        let (_, plain, plainResults) = evaluate("2.5 + 3 =\n:sum ↑\n:math ↑", .init(endOfLine: true))
        expect(plainResults.values[plain[0].location] == "5.5")
        // Without math there are no answers, just the numbers as written.
        let (_, others, otherResults) = evaluate("2 + 3 =\n:sum ↑")
        expect(otherResults.values[others[0].location] == "5")
    }

    func sumOptionsChooseWhatCounts() {
        func total(_ text: String, _ options: NoteWidget.SumOptions = .init(), tables: [Int: [[String]]] = [:]) -> String? {
            let s = NSMutableAttributedString(string: text)
            NoteDocument.makeWidgets(in: s)
            let found = NoteDocument.widgets(in: s).map {
                WidgetEngine.Widget(location: $0.location, kind: $0.kind, direction: $0.direction, sum: options)
            }
            return WidgetEngine.evaluate(MarkedText(s.string as NSString), widgets: found, tables: tables).values[found[0].location]
        }
        let text = ":sum\n3 apples 2\n7 pears\nrent 100.\n`5` and \"6\" and “8” 1"
        // Everything, leaving out backticks and quotes: 3 + 2 + 7 + 100 + 1.
        expect(total(text) == "113")
        // Only what ends each line: 2, 100, 1.
        expect(total(text, .init(endOfLine: true)) == "103")
        // Counting what's in backticks and quotation marks too.
        expect(total(text, .init(ignoreCode: false, ignoreQuotes: false)) == "132")
        // A number in backticks at the end of a line doesn't count, and nothing before it does instead.
        expect(total(":sum\nitem 4 `9`", .init(endOfLine: true)) == "0")
        // Tables, by their cells' text, when asked.
        let table = ":sum\n1\n\u{FFFC}"
        let cells = [4: [["10", "x 20"], ["`30`", ""]]]
        expect(total(table, tables: cells) == "1")
        expect(total(table, .init(ignoreTables: false), tables: cells) == "31")
        expect(total(table, .init(endOfLine: true, ignoreTables: false), tables: cells) == "31")
        // Where they are in their cells, for highlighting.
        let s = NSMutableAttributedString(string: table)
        NoteDocument.makeWidgets(in: s)
        let sum = WidgetEngine.Widget(location: 0, kind: .sum, direction: .down, sum: .init(ignoreTables: false))
        let spots = WidgetEngine.evaluate(MarkedText(s.string as NSString), widgets: [sum], tables: cells).tableHighlights
        expect(spots[.init(table: 4, row: 0, column: 0, range: NSRange(location: 0, length: 2))] == [0])
        expect(spots[.init(table: 4, row: 0, column: 1, range: NSRange(location: 2, length: 2))] == [0])
        expect(spots.count == 2)
    }

    func sumsLeaveOutCodeBlocks() {
        let (s, found) = widgets(":sum\n1\n```\n20\n```\n300 `4`")
        expect(WidgetEngine.evaluate(MarkedText(s), widgets: found).values[found[0].location] == "301")
        let (t, math) = widgets(":sum\n:math\n1 + 1 =\n```\n2 + 2 =\n```")
        expect(WidgetEngine.evaluate(MarkedText(t), widgets: math).values[math[0].location] == "4")
    }

    func countsWords() {
        let (s, found) = widgets(":count\nThe quick brown fox.\n# jumps over\n:end\nnot these")
        let results = WidgetEngine.evaluate(MarkedText(s), widgets: found)
        expect(results.values[found[0].location] == "6")
    }

    func evaluatesExpressions() {
        expect(MathExpression.evaluate("3+4") == 7)
        expect(MathExpression.evaluate("2 + 3 × 4") == 14)
        expect(MathExpression.evaluate("(2 + 3) * 4") == 20)
        expect(MathExpression.evaluate("-2^2") == -4)
        expect(MathExpression.evaluate("2^3^2") == 512)
        expect(MathExpression.evaluate("200 * 15%") == 30)
        expect(MathExpression.evaluate("$1,200 / 4") == 300)
        expect(MathExpression.evaluate("sqrt(16) + abs(-2)") == 6)
        expect(MathExpression.evaluate("1/0") == nil)
        expect(MathExpression.evaluate("3 +") == nil)
        expect(MathExpression.evaluate("carrots", variables: ["carrots": 4]) == 4)
        expect(MathExpression.evaluate("carrot price * 2", variables: ["carrot price": 1.5]) == 3)
    }

    func mathAreaAnswersAndAssigns() {
        // Only `:=` sets a variable, so a name not set yet, then `=`, can't be worked out.
        let (s, found) = widgets(":math\ncarrots := 4\nprice =\ncarrots =\nCarrots * 3 =\n3+4=\ntotal := carrots + 1 =\noops + 1 =\n5 / 0 =\nsqrt(-1) =\n3 + =\njust text\n:end\n1+1=")
        let results = WidgetEngine.evaluate(MarkedText(s), widgets: found)
        let texts = results.answers.map(\.text)
        expect(texts == ["err", "4", "12", "7", "5", "err", "err", "err", "err"])
        // Each is drawn after the line's last character.
        let first = results.answers[1]
        expect(s.substring(with: NSRange(location: first.location, length: 1)) == "=")
    }

    func formatsNumbers() {
        expect(Numbers.format(1234567) == "1,234,567")
        expect(Numbers.format(0.1 + 0.2) == "0.3")
        expect(Numbers.format(2.5, decimals: 2) == "2.50")
        expect(Numbers.format(-0.0001, decimals: 2) == "0.00")
    }

    func factorials() {
        expect(MathExpression.evaluate("5!") == 120)
        expect(MathExpression.evaluate("0!") == 1)
        expect(MathExpression.evaluate("3! + 1") == 7)
        expect(MathExpression.evaluate("(2+1)!") == 6)
        expect(MathExpression.evaluate("2 * 3!^2") == 72)
        expect(MathExpression.evaluate("-3!") == -6)
        expect(MathExpression.evaluate("3!!") == 720)
        expect(MathExpression.evaluate("2.5!") == nil)
        expect(MathExpression.evaluate("(-1)!") == nil)
        expect(MathExpression.evaluate("171!") == nil)
    }

    func hugeAndTinyAnswersAreScientific() {
        expect(Numbers.formatAnswer(123456789) == "123,456,789")
        expect(Numbers.formatAnswer(1e15) == "1 × 10^15")
        expect(Numbers.formatAnswer(-2.5e20) == "-2.5 × 10^20")
        expect(Numbers.formatAnswer(Double(MathExpression.factorial(25)!)) == "1.5511 × 10^25")
        expect(Numbers.formatAnswer(0.0001) == "0.0001")
        expect(Numbers.formatAnswer(0.000001234) == "1.234 × 10^-6")
        expect(Numbers.formatAnswer(9.99999e20) == "1 × 10^21")
        expect(Numbers.formatAnswer(0) == "0")
        // Math reads the notation back.
        expect(abs(MathExpression.evaluate("1.5 × 10^25 / 10^24")! - 15) < 1e-9)
    }

    func fractionsWhenTheyAreExact() {
        expect(Numbers.fraction(0.75)! == (3, 4))
        expect(Numbers.fraction(-7.0 / 3)! == (-7, 3))
        expect(Numbers.fraction(0.1 + 0.2)! == (3, 10))
        expect(Numbers.fraction(2) == nil)
        expect(Numbers.fraction(.pi) == nil)
        expect(Numbers.fraction(2.0.squareRoot()) == nil)
        let (s, found) = widgets(":math\n3 / 4 =\n1/3 + 1/6 =\n6 / 3 =\nsqrt(2) =\n3 + 1/4 =\n0 - 7/3 =")
        var withFractions = found
        withFractions[0].math = .init(fractions: true)
        expect(WidgetEngine.evaluate(MarkedText(s), widgets: found).answers.map(\.text).prefix(5) == ["0.75", "0.5", "2", "1.4142135624", "3.25"])
        let texts = WidgetEngine.evaluate(MarkedText(s), widgets: withFractions).answers.map(\.text)
        expect(texts.prefix(5) == ["0.75 (3/4)", "0.5 (1/2)", "2", "1.4142135624", "3.25 (3 + 1/4)"] && texts[5].hasSuffix(" (-2 - 1/3)"))
        withFractions[0].math = .init(fractions: true, improper: true)
        expect(WidgetEngine.evaluate(MarkedText(s), widgets: withFractions).answers.map(\.text)[4] == "3.25 (13/4)")
    }
}

/// Widgets in the editor: making them, what they show, and how they behave as text.
@MainActor
struct WidgetEditorTests {
    func typingColonOffersWidgets() {
        let e = Editor()
        e.type(":")
        expect(e.view.widgetCompletion?.matches == NoteMacro.all)
        e.type("s")
        expect(e.view.widgetCompletion?.matches == [.widget(.sum)])
        e.type("x")
        expect(e.view.widgetCompletion == nil)
    }

    func noOfferMidLineOrInCode() {
        let e = Editor()
        e.type("time :s")
        expect(e.view.widgetCompletion == nil)
        let f = Editor()
        f.load("```\n\n```")
        f.select(4)
        f.type(":s")
        expect(f.view.widgetCompletion == nil)
    }

    func returnChoosesHighlightedWidget() {
        let e = Editor()
        e.type(":")
        e.press(#selector(NSResponder.moveDown(_:)))
        expect(e.view.widgetCompletion?.selectedMacro == .widget(.count))
        e.returnKey()
        expect(e.widget(at: 0)?.kind == .count)
        expect(e.text == "\u{FFFC}\n")
        expect(e.caret == 2)
        expect(e.view.widgetCompletion == nil)
        // One undo brings back what was typed.
        e.undo.undo()
        expect(e.text == ":")
    }

    func typingNameAndSpaceMakesWidget() {
        let e = Editor()
        e.load("first\n\nlast")
        e.select(6)
        e.type(":sum 4")
        expect(e.widget(at: 6)?.kind == .sum)
        expect(e.text == "first\n\u{FFFC}\n4\nlast")
        expect(e.widget(at: 6)?.value == "4")
    }

    func aliasesWorkLikeWidgetNames() {
        let settings = Settings.shared
        let saved = settings.widgetAliasText
        defer { settings.widgetAliasText = saved }
        // Cleaned up: lowercase letters only, never a real name, each claimed once.
        settings.widgetAliasText = ["sum": "Total, :add, sum, x1", "count": "add words", "table": "grid"]
        expect(settings.widgetAliases == ["sum": ["total", "add"], "count": ["words"], "table": ["grid"]])
        expect(NoteMacro.named("TOTAL") == .widget(.sum) && NoteMacro.named("grid") == .table)

        let e = Editor()
        e.type(":to")
        expect(e.view.widgetCompletion?.matches == [.widget(.sum), .widget(.toc), .stamp(.today)])
        expect(e.view.completionMenuContent?.rows.first?.title == ":total")
        e.type("tal 3")
        expect(e.widget(at: 0)?.kind == .sum)
        expect(e.widget(at: 0)?.value == "3")
        // A real name is offered as itself.
        let f = Editor()
        f.type(":cou")
        expect(f.view.widgetCompletion?.matches == [.widget(.count)])
        expect(f.view.completionMenuContent?.rows.first?.title == ":count")
        // Pasted lines that spell an alias make the widget too.
        expect(NoteWidget.parse(":add ↑")! == (.sum, .up))
    }

    func escapeDismissesUntilLineChanges() {
        let e = Editor()
        e.type(":su")
        e.press(#selector(NSResponder.cancelOperation(_:)))
        expect(e.view.widgetCompletion == nil)
        e.returnKey()
        expect(e.text == ":su\n")
        e.backspace()
        e.backspace()
        expect(e.view.widgetCompletion?.matches == [.widget(.sum)])
    }

    func sumUpdatesAsYouType() {
        let e = Editor()
        e.type(":sum ")
        e.type("12 apples\n30 pears")
        expect(e.widgetValues == ["42"])
        let numberIndex = (e.text as NSString).range(of: "30").location
        expect(e.numberHighlight(at: numberIndex) as? [Int] == [0])
        // Deleting the widget clears the highlights.
        e.select(0, 1)
        e.backspace()
        expect(e.numberHighlight(at: numberIndex - 1) == nil)
    }

    func hoveringASumHighlightsItsNumbers() {
        let e = Editor()
        e.loadWithWidgets(":sum ↓\n1\n:sum ↓\n2")
        expect(e.widgetValues == ["3", "2"])
        let lm = e.view.noteLayoutManager
        expect(lm.hoveredSum == nil)
        let second = (e.text as NSString).range(of: "\n\u{FFFC}").location + 1
        let rect = e.view.rect(forCharacterAt: second)
        e.view.setHoveredSum(e.view.widgetChip(at: NSPoint(x: rect.minX + 4, y: rect.midY)))
        expect(lm.hoveredSum == second)
        // Typing above it keeps the highlight on the same sum.
        e.select(3, 0)
        e.type("0")
        expect(lm.hoveredSum == second + 1 && e.widgetValues == ["12", "2"])
        e.view.setHoveredSum(nil)
        expect(lm.hoveredSum == nil)
    }

    func arrowSetsDirection() {
        let e = Editor()
        // A new widget looks both ways, up to an `:end`.
        e.loadWithWidgets("1\n:end\n5\n:sum\n7")
        expect(e.widget(at: 6)?.direction == .both && e.widget(at: 6)?.value == "12")
        e.event { e.view.setWidgetDirection(.up, at: 6) }
        expect(e.widget(at: 6)?.direction == .up && e.widget(at: 6)?.value == "5")
        e.event { e.view.setWidgetDirection(.down, at: 6) }
        expect(e.widget(at: 6)?.value == "7")
        e.undo.undo()
        expect(e.widget(at: 6)?.direction == .up && e.widget(at: 6)?.value == "5")
        // Written out, only a direction other than the default shows.
        expect(NoteWidget(location: 0, kind: .sum).text == ":sum" && NoteWidget(location: 0, kind: .sum, direction: .down).text == ":sum ↓")
        expect(NoteWidget.parse(":count ↕")! == (.count, .both) && NoteWidget.parse(":paste ↕") == nil && NoteWidget.parse(":paste")! == (.paste, .down))
    }

    func wordCountCanCountCharacters() {
        let e = Editor()
        e.loadWithWidgets(":count\n# Big day\n• two words\n\t[ ] ok :sum")
        expect(e.widgetValues == ["6"])
        var options = NoteWidget.CountOptions(mode: .characters)
        e.event { e.view.setCountOptions(options, forWidgetAt: 0) }
        // "Big day" 7, "two words" 9, "ok :sum" 7; marks, indents and line breaks don't count.
        expect(e.widgetValues == ["23"])
        options.whitespace = false
        e.event { e.view.setCountOptions(options, forWidgetAt: 0) }
        expect(e.widgetValues == ["20"])
        expect(e.widget(at: 0)?.count == options)
        // The options are saved with the widget, and undo takes each change back.
        expect(NoteDocument.widgets(in: e.view.textStorage!).first?.count == options)
        e.undo.undo()
        expect(e.widgetValues == ["23"])
        e.undo.undo()
        expect(e.widgetValues == ["6"] && NoteDocument.widgets(in: e.view.textStorage!).first?.count == nil)
    }

    func countsReachIntoTablesNotWidgets() {
        // A widget, an image or a table's own character never counts; a table's cells do.
        let s = "a\u{FFFC}b c\n\u{FFFC}\nHidden line\nlast" as NSString
        let all = NSRange(location: 0, length: s.length)
        let tables = [6: [["two words", "x"], ["one\nmore line"]]]
        let folded = [NSRange(location: 8, length: 12)]
        func count(_ o: NoteWidget.CountOptions) -> Int? { WidgetEngine.count(MarkedText(s), all, options: o, tables: tables, folded: folded) }
        expect(count(.init(mode: .characters, ignoreCollapsed: true, ignoreTables: true)) == 8)
        expect(count(.init(mode: .words, ignoreTables: true)) == 6)
        expect(count(.init(mode: .words)) == 12)
        expect(count(.init(mode: .words, ignoreCollapsed: true)) == 10)
        // The table's own line isn't a line, blank or not; each line of each cell is.
        expect(count(.init(mode: .lines, blankLines: true, ignoreTables: true)) == 3)
        expect(count(.init(mode: .lines)) == 7)
        expect(count(.init(mode: .regex, pattern: "line")) == 2)
    }

    func countInEditorSeesTableCells() {
        let e = Editor()
        e.loadWithTable("@table\n:count ↑", cells: [["two words", "three more words"]])
        NoteDocument.makeWidgets(in: e.view.textStorage!)
        e.view.refreshWidgets()
        expect(e.widgetValues == ["5"])
    }

    func countModes() throws {
        var title = LineStyle(line: 0, style: "heading")
        title.level = 1
        let s = StyledLines("Title\nOne. Two, `three`!\n\n```\ncode line\n```\nfour cats Cat", styles: [title])
        let all = NSRange(location: 0, length: s.lineText.length)
        func count(_ o: NoteWidget.CountOptions) -> Int? { WidgetEngine.count(s, all, options: o) }
        expect(count(.init(mode: .lines)) == 6)
        expect(count(.init(mode: .lines, blankLines: true)) == 7)
        expect(count(.init(mode: .lines, ignoreHeadings: true, ignoreCode: true)) == 2)
        // "Title", "One.", "Two, `three`!", "code line", "four cats Cat" (fences have no letters).
        expect(count(.init(mode: .sentences)) == 5)
        expect(count(.init(mode: .words, ignoreCode: true)) == 6)
        expect(count(.init(mode: .characters, whitespace: false, punctuation: false, ignoreHeadings: true, ignoreCode: true)) == 17)
        expect(count(.init(mode: .regex, pattern: "cat")) == 1)
        expect(count(.init(mode: .regex, pattern: "cat", ignoreCase: true)) == 2)
        expect(count(.init(mode: .regex, pattern: "^\\w+")) == 4)
        expect(count(.init(mode: .regex, pattern: "x*")) == 0)
        expect(count(.init(mode: .regex, pattern: "(")) == nil)
        expect(count(.init(mode: .regex)) == nil)
        // Notes saved before modes read back: `:wc` and `characters`.
        let old = try JSONDecoder().decode(NoteWidget.self, from: Data(#"{"location":0,"kind":"wc","direction":"down","count":{"characters":true,"whitespace":false,"widgets":false}}"#.utf8))
        expect(old.kind == .count && old.count == .init(mode: .characters, whitespace: false))
        let saved = try JSONDecoder().decode(NoteWidget.CountOptions.self, from: JSONEncoder().encode(NoteWidget.CountOptions(mode: .regex, pattern: "a+")))
        expect(saved == .init(mode: .regex, pattern: "a+"))
        expect(NoteWidget.parse(":wc ↑")! == (.count, .up))
    }

    func clickingAWordCountOpensItsOptions() throws {
        let e = Editor()
        e.loadWithWidgets(":count\nsome words")
        var shown: NoteWidget.CountOptions?
        var change: ((NoteWidget.CountOptions) -> Void)?
        let saved = NoteTextView.presentCountOptions
        NoteTextView.presentCountOptions = { _, options, _, _, onChange, _ in shown = options; change = onChange }
        defer { NoteTextView.presentCountOptions = saved }
        e.view.layoutManager?.ensureLayout(for: e.view.textContainer!)
        let hit = try require(e.view.widgetChip(at: NSPoint(x: e.view.textContainerOrigin.x + 6, y: e.view.rect(forCharacterAt: 0).midY)))
        let chip = try require(e.view.countChip(at: NSPoint(x: hit.rect.minX + 4, y: hit.rect.midY)))
        e.view.showCountOptions(at: chip.index, rect: chip.rect)
        expect(shown == .words)
        e.event { change?(NoteWidget.CountOptions(mode: .characters)) }
        expect(e.widgetValues == ["10"])
    }

    func clickingASumOpensItsOptions() throws {
        let e = Editor()
        e.loadWithWidgets(":sum\n3 apples 2\n\"5\"")
        var shown: NoteWidget.SumOptions?
        var change: ((NoteWidget.SumOptions) -> Void)?
        var turn: ((NoteWidget.Direction) -> Void)?
        let saved = NoteTextView.presentSumOptions
        NoteTextView.presentSumOptions = { _, options, direction, _, onChange, onDirection in
            expect(direction == .both)
            shown = options; change = onChange; turn = onDirection
        }
        defer { NoteTextView.presentSumOptions = saved }
        e.view.layoutManager?.ensureLayout(for: e.view.textContainer!)
        let hit = try require(e.view.widgetChip(at: NSPoint(x: e.view.textContainerOrigin.x + 6, y: e.view.rect(forCharacterAt: 0).midY)))
        let chip = try require(e.view.optionsChip(at: NSPoint(x: hit.rect.minX + 4, y: hit.rect.midY)))
        expect(chip.kind == .sum)
        e.view.showWidgetOptions(at: chip.index, rect: chip.rect)
        expect(shown == NoteWidget.SumOptions())
        expect(e.widgetValues == ["5"])
        e.event { change?(.init(endOfLine: true, ignoreQuotes: false)) }
        expect(e.widgetValues == ["7"])
        expect(NoteDocument.widgets(in: e.view.textStorage!).first?.sum == .init(endOfLine: true, ignoreQuotes: false))
        e.undo.undo()
        expect(e.widgetValues == ["5"])
        // Its arrow opens the same options, where it can be pointed another way.
        let arrow = try require(e.view.optionsChip(at: NSPoint(x: hit.rect.maxX - 4, y: hit.rect.midY)))
        expect(arrow.index == chip.index && e.view.widgetArrow(at: NSPoint(x: hit.rect.maxX - 4, y: hit.rect.midY)) == nil)
        e.event { turn?(.up) }
        expect(e.widget(at: chip.index)?.direction == .up && e.widgetValues == ["0"])
    }

    func sumsAndMathCanIgnoreHeadings() {
        // Line 1 is a heading, kept beside the text.
        var heading = LineStyle(line: 1, style: "heading")
        heading.level = 1
        let (s, found) = WidgetEngineTests.widgets(":sum\n5 =\n3")
        let sumLines = StyledLines(s as String, styles: [heading])
        expect(WidgetEngine.evaluate(sumLines, widgets: found).values[found[0].location] == "8")
        var sum = found
        sum[0].sum = .init(ignoreHeadings: true)
        expect(WidgetEngine.evaluate(sumLines, widgets: sum).values[found[0].location] == "3")
        // Math leaves headings alone unless told not to.
        let (m, maths) = WidgetEngineTests.widgets(":math\n1 + 1 =\n2 + 2 =")
        let mathLines = StyledLines(m as String, styles: [heading])
        expect(WidgetEngine.evaluate(mathLines, widgets: maths).answers.map(\.text) == ["4"])
        var all = maths
        all[0].math = .init(ignoreHeadings: false)
        expect(WidgetEngine.evaluate(mathLines, widgets: all).answers.map(\.text) == ["2", "4"])
        // So does count.
        let lines = StyledLines("a\nTitle\nb", styles: [heading])
        expect(WidgetEngine.count(lines, NSRange(location: 0, length: 9), options: .init(mode: .lines, ignoreHeadings: true)) == 2)
        // A quote line holding ``` isn't a fence, so the tag below it isn't in code.
        var note = Note(text: "```\n#tag\n```")
        note.styles = [LineStyle(line: 0, style: "quote")]
        note.makeTagsFromText()
        var fenced = Note(text: "```\n#tag\n```")
        fenced.makeTagsFromText()
        expect(note.tags == ["tag"] && fenced.tags == [])
        // Old saved options get the new ones' defaults.
        let old = try? JSONDecoder().decode(NoteWidget.MathOptions.self, from: Data(#"{"fractions":true}"#.utf8))
        expect(old == .init(fractions: true))
        let oldSum = try? JSONDecoder().decode(NoteWidget.SumOptions.self, from: Data(#"{"endOfLine":true,"ignoreTables":false,"ignoreCode":true,"ignoreQuotes":true}"#.utf8))
        expect(oldSum == .init(endOfLine: true, ignoreTables: false))
    }

    func sumsFollowTablesTheyLookIn() throws {
        let e = Editor()
        e.loadWithTable(":sum\n1\n@table", cells: [["10", "x"]])
        NoteDocument.makeWidgets(in: e.view.textStorage!)
        e.view.refreshWidgets()
        expect(e.widgetValues == ["1"])
        let index = try require(e.view.widgetAttachments.first?.0)
        e.event { e.view.setSumOptions(.init(ignoreTables: false), forWidgetAt: index) }
        expect(e.widgetValues == ["11"])
        let table = try require(e.table)
        table.activate(e.cell(0, 1))
        e.event { table.editor.insertText("5", replacementRange: table.editor.selectedRange()) }
        expect(e.widgetValues == ["16"])
    }

    func clickingMathOpensItsOptions() throws {
        let e = Editor()
        e.loadWithWidgets(":math\n1 / 4 =")
        var shown: NoteWidget.MathOptions?
        var change: ((NoteWidget.MathOptions) -> Void)?
        let saved = NoteTextView.presentMathOptions
        NoteTextView.presentMathOptions = { _, options, _, _, onChange, _ in shown = options; change = onChange }
        defer { NoteTextView.presentMathOptions = saved }
        e.view.layoutManager?.ensureLayout(for: e.view.textContainer!)
        let hit = try require(e.view.widgetChip(at: NSPoint(x: e.view.textContainerOrigin.x + 6, y: e.view.rect(forCharacterAt: 0).midY)))
        let chip = try require(e.view.optionsChip(at: NSPoint(x: hit.rect.minX + 4, y: hit.rect.midY)))
        expect(chip.kind == .math)
        e.view.showWidgetOptions(at: chip.index, rect: chip.rect)
        expect(shown == NoteWidget.MathOptions())
        let end = (e.text as NSString).length - 1
        e.event { change?(.init(fractions: true)) }
        expect(e.mathAnswer(at: end) as? String == "0.25 (1/4)")
        expect(NoteDocument.widgets(in: e.view.textStorage!).first?.math == .init(fractions: true))
        e.undo.undo()
        expect(e.mathAnswer(at: end) as? String == "0.25")
        expect(NoteDocument.widgets(in: e.view.textStorage!).first?.math == nil)
    }

    func mathAnswersAreMarked() {
        let e = Editor()
        e.loadWithWidgets(":math\nx := 6\nx * 7 =")
        let end = (e.text as NSString).length - 1
        expect(e.mathAnswer(at: end) as? String == "42")
    }

    /// Lines wrap with room for their answers, and the `=` goes with its answer.
    func answersTakeRoomInTheLine() throws {
        let e = Editor()
        e.loadWithWidgets(":math\n6 * 7 =\n6 * 7 = ")
        let ns = e.text as NSString
        let first = ns.range(of: "=").location
        let second = ns.range(of: "=", options: .backwards).location
        let font = try require(e.attribute(.font, at: first) as? NSFont)
        let room = NoteLayoutManager.answerWidth("42", font: font)
        expect(e.attribute(.kern, at: first) as? CGFloat == room)
        // A trailing space after the `=` doesn't change where the room goes.
        expect(e.attribute(.kern, at: second) as? CGFloat == room && e.attribute(.kern, at: second + 1) == nil)
        // The answer sits a space after the `=`, inside the room.
        let lm = e.view.noteLayoutManager
        let glyph = lm.glyphIndexForCharacter(at: first)
        let equalsEnd = lm.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil).minX + lm.location(forGlyphAt: glyph).x
            + ("=" as NSString).size(withAttributes: [.font: font]).width
        let answer = try require(lm.mathAnswerLayout(at: first)?.rect)
        expect(abs(answer.minX - (equalsEnd + NoteLayoutManager.spaceWidth(font))) < 0.5)
        // Narrow enough that the line only fits without its answer, the `=` goes down with it.
        let width = ("6 * 7 =" as NSString).size(withAttributes: [.font: font]).width + 4
        e.view.textContainer?.widthTracksTextView = false
        e.view.textContainer?.size = NSSize(width: width, height: .greatestFiniteMagnitude)
        lm.ensureLayout(for: e.view.textContainer!)
        let six = lm.lineFragmentRect(forGlyphAt: lm.glyphIndexForCharacter(at: first - 6), effectiveRange: nil)
        let equals = lm.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        expect(equals.minY > six.minY)
        // Without an answer, there's no room kept.
        e.select((e.text as NSString).length)
        e.type("x")
        expect(e.attribute(.kern, at: second) == nil)
    }

    func typingBesideWidgetStartsNewLine() {
        let e = Editor()
        e.loadWithWidgets(":count")
        e.select(1)
        e.type("hi")
        expect(e.text == "\u{FFFC}\nhi")
        e.select(0)
        e.type("a")
        expect(e.text == "a\n\u{FFFC}\nhi")
        expect(e.caret == 1)
    }

    func backspaceAfterWidgetSelectsIt() {
        let e = Editor()
        e.loadWithWidgets(":count\nhello")
        e.select(2)
        e.backspace()
        expect(e.view.selectedRange() == NSRange(location: 0, length: 1))
        expect(e.text == "\u{FFFC}\nhello")
    }

    func widgetsSaveAndCopy() throws {
        let e = Editor()
        e.loadWithWidgets("1\n:sum ↑\n:end")
        let saved = e.view.widgets
        expect(saved.map(\.kind) == [.sum, .end])
        expect(saved[0].direction == .up)
        let note = Note(version1: Note(text: e.view.plainText, widgets: saved))
        let decoded = try JSONDecoder().decode(Note.self, from: JSONEncoder().encode(note))
        expect(decoded.widgets == saved)
        expect(decoded.title == "1")

        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        pb.clearContents()
        e.select(0, (e.text as NSString).length)
        expect(e.view.writeSelection(to: pb, type: .string))
        expect(pb.string(forType: .string) == "1\n:sum ↑\n:end")

        // Pasting that text elsewhere makes widgets again.
        let f = Editor()
        var pasted = false
        f.event { pasted = f.view.readSelection(from: pb, type: .string) }
        expect(pasted)
        expect(f.view.widgets.map(\.kind) == [.sum, .end])
        expect(f.widgetValues == ["1", ""])
    }

    func offersVariablesInMathArea() {
        let e = Editor()
        e.loadWithWidgets(":math\ncarrots := 4\nCarrot price := 2.5\n")
        e.select((e.text as NSString).length)
        e.type("car")
        expect(e.view.variableCompletion?.matches.map(\.name) == ["carrots", "Carrot price"])
        e.type("rot p")
        expect(e.view.variableCompletion?.matches.map(\.name) == ["Carrot price"])
        expect(e.view.completionMenuContent?.rows.first?.detail == "= 2.5")
        e.returnKey()
        expect(e.text.hasSuffix("\nCarrot price"))
        expect(e.view.variableCompletion == nil)
        e.type(" * 2 =")
        let end = (e.text as NSString).length - 1
        expect(e.mathAnswer(at: end) as? String == "5")
    }

    func systemMathResultsOffInMathAreas() {
        guard #available(macOS 15.0, *) else { return }
        let e = Editor()
        e.loadWithWidgets("1 + 1\n:math ↓\n2 + 2\n:end\n3 + 3")
        let s = e.text as NSString
        e.select(s.range(of: "1 + 1").location + 2)
        expect(e.view.mathExpressionCompletionType == .default)
        e.select(s.range(of: "2 + 2").location + 2)
        expect(e.view.mathExpressionCompletionType == .no)
        e.select(s.range(of: "3 + 3").location + 2)
        expect(e.view.mathExpressionCompletionType == .default)
    }

    func variablesOnlyFromEarlierLinesOfTheArea() {
        let e = Editor()
        e.loadWithWidgets("total := 3\n:math ↓\nx := 1\n")
        e.select((e.text as NSString).length)
        e.type("to")
        expect(e.view.variableCompletion == nil)
        // An exact name needs no completing.
        e.type("\nx")
        expect(e.view.variableCompletion == nil)
        e.type("\nxylophone := 2\nx")
        expect(e.view.variableCompletion?.matches.map(\.name) == ["xylophone"])
        // Escape puts it away for this name.
        e.press(#selector(NSResponder.cancelOperation(_:)))
        expect(e.view.variableCompletion == nil)
        e.type("y")
        expect(e.view.variableCompletion == nil)
        e.backspace()
        e.backspace()
        e.type("xy")
        expect(e.view.variableCompletion?.matches.map(\.name) == ["xylophone"])
    }

    func movingTheCaretDoesNotOfferVariables() {
        let e = Editor()
        e.loadWithWidgets(":math\nxylophone := 2\nx + 1")
        e.select((e.text as NSString).length - 4)
        expect(e.view.variableCompletion == nil)
    }

    func answersSelectAndCopy() throws {
        let e = Editor()
        e.loadWithWidgets(":math\n6 * 7 =\nmore")
        let equals = (e.text as NSString).range(of: "=").location
        let rect = try require(e.view.answerRect(at: equals))
        expect(e.view.mathAnswer(at: NSPoint(x: rect.midX, y: rect.midY)) == equals)
        expect(e.view.mathAnswer(at: NSPoint(x: rect.minX - 20, y: rect.midY)) == nil)
        e.view.selectAnswer(at: equals)
        expect(e.view.selectedAnswer == equals)
        expect(e.view.selectedRange() == NSRange(location: equals + 1, length: 0))

        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        let saved = NoteTextView.answerPasteboard
        NoteTextView.answerPasteboard = pb
        defer { NoteTextView.answerPasteboard = saved }
        e.view.copy(nil)
        expect(pb.string(forType: .string) == "42")

        // Delete lets go of it rather than deleting text; moving the caret does too.
        e.backspace()
        expect(e.view.selectedAnswer == nil && e.text.contains("6 * 7 ="))
        e.view.selectAnswer(at: equals)
        e.select(0)
        expect(e.view.selectedAnswer == nil)
    }
}

@MainActor
let widgetChecks: [(String, () throws -> Void)] = [
    ("WidgetEditorTests.systemMathResultsOffInMathAreas", { WidgetEditorTests().systemMathResultsOffInMathAreas() }),
    ("WidgetEngineTests.findsStandaloneNumbers", { WidgetEngineTests().findsStandaloneNumbers() }),
    ("WidgetEngineTests.sumLooksDownToEnd", { WidgetEngineTests().sumLooksDownToEnd() }),
    ("WidgetEngineTests.sumLooksUp", { WidgetEngineTests().sumLooksUp() }),
    ("WidgetEngineTests.numbersKnowWhichSumsSawThem", { WidgetEngineTests().numbersKnowWhichSumsSawThem() }),
    ("WidgetEngineTests.sumOptionsChooseWhatCounts", { WidgetEngineTests().sumOptionsChooseWhatCounts() }),
    ("WidgetEngineTests.sumsLeaveOutCodeBlocks", { WidgetEngineTests().sumsLeaveOutCodeBlocks() }),
    ("WidgetEngineTests.sumsCountMathAnswersAsNumbers", { WidgetEngineTests().sumsCountMathAnswersAsNumbers() }),
    ("WidgetEngineTests.countsWords", { WidgetEngineTests().countsWords() }),
    ("WidgetEngineTests.evaluatesExpressions", { WidgetEngineTests().evaluatesExpressions() }),
    ("WidgetEngineTests.mathAreaAnswersAndAssigns", { WidgetEngineTests().mathAreaAnswersAndAssigns() }),
    ("WidgetEngineTests.formatsNumbers", { WidgetEngineTests().formatsNumbers() }),
    ("WidgetEngineTests.factorials", { WidgetEngineTests().factorials() }),
    ("WidgetEngineTests.hugeAndTinyAnswersAreScientific", { WidgetEngineTests().hugeAndTinyAnswersAreScientific() }),
    ("WidgetEngineTests.fractionsWhenTheyAreExact", { WidgetEngineTests().fractionsWhenTheyAreExact() }),
    ("WidgetEditorTests.typingColonOffersWidgets", { WidgetEditorTests().typingColonOffersWidgets() }),
    ("WidgetEditorTests.noOfferMidLineOrInCode", { WidgetEditorTests().noOfferMidLineOrInCode() }),
    ("WidgetEditorTests.returnChoosesHighlightedWidget", { WidgetEditorTests().returnChoosesHighlightedWidget() }),
    ("WidgetEditorTests.typingNameAndSpaceMakesWidget", { WidgetEditorTests().typingNameAndSpaceMakesWidget() }),
    ("WidgetEditorTests.aliasesWorkLikeWidgetNames", { WidgetEditorTests().aliasesWorkLikeWidgetNames() }),
    ("WidgetEditorTests.escapeDismissesUntilLineChanges", { WidgetEditorTests().escapeDismissesUntilLineChanges() }),
    ("WidgetEditorTests.sumUpdatesAsYouType", { WidgetEditorTests().sumUpdatesAsYouType() }),
    ("WidgetEditorTests.hoveringASumHighlightsItsNumbers", { WidgetEditorTests().hoveringASumHighlightsItsNumbers() }),
    ("WidgetEditorTests.arrowSetsDirection", { WidgetEditorTests().arrowSetsDirection() }),
    ("WidgetEditorTests.wordCountCanCountCharacters", { WidgetEditorTests().wordCountCanCountCharacters() }),
    ("WidgetEditorTests.countsReachIntoTablesNotWidgets", { WidgetEditorTests().countsReachIntoTablesNotWidgets() }),
    ("WidgetEditorTests.countInEditorSeesTableCells", { WidgetEditorTests().countInEditorSeesTableCells() }),
    ("WidgetEditorTests.countModes", { try WidgetEditorTests().countModes() }),
    ("WidgetEditorTests.clickingAWordCountOpensItsOptions", { try WidgetEditorTests().clickingAWordCountOpensItsOptions() }),
    ("WidgetEditorTests.clickingASumOpensItsOptions", { try WidgetEditorTests().clickingASumOpensItsOptions() }),
    ("WidgetEditorTests.sumsAndMathCanIgnoreHeadings", { WidgetEditorTests().sumsAndMathCanIgnoreHeadings() }),
    ("WidgetEditorTests.sumsFollowTablesTheyLookIn", { try WidgetEditorTests().sumsFollowTablesTheyLookIn() }),
    ("WidgetEditorTests.clickingMathOpensItsOptions", { try WidgetEditorTests().clickingMathOpensItsOptions() }),
    ("WidgetEditorTests.answersTakeRoomInTheLine", { try WidgetEditorTests().answersTakeRoomInTheLine() }),
    ("WidgetEditorTests.mathAnswersAreMarked", { WidgetEditorTests().mathAnswersAreMarked() }),
    ("WidgetEditorTests.typingBesideWidgetStartsNewLine", { WidgetEditorTests().typingBesideWidgetStartsNewLine() }),
    ("WidgetEditorTests.backspaceAfterWidgetSelectsIt", { WidgetEditorTests().backspaceAfterWidgetSelectsIt() }),
    ("WidgetEditorTests.offersVariablesInMathArea", { WidgetEditorTests().offersVariablesInMathArea() }),
    ("WidgetEditorTests.variablesOnlyFromEarlierLinesOfTheArea", { WidgetEditorTests().variablesOnlyFromEarlierLinesOfTheArea() }),
    ("WidgetEditorTests.movingTheCaretDoesNotOfferVariables", { WidgetEditorTests().movingTheCaretDoesNotOfferVariables() }),
    ("WidgetEditorTests.answersSelectAndCopy", { try WidgetEditorTests().answersSelectAndCopy() }),
    ("WidgetEditorTests.widgetsSaveAndCopy", { try WidgetEditorTests().widgetsSaveAndCopy() }),
]
