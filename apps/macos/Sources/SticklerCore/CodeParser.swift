import Foundation
import SticklerRust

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

    /// Paragraph ranges of every complete fenced block, each running from its opening fence through its closing fence.
    /// A fence with no closing partner is plain text. The Rust core's answer (`OpenNote.fencedBlocks`).
    public static func fencedBlocks(_ source: LineSource) -> [NSRange] {
        coreNote(lines: source).fencedBlocks().map { NSRange(location: Int($0.location), length: Int($0.length)) }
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

/// The note as the Rust core sees it, made for `source`'s lines: each paragraph's style as `LineParser` reads it (kept
/// beside the text, or spelled by its marker or heading marks). Attributed text with Done headers and numbering options
/// has a fuller one in SticklerKit (`NSAttributedString.coreNote`).
public func coreNote(lines source: LineSource) -> OpenNote {
    let ns = source.lineText
    var styles: [ParagraphStyle] = []
    for para in ns.paragraphs() {
        let prefix = LineParser.parse(source, paragraphRange: para)
        var name = "body"
        switch prefix.marker {
        case .bullet: name = "bullet"
        case .unchecked, .checked: name = "checklist"
        case .quote: name = "quote"
        case .numbered: name = "numbered"
        case nil: if prefix.heading > 0 { name = "heading" }
        }
        styles.append(ParagraphStyle(location: UInt32(para.location), style: name, level: UInt32(prefix.heading), done: false, numbering: nil, endsLists: false))
    }
    return OpenNote(text: ns as String, styles: styles)
}
