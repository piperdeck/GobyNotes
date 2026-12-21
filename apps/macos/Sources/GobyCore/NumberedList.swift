import Foundation

/// How a numbered list's items are labelled: the kind of numbering, what goes around it, and
/// whether it sits on a faint rounded background.
public struct NumlistFormat: Codable, Equatable {
    public enum Style: String, Codable, CaseIterable {
        case numbers, upperRoman, lowerRoman, upperLetters, lowerLetters

        /// The first three, as shown in menus.
        public var example: String {
            (1...3).map { NumlistFormat.counter($0, self) }.joined(separator: ", ")
        }
    }

    public enum Punctuation: String, Codable, CaseIterable {
        case period, parenthesis, parentheses, dash, none, circle, square

        /// Drawn with an outline around the label rather than punctuation.
        public var isOutlined: Bool { self == .circle || self == .square }

        /// How `1` (or `a`, `i`…) looks with it, in words, for accessibility.
        public func example(_ counter: String) -> String {
            switch self {
            case .circle: return counter + " in a circle"
            case .square: return counter + " in a square"
            case .none: return counter + " alone"
            default: return NumlistFormat.punctuate(counter, self)
            }
        }
    }

    public var style: Style
    public var punctuation: Punctuation
    /// A faint rounded background behind the label.
    public var background: Bool
    /// The background's color: one of `WidgetColors`, or nil for grey.
    public var backgroundColor: Int?

    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()

    enum CodingKeys: String, CodingKey, CaseIterable { case style, punctuation, background, backgroundColor }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(style, forKey: .style)
        try c.encode(punctuation, forKey: .punctuation)
        try c.encode(background, forKey: .background)
        try c.encodeIfPresent(backgroundColor, forKey: .backgroundColor)
        try extras.encode(to: encoder)
    }

    /// The names of the background colors: grey, then each of `WidgetColors`.
    public static let colorNames = ["Grey", "Orange", "Blue", "Green", "Purple", "Pink", "Teal"]

    public init(style: Style = .numbers, punctuation: Punctuation = .period, background: Bool = true, backgroundColor: Int? = nil) {
        self.style = style
        self.punctuation = punctuation
        self.background = background
        self.backgroundColor = backgroundColor
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        style = (try? c.decodeIfPresent(Style.self, forKey: .style)) ?? .numbers
        punctuation = (try? c.decodeIfPresent(Punctuation.self, forKey: .punctuation)) ?? .period
        background = (try? c.decodeIfPresent(Bool.self, forKey: .background)) ?? true
        backgroundColor = (try? c.decodeIfPresent(Int.self, forKey: .backgroundColor)) ?? nil
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    /// What typing a list's first label (`1.`, `a)`, `(i)`…) at the start of a line asks
    /// for, or nil when `lead` isn't one.
    public static func typedStart(_ lead: String) -> (style: Style, punctuation: Punctuation)? {
        var text = lead
        let punctuation: Punctuation
        if text.hasPrefix("("), text.hasSuffix(")"), text.count == 3 {
            punctuation = .parentheses
            text = String(text.dropFirst().dropLast())
        } else if let last = text.last, text.count == 2 {
            switch last {
            case ".": punctuation = .period
            case ")": punctuation = .parenthesis
            case "–", "-": punctuation = .dash
            default: return nil
            }
            text = String(text.dropLast())
        } else {
            return nil
        }
        switch text {
        case "1": return (.numbers, punctuation)
        case "a": return (.lowerLetters, punctuation)
        case "A": return (.upperLetters, punctuation)
        case "i": return (.lowerRoman, punctuation)
        case "I": return (.upperRoman, punctuation)
        default: return nil
        }
    }

    /// The default for each of the first three levels of indentation. Deeper levels take
    /// turns with these.
    public static let levelDefaults: [NumlistFormat] = [
        NumlistFormat(style: .numbers), NumlistFormat(style: .lowerLetters), NumlistFormat(style: .lowerRoman),
    ]

    /// The whole label for item `n`: `3.`, `c)`, `(iii)`…
    public func label(_ n: Int) -> String {
        Self.punctuate(Self.counter(n, style), punctuation)
    }

    static func punctuate(_ counter: String, _ punctuation: Punctuation) -> String {
        switch punctuation {
        case .period: return counter + "."
        case .parenthesis: return counter + ")"
        case .parentheses: return "(" + counter + ")"
        case .dash: return counter + "–"
        case .none, .circle, .square: return counter
        }
    }

    /// `n` counted in `style`: 3, iii, C…
    public static func counter(_ n: Int, _ style: Style) -> String {
        switch style {
        case .numbers: return String(n)
        case .upperRoman: return roman(n) ?? String(n)
        case .lowerRoman: return roman(n)?.lowercased() ?? String(n)
        case .upperLetters: return letters(n).uppercased()
        case .lowerLetters: return letters(n)
        }
    }

    /// 1 → a, 26 → z, 27 → aa, 28 → ab… 702 → zz, 703 → aaa.
    static func letters(_ n: Int) -> String {
        guard n > 0 else { return String(n) }
        var n = n
        var out: [Character] = []
        while n > 0 {
            n -= 1
            out.append(Character(Unicode.Scalar(UInt8(97 + n % 26))))
            n /= 26
        }
        return String(out.reversed())
    }

    /// Roman numerals up to 3999; nil beyond.
    static func roman(_ n: Int) -> String? {
        guard (1...3999).contains(n) else { return nil }
        let table: [(Int, String)] = [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"),
                                      (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")]
        var n = n
        var out = ""
        for (value, numeral) in table {
            while n >= value {
                out += numeral
                n -= value
            }
        }
        return out
    }
}

/// What a numbered item keeps for itself: where its count comes from, and how it looks.
public struct NumlistOptions: Codable, Equatable {
    public enum Start: String, Codable {
        /// Carries on from the item directly above it (at the same indentation, past anything
        /// nested deeper), or starts at 1 when there isn't one.
        case auto
        /// Carries on from the last numbered item above it at the same indentation, wherever it is.
        case resume
        /// Always starts at 1.
        case restart
    }

    public var start: Start
    /// Nil for the default in Settings for the item's indentation.
    public var format: NumlistFormat?

    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()

    enum CodingKeys: String, CodingKey, CaseIterable { case start, format }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(start, forKey: .start)
        try c.encodeIfPresent(format, forKey: .format)
        try extras.encode(to: encoder)
    }

    public init(start: Start = .auto, format: NumlistFormat? = nil) {
        self.start = start
        self.format = format
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        start = (try? c.decodeIfPresent(Start.self, forKey: .start)) ?? .auto
        format = try? c.decodeIfPresent(NumlistFormat.self, forKey: .format)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }
}
