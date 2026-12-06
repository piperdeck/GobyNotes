import Foundation

extension NSAttributedString.Key {
    /// User-applied bold. Bold, italic, strikethrough and highlight are the persisted inline formatting.
    public static let stBold = NSAttributedString.Key("app.stickler.bold")
    /// User-applied italic.
    public static let stItalic = NSAttributedString.Key("app.stickler.italic")
    /// User-applied highlight. Its value is the `HighlightColor`'s raw value.
    public static let stHighlight = NSAttributedString.Key("app.stickler.highlight")
    /// User-applied strikethrough.
    public static let stStrikethrough = NSAttributedString.Key("app.stickler.strikethrough")
    /// Display-only: marks the glyphs of a list marker that the layout manager draws itself.
    public static let stMarker = NSAttributedString.Key("app.stickler.marker")
    /// Display-only: on the first character of a line whose marker is kept beside its text, the marker the layout
    /// manager draws in the room before it.
    public static let stLineMarker = NSAttributedString.Key("app.stickler.lineMarker")
    /// Display-only: the paragraph is part of a fenced ``` code block (fence lines included).
    public static let stCodeBlock = NSAttributedString.Key("app.stickler.codeBlock")
    /// Display-only: inline `code`, backticks included.
    public static let stInlineCode = NSAttributedString.Key("app.stickler.inlineCode")
    /// Transient: a closing bracket or quote that was inserted automatically, so typing the
    /// same character steps over it instead of adding another. Never saved.
    public static let stAutoCloser = NSAttributedString.Key("app.stickler.autoCloser")
}

/// A list marker or quote mark at the start of a line (after any indentation tabs).
public enum Marker: Int, Equatable {
    case bullet = 1
    case unchecked = 2
    case checked = 3
    /// A quote line, stored just as Markdown writes it: "> ". Drawn as a bar in the margin.
    case quote = 4
    /// An item in a numbered list: a `:numlist` attachment (U+FFFC) and an en space. The
    /// attachment knows the item's options; its number is worked out from the lines around it.
    case numbered = 5

    /// Canonical text, including the trailing space.
    public var text: String {
        switch self {
        case .bullet: return "• "
        case .unchecked: return "[ ] "
        case .checked: return "[x] "
        case .quote: return "> "
        case .numbered: return "\u{FFFC}\u{2002}"
        }
    }

    public var length: Int { (text as NSString).length }
    public var isCheckbox: Bool { self == .unchecked || self == .checked }
}

/// The structural prefix of one paragraph: `\t* (marker)?`.
public struct LinePrefix: Equatable {
    /// Paragraph range including its terminating newline, if any.
    public var paragraphRange: NSRange
    /// End of the paragraph's text, before the newline.
    public var contentEnd: Int
    public var indent: Int
    public var marker: Marker?
    /// The heading level (1…6), or 0. Every reader of a line's heading goes through this
    /// (`HeadingParser.level(_:_:)` returns it), so it can stop coming from the text's "#" marks
    /// (specs/initiatives/markdown-characters.md, step 3).
    public var heading: Int = 0
    /// Where a heading's "#… " marks are in the text, if it has them.
    public var headingMarks: NSRange?
    /// Where the line's words start: past its tabs, marker and heading marks.
    public var textStart: Int { headingMarks.map(NSMaxRange) ?? contentStart }

    public var start: Int { paragraphRange.location }
    public var markerLocation: Int { start + indent }
    /// How many characters the marker takes in the text: its text's length, or 0 for a style kept
    /// beside the text (`LineSource.storedStyle`).
    public var markerLength: Int = 0
    /// Total prefix length: tabs plus marker (with its space).
    public var length: Int { indent + markerLength }
    public var contentStart: Int { start + length }
    public var contentRange: NSRange { NSRange(location: contentStart, length: max(0, contentEnd - contentStart)) }
    public var isContentEmpty: Bool { contentEnd <= contentStart }
    public var markerRange: NSRange? {
        marker.map { _ in NSRange(location: markerLocation, length: markerLength) }
    }
    public var isQuote: Bool { marker == .quote }

