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

/// Headings, kept beside the text as a line's style. In formatVersion 1's form (`MarkedText`), a line whose text starts
/// with "# " to "###### ".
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
}
