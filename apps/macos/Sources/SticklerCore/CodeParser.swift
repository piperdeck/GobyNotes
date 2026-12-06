import Foundation

/// Finds Markdown-style code in a note: fenced blocks between ``` lines, and inline `code`.
/// The text is stored as-is; this only decides how it is displayed.
public enum CodeParser {
    /// The parts of `range` outside `code` (ranges in order, as found).
    public static func outside(_ code: [NSRange], in range: NSRange) -> [NSRange] {
        var pieces: [NSRange] = []
        var loc = range.location
        for code in code where NSIntersectionRange(code, range).length > 0 {
            if code.location > loc { pieces.append(NSRange(location: loc, length: code.location - loc)) }
            loc = max(loc, NSMaxRange(code))
        }
        if loc < NSMaxRange(range) { pieces.append(NSRange(location: loc, length: NSMaxRange(range) - loc)) }
        return pieces
    }

    /// Whether the paragraph is a fence line: optional indentation, then ``` and an optional
    /// language name.
    public static func isFence(_ s: NSString, _ prefix: LinePrefix) -> Bool {
        guard prefix.marker == nil else { return false }
        let content = s.substring(with: prefix.contentRange)
        guard content.hasPrefix("```") else { return false }
        return content.dropFirst(3).allSatisfy { $0.isLetter || $0.isNumber || "+-#_.".contains($0) }
    }

    /// Paragraph ranges of every complete fenced block, each running from its opening fence
    /// through its closing fence. A fence with no closing partner is plain text.
    public static func fencedBlocks(_ source: LineSource) -> [NSRange] {
        let s = source.lineText
        var blocks: [NSRange] = []
        var open: Int?
        for para in s.paragraphs() {
            if isFence(s, LineParser.parse(source, paragraphRange: para)) {
                if let start = open {
                    blocks.append(NSRange(location: start, length: NSMaxRange(para) - start))
                    open = nil
                } else {
                    open = para.location
                }
            }
        }
        return blocks
    }

    /// Inline code spans in `range` (one paragraph's text), backticks included. A run of n
    /// backticks is closed by the next run of exactly n; a run with no partner is literal.
    public static func inlineSpans(_ s: NSString, in range: NSRange) -> [NSRange] {
        var runs: [NSRange] = []
        var i = range.location
        let end = NSMaxRange(range)
        while i < end {
            guard s.character(at: i) == 0x60 else { i += 1; continue }
            var j = i
            while j < end, s.character(at: j) == 0x60 { j += 1 }
            runs.append(NSRange(location: i, length: j - i))
            i = j
        }
        var spans: [NSRange] = []
        var k = 0
        while k < runs.count {
            if let close = runs[(k + 1)...].firstIndex(where: { $0.length == runs[k].length }) {
                spans.append(NSRange(location: runs[k].location, length: NSMaxRange(runs[close]) - runs[k].location))
                k = close + 1
            } else {
                k += 1
            }
        }
        return spans
    }
}

/// Markdown-style headings: a line whose text starts with "# " to "###### ". Like code,
/// the marks stay in the text (shown dimmed) and only change how the line is displayed.
public enum HeadingParser {
    public static let maxLevel = 6

    /// The heading level (1…6) of a paragraph, or 0. List items are never headings.
    public static func level(_ s: NSString, _ prefix: LinePrefix) -> Int { prefix.heading }

    public static func level(_ s: NSString, at start: Int, end: Int) -> Int {
        var i = start
        while i < end, s.character(at: i) == 0x23 { i += 1 }
        let hashes = i - start
        guard (1...maxLevel).contains(hashes), i < end, s.character(at: i) == 0x20 else { return 0 }
        return hashes
    }

    /// The "#… " marks at the start of a heading paragraph's text.
    public static func marksRange(_ s: NSString, _ prefix: LinePrefix) -> NSRange? { prefix.headingMarks }

    /// A line's text without its heading marks.
    public static func stripped(_ line: String) -> String {
        let ns = line as NSString
        let level = level(ns, at: 0, end: ns.length)
        return level > 0 ? ns.substring(from: level + 1) : line
    }
}

/// Quote lines: "> " after any indentation, stored just as Markdown writes it. Consecutive
/// quote lines make one quote, and a line indented deeper than the shallowest line of its
/// quote is quoted inside it, the way Markdown writes "> > ". In code, "> " is just text.
public enum QuoteParser {
    public struct Run {
        /// The run's lines, in order.
        public var lines: [LinePrefix]
        /// The shallowest indent among them: the outer quote's level.
        public var base: Int
    }

    /// Every run of consecutive quote lines that touches `range`, whole. `isCode` says whether
    /// the paragraph starting at a location is inside a fenced code block.
    public static func runs(_ source: LineSource, touching range: NSRange, isCode: (Int) -> Bool) -> [Run] {
        let s = source.lineText
        guard s.length > 0 else { return [] }
        func quote(at location: Int) -> LinePrefix? {
            let line = LineParser.parse(source, paragraphContaining: location)
            guard line.isQuote, line.paragraphRange.length > 0, !isCode(line.start) else { return nil }
            return line
        }
        var location = s.paragraphRange(for: NSRange(location: min(range.location, s.length), length: 0)).location
        while location > 0, quote(at: location - 1) != nil {
            location = s.paragraphRange(for: NSRange(location: location - 1, length: 0)).location
        }
        let end = NSMaxRange(range)
        var runs: [Run] = []
        var current: [LinePrefix] = []
        func finish() {
            if !current.isEmpty { runs.append(Run(lines: current, base: current.map(\.indent).min() ?? 0)) }
            current = []
        }
        while location < s.length {
            let para = s.paragraphRange(for: NSRange(location: location, length: 0))
            guard para.length > 0 else { break }
            if let line = quote(at: location) {
                current.append(line)
            } else {
                finish()
                if location > end { break }
            }
            location = NSMaxRange(para)
        }
        finish()
        return runs
    }

    /// Whether the paragraph at a location of `s` is in a fenced code block.
    public static func codeTest(_ source: LineSource) -> (Int) -> Bool {
        let blocks = CodeParser.fencedBlocks(source)
        return { location in blocks.contains { NSLocationInRange(location, $0) } }
    }
}