    /// The same line with a quote mark read as plain text, as it is in code, where "> " is
    /// far more likely to be a prompt or an arrow than a quote.
    public var droppingQuote: LinePrefix {
        guard marker == .quote else { return self }
        var plain = self
        plain.marker = nil
        return plain
    }

    init(paragraphRange: NSRange, contentEnd: Int, indent: Int, marker: Marker?, string s: NSString) {
        self.paragraphRange = paragraphRange
        self.contentEnd = contentEnd
        self.indent = indent
        self.marker = marker
        markerLength = marker?.length ?? 0
        // List items are never headings.
        heading = marker == nil ? HeadingParser.level(s, at: contentStart, end: contentEnd) : 0
        if heading > 0 { headingMarks = NSRange(location: contentStart, length: heading + 1) }
    }
}

/// A line's style kept beside the text rather than written into it.
public struct StoredLineStyle: Equatable {
    public var marker: Marker?
    public var heading: Int

    public init(marker: Marker? = nil, heading: Int = 0) {
        self.marker = marker
        self.heading = heading
    }
}

extension NSAttributedString.Key {
    /// A paragraph's text style (a `LineStyleValue`), read from its first character. Set over the whole paragraph,
    /// newline included; an empty last paragraph keeps its style in `trailingLineStyle`.
    public static let stLineStyle = NSAttributedString.Key("app.stickler.lineStyle")
}

/// A line's style as the text storage holds it: a `styles` entry (format/NoteFormat.md, "Lines") without its line.
public final class LineStyleValue: NSObject {
    public let style: LineStyle

    public init(_ style: LineStyle) {
        var style = style
        style.line = 0
        self.style = style
    }

    public static let body = LineStyleValue(LineStyle(line: 0, style: "body"))

    public static func heading(_ level: Int) -> LineStyleValue {
        guard level > 0 else { return body }
        var style = LineStyle(line: 0, style: "heading")
        style.level = min(level, HeadingParser.maxLevel)
        return LineStyleValue(style)
    }

    public static func marker(_ marker: Marker?) -> LineStyleValue {
        switch marker {
        case nil: return body
        case .bullet: return LineStyleValue(LineStyle(line: 0, style: "bullet"))
        case .unchecked, .checked:
            var style = LineStyle(line: 0, style: "checklist")
            style.checked = marker == .checked
            return LineStyleValue(style)
        case .quote: return LineStyleValue(LineStyle(line: 0, style: "quote"))
        case .numbered: return numbered(nil)
        }
    }

    /// A numbered item with its options (nil for the defaults) and any keys of its entry this version doesn't know.
    public static func numbered(_ options: NumlistOptions?, extras: UnknownKeys = UnknownKeys()) -> LineStyleValue {
        var style = LineStyle(line: 0, style: "numbered")
        style.numlist = options == NumlistOptions() ? nil : options
        style.extras = extras
        return LineStyleValue(style)
    }

    public var stored: StoredLineStyle {
        switch style.style {
        case "heading": return StoredLineStyle(heading: min(max(style.level ?? 1, 1), HeadingParser.maxLevel))
        case "bullet": return StoredLineStyle(marker: .bullet)
        case "checklist": return StoredLineStyle(marker: style.checked == true ? .checked : .unchecked)
        case "quote": return StoredLineStyle(marker: .quote)
        case "numbered": return StoredLineStyle(marker: .numbered)
        default: return StoredLineStyle()
        }
    }

    public var isBody: Bool { stored == StoredLineStyle() && style.extras.values.isEmpty && style.style == "body" }

    /// shortcut: the styles kept beside the text so far; markers of the others are still read from the characters,
    /// while specs/initiatives/markdown-characters.md, step 3, moves them one at a time. Headings always are.
    public static let migratedMarkers: Set<Marker> = [.bullet, .unchecked, .checked, .quote, .numbered]

    public override func isEqual(_ object: Any?) -> Bool { (object as? LineStyleValue)?.style == style }
    public override var hash: Int { style.style.hashValue ^ (style.level ?? 0) }
}

