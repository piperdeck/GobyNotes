import Foundation

// formatVersion 2 (format/NoteFormat.md): a note's text holds only what's shown, with each line's style in `styles`, and
// everything about a whole line (styles, folds, anchors, smart-checklist items) counted in lines rather than characters.
//
// In memory a note is formatVersion 2, but keeps folds, anchors and smart-checklist items at character offsets, as the
// editor does; they're counted in lines here when it's written, and back when it's read. formatVersion 1 (markers and
// heading marks in the text) is converted here too, for old files and sync mapping 1.

/// One line's entry in `styles`.
public struct LineStyle: Codable, Equatable {
    public var line: Int
    /// heading, bullet, checklist, quote or numbered; any other is kept and the line shown as body text.
    public var style: String
    public var level: Int?
    public var checked: Bool?
    /// A smart checklist item's id, matched by its copy's.
    public var id: String?
    /// A numbered item's options (`start`, `format`), flattened into the entry.
    public var numlist: NumlistOptions?
    public var extras = UnknownKeys()

    enum CodingKeys: String, CodingKey, CaseIterable { case line, style, level, checked, id, start, format }

    public init(line: Int, style: String) {
        self.line = line
        self.style = style
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        line = try c.decode(Int.self, forKey: .line)
        style = try c.decode(String.self, forKey: .style)
        guard Self.known.contains(style) else {
            // A style this version doesn't know keeps everything as it was.
            extras = try UnknownKeys(from: decoder, known: [CodingKeys.line.stringValue, CodingKeys.style.stringValue])
            return
        }
        level = try c.decodeIfPresent(Int.self, forKey: .level)
        checked = try c.decodeIfPresent(Bool.self, forKey: .checked)
        id = try c.decodeIfPresent(String.self, forKey: .id)
        if let start = try? c.decodeIfPresent(NumlistOptions.Start.self, forKey: .start) {
            numlist = NumlistOptions(start: start, format: try? c.decodeIfPresent(NumlistFormat.self, forKey: .format))
        }
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(line, forKey: .line)
        try c.encode(style, forKey: .style)
        try c.encodeIfPresent(level, forKey: .level)
        try c.encodeIfPresent(checked, forKey: .checked)
        try c.encodeIfPresent(id, forKey: .id)
        try c.encodeIfPresent(numlist?.start, forKey: .start)
        try c.encodeIfPresent(numlist?.format, forKey: .format)
        try numlist?.extras.encode(to: encoder)
        try extras.encode(to: encoder)
    }

    static let known: Set<String> = ["heading", "bullet", "checklist", "quote", "numbered"]
}

/// An anchor in formatVersion 2: a line, not a character.
struct LineAnchor: Codable {
    var line: Int
    var id: String
    var extras = UnknownKeys()

    enum CodingKeys: String, CodingKey, CaseIterable { case line, id }

    init(line: Int, id: String, extras: UnknownKeys) {
        self.line = line
        self.id = id
        self.extras = extras
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        line = try c.decode(Int.self, forKey: .line)
        id = try c.decode(String.self, forKey: .id)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(line, forKey: .line)
        try c.encode(id, forKey: .id)
        try extras.encode(to: encoder)
    }
}

/// The parts of a note that differ between formatVersion 1 (in memory) and 2 (on disk).
struct FormatV2 {
    var text: String
    var bold: [Span], italic: [Span], strikethrough: [Span]
    var highlights: [Highlight]
    var links: [NoteLink], images: [NoteImage], widgets: [NoteWidget], tables: [NoteTable], stamps: [NoteStamp]
    var styles: [LineStyle]
    var collapsed: [Int]
    var anchors: [LineAnchor]
    /// Done headers and copies; items are in `styles`.
    var checklist: [ChecklistMark]
    var tags: [NoteTag]

    /// Where each line starts, in UTF-16.
    static func lineStarts(_ ns: NSString) -> [Int] {
        var starts = [0]
        for i in 0..<ns.length where ns.character(at: i) == 0x0A { starts.append(i + 1) }
        return starts
    }

