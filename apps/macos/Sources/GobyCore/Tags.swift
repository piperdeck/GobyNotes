import Foundation

/// Finds `#tags` in text: a `#` straight after the start of a line, a space or an opening
/// bracket or quote, followed by letters, digits, `_` and `-`, with at least one letter
/// (so `#1` and `issue #42` aren't tags). Tags can also sit right next to each other with
/// nothing between them: `#one#two` is two tags. `# ` with a space is a heading, never a tag, and
/// nothing in code is a tag. Tags are objects (`NoteTag`), so this only reads notes saved when tags were text
/// (`Note.makeTagsFromText`), and tag names typed elsewhere.
public enum TagParser {
    /// Whether `c` can be part of a tag's name.
    public static func isNameCharacter(_ c: unichar) -> Bool {
        if c == 0x5F || c == 0x2D { return true }  // _ -
        guard let scalar = UnicodeScalar(c) else { return false }
        return CharacterSet.alphanumerics.contains(scalar)
    }

    /// Whether a tag's `#` can come straight after `c`.
    static func canPrecede(_ c: unichar) -> Bool {
        if let scalar = UnicodeScalar(c), CharacterSet.whitespacesAndNewlines.contains(scalar) { return true }
        return "([{\"'“‘«".utf16.contains(c)
    }

    /// Whether a `#` at `location` could start a tag, judging by what's before it.
    public static func canStart(_ s: NSString, at location: Int, lineStart: Int) -> Bool {
        guard location < s.length, s.character(at: location) == 0x23 else { return false }
        return location == lineStart || canPrecede(s.character(at: location - 1))
    }

    /// The tag whose `#` is at `location`, or nil. A `#` that
    /// comes straight `afterTag` can start one whatever it follows.
    static func tag(_ s: NSString, at location: Int, lineStart: Int, end: Int, afterTag: Bool = false) -> NSRange? {
        guard afterTag ? (location < s.length && s.character(at: location) == 0x23) : canStart(s, at: location, lineStart: lineStart)
        else { return nil }
        var i = location + 1
        while i < end, isNameCharacter(s.character(at: i)) { i += 1 }
        let name = NSRange(location: location + 1, length: i - location - 1)
        guard name.length > 0, s.substring(with: name).contains(where: \.isLetter) else { return nil }
        return NSRange(location: location, length: i - location)
    }

    /// The tags in `range` (one paragraph's text, not in a code block), `#` included,
    /// skipping inline code spans. `isTag` says whether the character at an index is already
    /// a tag (in the editor, where a tag is one character), so a `#` right after it starts another.
    public static func spans(_ s: NSString, in range: NSRange, skipping code: [NSRange] = [],
                             isTag: ((Int) -> Bool)? = nil) -> [NSRange] {
        var spans: [NSRange] = []
        var lastEnd = -1
        var i = range.location
        let end = NSMaxRange(range)
        while i < end {
            if let span = code.first(where: { NSLocationInRange(i, $0) }) {
                i = NSMaxRange(span)
                continue
            }
            let afterTag = i == lastEnd || (i > range.location && isTag?(i - 1) == true)
            if let tag = tag(s, at: i, lineStart: range.location, end: end, afterTag: afterTag),
               !code.contains(where: { NSIntersectionRange($0, tag).length > 0 }) {
                spans.append(tag)
                i = NSMaxRange(tag)
                lastEnd = i
            } else {
                i += 1
            }
        }
        return spans
    }

    /// The tags in the paragraphs `range` touches, `#` included, skipping inline code and any
    /// paragraph `inCodeBlock` says is in a code block.
    public static func spans(_ source: LineSource, inParagraphsOf range: NSRange, isTag: ((Int) -> Bool)? = nil,
                      inCodeBlock: (NSRange) -> Bool) -> [NSRange] {
        let ns = source.lineText
        guard ns.length > 0 else { return [] }
        let start = min(range.location, ns.length)
        let all = ns.paragraphRange(for: NSRange(location: start, length: min(range.length, ns.length - start)))
        var found: [NSRange] = []
        for para in ns.paragraphs(in: all) {
            guard !inCodeBlock(para) else { continue }
            let prefix = LineParser.parse(source, paragraphRange: para)
            found += spans(ns, in: prefix.contentRange, skipping: CodeParser.inlineSpans(ns, in: prefix.contentRange), isTag: isTag)
        }
        return found
    }

    /// Every tag in `source`, `#` included, outside code.
    public static func allSpans(_ source: LineSource) -> [NSRange] {
        let blocks = CodeParser.fencedBlocks(source)
        return spans(source, inParagraphsOf: NSRange(location: 0, length: source.lineText.length)) { para in
            blocks.contains { NSLocationInRange(para.location, $0) }
        }
    }

    /// Every tag in a note's text, without its `#`, in order, each spelling once. Code blocks
    /// and inline code are skipped.
    public static func tags(in source: LineSource) -> [String] {
        let ns = source.lineText
        var seen = Set<String>()
        var tags: [String] = []
        for span in allSpans(source) {
            let name = ns.substring(with: NSRange(location: span.location + 1, length: span.length - 1))
            if seen.insert(name).inserted { tags.append(name) }
        }
        return tags
    }

