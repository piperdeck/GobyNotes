import Foundation

/// Works out what every widget in a note shows. Each widget looks up or down the note,
/// paragraph by paragraph, to the end of the note or the first `:end` in the way.
public enum WidgetEngine {
    public struct Widget {
        public var location: Int
        var kind: NoteWidget.Kind
        var direction: NoteWidget.Direction
        var count: NoteWidget.CountOptions = .words
        var math: NoteWidget.MathOptions = .init()
        var sum: NoteWidget.SumOptions = .init()

        public init(location: Int, kind: NoteWidget.Kind, direction: NoteWidget.Direction, count: NoteWidget.CountOptions = .words,
                    math: NoteWidget.MathOptions = .init(), sum: NoteWidget.SumOptions = .init()) {
            self.location = location
            self.kind = kind
            self.direction = direction
            self.count = count
            self.math = math
            self.sum = sum
        }
    }

    public struct Results: Equatable {
        public init() {}

        /// What each widget shows, by its location.
        public var values: [Int: String] = [:]
        /// Numbers sums have seen, each with the location of every sum that saw it, in order.
        public var highlights: [Highlight] = []
        /// Numbers in tables' cells that sums have seen, with the location of every sum that saw each.
        public var tableHighlights: [TableSpot: [Int]] = [:]
        /// Answers to `… =` lines: the answer and the character it is drawn after.
        public var answers: [Answer] = []
        /// The sums that added each answer up (rather than the numbers in its line), by the
        /// answer's location.
        public var answerSums: [Int: [Int]] = [:]
        /// Every variable set in a math area, in the order they're set.
        public var variables: [Variable] = []
        /// The numbers math works with, and the empty slots waiting for one, in order.
        public var terms: [Term] = []
        /// The text each `:math` can see.
        public var mathAreas: [NSRange] = []
    }

    /// A number a math line works with, or an empty slot (`□`) for one.
    public struct Term: Equatable {
        public var range: NSRange
        public var isPlaceholder: Bool
    }

    public struct Variable: Equatable {
        /// As first typed, with single spaces.
        public var name: String
        public var value: Double
        /// The start of the line that sets it.
        public var line: Int
        /// The math area it belongs to.
        public var area: NSRange

        public var key: String { name.lowercased() }
    }

    /// A number in a table's cell: the table's location, the cell, and where in its text.
    public struct TableSpot: Hashable {
        public var table: Int
        public var row: Int
        public var column: Int
        public var range: NSRange
    }

    public struct Highlight: Equatable {
        public var range: NSRange
        /// Where each sum that saw it is.
        public var sums: [Int]
    }

    public struct Answer: Equatable {
        public var location: Int
        public var text: String
        /// What it works out to; nil for `err`.
        public var value: Double? = nil
        /// The line's content, which a sum that sees the answer adds up as just the answer.
        public var line: NSRange = NSRange(location: NSNotFound, length: 0)
    }