    /// The line holding `location`.
    static func line(of location: Int, in starts: [Int]) -> Int {
        var lo = 0, hi = starts.count - 1
        while lo < hi {
            let mid = (lo + hi + 1) / 2
            if starts[mid] <= location { lo = mid } else { hi = mid - 1 }
        }
        return lo
    }
}

// In an extension, so the struct keeps its memberwise initializer.
extension FormatV2 {
    /// A note in formatVersion 1's form, as it is, for writing formatVersion 1.
    init(rawVersion1 note: Note) {
        self.init(text: note.text, bold: note.bold, italic: note.italic, strikethrough: note.strikethrough,
                  highlights: note.highlights, links: note.links, images: note.images, widgets: note.widgets,
                  tables: note.tables, stamps: note.stamps, styles: [], collapsed: [], anchors: [], checklist: [], tags: note.tagObjects)
    }

    // MARK: In memory ↔ in a file

    /// `note` as a file holds it.
    init(_ note: Note) {
        let starts = Self.lineStarts(note.text as NSString)
        var styleAt = Dictionary(note.styles.map { ($0.line, $0) }, uniquingKeysWith: { a, _ in a })
        // Smart-checklist items go into their entries.
        for mark in note.checklist where mark.kind == .item {
            let k = Self.line(of: mark.location, in: starts)
            // shortcut: an item mark on a line that's no longer a checklist item is dropped, as the tidy would drop it.
            guard styleAt[k]?.style == "checklist" else { continue }
            styleAt[k]!.id = mark.id
            styleAt[k]!.extras.values.merge(mark.extras.values) { a, _ in a }
        }
        self.init(text: note.text, bold: note.bold, italic: note.italic, strikethrough: note.strikethrough,
                  highlights: note.highlights, links: note.links, images: note.images, widgets: note.widgets,
                  tables: note.tables, stamps: note.stamps, styles: styleAt.values.sorted { $0.line < $1.line },
                  collapsed: Array(Set(note.collapsed.map { Self.line(of: $0, in: starts) })).sorted(),
                  anchors: note.anchors.map { LineAnchor(line: Self.line(of: $0.location, in: starts), id: $0.id, extras: $0.extras) }
                    .sorted { $0.line < $1.line },
                  checklist: note.checklist.filter { $0.kind != .item }, tags: note.tagObjects)
    }

    /// Fills `note` (decoded with formatVersion 2's keys) as it's kept in memory.
    func apply(to note: inout Note) {
        let starts = Self.lineStarts(text as NSString)
        func lineStart(_ k: Int) -> Int { starts[min(max(k, 0), starts.count - 1)] }
        var items: [ChecklistMark] = []
        note.text = text
        note.bold = bold
        note.italic = italic
        note.strikethrough = strikethrough
        note.highlights = highlights
        note.links = links
        note.images = images
        note.widgets = widgets
        note.tables = tables
        note.stamps = stamps
        note.tagObjects = tags
        note.styles = styles.filter { $0.line >= 0 && $0.line < starts.count }.sorted { $0.line < $1.line }.map { style in
            guard style.style == "checklist", let id = style.id else { return style }
            // An item's id, and the keys this version doesn't know, go with its mark.
            var mark = ChecklistMark(location: lineStart(style.line), kind: .item, id: id)
            mark.extras = style.extras
            items.append(mark)
            var kept = style
            kept.id = nil
            kept.extras = UnknownKeys()
            return kept
        }
        note.checklist = (checklist + items).sorted { $0.location < $1.location }
        note.collapsed = collapsed.map(lineStart)
        note.anchors = anchors.map { var a = NoteAnchor(location: lineStart($0.line), id: $0.id); a.extras = $0.extras; return a }
    }

    // MARK: formatVersion 1 → 2

