import Foundation

/// A widget saved in a note: an object on a line of its own that works on the text above or
/// below it. In the text it is a single attachment character (U+FFFC) at `location`.
/// (Not to be confused with the desktop "Sticky Note" widgets.)
public struct NoteWidget: Codable, Equatable {
    public enum Kind: String, Codable, CaseIterable {
        /// Adds up the numbers it can see.
        case sum
        /// Counts the words, characters, lines, sentences or regex matches it can see.
        case count
        /// Works out `3 + 4 =` and `carrots = 4` in the lines it can see.
        case math
        /// Stops the sightline of every other widget.
        case end
        /// A horizontal rule, with room above and below it. Other widgets see past it.
        case hr
        /// Writes out whatever is copied to the clipboard, moving on a line each time.
        case paste
        /// An item in a numbered list. Unlike the others it's a list marker, at the start of a
        /// line of text, rather than a line of its own.
        case numlist
        /// A table of contents: the note's headings, each a link to its heading.
        case toc
        /// A checklist: a list to edit and, under it, the items that are Done. Its `content` is in the widget's `extras`.
        case checklist
        /// A kind this version doesn't know, written by a newer Goby or another app. It's
        /// shown as a plain chip and saved back as it was; its own name is in the widget's
        /// `extras`, with everything else about it.
        case unknown

        /// Every kind that can be typed or picked: all but `unknown`.
        public static var allCases: [Kind] { [.sum, .count, .math, .end, .hr, .paste, .numlist, .toc, .checklist] }

        /// What the widget is typed as, after the colon.
        public var name: String { rawValue }

        /// Shown beside the name in the list of widgets.
        public var summary: String {
            switch self {
            case .sum: return "Adds up the numbers"
            case .count: return "Counts words, lines, sentences…"
            case .math: return "Works out sums like 3 + 4 ="
            case .end: return "Stops other widgets looking further"
            case .hr: return "A horizontal rule"
            case .paste: return "Writes out what you copy"
            case .numlist: return "An item in a numbered list"
            case .toc: return "A table of contents of the headings"
            case .checklist: return "A checklist, with what's done put away"
            case .unknown: return "A widget from a newer Goby"
            }
        }

        public init(from decoder: Decoder) throws {
            let raw = try decoder.singleValueContainer().decode(String.self)
            // A count was `:wc` before it could count more than words.
            self = Kind.allCases.first { $0.rawValue == (raw == "wc" ? "count" : raw) } ?? .unknown
        }

        /// Whether it looks up or down the note.
        public var hasDirection: Bool { ![.end, .hr, .numlist, .toc, .checklist, .unknown].contains(self) }

        /// Which way it looks when first typed: both ways, except a `:paste`, which writes downwards.
        public var defaultDirection: Direction { hasDirection && self != .paste ? .both : .down }
    }

    /// Which way a widget looks. In a note's text only up and down (or both, for any widget
    /// but a `:paste`) mean anything; a `:paste` in a table cell can point left or right too,
    /// stepping across the row.
    public enum Direction: String, Codable {
        case down, up, left, right, both

        /// As written after a widget's name for other apps (nothing for its kind's default), and as an arrow.
        public var arrow: String {
            switch self {
            case .down: return "↓"
            case .up: return "↑"
            case .left: return "←"
            case .right: return "→"
            case .both: return "↕"
            }
        }

        public var title: String {
            switch self {
            case .down: return "Down"
            case .up: return "Up"
            case .left: return "Left"
            case .right: return "Right"
            case .both: return "Up & Down"
            }
        }
    }

    /// What a `:count` counts, and what it leaves out. Each mode uses some of the options; the
    /// `ignore…` ones apply to all of them. Widgets, images and links never count.
    public struct CountOptions: Codable, Equatable {
        public enum Mode: String, Codable, CaseIterable {
            case words, characters, lines, sentences, regex
            public var title: String { rawValue.capitalized }
        }