    /// `tables` holds the text of each table's cells, by the table's location, for sums and
    /// counts that look in tables. `folded` is the text hidden in collapsed sections.
    public static func evaluate(_ source: LineSource, widgets: [Widget], tables: [Int: [[String]]] = [:], folded: [NSRange] = []) -> Results {
        let s = source.lineText
        var results = Results()
        guard !widgets.isEmpty else { return results }
        let sorted = widgets.sorted { $0.location < $1.location }
        let ends = sorted.filter { $0.kind == .end }.map(\.location)

        // Math first, so sums can add up its answers.
        for widget in sorted where widget.kind == .math {
            let range = sightline(of: widget, ends: ends, in: s)
            let area = MathArea.evaluate(source, range: range, options: widget.math)
            results.mathAreas.append(range)
            results.answers += area.answers
            results.variables += area.variables
            results.terms += area.terms
        }
        // Two math areas can see the same line.
        var answersSeen = Set<Int>()
        let answered = results.answers.filter { $0.value != nil && answersSeen.insert($0.location).inserted }

        let codeBlocks = sorted.contains { $0.kind == .sum } ? CodeParser.fencedBlocks(source) : []

        var seen: [NSRange: [Int]] = [:]
        var tableSeen: [TableSpot: [Int]] = [:]
        for widget in sorted {
            let range = sightline(of: widget, ends: ends, in: s)
            switch widget.kind {
            case .sum:
                let options = widget.sum
                var numbers: [Numbers.Found] = []
                for para in s.paragraphs(in: range) {
                    if options.ignoreCode, codeBlocks.contains(where: { NSLocationInRange(para.location, $0) }) { continue }
                    if options.ignoreCollapsed, folded.contains(where: { NSLocationInRange(para.location, $0) }) { continue }
                    let prefix = LineParser.parse(source, paragraphRange: para)
                    if options.ignoreHeadings, prefix.heading > 0 { continue }
                    // A math answer is a number at the end of its line, like any other.
                    let answer = answered.first { NSLocationInRange($0.location, para) }
                    var found = sumNumbers(in: s, line: prefix.contentRange, options: options, endsWithNumber: answer != nil)
                    for number in found { seen[number.range, default: []].append(widget.location) }
                    if let answer {
                        results.answerSums[answer.location, default: []].append(widget.location)
                        let value = answer.value ?? 0
                        let written = Numbers.format(value)
                        let decimals = written.firstIndex(of: ".").map { written.distance(from: $0, to: written.endIndex) - 1 } ?? 0
                        found.append(Numbers.Found(range: NSRange(location: answer.location, length: 0), value: value, decimals: decimals))
                    }
                    numbers += found
                }
                // Tables' cells, when the sum looks in them.
                if !options.ignoreTables {
                    for (location, rows) in tables where NSLocationInRange(location, range)
                        && !(options.ignoreCollapsed && folded.contains { NSLocationInRange(location, $0) }) {
                        for (r, row) in rows.enumerated() {
                            for (c, cell) in row.enumerated() {
                                let text = cell as NSString
                                var at = 0
                                while at < text.length {
                                    let line = text.lineRange(for: NSRange(location: at, length: 0))
                                    at = NSMaxRange(line)
                                    var content = line
                                    while content.length > 0, let last = UnicodeScalar(text.character(at: NSMaxRange(content) - 1)),
                                          CharacterSet.newlines.contains(last) || last.value == 0x2028 { content.length -= 1 }
                                    for number in sumNumbers(in: text, line: content, options: options) {
                                        numbers.append(number)
                                        tableSeen[TableSpot(table: location, row: r, column: c, range: number.range), default: []]
                                            .append(widget.location)
                                    }
                                }
                            }
                        }
                    }
                }
                results.values[widget.location] = Numbers.formatSum(numbers)
            case .count:
                // A regex that doesn't compile counts nothing.
                results.values[widget.location] = count(source, range, options: widget.count, tables: tables, folded: folded).map(Numbers.grouped) ?? "?"
            case .math, .end, .hr, .paste, .numlist, .toc, .unknown:
                break
            }
        }
        results.highlights = seen.map { Highlight(range: $0.key, sums: $0.value) }
            .sorted { $0.range.location < $1.range.location }
        results.tableHighlights = tableSeen
        results.answers.sort { $0.location < $1.location }
        // Two math areas can see the same line.
        var termsSeen = Set<Int>()
        results.terms = results.terms.sorted { $0.range.location < $1.range.location }
            .filter { termsSeen.insert($0.range.location).inserted }
        return results
    }

    /// The numbers a sum adds up in one line's text (`line`): all of them, or only the one
    /// that ends the line, leaving out any in backticks or quotation marks as `options` say.
    /// `endsWithNumber` says something after the text (a math answer) ends the line instead.
    static func sumNumbers(in s: NSString, line: NSRange, options: NoteWidget.SumOptions,
                           endsWithNumber: Bool = false) -> [Numbers.Found] {
        var found = Numbers.find(in: s, range: line)
        if options.endOfLine {
            if endsWithNumber { return [] }
            // Only a number with nothing after it but spaces or closing punctuation.
            guard let last = found.last else { return [] }
            let rest = s.substring(with: NSRange(location: NSMaxRange(last.range), length: NSMaxRange(line) - NSMaxRange(last.range)))
            guard rest.allSatisfy({ $0.isWhitespace || ".,;:!?)]}%\"”'’`".contains($0) }) else { return [] }
            found = [last]
        }
        var excluded: [NSRange] = []
        if options.ignoreCode { excluded += CodeParser.inlineSpans(s, in: line) }
        if options.ignoreQuotes { excluded += quotedSpans(s, in: line) }
        return found.filter { number in !excluded.contains { NSIntersectionRange($0, number.range).length > 0 } }
    }

    /// The stretches of `range` in double quotation marks, straight or curly, marks included.
    static func quotedSpans(_ s: NSString, in range: NSRange) -> [NSRange] {
        var spans: [NSRange] = []
        var open: Int?
        var curly = false
        for i in range.location..<NSMaxRange(range) {
            switch s.character(at: i) {
            case 0x22:  // "
                if let start = open, !curly {
                    spans.append(NSRange(location: start, length: i + 1 - start))
                    open = nil
                } else if open == nil {
                    open = i
                    curly = false
                }
            case 0x201C:  // “
                if open == nil { open = i; curly = true }
            case 0x201D:  // ”
                if let start = open, curly {
                    spans.append(NSRange(location: start, length: i + 1 - start))
                    open = nil
                }
            default: break
            }
        }
        return spans
    }

