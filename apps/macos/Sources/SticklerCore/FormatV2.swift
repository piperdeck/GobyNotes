import Foundation

// formatVersion 2 (format/NoteFormat.md): a note's text holds only what's shown, with each line's style in `styles`, and
// everything about a whole line (styles, folds, anchors, smart-checklist items) counted in lines rather than characters.
//
// shortcut: in memory a note is still formatVersion 1 (markers and heading marks in its text, line data at character
// offsets), converted here when it's read and written, so the editor and sync work unchanged. Upgrade when the editor
// keeps styles beside its text (specs/initiatives/markdown-characters.md, step 3).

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

/// What a line's `styles` entry holds that a formatVersion 1 note can't: its unknown keys, or the whole entry of a
/// style this version doesn't know. Kept on its paragraph while the note is open, and written back into the entry.
public struct LineData: Equatable {
    /// Where the paragraph starts (UTF-16, formatVersion 1 text).
    public var location: Int
    public var values: [String: JSONValue]

    public init(location: Int, values: [String: JSONValue]) {
        self.location = location
        self.values = values
    }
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
    /// The note as it is in memory, for writing formatVersion 1 (no styles; line data stays at character offsets).
    init(version1 note: Note) {
        self.init(text: note.text, bold: note.bold, italic: note.italic, strikethrough: note.strikethrough,
                  highlights: note.highlights, links: note.links, images: note.images, widgets: note.widgets,
                  tables: note.tables, stamps: note.stamps, styles: [], collapsed: [], anchors: [], checklist: [])
    }

    // MARK: Writing: formatVersion 1 → 2

    init(_ note: Note) {
        let ns = note.text as NSString
        let starts = Self.lineStarts(ns)
        let code = CodeParser.fencedBlocks(ns)
        var deletions: [NSRange] = []
        var styleAt: [Int: LineStyle] = [:]
        var numlists = Dictionary(note.widgets.filter { $0.kind == .numlist }.map { ($0.location, $0) }, uniquingKeysWith: { a, _ in a })
        for (k, start) in starts.enumerated() {
            let end = k + 1 < starts.count ? starts[k + 1] : ns.length
            let prefix = LineParser.parse(ns, paragraphRange: NSRange(location: start, length: end - start))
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
        for data in note.lineData {
            let k = Self.line(of: data.location, in: starts)
            if var style = styleAt[k] {
                style.extras.values.merge(data.values.filter { $0.key != "style" && $0.key != "line" }) { a, _ in a }
                styleAt[k] = style
            } else if case .string(let name)? = data.values["style"] {
                var style = LineStyle(line: k, style: name)
                style.extras.values = data.values.filter { $0.key != "style" && $0.key != "line" }
                styleAt[k] = style
            }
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
        checklist = note.checklist.filter { $0.kind != .item }.map { var o = $0; o.location = new(o.location); return o }
        styles = styleAt.values.sorted { $0.line < $1.line }
        collapsed = Array(Set(note.collapsed.map { Self.line(of: $0, in: starts) })).sorted()
        anchors = note.anchors.map { LineAnchor(line: Self.line(of: $0.location, in: starts), id: $0.id, extras: $0.extras) }
            .sorted { $0.line < $1.line }
    }

    // MARK: Reading: formatVersion 2 → 1

    /// Fills `note` (decoded with formatVersion 2's keys) in formatVersion 1's form.
    func apply(to note: inout Note) {
        let ns = text as NSString
        let starts = Self.lineStarts(ns)
        var insertions: [(at: Int, text: String)] = []
        var numlists: [(at: Int, options: NumlistOptions?)] = []
        var styles = styles
        var items: [(line: Int, mark: ChecklistMark)] = []
        var data: [(line: Int, values: [String: JSONValue])] = []
        for i in styles.indices where styles[i].style == "numbered" && styles[i].numlist != nil {
            // A numbered item's unknown keys go back to its options (with no options, to its line's data).
            styles[i].numlist!.extras = styles[i].extras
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
                } else if !style.extras.values.isEmpty {
                    data.append((style.line, style.extras.values))
                }
            } else {
                data.append((style.line, style.extras.values.merging(["style": .string(style.style)]) { a, _ in a }))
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
        note.widgets = (widgets.map { var o = $0; o.location = start(o.location); return o }
            + numlists.map { NoteWidget(location: end($0.at), kind: .numlist, numlist: $0.options) })
            .sorted { $0.location < $1.location }
        note.checklist = (checklist.map { var o = $0; o.location = start(o.location); return o }
            + items.map { var m = $0.mark; m.location = lineStart($0.line); return m })
            .sorted { $0.location < $1.location }
        note.collapsed = collapsed.map(lineStart)
        note.anchors = anchors.map { var a = NoteAnchor(location: lineStart($0.line), id: $0.id); a.extras = $0.extras; return a }
        note.lineData = data.map { LineData(location: lineStart($0.line), values: $0.values) }
    }
}