nonisolated(unsafe) private var trailingLineStyleKey: UInt8 = 0

private final class TrailingLineStyleBox: NSObject {
    var style: LineStyleValue?
}

extension NSAttributedString {
    /// Where text that keeps its styles beside it (the editor's) keeps its empty last paragraph's style, which has no
    /// character to carry it. Nil (rather than body) in text that doesn't keep styles that way.
    public var trailingLineStyle: LineStyleValue? {
        get {
            (objc_getAssociatedObject(self, &trailingLineStyleKey) as? TrailingLineStyleBox).map { $0.style ?? .body }
        }
        set {
            let box = objc_getAssociatedObject(self, &trailingLineStyleKey) as? TrailingLineStyleBox ?? TrailingLineStyleBox()
            box.style = newValue
            objc_setAssociatedObject(self, &trailingLineStyleKey, box, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        }
    }
}

/// What `LineParser` reads lines from: text, and the style kept for each paragraph, where the
/// source keeps styles beside its text. Plain text keeps them in its characters (formatVersion 1's
/// form: markers and heading marks); attributed text keeps them in `.stLineStyle`.
public protocol LineSource {
    var lineText: NSString { get }
    /// The style kept for the paragraph starting at `start`, or nil to read it from the characters.
    func storedStyle(atParagraph start: Int) -> StoredLineStyle?
}


/// Text in formatVersion 1's form, its styles in its characters: old files, sync mapping 1, pasted Markdown, and
/// table cells (which have no styles of their own).
public struct MarkedText: LineSource {
    public let lineText: NSString
    public init(_ text: NSString) { lineText = text }
    public init(_ text: String) { lineText = text as NSString }
    public func storedStyle(atParagraph start: Int) -> StoredLineStyle? { nil }
}

/// Text in formatVersion 2's form and its `styles` (by line): what a `Note` holds. A line without an entry is body text.
public struct StyledLines: LineSource {
    public let lineText: NSString
    let styleAt: [Int: StoredLineStyle]

    public init(_ text: String, styles: [LineStyle]) {
        lineText = text as NSString
        let starts = FormatV2.lineStarts(lineText)
        styleAt = Dictionary(styles.filter { starts.indices.contains($0.line) }.map { (starts[$0.line], LineStyleValue($0).stored) },
                             uniquingKeysWith: { a, _ in a })
    }

    public func storedStyle(atParagraph start: Int) -> StoredLineStyle? { styleAt[start] ?? StoredLineStyle() }
}

extension Note {
    /// The note's text with its styles, for reading its lines.
    public var lines: StyledLines { StyledLines(text, styles: styles) }
}

extension NSAttributedString: LineSource {
    public var lineText: NSString { string as NSString }
    public func storedStyle(atParagraph start: Int) -> StoredLineStyle? { lineStyle(atParagraph: start)?.stored }

    /// The style of the paragraph starting at `start`: its first character's, or for an empty last paragraph, the
    /// trailing style. Nil where there's none, which is text in formatVersion 1's
    /// form, its styles in its characters.
    /// shortcut: nil reads the characters while notes are still formatVersion 1 in memory; becomes body when the
    /// in-memory `Note` is formatVersion 2 (specs/initiatives/markdown-characters.md, B1).
    public func lineStyle(atParagraph start: Int) -> LineStyleValue? {
        if start < length { return attribute(.stLineStyle, at: start, effectiveRange: nil) as? LineStyleValue }
        return trailingLineStyle
    }
}

public enum LineParser {
    public static let maxIndent = 10

    public static func parse(_ source: LineSource, paragraphContaining location: Int) -> LinePrefix {
        let s = source.lineText
        let loc = max(0, min(location, s.length))
        return parse(source, paragraphRange: s.paragraphRange(for: NSRange(location: loc, length: 0)))
    }