    /// `note`, in formatVersion 1's form, as a formatVersion 2 file holds it.
    init(convertingVersion1 note: Note) {
        let ns = note.text as NSString
        let starts = Self.lineStarts(ns)
        let code = CodeParser.fencedBlocks(MarkedText(ns))
        var deletions: [NSRange] = []
        var styleAt: [Int: LineStyle] = [:]
        var numlists = Dictionary(note.widgets.filter { $0.kind == .numlist }.map { ($0.location, $0) }, uniquingKeysWith: { a, _ in a })
        for (k, start) in starts.enumerated() {
            let end = k + 1 < starts.count ? starts[k + 1] : ns.length
            let prefix = LineParser.parse(MarkedText(ns), paragraphRange: NSRange(location: start, length: end - start))
            guard !code.contains(where: { NSLocationInRange(start, $0) }) else { continue }
            var style: LineStyle
            switch prefix.marker {
            case .bullet: style = LineStyle(line: k, style: "bullet")
            case .unchecked, .checked:
                style = LineStyle(line: k, style: "checklist")
                style.checked = prefix.marker == .checked
            case .quote: style = LineStyle(line: k, style: "quote")
            case .numbered:
                style = LineStyle(line: k, style: "numbered")
                // The widget's options and any keys it has that this version doesn't know, all in the entry.
                let widget = numlists.removeValue(forKey: prefix.markerLocation)
                style.numlist = widget?.numlist
                style.extras = widget?.extras ?? UnknownKeys()
            case nil:
                let level = HeadingParser.level(ns, prefix)
                guard level > 0 else { continue }
                style = LineStyle(line: k, style: "heading")
                style.level = level
                deletions.append(NSRange(location: prefix.contentStart, length: level + 1))
                styleAt[k] = style
                continue
            }
            deletions.append(prefix.markerRange!)
            styleAt[k] = style
        }
        // Smart-checklist items and anything else this app keeps for a line go into its entry.
        for mark in note.checklist where mark.kind == .item {
            let k = Self.line(of: mark.location, in: starts)
            // shortcut: an item mark on a line that's no longer a checklist item is dropped, as the tidy would drop it.
            guard styleAt[k]?.style == "checklist" else { continue }
            styleAt[k]!.id = mark.id
            styleAt[k]!.extras.values.merge(mark.extras.values) { a, _ in a }
        }

        func new(_ o: Int) -> Int { o - deletions.reduce(0) { $0 + max(0, min(o, NSMaxRange($1)) - $1.location) } }
        func spans(_ list: [Span]) -> [Span] {
            list.compactMap { s in let a = new(s.location), b = new(s.location + s.length); return b > a ? Span(a, b - a) : nil }
        }
        let kept = NSMutableString(string: ns)
        for d in deletions.sorted(by: { $0.location > $1.location }) { kept.deleteCharacters(in: d) }
        text = kept as String
        bold = spans(note.bold)
        italic = spans(note.italic)
        strikethrough = spans(note.strikethrough)
        highlights = note.highlights.compactMap { h in
            let a = new(h.location), b = new(h.location + h.length); return b > a ? Highlight(a, b - a, h.color) : nil
        }
        links = note.links.map { var o = $0; o.location = new(o.location); return o }
        images = note.images.map { var o = $0; o.location = new(o.location); return o }
        widgets = note.widgets.filter { $0.kind != .numlist }.map { var o = $0; o.location = new(o.location); return o }
        tables = note.tables.map { var o = $0; o.location = new(o.location); return o }
        stamps = note.stamps.map { var o = $0; o.location = new(o.location); return o }
        tags = note.tagObjects.map { var o = $0; o.location = new(o.location); return o }
        checklist = note.checklist.filter { $0.kind != .item }.map { var o = $0; o.location = new(o.location); return o }
        styles = styleAt.values.sorted { $0.line < $1.line }
        collapsed = Array(Set(note.collapsed.map { Self.line(of: $0, in: starts) })).sorted()
        anchors = note.anchors.map { LineAnchor(line: Self.line(of: $0.location, in: starts), id: $0.id, extras: $0.extras) }
            .sorted { $0.line < $1.line }
    }

    // MARK: formatVersion 2 → 1

