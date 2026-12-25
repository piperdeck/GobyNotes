import Foundation

/// A UTF-16 range inside a note's text, stored compactly as `[location, length]`.
public struct Span: Codable, Equatable {
    public var location: Int
    public var length: Int

    public init(_ location: Int, _ length: Int) {
        self.location = location
        self.length = length
    }

    public init(_ range: NSRange) {
        self.init(range.location, range.length)
    }

    public var range: NSRange { NSRange(location: location, length: length) }

    public init(from decoder: Decoder) throws {
        var c = try decoder.unkeyedContainer()
        location = try c.decode(Int.self)
        length = try c.decode(Int.self)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.unkeyedContainer()
        try c.encode(location)
        try c.encode(length)
    }
}

/// The color of a highlight, like a highlighter pen's.
public enum HighlightColor: String, Codable, CaseIterable {
    case yellow, green, blue, pink, purple

    public var displayName: String { rawValue.capitalized }
}

/// A highlighted range of a note's text, stored compactly as `[location, length, "color"]`.
public struct Highlight: Codable, Equatable {
    public var location: Int
    public var length: Int
    public var color: HighlightColor

    public init(_ location: Int, _ length: Int, _ color: HighlightColor = .yellow) {
        self.location = location
        self.length = length
        self.color = color
    }

    public var range: NSRange { NSRange(location: location, length: length) }

    public init(from decoder: Decoder) throws {
        var c = try decoder.unkeyedContainer()
        location = try c.decode(Int.self)
        length = try c.decode(Int.self)
        // A color this version doesn't know is shown as the default.
        color = c.isAtEnd ? .yellow : (try? c.decode(HighlightColor.self)) ?? .yellow
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.unkeyedContainer()
        try c.encode(location)
        try c.encode(length)
        try c.encode(color)
    }
}

/// The paper color of a note.
public enum NoteColor: String, Codable, CaseIterable {
    case yellow, coral, peach, mint, sage, fog, storm, dusk, blossom, clay, chalk

    public var displayName: String { rawValue.capitalized }
}

/// The typeface family a note is set in.
public enum NoteFont: String, Codable, CaseIterable {
    case sans, serif, mono

    public var displayName: String {
        switch self {
        case .sans: return "Sans-Serif"
        case .serif: return "Serif"
        case .mono: return "Monospaced"
        }
    }

    /// What the title bar's font button says.
    public var shortName: String {
        switch self {
        case .sans: return "Sans"
        case .serif: return "Serif"
        case .mono: return "Mono"
        }
    }
}

/// One sticky note, in formatVersion 2's form: its text holds only what's shown (leading tabs are indentation), each
/// line's style is in `styles`, and bold, italic, strikethrough and highlights are stored as ranges. Unlike in a file,
/// collapsed lines, anchors and smart-checklist items are kept at character offsets (`FormatV2`).
public struct Note: Codable, Identifiable, Equatable {
    public static let defaultFontSize: Double = 14

    public var id: UUID
    public var text: String
    public var bold: [Span]
    public var italic: [Span]
    public var strikethrough: [Span]
    /// Highlighted ranges, each with its color.
    public var highlights: [Highlight]
    /// Link chips, each at a U+FFFC character in `text`.
    public var links: [NoteLink]
    /// Images, each at a U+FFFC character in `text`.
    public var images: [NoteImage]
    /// Widgets (`:sum`, `:count`, `:math`, `:end`), each at a U+FFFC character in `text`.
    public var widgets: [NoteWidget]
    /// Tables, each at a U+FFFC character in `text`.
    public var tables: [NoteTable]
    /// Date stamps (`:now`, `:today`), each at a U+FFFC character in `text`.
    public var stamps: [NoteStamp]
    /// Start offsets of the paragraphs that are collapsed, hiding what's nested under them.
    public var collapsed: [Int]
    /// The paragraphs (headings) that links point to, each with its id.
    public var anchors: [NoteAnchor]
    /// Smart checklists' Done section headers, and the items with copies in them.
    public var checklist: [ChecklistMark]
    public var fontSize: Double
    /// The note's window frame in screen coordinates.
    public var frame: CGRect?
    /// Pinned notes float above other apps' windows.
    public var pinned: Bool
    /// A collapsed note shows only a slim strip along its top edge (`frame` keeps its full
    /// size), opening up while the pointer is over it.
    public var collapsedToBar: Bool
    public var color: NoteColor
    public var font: NoteFont
    /// A title set by hand. When empty, the note's first line is its title.
    public var customTitle: String
    public var createdAt: Date
    public var modifiedAt: Date
    /// Set when the note is archived: kept out of sight, but preserved indefinitely.
    public var archivedAt: Date?
    /// Set when the note is moved to the trash. Trashed notes are deleted for good once
    /// they've been there for `Note.trashDays` days.
    public var trashedAt: Date?
    /// Whether an active note has its own window on screen. Closing the window keeps the
    /// note active, listed in All Notes.
    public var isOpen: Bool
    /// Starred notes come first in All Notes. Only active notes can be starred.
    public var starred: Bool
    /// Smart checklists turned on or off for this note alone; nil goes by Settings.
    public var smartChecklists: Bool?
    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()
    /// Each styled line's style (format/NoteFormat.md, "Lines"), by its line, in order. A smart checklist item's id is
    /// in `checklist`, not here.
    public var styles: [LineStyle] = []
    /// Tags, each at a U+FFFC character in `text` (`tags` in a file).
    public var tagObjects: [NoteTag] = []