    public static func parse(_ source: LineSource, paragraphRange para: NSRange) -> LinePrefix {
        let s = source.lineText
        var contentEnd = NSMaxRange(para)
        while contentEnd > para.location, isNewline(s.character(at: contentEnd - 1)) {
            contentEnd -= 1
        }
        var i = para.location
        var indent = 0
        while i < contentEnd, s.character(at: i) == 0x09 {
            indent += 1
            i += 1
        }
        let marker = markerAt(s, i, contentEnd)
        if let stored = source.storedStyle(atParagraph: para.location) {
            // shortcut: markers not moved out of the text yet are still read from it (see `LineStyleValue.migratedMarkers`).
            let inText = stored.marker == nil && stored.heading == 0 ? marker.flatMap { LineStyleValue.migratedMarkers.contains($0) ? nil : $0 } : nil
            var prefix = LinePrefix(paragraphRange: para, contentEnd: contentEnd, indent: indent, marker: stored.marker ?? inText, string: s)
            prefix.markerLength = inText?.length ?? 0
            prefix.heading = stored.marker == nil ? stored.heading : 0
            prefix.headingMarks = nil
            return prefix
        }
        return LinePrefix(paragraphRange: para, contentEnd: contentEnd, indent: indent, marker: marker, string: s)
    }

    public static func markerAt(_ s: NSString, _ i: Int, _ end: Int) -> Marker? {
        if i + 2 <= end, s.character(at: i) == 0x3E, s.character(at: i + 1) == 0x20 {  // "> "
            return .quote
        }
        if i + 2 <= end, s.character(at: i) == 0x2022, s.character(at: i + 1) == 0x20 {
            return .bullet
        }
        if i + 2 <= end, s.character(at: i) == 0xFFFC, s.character(at: i + 1) == 0x2002 {
            return .numbered
        }
        if i + 4 <= end, s.character(at: i) == 0x5B, s.character(at: i + 2) == 0x5D, s.character(at: i + 3) == 0x20 {
            switch s.character(at: i + 1) {
            case 0x20: return .unchecked
            case 0x78, 0x58: return .checked  // x, X
            default: return nil
            }
        }
        return nil
    }

    public static func isNewline(_ c: unichar) -> Bool {
        c == 0x0A || c == 0x0D || c == 0x2028 || c == 0x2029
    }

    /// Start offsets of every paragraph touched by `range`. A selection that ends exactly
    /// at the start of a paragraph doesn't include that paragraph.
    public static func paragraphStarts(_ s: NSString, covering range: NSRange) -> [Int] {
        let startLoc = min(range.location, s.length)
        var lastLoc = NSMaxRange(range)
        if range.length > 0 { lastLoc -= 1 }
        lastLoc = min(max(lastLoc, startLoc), s.length)
        var starts: [Int] = []
        var loc = s.paragraphRange(for: NSRange(location: startLoc, length: 0)).location
        while true {
            starts.append(loc)
            let next = NSMaxRange(s.paragraphRange(for: NSRange(location: loc, length: 0)))
            if next <= loc || next > lastLoc { break }
            // The end of the text only starts a paragraph when it follows a newline.
            if next == s.length && !isNewline(s.character(at: next - 1)) { break }
            loc = next
        }
        return starts
    }

}

extension NSString {
    /// The paragraphs from the one `range` starts in up to the end of `range` (all of the
    /// string by default), each with its line break, in order.
    public func paragraphs(in range: NSRange? = nil) -> ParagraphRanges {
        let range = range ?? NSRange(location: 0, length: length)
        return ParagraphRanges(string: self, location: range.location, end: min(NSMaxRange(range), length))
    }
}

/// The paragraphs of a stretch of text, one after the other. See `NSString.paragraphs(in:)`.
public struct ParagraphRanges: Sequence, IteratorProtocol {
    let string: NSString
    public var location: Int
    let end: Int

    public mutating func next() -> NSRange? {
        guard location < end else { return nil }
        let para = string.paragraphRange(for: NSRange(location: location, length: 0))
        guard NSMaxRange(para) > location else { return nil }
        location = NSMaxRange(para)
        return para
    }
}