        public var mode: Mode
        /// Counting characters, whether spaces and tabs count. (Line breaks never do.)
        public var whitespace: Bool
        /// Counting characters, whether punctuation and symbols count.
        public var punctuation: Bool
        /// Counting lines, whether empty ones count.
        public var blankLines: Bool
        /// Counting regex matches, the regular expression.
        public var pattern: String
        /// Counting regex matches, whether case is ignored.
        public var ignoreCase: Bool
        /// Headings are left out.
        public var ignoreHeadings: Bool
        /// Text in backticks and code blocks is left out.
        public var ignoreCode: Bool
        /// Text hidden in collapsed sections is left out.
        public var ignoreCollapsed: Bool
        /// Text in tables' cells is left out.
        public var ignoreTables: Bool
        /// Checklist widgets are left out (never the note's own checklist lines).
        public var ignoreChecklistWidgets: Bool
        /// Keys this version doesn't know, written back as they were.
        public var extras = UnknownKeys()

        public init(mode: Mode = .words, whitespace: Bool = true, punctuation: Bool = true,
                    blankLines: Bool = false, pattern: String = "", ignoreCase: Bool = false,
                    ignoreHeadings: Bool = false, ignoreCode: Bool = false, ignoreCollapsed: Bool = false,
                    ignoreTables: Bool = false, ignoreChecklistWidgets: Bool = false) {
            self.mode = mode
            self.whitespace = whitespace
            self.punctuation = punctuation
            self.blankLines = blankLines
            self.pattern = pattern
            self.ignoreCase = ignoreCase
            self.ignoreHeadings = ignoreHeadings
            self.ignoreCode = ignoreCode
            self.ignoreCollapsed = ignoreCollapsed
            self.ignoreTables = ignoreTables
            self.ignoreChecklistWidgets = ignoreChecklistWidgets
        }

        public static let words = CountOptions()

        /// What the chip says it counts: the mode, or for a regex, the regex itself.
        public var unit: String { mode == .regex ? (pattern.isEmpty ? "regex" : pattern) : mode.rawValue }

        enum CodingKeys: String, CodingKey, CaseIterable {
            case mode, whitespace, punctuation, blankLines, pattern, ignoreCase, ignoreHeadings, ignoreCode, ignoreCollapsed, ignoreTables, ignoreChecklistWidgets
            /// Before modes, counting characters rather than words.
            case characters
        }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            let d = CountOptions()
            let old: Mode = try c.decodeIfPresent(Bool.self, forKey: .characters) == true ? .characters : .words
            self.init(mode: try c.decodeIfPresent(Mode.self, forKey: .mode) ?? old,
                      whitespace: try c.decodeIfPresent(Bool.self, forKey: .whitespace) ?? d.whitespace,
                      punctuation: try c.decodeIfPresent(Bool.self, forKey: .punctuation) ?? d.punctuation,
                      blankLines: try c.decodeIfPresent(Bool.self, forKey: .blankLines) ?? d.blankLines,
                      pattern: try c.decodeIfPresent(String.self, forKey: .pattern) ?? d.pattern,
                      ignoreCase: try c.decodeIfPresent(Bool.self, forKey: .ignoreCase) ?? d.ignoreCase,
                      ignoreHeadings: try c.decodeIfPresent(Bool.self, forKey: .ignoreHeadings) ?? d.ignoreHeadings,
                      ignoreCode: try c.decodeIfPresent(Bool.self, forKey: .ignoreCode) ?? d.ignoreCode,
                      ignoreCollapsed: try c.decodeIfPresent(Bool.self, forKey: .ignoreCollapsed) ?? d.ignoreCollapsed,
                      ignoreTables: try c.decodeIfPresent(Bool.self, forKey: .ignoreTables) ?? d.ignoreTables,
                      ignoreChecklistWidgets: try c.decodeIfPresent(Bool.self, forKey: .ignoreChecklistWidgets) ?? d.ignoreChecklistWidgets)
            // `widgets` is an option counts no longer have.
            extras = try UnknownKeys(from: decoder, known: CodingKeys.self, alsoKnown: ["widgets"])
        }