    public init(id: UUID = UUID(), text: String = "", bold: [Span] = [], italic: [Span] = [], strikethrough: [Span] = [], highlights: [Highlight] = [], links: [NoteLink] = [],
                images: [NoteImage] = [], widgets: [NoteWidget] = [], tables: [NoteTable] = [], stamps: [NoteStamp] = [], collapsed: [Int] = [], anchors: [NoteAnchor] = [], checklist: [ChecklistMark] = [], fontSize: Double = Note.defaultFontSize, frame: CGRect? = nil, pinned: Bool = false, collapsedToBar: Bool = false,
                color: NoteColor = .yellow, font: NoteFont = .sans, customTitle: String = "",
                createdAt: Date = Date(), modifiedAt: Date = Date(), archivedAt: Date? = nil, trashedAt: Date? = nil,
                isOpen: Bool? = nil, starred: Bool = false, smartChecklists: Bool? = nil) {
        self.id = id
        self.text = text
        self.bold = bold
        self.italic = italic
        self.strikethrough = strikethrough
        self.highlights = highlights
        self.links = links
        self.images = images
        self.widgets = widgets
        self.tables = tables
        self.stamps = stamps
        self.collapsed = collapsed
        self.anchors = anchors
        self.checklist = checklist
        self.fontSize = fontSize
        self.frame = frame
        self.pinned = pinned
        self.collapsedToBar = collapsedToBar
        self.color = color
        self.font = font
        self.customTitle = customTitle
        self.createdAt = createdAt
        self.modifiedAt = modifiedAt
        self.archivedAt = archivedAt
        self.trashedAt = trashedAt
        self.isOpen = isOpen ?? (archivedAt == nil && trashedAt == nil)
        self.starred = starred
        self.smartChecklists = smartChecklists
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(UUID.self, forKey: .id)
        text = try c.decodeIfPresent(String.self, forKey: .text) ?? ""
        bold = try c.decodeIfPresent([Span].self, forKey: .bold) ?? []
        italic = try c.decodeIfPresent([Span].self, forKey: .italic) ?? []
        strikethrough = (try? c.decodeIfPresent([Span].self, forKey: .strikethrough)) ?? []
        highlights = (try? c.decodeIfPresent([Highlight].self, forKey: .highlights)) ?? []
        links = (try? c.decodeIfPresent([NoteLink].self, forKey: .links)) ?? []
        images = (try? c.decodeIfPresent([NoteImage].self, forKey: .images)) ?? []
        widgets = (try? c.decodeIfPresent([NoteWidget].self, forKey: .widgets)) ?? []
        tables = (try? c.decodeIfPresent([NoteTable].self, forKey: .tables)) ?? []
        stamps = (try? c.decodeIfPresent([NoteStamp].self, forKey: .stamps)) ?? []
        collapsed = (try? c.decodeIfPresent([Int].self, forKey: .collapsed)) ?? []
        anchors = (try? c.decodeIfPresent([NoteAnchor].self, forKey: .anchors)) ?? []
        checklist = (try? c.decodeIfPresent([ChecklistMark].self, forKey: .checklist)) ?? []
        fontSize = try c.decodeIfPresent(Double.self, forKey: .fontSize) ?? Note.defaultFontSize
        frame = try c.decodeIfPresent(CGRect.self, forKey: .frame)
        // Pinning used to be called floating.
        pinned = try c.decodeIfPresent(Bool.self, forKey: .pinned)
            ?? c.decodeIfPresent(Bool.self, forKey: .floating) ?? false
        collapsedToBar = try c.decodeIfPresent(Bool.self, forKey: .collapsedToBar) ?? false
        color = (try? c.decodeIfPresent(NoteColor.self, forKey: .color)) ?? .yellow
        font = (try? c.decodeIfPresent(NoteFont.self, forKey: .font)) ?? .sans
        customTitle = try c.decodeIfPresent(String.self, forKey: .customTitle) ?? ""
        createdAt = try c.decodeIfPresent(Date.self, forKey: .createdAt) ?? Date()
        modifiedAt = try c.decodeIfPresent(Date.self, forKey: .modifiedAt) ?? createdAt
        archivedAt = try c.decodeIfPresent(Date.self, forKey: .archivedAt)
        trashedAt = try c.decodeIfPresent(Date.self, forKey: .trashedAt)
        // Notes saved before closing kept them active were all open while they were active.
        let closed = try c.decodeIfPresent(Bool.self, forKey: .closed) ?? false
        let starred = try c.decodeIfPresent(Bool.self, forKey: .starred) ?? false
        isOpen = archivedAt == nil && trashedAt == nil && !closed
        self.starred = archivedAt == nil && trashedAt == nil && starred
        smartChecklists = try? c.decodeIfPresent(Bool.self, forKey: .smartChecklists)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
        tagObjects = (try? c.decodeIfPresent([NoteTag].self, forKey: .tagObjects)) ?? []
        // Written before tags were objects, its `#tag` text is its tags.
        let tagsAsText = !c.contains(.tagObjects)
        // formatVersion 1 files (and sync mapping 1) have no version, and are converted; 2 has styles beside the text
        // and line data in lines.
        guard (try? c.decodeIfPresent(Int.self, forKey: .formatVersion)) ?? 1 >= 2 else {
            self = Note(version1: self)
            if tagsAsText { makeTagsFromText() }
            return
        }
        FormatV2(text: text, bold: bold, italic: italic, strikethrough: strikethrough, highlights: highlights,
                 links: links, images: images, widgets: widgets, tables: tables, stamps: stamps,
                 styles: (try? c.decodeIfPresent([LineStyle].self, forKey: .styles)) ?? [],
                 collapsed: collapsed,
                 anchors: (try? c.decodeIfPresent([LineAnchor].self, forKey: .anchors)) ?? [],
                 checklist: checklist, tags: tagObjects).apply(to: &self)
        if tagsAsText { makeTagsFromText() }
    }