    /// The text a widget can see: whole paragraphs, from beside it to the end of the note or
    /// the nearest `:end` in its direction. Looking both ways, its own line is in the middle.
    static func sightline(of widget: Widget, ends: [Int], in s: NSString) -> NSRange {
        let own = s.paragraphRange(for: NSRange(location: widget.location, length: 0))
        if widget.direction == .both {
            var up = widget, down = widget
            (up.direction, down.direction) = (.up, .down)
            return NSUnionRange(sightline(of: up, ends: ends, in: s), sightline(of: down, ends: ends, in: s))
        }
        switch widget.direction.vertical {
        case .down, .right, .both:
            let start = NSMaxRange(own)
            let stop = ends.first { $0 > widget.location }
                .map { s.paragraphRange(for: NSRange(location: $0, length: 0)).location } ?? s.length
            return NSRange(location: start, length: max(0, stop - start))
        case .up, .left:
            let stop = own.location
            let start = ends.last { $0 < widget.location }
                .map { NSMaxRange(s.paragraphRange(for: NSRange(location: $0, length: 0))) } ?? 0
            return NSRange(location: start, length: max(0, stop - start))
        }
    }

    /// What a `:count` counts in `range`; nil for a regex that doesn't compile.
    static func count(_ source: LineSource, _ range: NSRange, options: NoteWidget.CountOptions,
                      tables: [Int: [[String]]] = [:], folded: [NSRange] = []) -> Int? {
        let lines = countedLines(source, range, options: options, tables: tables, folded: folded)
        // Widgets, images and links aren't words, sentences or matches, but they do part words.
        let text = lines.joined(separator: "\n").replacingOccurrences(of: "\u{FFFC}", with: " ")
        switch options.mode {
        case .words:
            return pieces(of: text, .byWords)
        case .sentences:
            return pieces(of: text, .bySentences) { $0.contains { $0.isLetter || $0.isNumber } }
        case .lines:
            return lines.filter { options.blankLines || !$0.allSatisfy(\.isWhitespace) }.count
        case .characters:
            return lines.joined().reduce(0) { count, ch in
                if ch.isNewline || ch == "\u{FFFC}" { return count }
                if ch.isWhitespace { return count + (options.whitespace ? 1 : 0) }
                if ch.isPunctuation || ch.isSymbol { return count + (options.punctuation ? 1 : 0) }
                return count + 1
            }
        case .regex:
            guard !options.pattern.isEmpty,
                  let regex = try? NSRegularExpression(pattern: options.pattern,
                                                       options: options.ignoreCase ? [.anchorsMatchLines, .caseInsensitive] : .anchorsMatchLines)
            else { return nil }
            // Empty matches (`a*` between letters) aren't anything to count.
            return regex.matches(in: text, range: NSRange(location: 0, length: (text as NSString).length)).filter { $0.range.length > 0 }.count
        }
    }

    private static func pieces(of text: String, _ unit: String.EnumerationOptions, counting: @escaping (String) -> Bool = { _ in true }) -> Int {
        var count = 0
        text.enumerateSubstrings(in: text.startIndex..., options: unit) { piece, _, _, _ in
            if counting(piece ?? "") { count += 1 }
        }
        return count
    }

    /// The text of each paragraph in `range`, leaving out indentation, list markers, heading
    /// marks, line breaks and widgets (images and links too), and headings, code, collapsed
    /// sections or tables as `options` says. A table's cells follow its line, each line of a
    /// cell a line of its own.
    static func countedLines(_ source: LineSource, _ range: NSRange, options: NoteWidget.CountOptions,
                             tables: [Int: [[String]]] = [:], folded: [NSRange] = []) -> [String] {
        let s = source.lineText
        guard range.length > 0 else { return [] }
        let blocks = options.ignoreCode ? CodeParser.fencedBlocks(source) : []
        var lines: [String] = []
        func add(_ text: String) {
            // A line of nothing but widgets isn't a line at all, even a blank one.
            if text.contains("\u{FFFC}"), text.allSatisfy({ $0 == "\u{FFFC}" || $0.isWhitespace }) { return }
            lines.append(text)
        }
        for para in s.paragraphs(in: range) {
            if options.ignoreCollapsed, folded.contains(where: { NSLocationInRange(para.location, $0) }) { continue }
            let prefix = LineParser.parse(source, paragraphRange: para)
            var start = max(prefix.contentStart, range.location)
            if prefix.heading > 0 {
                if options.ignoreHeadings { continue }
                start = max(start, prefix.textStart)
            }
            if blocks.contains(where: { NSLocationInRange(para.location, $0) }) { continue }
            let end = min(prefix.contentEnd, NSMaxRange(range))
            let content = NSRange(location: start, length: max(0, end - start))
            let kept = options.ignoreCode ? CodeParser.outside(CodeParser.inlineSpans(s, in: content), in: content) : [content]
            add(kept.map { s.substring(with: $0) }.joined().trimmingCharacters(in: .newlines))
            guard !options.ignoreTables else { continue }
            for (location, rows) in tables.sorted(by: { $0.key < $1.key }) where NSLocationInRange(location, content) {
                for cell in rows.joined() {
                    let cell = cell as NSString
                    for line in cell.paragraphs() {
                        let content = LineParser.parse(MarkedText(cell), paragraphRange: line).contentRange
                        let kept = options.ignoreCode ? CodeParser.outside(CodeParser.inlineSpans(cell, in: content), in: content) : [content]
                        add(kept.map { cell.substring(with: $0) }.joined().trimmingCharacters(in: .newlines))
                    }
                }
            }
        }
        return lines
    }
}

