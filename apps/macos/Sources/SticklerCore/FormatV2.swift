import Foundation
import SticklerRust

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
}

extension Note {
    /// `note`, in formatVersion 1's form (markers and heading marks in its text), made formatVersion 2's by the Rust core
    /// (`readNoteFile`), as a formatVersion 1 file is. Only what the conversion changes is taken from it (the text, its
    /// spans and objects, and the lines' data); dates and the rest stay as they were, since a file keeps dates only to
    /// the second.
    public init(version1 note: Note) {
        self = note
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.userInfo[Note.formatVersionKey] = 1
        guard let data = try? encoder.encode(note), let json = readNoteFile(file: String(decoding: data, as: UTF8.self)),
              let v2 = try? NoteStore.decoder.decode(Note.self, from: Data(json.utf8)) else { return }
        text = v2.text
        bold = v2.bold
        italic = v2.italic
        strikethrough = v2.strikethrough
        highlights = v2.highlights
        links = v2.links
        images = v2.images
        widgets = v2.widgets
        tables = v2.tables
        stamps = v2.stamps
        tagObjects = v2.tagObjects
        styles = v2.styles
        collapsed = v2.collapsed
        anchors = v2.anchors
        checklist = v2.checklist
    }
}