    /// The format version this app writes.
    public static let formatVersion = 2
    /// Set to 1 in an encoder's `userInfo` to write a note that's in formatVersion 1's form as it is, as a formatVersion 1
    /// file, for the Rust core to convert (`Note(version1:)`).
    public static let formatVersionKey = CodingUserInfoKey(rawValue: "app.gobynotes.formatVersion")!

    enum CodingKeys: String, CodingKey, CaseIterable {
        case id, text, bold, italic, strikethrough, highlights, links, images, widgets, tables, stamps, collapsed, anchors, checklist, fontSize, frame, pinned, floating, collapsedToBar, color, font, customTitle
        case createdAt, modifiedAt, archivedAt, trashedAt, closed, starred, smartChecklists, formatVersion, styles
        case tagObjects = "tags"
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        let version1 = encoder.userInfo[Note.formatVersionKey] as? Int == 1
        let v2 = version1 ? FormatV2(rawVersion1: self) : FormatV2(self)
        if !version1 { try c.encode(Note.formatVersion, forKey: .formatVersion) }
        try c.encode(id, forKey: .id)
        try c.encode(v2.text, forKey: .text)
        try c.encode(v2.bold, forKey: .bold)
        try c.encode(v2.italic, forKey: .italic)
        if !v2.strikethrough.isEmpty { try c.encode(v2.strikethrough, forKey: .strikethrough) }
        if !v2.highlights.isEmpty { try c.encode(v2.highlights, forKey: .highlights) }
        if !v2.links.isEmpty { try c.encode(v2.links, forKey: .links) }
        if !v2.images.isEmpty { try c.encode(v2.images, forKey: .images) }
        if !v2.widgets.isEmpty { try c.encode(v2.widgets, forKey: .widgets) }
        if !v2.tables.isEmpty { try c.encode(v2.tables, forKey: .tables) }
        if !v2.stamps.isEmpty { try c.encode(v2.stamps, forKey: .stamps) }
        if !v2.styles.isEmpty { try c.encode(v2.styles, forKey: .styles) }
        // Always, even empty: a note without it was saved when tags were text.
        try c.encode(v2.tags, forKey: .tagObjects)
        if version1 {
            if !collapsed.isEmpty { try c.encode(collapsed, forKey: .collapsed) }
            if !anchors.isEmpty { try c.encode(anchors, forKey: .anchors) }
            if !checklist.isEmpty { try c.encode(checklist, forKey: .checklist) }
        } else {
            if !v2.collapsed.isEmpty { try c.encode(v2.collapsed, forKey: .collapsed) }
            if !v2.anchors.isEmpty { try c.encode(v2.anchors, forKey: .anchors) }
            if !v2.checklist.isEmpty { try c.encode(v2.checklist, forKey: .checklist) }
        }
        try c.encode(fontSize, forKey: .fontSize)
        try c.encodeIfPresent(frame, forKey: .frame)
        try c.encode(pinned, forKey: .pinned)
        if collapsedToBar { try c.encode(collapsedToBar, forKey: .collapsedToBar) }
        try c.encode(color, forKey: .color)
        try c.encode(font, forKey: .font)
        if !customTitle.isEmpty { try c.encode(customTitle, forKey: .customTitle) }
        try c.encode(createdAt, forKey: .createdAt)
        try c.encode(modifiedAt, forKey: .modifiedAt)
        try c.encodeIfPresent(archivedAt, forKey: .archivedAt)
        try c.encodeIfPresent(trashedAt, forKey: .trashedAt)
        if state == .active { try c.encode(true, forKey: .closed) }
        if starred { try c.encode(true, forKey: .starred) }
        try c.encodeIfPresent(smartChecklists, forKey: .smartChecklists)
        try extras.encode(to: encoder)
    }