        public func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: CodingKeys.self)
            try c.encode(mode, forKey: .mode)
            try c.encode(whitespace, forKey: .whitespace)
            try c.encode(punctuation, forKey: .punctuation)
            try c.encode(blankLines, forKey: .blankLines)
            try c.encode(pattern, forKey: .pattern)
            try c.encode(ignoreCase, forKey: .ignoreCase)
            try c.encode(ignoreHeadings, forKey: .ignoreHeadings)
            try c.encode(ignoreCode, forKey: .ignoreCode)
            try c.encode(ignoreCollapsed, forKey: .ignoreCollapsed)
            try c.encode(ignoreTables, forKey: .ignoreTables)
            try c.encode(ignoreChecklistWidgets, forKey: .ignoreChecklistWidgets)
            try extras.encode(to: encoder)
        }
    }

    /// How a `:math` shows its answers, and what it leaves out.
    public struct MathOptions: Codable, Equatable {
        /// Answers that are fractions show as one too, after the decimal: `3.25 (3 + 1/4)`.
        public var fractions: Bool
        /// Fractions show as `13/4` rather than as a mixed number, `3 + 1/4`.
        public var improper: Bool
        /// Lines that are headings aren't worked out.
        public var ignoreHeadings: Bool

        /// Keys this version doesn't know, written back as they were.
        public var extras = UnknownKeys()

        enum CodingKeys: String, CodingKey, CaseIterable { case fractions, improper, ignoreHeadings }

        public func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: CodingKeys.self)
            try c.encode(fractions, forKey: .fractions)
            try c.encode(improper, forKey: .improper)
            try c.encode(ignoreHeadings, forKey: .ignoreHeadings)
            try extras.encode(to: encoder)
        }

        public init(fractions: Bool = false, improper: Bool = false, ignoreHeadings: Bool = true) {
            self.fractions = fractions
            self.improper = improper
            self.ignoreHeadings = ignoreHeadings
        }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            let d = MathOptions()
            self.init(fractions: try c.decodeIfPresent(Bool.self, forKey: .fractions) ?? d.fractions,
                      improper: try c.decodeIfPresent(Bool.self, forKey: .improper) ?? d.improper,
                      ignoreHeadings: try c.decodeIfPresent(Bool.self, forKey: .ignoreHeadings) ?? d.ignoreHeadings)
            extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
        }
    }

    /// What a `:sum` adds up.
    public struct SumOptions: Codable, Equatable {
        /// Only the number that ends each line, rather than every number in it.
        public var endOfLine: Bool
        /// Numbers in tables are left out.
        public var ignoreTables: Bool
        /// Numbers in backticks, inline code or code blocks, are left out.
        public var ignoreCode: Bool
        /// Numbers in double quotation marks are left out.
        public var ignoreQuotes: Bool
        /// Numbers in headings are left out.
        public var ignoreHeadings: Bool
        /// Numbers hidden in collapsed sections are left out.
        public var ignoreCollapsed: Bool
        /// Numbers in checklist widgets are left out (never those in the note's own checklist lines).
        public var ignoreChecklistWidgets: Bool

        /// Keys this version doesn't know, written back as they were.
        public var extras = UnknownKeys()

        enum CodingKeys: String, CodingKey, CaseIterable { case endOfLine, ignoreTables, ignoreCode, ignoreQuotes, ignoreHeadings, ignoreCollapsed, ignoreChecklistWidgets }

        public func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: CodingKeys.self)
            try c.encode(endOfLine, forKey: .endOfLine)
            try c.encode(ignoreTables, forKey: .ignoreTables)
            try c.encode(ignoreCode, forKey: .ignoreCode)
            try c.encode(ignoreQuotes, forKey: .ignoreQuotes)
            try c.encode(ignoreHeadings, forKey: .ignoreHeadings)
            try c.encode(ignoreCollapsed, forKey: .ignoreCollapsed)
            try c.encode(ignoreChecklistWidgets, forKey: .ignoreChecklistWidgets)
            try extras.encode(to: encoder)
        }

        public init(endOfLine: Bool = false, ignoreTables: Bool = true, ignoreCode: Bool = true, ignoreQuotes: Bool = true,
                    ignoreHeadings: Bool = false, ignoreCollapsed: Bool = false, ignoreChecklistWidgets: Bool = false) {
            self.endOfLine = endOfLine
            self.ignoreTables = ignoreTables
            self.ignoreCode = ignoreCode
            self.ignoreQuotes = ignoreQuotes
            self.ignoreHeadings = ignoreHeadings
            self.ignoreCollapsed = ignoreCollapsed
            self.ignoreChecklistWidgets = ignoreChecklistWidgets
        }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            let d = SumOptions()
            self.init(endOfLine: try c.decodeIfPresent(Bool.self, forKey: .endOfLine) ?? d.endOfLine,
                      ignoreTables: try c.decodeIfPresent(Bool.self, forKey: .ignoreTables) ?? d.ignoreTables,
                      ignoreCode: try c.decodeIfPresent(Bool.self, forKey: .ignoreCode) ?? d.ignoreCode,
                      ignoreQuotes: try c.decodeIfPresent(Bool.self, forKey: .ignoreQuotes) ?? d.ignoreQuotes,
                      ignoreHeadings: try c.decodeIfPresent(Bool.self, forKey: .ignoreHeadings) ?? d.ignoreHeadings,
                      ignoreCollapsed: try c.decodeIfPresent(Bool.self, forKey: .ignoreCollapsed) ?? d.ignoreCollapsed,
                      ignoreChecklistWidgets: try c.decodeIfPresent(Bool.self, forKey: .ignoreChecklistWidgets) ?? d.ignoreChecklistWidgets)
            extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
        }
    }

    /// How a `:paste` writes what's copied.
    public struct PasteOptions: Codable, Equatable {
        /// Each copy replaces the next line, rather than going on a new line of its own.
        public var overwrite: Bool
        /// In a table cell, back and forth: overwriting across the row this many cells, then
        /// back to the column it started in, a row down. (Overwriting is on too.) Nil when not.
        public var backAndForth: Int?
        /// Going back and forth, how many cells it has written in this row so far; nil for none.
        public var crossed: Int?

        /// Keys this version doesn't know, written back as they were.
        public var extras = UnknownKeys()

        enum CodingKeys: String, CodingKey, CaseIterable { case overwrite, backAndForth, crossed }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            overwrite = try c.decode(Bool.self, forKey: .overwrite)
            backAndForth = try c.decodeIfPresent(Int.self, forKey: .backAndForth)
            crossed = try c.decodeIfPresent(Int.self, forKey: .crossed)
            extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
        }

        public func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: CodingKeys.self)
            try c.encode(overwrite, forKey: .overwrite)
            try c.encodeIfPresent(backAndForth, forKey: .backAndForth)
            try c.encodeIfPresent(crossed, forKey: .crossed)
            try extras.encode(to: encoder)
        }

        public init(overwrite: Bool = false, backAndForth: Int? = nil, crossed: Int? = nil) {
            self.overwrite = overwrite || backAndForth != nil
            self.backAndForth = backAndForth.map { max(1, $0) }
            self.crossed = backAndForth == nil || crossed == 0 ? nil : crossed
        }

        /// The cells a back-and-forth widget writes in a row, when the mode is first picked.
        public static let defaultBackAndForth = 3
        /// The most a back-and-forth widget can be set to write in a row.
        public static let maxBackAndForth = 99

        /// Going back and forth, how many cells it has written in this row so far.
        public var crossedCount: Int { crossed ?? 0 }
    }

    public var location: Int
    public var kind: Kind
    public var direction: Direction
    /// What a `:count` counts; nil for words.
    public var count: CountOptions?
    /// How a `:math` shows answers; nil for the defaults.
    public var math: MathOptions?
    /// What a `:sum` adds up; nil for the defaults.
    public var sum: SumOptions?
    /// How a `:paste` writes; nil for the defaults.
    public var paste: PasteOptions?
    /// Where a `:numlist` item's count comes from and how it looks; nil for the defaults.
    public var numlist: NumlistOptions?
    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()

    enum CodingKeys: String, CodingKey, CaseIterable { case location, kind, direction, count, math, sum, paste, numlist }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        location = try c.decode(Int.self, forKey: .location)
        kind = try c.decode(Kind.self, forKey: .kind)
        // A kind this version doesn't know keeps everything but where it is, as it was.
        guard kind != .unknown else {
            direction = .down
            extras = try UnknownKeys(from: decoder, known: [CodingKeys.location.stringValue])
            return
        }
        direction = try c.decode(Direction.self, forKey: .direction)
        count = try c.decodeIfPresent(CountOptions.self, forKey: .count)
        math = try c.decodeIfPresent(MathOptions.self, forKey: .math)
        sum = try c.decodeIfPresent(SumOptions.self, forKey: .sum)
        paste = try c.decodeIfPresent(PasteOptions.self, forKey: .paste)
        numlist = try c.decodeIfPresent(NumlistOptions.self, forKey: .numlist)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(location, forKey: .location)
        guard kind != .unknown else { return try extras.encode(to: encoder) }
        try c.encode(kind, forKey: .kind)
        try c.encode(direction, forKey: .direction)
        try c.encodeIfPresent(count, forKey: .count)
        try c.encodeIfPresent(math, forKey: .math)
        try c.encodeIfPresent(sum, forKey: .sum)
        try c.encodeIfPresent(paste, forKey: .paste)
        try c.encodeIfPresent(numlist, forKey: .numlist)
        try extras.encode(to: encoder)
    }

    public init(location: Int, kind: Kind, direction: Direction? = nil, count: CountOptions? = nil,
                math: MathOptions? = nil, paste: PasteOptions? = nil, numlist: NumlistOptions? = nil, sum: SumOptions? = nil) {
        self.sum = sum
        self.location = location
        self.kind = kind
        self.direction = direction ?? kind.defaultDirection
        self.count = count
        self.math = math
        self.paste = paste
        self.numlist = numlist
    }

    /// The name an `unknown` widget was saved with (its kind's name otherwise).
    public var name: String { Self.name(of: kind, extras: extras) }

    /// The name of a widget of `kind` with `extras`: for an `unknown` one, the name it was saved with.
    public static func name(of kind: Kind, extras: UnknownKeys) -> String {
        guard kind == .unknown else { return kind.name }
        if case .string(let name) = extras.values["kind"] { return name }
        return "?"
    }

    /// What a widget's name starts with, typed or written as text (`;sum`): the one chosen in Settings.
    nonisolated(unsafe) public static var character = defaultCharacter
    public static let defaultCharacter = ";"

    /// The widget as text, for other apps: `:sum`, or `:sum ↑` when it looks only up. A rule is
    /// Markdown's `---`.
    public var text: String {
        if kind == .hr { return "---" }
        if kind == .unknown { return Self.character + name }
        return Self.character + kind.name + (kind.hasDirection && direction != kind.defaultDirection ? " " + direction.arrow : "")
    }

    /// Whether `line` is a Markdown horizontal rule: three or more `-`, `*` or `_` and nothing else.
    public static func isMarkdownRule(_ line: String) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard trimmed.count >= 3, let first = trimmed.first, "-*_".contains(first) else { return false }
        return trimmed.allSatisfy { $0 == first }
    }

}