// MARK: - Numbers

public enum Numbers {
    struct Found {
        public var range: NSRange
        public var value: Double
        var decimals: Int
    }

    /// A number standing on its own: not part of a word ("H2O", "v2") or another number. A
    /// minus sign counts when nothing is right before it ("-5", but "10-5" is 10 and 5).
    /// Thousands may be grouped with commas.
    static let pattern = try! NSRegularExpression(
        pattern: #"(?<![\p{L}\p{N}_.])(?:-(?=\.?\d))?(?:\d{1,3}(?:,\d{3})+(?!\d)|\d+)?(?:\.\d+)?(?<=\d)(?![\p{N}])"#)

    static func find(in s: NSString, range: NSRange) -> [Found] {
        guard range.length > 0 else { return [] }
        return pattern.matches(in: s as String, range: range).compactMap { match in
            let text = s.substring(with: match.range)
            guard let value = Double(text.replacingOccurrences(of: ",", with: "")) else { return nil }
            let decimals = text.firstIndex(of: ".").map { text.distance(from: $0, to: text.endIndex) - 1 } ?? 0
            return Found(range: match.range, value: value, decimals: decimals)
        }
    }

    static func formatSum(_ numbers: [Found]) -> String {
        let total = numbers.reduce(0) { $0 + $1.value }
        return format(total, decimals: min(6, numbers.map(\.decimals).max() ?? 0))
    }

    /// With exactly `decimals` places, or up to `maxDecimals` when `decimals` is nil.
    public static func format(_ value: Double, decimals: Int? = nil, maxDecimals: Int = 10) -> String {
        let formatter = NumberFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.numberStyle = .decimal
        formatter.usesGroupingSeparator = true
        formatter.groupingSeparator = ","
        formatter.groupingSize = 3
        formatter.decimalSeparator = "."
        formatter.minimumFractionDigits = decimals ?? 0
        formatter.maximumFractionDigits = decimals ?? maxDecimals
        formatter.roundingMode = .halfUp
        var text = formatter.string(from: NSNumber(value: value)) ?? String(value)
        // Rounding can leave "-0" or "-0.00".
        if text.hasPrefix("-"), text.dropFirst().allSatisfy({ $0 == "0" || $0 == "." || $0 == "," }) {
            text.removeFirst()
        }
        return text
    }

    static func grouped(_ n: Int) -> String { format(Double(n), decimals: 0) }

    /// From here up, or below `scientificBelow`, a math answer is shown in scientific notation.
    static let scientificFrom = 1e15
    static let scientificBelow = 1e-5

    /// A math answer: written out in full, or as `1.2346 × 10^20` when it's so big or so small
    /// that the full number would be a wall of zeros (or round to 0). Math can read either back.
    static func formatAnswer(_ value: Double) -> String {
        let magnitude = Swift.abs(value)
        guard magnitude >= scientificFrom || (magnitude > 0 && magnitude < scientificBelow) else { return format(value) }
        var exponent = Int(Foundation.floor(Foundation.log10(magnitude)))
        var mantissa = value / Foundation.pow(10, Double(exponent))
        // Rounding the mantissa can carry it to 10.
        if Swift.abs((mantissa * 10_000).rounded() / 10_000) >= 10 {
            mantissa /= 10
            exponent += 1
        }
        return format(mantissa, maxDecimals: 4) + " × 10^" + String(exponent)
    }

    /// `value` as a fraction n/d in lowest terms, when it is one (to within rounding error)
    /// with a denominator from 2 to `maxDenominator`. Whole numbers aren't fractions.
    static func fraction(_ value: Double, maxDenominator: Int = 10_000) -> (Int, Int)? {
        guard value.isFinite, Swift.abs(value) < 1e12, value != value.rounded() else { return nil }
        // Continued fraction convergents of |value|.
        let x = Swift.abs(value)
        var (h0, h1) = (0, 1), (k0, k1) = (1, 0)
        var rest = x
        for _ in 0..<40 {
            let a = Int(Foundation.floor(rest))
            let (h2, k2) = (a * h1 + h0, a * k1 + k0)
            guard k2 <= maxDenominator else { break }
            (h0, h1, k0, k1) = (h1, h2, k1, k2)
            if Swift.abs(Double(h1) / Double(k1) - x) <= 1e-9 * Swift.max(1, x) {
                return k1 > 1 ? (value < 0 ? -h1 : h1, k1) : nil
            }
            let frac = rest - Double(a)
            guard frac > 1e-12 else { break }
            rest = 1 / frac
        }
        return nil
    }
}

// MARK: - Math

/// A line of a math area, read by its `:=`: `names := values` declares variables, and any other
/// line ending in `=` asks for its answer. Ranges are in the note's text, each without the
/// spaces around it.
public struct MathLine {
    /// Has a `:=`, so it sets the variables named before it.
    public var isDeclaration = false
    /// The names before `:=`, split at its commas (an empty one is a zero-length range).
    public var names: [NSRange] = []
    /// The `:=`.
    public var assignment = NSRange(location: NSNotFound, length: 0)
    /// What's after `:=` (up to an `=` ending the line), split at commas; none while there's
    /// nothing there.
    public var values: [NSRange] = []
    /// On a line that isn't a declaration, what's before the `=` ending it.
    var expression = NSRange(location: NSNotFound, length: 0)
    /// Ends in `=` (not the `=` of `:=`), asking for the line's answer.
    var asks = false