    /// How long a note stays in the trash before it's deleted for good.
    public static let trashDays = 30

    /// Where a note is: in a window of its own, active (listed in All Notes), archived or in the trash.
    public enum State: Equatable {
        case windowed, active, archived, trashed
    }

    public var state: State {
        if trashedAt != nil { return .trashed }
        if archivedAt != nil { return .archived }
        return isOpen ? .windowed : .active
    }

    public var isArchived: Bool { trashedAt == nil && archivedAt != nil }
    public var isTrashed: Bool { trashedAt != nil }
    /// Active notes, with a window or without one.
    public var isActive: Bool { trashedAt == nil && archivedAt == nil }

    /// When a trashed note will be deleted for good.
    public var purgeDate: Date? {
        trashedAt.map { Calendar.current.date(byAdding: .day, value: Note.trashDays, to: $0) ?? $0 }
    }

    /// The note moved to `state`. Only active notes stay starred.
    public func moved(to state: State, at date: Date = Date()) -> Note {
        var note = self
        note.isOpen = state == .windowed
        note.archivedAt = state == .archived ? (isArchived ? archivedAt : date) : nil
        note.trashedAt = state == .trashed ? (isTrashed ? trashedAt : date) : nil
        if state == .archived || state == .trashed { note.starred = false }
        return note
    }

    /// Every date stamp in the note: in its text, and in its tables' cells.
    public var allStamps: [NoteStamp] { stamps + tables.flatMap(\.content.allStamps) }

    /// The latest date stamp in the note, if it has one.
    public var latestStamp: Date? { allStamps.map(\.date).max() }

    /// The files of every image the note uses, in its text, its tables' cells or its checklist widgets.
    public var imageFiles: [String] {
        images.map(\.file) + tables.flatMap { $0.content.allImages.map(\.file) } + widgets.flatMap(\.listImages)
    }
}