    /// Fills `note` in formatVersion 1's form, which has no place for styles it doesn't know or their unknown keys.
    func applyVersion1(to note: inout Note) {
        let ns = text as NSString
        let starts = Self.lineStarts(ns)
        var insertions: [(at: Int, text: String)] = []
        var numlists: [(at: Int, options: NumlistOptions?)] = []
        var styles = styles
        var items: [(line: Int, mark: ChecklistMark)] = []
        for i in styles.indices where styles[i].style == "numbered" && styles[i].numlist != nil {
            // A numbered item's unknown keys go back to its options (with no options, to its line's data).
            styles[i].numlist!.extras.values.merge(styles[i].extras.values) { a, _ in a }
            styles[i].extras = UnknownKeys()
        }
        for style in styles where style.line >= 0 && style.line < starts.count {
            let start = starts[style.line]
            var tabs = start
            while tabs < ns.length, ns.character(at: tabs) == 0x09 { tabs += 1 }
            let marker: String?
            switch style.style {
            case "heading": marker = String(repeating: "#", count: min(max(style.level ?? 1, 1), HeadingParser.maxLevel)) + " "
            case "bullet": marker = Marker.bullet.text
            case "checklist": marker = (style.checked == true ? Marker.checked : Marker.unchecked).text
            case "quote": marker = Marker.quote.text
            case "numbered": marker = Marker.numbered.text
            default: marker = nil
            }
            if let marker {
                insertions.append((tabs, marker))
                if style.style == "numbered" { numlists.append((tabs, style.numlist)) }
                if let id = style.id, style.style == "checklist" {
                    var mark = ChecklistMark(location: 0, kind: .item, id: id)
                    mark.extras = style.extras
                    items.append((style.line, mark))
                }
            }
        }
        insertions.sort { $0.at < $1.at }
        // A place where a marker goes in maps after it for a start, before it for an end (an end there is the line
        // before's last character).
        func start(_ o: Int) -> Int { o + insertions.reduce(0) { $0 + ($1.at <= o ? ($1.text as NSString).length : 0) } }
        func end(_ o: Int) -> Int { o + insertions.reduce(0) { $0 + ($1.at < o ? ($1.text as NSString).length : 0) } }
        func lineStart(_ k: Int) -> Int { end(starts[min(max(k, 0), starts.count - 1)]) }
        func spans(_ list: [Span]) -> [Span] { list.map { Span(start($0.location), end($0.location + $0.length) - start($0.location)) } }

        let full = NSMutableString(string: ns)
        for ins in insertions.reversed() { full.insert(ins.text, at: ins.at) }
        note.text = full as String
        note.bold = spans(bold)
        note.italic = spans(italic)
        note.strikethrough = spans(strikethrough)
        note.highlights = highlights.map { Highlight(start($0.location), end($0.location + $0.length) - start($0.location), $0.color) }
        note.links = links.map { var o = $0; o.location = start(o.location); return o }
        note.images = images.map { var o = $0; o.location = start(o.location); return o }
        note.tables = tables.map { var o = $0; o.location = start(o.location); return o }
        note.stamps = stamps.map { var o = $0; o.location = start(o.location); return o }
        note.tagObjects = tags.map { var o = $0; o.location = start(o.location); return o }
        note.widgets = (widgets.map { var o = $0; o.location = start(o.location); return o }
            + numlists.map { NoteWidget(location: end($0.at), kind: .numlist, numlist: $0.options) })
            .sorted { $0.location < $1.location }
        note.checklist = (checklist.map { var o = $0; o.location = start(o.location); return o }
            + items.map { var m = $0.mark; m.location = lineStart($0.line); return m })
            .sorted { $0.location < $1.location }
        note.collapsed = collapsed.map(lineStart)
        note.anchors = anchors.map { var a = NoteAnchor(location: lineStart($0.line), id: $0.id); a.extras = $0.extras; return a }
        note.styles = []
    }
}

extension Note {
    /// `note`, in formatVersion 1's form (markers and heading marks in its text), made formatVersion 2's.
    public init(version1 note: Note) {
        self = note
        FormatV2(convertingVersion1: note).apply(to: &self)
    }

    /// This note in formatVersion 1's form, as sync mapping 1 carries it.
    public var version1: Note {
        var note = self
        FormatV2(self).applyVersion1(to: &note)
        return note
    }
}