    public init(_ s: NSString, _ prefix: LinePrefix) {
        var start = prefix.contentStart
        // A heading's marks aren't part of the math.
        start = max(start, prefix.textStart)
        var end = prefix.contentEnd
        while end > start, Self.isSpace(s.character(at: end - 1)) { end -= 1 }
        if end > start, s.character(at: end - 1) == 0x3D, end - 1 == start || s.character(at: end - 2) != 0x3A {
            asks = true
            end -= 1
        }
        let whole = NSRange(location: start, length: end - start)
        let assign = s.range(of: ":=", options: .literal, range: whole)
        guard assign.location != NSNotFound else {
            expression = Self.trimmed(s, whole)
            return
        }
        isDeclaration = true
        assignment = assign
        names = Self.split(s, NSRange(location: start, length: assign.location - start), digitGrouping: false)
        let right = NSRange(location: NSMaxRange(assign), length: end - NSMaxRange(assign))
        if Self.trimmed(s, right).length > 0 {
            values = Self.split(s, right, digitGrouping: true)
            // `1,2` for two names is two values, though a comma between digits groups them.
            if values.count < names.count {
                let every = Self.split(s, right, digitGrouping: false)
                if every.count == names.count { values = every }
            }
        }
    }

    /// Which name the caret at `location` (before the `:=`) is in.
    public func nameIndex(at location: Int) -> Int {
        names.lastIndex { $0.location <= location } ?? 0
    }

    public static func isSpace(_ c: unichar) -> Bool { c == 0x20 || c == 0x09 }

    public static func trimmed(_ s: NSString, _ range: NSRange) -> NSRange {
        var a = range.location, b = NSMaxRange(range)
        while a < b, isSpace(s.character(at: a)) { a += 1 }
        while b > a, isSpace(s.character(at: b - 1)) { b -= 1 }
        return NSRange(location: a, length: b - a)
    }

    /// `range` cut at its commas outside parentheses, each piece trimmed. With
    /// `digitGrouping`, a comma between two digits (`1,200`) groups them instead.
    public static func split(_ s: NSString, _ range: NSRange, digitGrouping: Bool) -> [NSRange] {
        func isDigit(_ i: Int) -> Bool {
            guard i >= range.location, i < NSMaxRange(range) else { return false }
            let c = s.character(at: i)
            return c >= 0x30 && c <= 0x39
        }
        var pieces: [NSRange] = []
        var pieceStart = range.location
        var depth = 0
        for i in range.location..<NSMaxRange(range) {
            switch s.character(at: i) {
            case 0x28: depth += 1
            case 0x29: depth -= 1
            case 0x2C where depth <= 0 && !(digitGrouping && isDigit(i - 1) && isDigit(i + 1)):
                pieces.append(trimmed(s, NSRange(location: pieceStart, length: i - pieceStart)))
                pieceStart = i + 1
            default: break
            }
        }
        pieces.append(trimmed(s, NSRange(location: pieceStart, length: NSMaxRange(range) - pieceStart)))
        return pieces
    }
}

public enum MathArea {
    struct Result {
        public var answers: [WidgetEngine.Answer] = []
        public var variables: [WidgetEngine.Variable] = []
        public var terms: [WidgetEngine.Term] = []
    }

    /// An empty slot in a math line, left by a chosen operation for a number to be typed in.
    public static let placeholder = "\u{25A1}"
    public static let placeholderCharacter: unichar = 0x25A1