// MARK: - What a checklist widget holds

extension NoteWidget {
    private var content: [String: JSONValue]? {
        guard kind == .checklist, case .object(let content)? = extras.values["content"] else { return nil }
        return content
    }

    /// A checklist's items, done or not, as a note of their own.
    public var items: Note? {
        guard var content else { return nil }
        content["id"] = .string(UUID().uuidString)
        content["formatVersion"] = .int(2)
        if content["tags"] == nil { content["tags"] = .array([]) }
        return (try? JSONEncoder().encode(content)).flatMap { try? NoteStore.decoder.decode(Note.self, from: $0) }
    }

    /// The files of the images in a checklist, read as `listTags` are.
    var listImages: [String] {
        guard case .array(let images)? = content?["images"] else { return [] }
        return images.compactMap { if case .object(let image) = $0, case .string(let file)? = image["file"] { file } else { nil } }
    }

    /// The names of the tags on a checklist's items, in order. (Read without its items: every note's are asked for at once.)
    public var listTags: [String] {
        guard case .array(let tags)? = content?["tags"] else { return [] }
        return tags.compactMap { tag -> (Int, String)? in
            guard case .object(let tag) = tag, case .int(let location)? = tag["location"], case .string(let name)? = tag["name"] else { return nil }
            return (location, name)
        }.sorted { $0.0 < $1.0 }.map(\.1)
    }
}