    /// The name tags are compared by: tags ignore case.
    public static func key(_ name: String) -> String { name.lowercased() }
}

/// A tag and how many notes use it, for the list offered while one is typed and All Notes'
/// tag menu.
public struct TagCount: Equatable {
    public var name: String
    public var count: Int

    /// Counts the notes that use each tag, ignoring case; each is shown as it's spelled in the
    /// first of `tagLists` that uses it. Most used first, then alphabetically.
    public static func counting(_ tagLists: [[String]]) -> [TagCount] {
        var counts: [String: TagCount] = [:]
        var order: [String] = []
        for tags in tagLists {
            for key in Set(tags.map(TagParser.key)) {
                if counts[key] != nil {
                    counts[key]!.count += 1
                } else {
                    counts[key] = TagCount(name: tags.first { TagParser.key($0) == key }!, count: 1)
                    order.append(key)
                }
            }
        }
        return order.compactMap { counts[$0] }.sorted {
            $0.count != $1.count ? $0.count > $1.count
                : $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending
        }
    }
}

/// A tag: a U+FFFC in a note's text, with its name (format/NoteFormat.md, "Objects in the text"). Only choosing one
/// while typing makes a tag: `#word` text is text.
public struct NoteTag: Codable, Equatable {
    public var location: Int
    /// Without its `#`.
    public var name: String
    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()

    public init(location: Int, name: String) {
        self.location = location
        self.name = name
    }

    enum CodingKeys: String, CodingKey, CaseIterable { case location, name }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        location = try c.decode(Int.self, forKey: .location)
        name = try c.decode(String.self, forKey: .name)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(location, forKey: .location)
        try c.encode(name, forKey: .name)
        try extras.encode(to: encoder)
    }
}

extension Note {
    /// The note's tags, those in checklist widgets too, without their `#`, in order, each spelling once.
    public var tags: [String] {
        var seen = Set<String>()
        let lists = widgets.filter { $0.kind == .checklist }.map { ($0.location, $0.listTags) }
        return (tagObjects.map { ($0.location, [$0.name]) } + lists).sorted { $0.0 < $1.0 }.flatMap(\.1).filter { seen.insert($0).inserted }
    }

    /// Turns `#tag` text (outside code) into tags, moving every offset after each to match. A note saved before tags
    /// were objects (no `tags` key) is read this way, once.
    mutating func makeTagsFromText() {
        let spans = TagParser.allSpans(lines)
        guard !spans.isEmpty else { return }
        let ns = text as NSString
        // A tag's `#` becomes its U+FFFC; its name goes from the text.
        let cuts = spans.map { NSRange(location: $0.location + 1, length: $0.length - 1) }
        func new(_ o: Int) -> Int { o - cuts.reduce(0) { $0 + max(0, min(o, NSMaxRange($1)) - $1.location) } }
        func moved<T>(_ list: [T], _ at: WritableKeyPath<T, Int>) -> [T] { list.map { var o = $0; o[keyPath: at] = new(o[keyPath: at]); return o } }
        func ranges(_ list: [Span]) -> [Span] {
            list.compactMap { s in let a = new(s.location), b = new(s.location + s.length); return b > a ? Span(a, b - a) : nil }
        }
        let out = NSMutableString(string: ns)
        for span in spans.reversed() { out.replaceCharacters(in: span, with: "\u{FFFC}") }
        tagObjects = (tagObjects + spans.map { NoteTag(location: $0.location, name: ns.substring(with: NSRange(location: $0.location + 1, length: $0.length - 1))) })
            .map { var t = $0; t.location = new(t.location); return t }.sorted { $0.location < $1.location }
        text = out as String
        bold = ranges(bold)
        italic = ranges(italic)
        strikethrough = ranges(strikethrough)
        highlights = highlights.compactMap { h in
            let a = new(h.location), b = new(h.location + h.length); return b > a ? Highlight(a, b - a, h.color) : nil
        }
        links = moved(links, \.location)
        images = moved(images, \.location)
        widgets = moved(widgets, \.location)
        tables = moved(tables, \.location)
        stamps = moved(stamps, \.location)
        checklist = moved(checklist, \.location)
        anchors = moved(anchors, \.location)
        collapsed = collapsed.map(new)
    }

    /// Whether the note has a tag starting with `query` (no `#`), ignoring case.
    public func hasTag(startingWith query: String) -> Bool {
        let query = TagParser.key(query)
        return tags.contains { TagParser.key($0).hasPrefix(query) }
    }
}

extension NoteStore {
    /// The tags of every note in the store (open or archived) other than `excluded`, one list
    /// per note, most recently changed first.
    public func tagLists(excluding excluded: UUID? = nil, archivedOnly: Bool = false) -> [[String]] {
        notes.values
            .filter { $0.id != excluded && !$0.isTrashed && (!archivedOnly || $0.isArchived) }
            .sorted { $0.modifiedAt > $1.modifiedAt }
            .map(\.tags)
            .filter { !$0.isEmpty }
    }
}