    /// Walks the lines a math widget can see, top to bottom. `name := expression` sets a
    /// variable (`a, b := 1, 2` several), and a line ending in `=` gets its answer drawn after
    /// it (`total := a + b =` does both). A line still holding an empty slot gets no answer yet.
    /// A declaration whose values don't match its names one for one gets `err` after them.
    static func evaluate(_ source: LineSource, range: NSRange, options: NoteWidget.MathOptions = .init()) -> Result {
        let s = source.lineText
        var result = Result()
        var variables: [String: Double] = [:]
        for para in s.paragraphs(in: range) {
            let prefix = LineParser.parse(source, paragraphRange: para)
            guard !prefix.isContentEmpty else { continue }
            if options.ignoreHeadings, prefix.heading > 0 { continue }
            let placeholders = placeholderRanges(s, in: prefix.contentRange)
            result.terms += placeholders.map { WidgetEngine.Term(range: $0, isPlaceholder: true) }
            let line = MathLine(s, prefix)
            // What this line can use: the variables set before it.
            let known = variables
            func terms(in piece: NSRange) -> [WidgetEngine.Term] {
                MathExpression.termRanges(in: s.substring(with: piece), variables: known).map {
                    WidgetEngine.Term(range: NSRange(location: piece.location + $0.location, length: $0.length), isPlaceholder: false)
                }
            }
            let answerAt = prefix.contentEnd - 1

            if line.isDeclaration {
                let names = line.names.map { MathExpression.variableName(s.substring(with: $0)) }
                // The names being set, and the values' numbers and variables, are Tabbed to.
                for (i, name) in line.names.enumerated() where names[i] != nil { result.terms.append(.init(range: name, isPlaceholder: false)) }
                for value in line.values { result.terms += terms(in: value) }
                let values = line.values.map { MathExpression.evaluate(s.substring(with: $0), variables: known) }
                // Still being typed: a slot to fill, or a name or value not there yet.
                let typing = !placeholders.isEmpty || line.values.isEmpty
                    || (line.names + line.values).contains { $0.length == 0 }
                guard line.values.count == line.names.count else {
                    if !typing { result.answers.append(WidgetEngine.Answer(location: answerAt, text: "err")) }
                    continue
                }
                for (i, name) in names.enumerated() {
                    guard let name, let value = values[i] else { continue }
                    variables[name] = value
                    let spelled = s.substring(with: line.names[i]).split(whereSeparator: \.isWhitespace).joined(separator: " ")
                    let first = result.variables.first { $0.key == name }?.name ?? spelled
                    result.variables.append(WidgetEngine.Variable(name: first, value: value, line: para.location, area: range))
                }
                if line.asks, placeholders.isEmpty {
                    let worked = values.compactMap { $0 }
                    if worked.count == values.count, names.allSatisfy({ $0 != nil }) {
                        let text = worked.map { answer($0, options: options) }.joined(separator: ", ")
                        result.answers.append(WidgetEngine.Answer(location: answerAt, text: text, value: worked.count == 1 ? worked[0] : nil,
                                                                  line: worked.count == 1 ? prefix.contentRange : NSRange(location: NSNotFound, length: 0)))
                    } else {
                        result.answers.append(WidgetEngine.Answer(location: answerAt, text: "err"))
                    }
                }
                continue
            }

            // Any other line is worked out when it ends in `=`.
            guard line.asks else { continue }
            result.terms += terms(in: line.expression)
            guard placeholders.isEmpty else { continue }
            let value = MathExpression.evaluate(s.substring(with: line.expression), variables: known)
            result.answers.append(WidgetEngine.Answer(location: answerAt, text: value.map { answer($0, options: options) } ?? "err",
                                                      value: value, line: prefix.contentRange))
        }
        return result
    }

    /// Where the empty slots are in `range`.
    static func placeholderRanges(_ s: NSString, in range: NSRange) -> [NSRange] {
        var found: [NSRange] = []
        var search = range
        while search.length > 0 {
            let hit = s.range(of: placeholder, options: .literal, range: search)
            guard hit.location != NSNotFound else { break }
            found.append(hit)
            search = NSRange(location: NSMaxRange(hit), length: NSMaxRange(range) - NSMaxRange(hit))
        }
        return found
    }

    /// How an answer is shown: in full, in scientific notation when it's too big or too small
    /// for that to say anything, and with its fraction after it when asked for and there is one:
    /// `3.25 (3 + 1/4)` (`-2 - 1/3` below zero), or `3.25 (13/4)` as an improper fraction.
    static func answer(_ value: Double, options: NoteWidget.MathOptions) -> String {
        let decimal = Numbers.formatAnswer(value)
        guard options.fractions, let (n, d) = Numbers.fraction(value) else { return decimal }
        guard !options.improper, Swift.abs(n) > d else { return "\(decimal) (\(n)/\(d))" }
        return "\(decimal) (\(n / d) \(n < 0 ? "-" : "+") \(Swift.abs(n % d))/\(d))"
    }
}

/// Arithmetic: + − × ÷ (or * and /), ^, %, ! (factorial), parentheses, variables, a few functions
/// (sqrt, abs, round, floor, ceil, ln, log, exp, sin, cos, tan) and pi.
public enum MathExpression {
    enum Token: Equatable {
        case number(Double)
        case word(String)
        case op(Character)
        case open, close
    }

    static let functions: [String: (Double) -> Double] = [
        "sqrt": { $0.squareRoot() }, "abs": { Swift.abs($0) }, "round": { $0.rounded() }, "floor": { $0.rounded(.down) },
        "ceil": { $0.rounded(.up) }, "ln": { Foundation.log($0) }, "log": { Foundation.log10($0) }, "exp": { Foundation.exp($0) },
        "sin": { Foundation.sin($0) }, "cos": { Foundation.cos($0) }, "tan": { Foundation.tan($0) },
    ]

    static let constants: [String: Double] = ["pi": .pi, "π": .pi]

    /// n! for a whole number from 0 up (past 170! it's too big to hold, so nil).
    static func factorial(_ n: Double) -> Double? {
        guard n >= 0, n == n.rounded(), n <= 170 else { return nil }
        var product = 1.0
        var i = 2.0
        while i <= n { product *= i; i += 1 }
        return product
    }

