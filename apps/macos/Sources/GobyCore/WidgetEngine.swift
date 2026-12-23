import Foundation
import GobyRust

/// What every widget in a note shows. The Rust core works it out (core/src/widgets.rs, through `OpenNote.widgets`;
/// `WidgetEngine.evaluate` in GobyKit asks it); these are its answers, as the editor reads them. Each widget looks up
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
        /// For a checklist, whether its Done is folded away.
        public var doneFolded = false

        public init(location: Int, kind: NoteWidget.Kind, direction: NoteWidget.Direction, count: NoteWidget.CountOptions = .words,
                    math: NoteWidget.MathOptions = .init(), sum: NoteWidget.SumOptions = .init(), json: String? = nil, doneFolded: Bool = false) {
            self.doneFolded = doneFolded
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

        public init(range: NSRange, sums: [Int]) {
            self.range = range
            self.sums = sums
        }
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
        if let json { return WidgetInput(location: UInt32(location), json: json, doneFolded: doneFolded) }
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
