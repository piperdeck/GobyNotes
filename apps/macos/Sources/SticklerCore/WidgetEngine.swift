import Foundation
import SticklerRust

/// What every widget in a note shows. The Rust core works it out (core/src/widgets.rs, through `OpenNote.widgets`;
/// `WidgetEngine.evaluate` in SticklerKit asks it); these are its answers, as the editor reads them. Each widget looks up
/// or down the note, paragraph by paragraph, to the end of the note or the first `:end` in the way.
public enum WidgetEngine {
    public struct Widget {
        public var location: Int
        public var kind: NoteWidget.Kind
        public var direction: NoteWidget.Direction
        public var count: NoteWidget.CountOptions = .words
        public var math: NoteWidget.MathOptions = .init()
        public var sum: NoteWidget.SumOptions = .init()
        /// Its JSON as its file has it, when there's more to it than the above (a `:paste`'s options, an unknown kind's name).
        public var json: String?

        public init(location: Int, kind: NoteWidget.Kind, direction: NoteWidget.Direction, count: NoteWidget.CountOptions = .words,
                    math: NoteWidget.MathOptions = .init(), sum: NoteWidget.SumOptions = .init(), json: String? = nil) {
            self.json = json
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
        /// The headings tables of contents list (only when one was evaluated).
        public var headings: [Heading] = []
        /// Which of `headings` each table of contents sits under, by its location.
        public var tocCurrent: [Int: Int] = [:]
        /// Each widget as the chips draw it (the core's display model), by its location.
        public var displays: [Int: WidgetDisplay] = [:]
    }

    /// A heading as a table of contents lists it.
    public struct Heading: Equatable {
        public var level: Int
        public var text: String
        /// Where the heading's paragraph starts.
        public var location: Int
        public init(level: Int, text: String, location: Int) { self.level = level; self.text = text; self.location = location }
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
}

extension WidgetEngine.Widget {
    /// The widget as a note file has it (format/NoteFormat.md, "Widget"), for the core.
    public var coreInput: WidgetInput {
        if let json { return WidgetInput(location: UInt32(location), json: json) }
        var object: [String: Any] = ["kind": kind.rawValue, "direction": direction.rawValue]
        func add<T: Encodable>(_ key: String, _ value: T) {
            if let data = try? JSONEncoder().encode(value), let json = try? JSONSerialization.jsonObject(with: data) { object[key] = json }
        }
        add("count", count)
        add("math", math)
        add("sum", sum)
        let data = (try? JSONSerialization.data(withJSONObject: object)) ?? Data("{}".utf8)
        return WidgetInput(location: UInt32(location), json: String(decoding: data, as: UTF8.self))
    }
}

extension WidgetEngine.Results {
    /// The core's answers (`OpenNote.widgets`), as the editor reads them.
    public init(_ r: WidgetResults) {
        func range(_ t: TextSpan) -> NSRange { NSRange(location: Int(t.location), length: Int(t.length)) }
        self.init()
        values = Dictionary(r.values.map { (Int($0.location), $0.text) }, uniquingKeysWith: { a, _ in a })
        highlights = r.highlights.map { WidgetEngine.Highlight(range: range($0.range), sums: $0.sums.map(Int.init)) }
        tableHighlights = Dictionary(r.tableHighlights.map {
            (WidgetEngine.TableSpot(table: Int($0.table), row: Int($0.row), column: Int($0.column), range: range($0.range)), $0.sums.map(Int.init))
        }, uniquingKeysWith: { a, _ in a })
        answers = r.answers.map {
            WidgetEngine.Answer(location: Int($0.location), text: $0.text, value: $0.value,
                                line: $0.line.map(range) ?? NSRange(location: NSNotFound, length: 0))
        }
        for answer in r.answers where !answer.sums.isEmpty { answerSums[Int(answer.location)] = answer.sums.map(Int.init) }
        variables = r.variables.map { WidgetEngine.Variable(name: $0.name, value: $0.value, line: Int($0.line), area: range($0.area)) }
        terms = r.terms.map { WidgetEngine.Term(range: range($0.range), isPlaceholder: $0.placeholder) }
        mathAreas = r.mathAreas.map(range)
        headings = r.headings.map { WidgetEngine.Heading(level: Int($0.level), text: $0.text, location: Int($0.location)) }
        for d in r.displays { if let current = d.current { tocCurrent[Int(d.location)] = Int(current) } }
        displays = Dictionary(r.displays.map { (Int($0.location), $0) }, uniquingKeysWith: { a, _ in a })
    }
}

// MARK: - Numbers

public enum Numbers {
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
        let start = prefix.contentStart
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
    /// An empty slot in a math line, left by a chosen operation for a number to be typed in.
    public static let placeholder = "\u{25A1}"
    public static let placeholderCharacter: unichar = 0x25A1
}

/// How math reads a line's terms, for editing math (Tab, renaming, `@` operations): its numbers, its variables' names,
/// and where an operation needs parentheses. The core works math out (core/src/widgets.rs); these stay here with the
/// editing rules until they move into the core too (specs/initiatives/rust-core.md, step 8).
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

    /// A variable's name in its canonical form (lowercased, single spaces), if `text` is one:
    /// words of letters, digits and underscores, starting with a letter.
    public static func variableName(_ text: String) -> String? {
        let words = text.split(whereSeparator: \.isWhitespace).map { $0.lowercased() }
        guard !words.isEmpty, let first = words.first?.first, first.isLetter || first == "_",
              words.allSatisfy({ $0.allSatisfy { $0.isLetter || $0.isNumber || $0 == "_" } }) else { return nil }
        let name = words.joined(separator: " ")
        return functions[name] == nil ? name : nil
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
}