    /// A variable's name in its canonical form (lowercased, single spaces), if `text` is one:
    /// words of letters, digits and underscores, starting with a letter.
    public static func variableName(_ text: String) -> String? {
        let words = text.split(whereSeparator: \.isWhitespace).map { $0.lowercased() }
        guard !words.isEmpty, let first = words.first?.first, first.isLetter || first == "_",
              words.allSatisfy({ $0.allSatisfy { $0.isLetter || $0.isNumber || $0 == "_" } }) else { return nil }
        let name = words.joined(separator: " ")
        return functions[name] == nil ? name : nil
    }

    static func tokenize(_ text: String) -> [Token]? {
        scan(Array(text), lenient: false)?.map(\.token)
    }

    /// Where the numbers in `text` are, as math reads them (`1,200.5` is one number; the `2`
    /// in `x2` is part of a name). Anything math can't read is skipped.
    static func numberRanges(in text: String) -> [NSRange] {
        termRanges(in: text, variables: [:])
    }

    /// Where the numbers in `text` are, and the names of `variables` it uses, read as math
    /// reads them: the longest run of words that names a variable is one name.
    public static func termRanges(in text: String, variables: [String: Double]) -> [NSRange] {
        let chars = Array(text)
        var offsets: [Int] = [0]  // the UTF-16 offset of each character
        for c in chars { offsets.append(offsets[offsets.count - 1] + c.utf16.count) }
        func nsRange(_ range: Range<Int>) -> NSRange {
            NSRange(location: offsets[range.lowerBound], length: offsets[range.upperBound] - offsets[range.lowerBound])
        }
        let tokens = scan(chars, lenient: true) ?? []
        var found: [NSRange] = []
        var i = 0
        while i < tokens.count {
            switch tokens[i].token {
            case .number:
                // A number after a word is part of a name (`x 1`).
                if i == 0 || { if case .word = tokens[i - 1].token { return false }; return true }() {
                    found.append(nsRange(tokens[i].range))
                }
                i += 1
            case .word:
                var words: [String] = []
                var j = i
                while j < tokens.count, case .word(let w) = tokens[j].token { words.append(w); j += 1 }
                let count = stride(from: words.count, through: 1, by: -1).first {
                    variables[words[0..<$0].joined(separator: " ")] != nil
                }
                if let count {
                    found.append(nsRange(tokens[i].range.lowerBound..<tokens[i + count - 1].range.upperBound))
                }
                i += count ?? 1
            default:
                i += 1
            }
        }
        return found
    }

    /// How tightly an expression holds together, loosest first: what an operator next to it
    /// needs it to be, at least, to be worked out as one piece.
    enum Binding: Int, Comparable {
        case sum = 1, product, negated, power, postfix, atom
        static func < (a: Binding, b: Binding) -> Bool { a.rawValue < b.rawValue }
    }

    /// How tightly `text` holds together: by the loosest operator outside its parentheses.
    /// Empty slots count as numbers.
    static func binding(of text: String) -> Binding {
        let tokens = scan(Array(text.replacingOccurrences(of: MathArea.placeholder, with: "1")), lenient: true)?.map(\.token) ?? []
        var loosest = Binding.atom
        var depth = 0
        for (i, token) in tokens.enumerated() {
            switch token {
            case .open: depth += 1
            case .close: depth -= 1
            case .op(let c) where depth == 0:
                let unary = (c == "-" || c == "+") && (i == 0 || isOperatorLike(tokens[i - 1]))
                let level: Binding = switch c {
                case _ where unary: .negated
                case "+", "-": .sum
                case "*", "/": .product
                case "^": .power
                default: .postfix
                }
                loosest = min(loosest, level)
            default: break
            }
        }
        return loosest
    }

    /// Whether `inserted`, put between `before` and `after` (the rest of the expression on
    /// either side), needs parentheses to be worked out as one piece: `□ + □` before `^ 2`
    /// does, and so does anything looser than a product after `−` or `÷`.
    public static func needsParentheses(_ inserted: String, before: String, after: String) -> Bool {
        let left = scan(Array(before), lenient: true)?.map(\.token) ?? []
        let right = scan(Array(after), lenient: true)?.map(\.token) ?? []
        var needed = Binding.sum
        if case .op(let c)? = left.last {
            let unary = left.count == 1 || isOperatorLike(left[left.count - 2])
            let wants: Binding = switch c {
            case _ where (c == "-" || c == "+") && unary: .negated
            case "+": .sum
            case "-", "*": .product
            case "/", "^": .negated
            default: .sum  // after `%` or `!` nothing reads anyway
            }
            needed = max(needed, wants)
        }
        if case .op(let c)? = right.first {
            let wants: Binding = switch c {
            case "^": .postfix
            case "%", "!": .atom
            case "*", "/": .product
            default: .sum
            }
            needed = max(needed, wants)
        }
        return binding(of: inserted) < needed
    }

    /// Whether a `-` or `+` after `token` is a sign rather than a sum.
    private static func isOperatorLike(_ token: Token) -> Bool {
        switch token {
        case .op(let c): c != "%" && c != "!"
        case .open: true
        default: false
        }
    }

    /// The tokens in `chars`, each with the characters it came from. A lenient scan skips
    /// what it can't read rather than giving up.
    private static func scan(_ chars: [Character], lenient: Bool) -> [(token: Token, range: Range<Int>)]? {
        var tokens: [(token: Token, range: Range<Int>)] = []
        var i = 0
        while i < chars.count {
            let c = chars[i]
            if c.isWhitespace || "$€£¥".contains(c) { i += 1; continue }
            if c.isNumber || (c == "." && i + 1 < chars.count && chars[i + 1].isNumber) {
                var j = i
                var digits = ""
                while j < chars.count {
                    let d = chars[j]
                    if d.isNumber || d == "." {
                        digits.append(d)
                        j += 1
                    } else if d == ",", !digits.isEmpty, !digits.contains("."), j + 3 < chars.count,
                              chars[(j + 1)...(j + 3)].allSatisfy(\.isNumber),
                              j + 4 >= chars.count || !chars[j + 4].isNumber {
                        j += 1  // a thousands separator
                    } else {
                        break
                    }
                }
                if let value = Double(digits) {
                    tokens.append((.number(value), i..<j))
                } else if !lenient {
                    return nil
                }
                i = j
                continue
            }
            if c.isLetter || c == "_" {
                var j = i
                while j < chars.count, chars[j].isLetter || chars[j].isNumber || chars[j] == "_" { j += 1 }
                tokens.append((.word(String(chars[i..<j]).lowercased()), i..<j))
                i = j
                continue
            }
            let token: Token
            switch c {
            case "+", "^", "%", "!": token = .op(c)
            case "-", "−", "–": token = .op("-")
            case "*", "×", "·": token = .op("*")
            case "/", "÷": token = .op("/")
            case "(": token = .open
            case ")": token = .close
            default:
                if !lenient { return nil }
                i += 1
                continue
            }
            tokens.append((token, i..<(i + 1)))
            i += 1
        }
        return tokens
    }

    public static func evaluate(_ text: String, variables: [String: Double] = [:]) -> Double? {
        guard let tokens = tokenize(text), !tokens.isEmpty else { return nil }
        var parser = Parser(tokens: tokens, variables: variables)
        guard let value = parser.expression(), parser.index == tokens.count, value.isFinite else { return nil }
        return value
    }

    private struct Parser {
        let tokens: [Token]
        public let variables: [String: Double]
        var index = 0

        var next: Token? { index < tokens.count ? tokens[index] : nil }

        mutating func expression() -> Double? {
            guard var value = term() else { return nil }
            while case .op(let c)? = next, c == "+" || c == "-" {
                index += 1
                guard let rhs = term() else { return nil }
                value = c == "+" ? value + rhs : value - rhs
            }
            return value
        }

        mutating func term() -> Double? {
            guard var value = unary() else { return nil }
            while case .op(let c)? = next, c == "*" || c == "/" {
                index += 1
                guard let rhs = unary() else { return nil }
                value = c == "*" ? value * rhs : value / rhs
            }
            return value
        }

        mutating func unary() -> Double? {
            if case .op(let c)? = next, c == "-" || c == "+" {
                index += 1
                guard let value = unary() else { return nil }
                return c == "-" ? -value : value
            }
            return power()
        }

        mutating func power() -> Double? {
            guard let base = postfix() else { return nil }
            if case .op("^")? = next {
                index += 1
                guard let exponent = unary() else { return nil }
                return Foundation.pow(base, exponent)
            }
            return base
        }

        mutating func postfix() -> Double? {
            guard var value = primary() else { return nil }
            while case .op(let c)? = next, c == "%" || c == "!" {
                index += 1
                if c == "%" {
                    value /= 100
                } else {
                    guard let product = MathExpression.factorial(value) else { return nil }
                    value = product
                }
            }
            return value
        }

        mutating func primary() -> Double? {
            switch next {
            case .number(let value)?:
                index += 1
                return value
            case .open?:
                index += 1
                guard let value = expression(), next == .close else { return nil }
                index += 1
                return value
            case .word?:
                return wordValue()
            default:
                return nil
            }
        }

        /// The longest run of words that names a variable, else a function call or a constant.
        mutating func wordValue() -> Double? {
            var words: [String] = []
            var j = index
            while j < tokens.count, case .word(let w) = tokens[j] { words.append(w); j += 1 }
            for count in stride(from: words.count, through: 1, by: -1) {
                if let value = variables[words[0..<count].joined(separator: " ")] {
                    index += count
                    return value
                }
            }
            let word = words[0]
            index += 1
            if let function = MathExpression.functions[word], next == .open {
                guard let argument = primary() else { return nil }
                return function(argument)
            }
            return MathExpression.constants[word]
        }
    }
}
