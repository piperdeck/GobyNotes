import Foundation

/// Inline formatting within one cell's text: for each kind of formatting, by its saved name
/// ("bold", "italic"), the ranges of the text (in UTF-16) it covers. Saved as a JSON object,
/// `{"bold": [[0, 3]]}`. Kinds this version doesn't know are kept as they are.
public struct CellFormatting: Codable, Equatable {
    public private(set) var spans: [String: [Span]]

    public init(_ spans: [String: [Span]] = [:]) {
        self.spans = spans.filter { !$0.value.isEmpty }
    }

    public var isEmpty: Bool { spans.isEmpty }

    public subscript(name: String) -> [Span] {
        get { spans[name] ?? [] }
        set { spans[name] = newValue.isEmpty ? nil : newValue }
    }

    public init(from decoder: Decoder) throws {
        self.init(try decoder.singleValueContainer().decode([String: [Span]].self))
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        try c.encode(spans)
    }

    /// One kind of formatting: the name it's saved under, and the attribute that carries it in
    /// attributed text. `value` nil means the attribute is a flag (`true`); a kind that comes in
    /// several varieties (a highlight color, say) registers one kind per value, each with its own
    /// name ("highlight-yellow") and the attribute's value for it ("yellow").
    public struct Kind {
        public let name: String
        public let key: NSAttributedString.Key
        public let value: String?

        public init(name: String, key: NSAttributedString.Key, value: String? = nil) {
            self.name = name
            self.key = key
            self.value = value
        }

        var attributeValue: Any { value ?? true }

        public func matches(_ attribute: Any?) -> Bool {
            guard let attribute else { return false }
            if let value { return (attribute as? String) == value }
            return true
        }
    }

    /// Every kind of formatting a cell can hold. Add a kind here to have cells keep it: the cell
    /// editor, copy and paste, saving and undo all carry every kind listed.
    public static let kinds: [Kind] = [
        Kind(name: "bold", key: .stBold),
        Kind(name: "italic", key: .stItalic),
        Kind(name: "strikethrough", key: .stStrikethrough),
    ] + HighlightColor.allCases.map { Kind(name: "highlight-\($0.rawValue)", key: .stHighlight, value: $0.rawValue) }

    /// The attributes that carry formatting, each once.
    public static var keys: [NSAttributedString.Key] {
        var seen = Set<NSAttributedString.Key>()
        return kinds.map(\.key).filter { seen.insert($0).inserted }
    }

    /// The formatting of attributed text, read from its attributes.
    public init(of s: NSAttributedString) {
        var spans: [String: [Span]] = [:]
        let all = NSRange(location: 0, length: s.length)
        for kind in Self.kinds {
            var found: [Span] = []
            s.enumerateAttribute(kind.key, in: all, options: []) { value, range, _ in
                guard kind.matches(value) else { return }
                if let last = found.last, last.location + last.length == range.location {
                    found[found.count - 1].length += range.length
                } else {
                    found.append(Span(range))
                }
            }
            if !found.isEmpty { spans[kind.name] = found }
        }
        self.init(spans)
    }

    /// Puts the formatting on `s` as attributes. Kinds this version doesn't know are left off.
    public func apply(to s: NSMutableAttributedString) {
        for kind in Self.kinds {
            for span in self[kind.name] {
                let start = max(0, min(span.location, s.length))
                let end = max(start, min(span.location + span.length, s.length))
                if end > start { s.addAttribute(kind.key, value: kind.attributeValue, range: NSRange(location: start, length: end - start)) }
            }
        }
    }

    /// The formatting with every range cut down to fit text `length` long.
    func clamped(toLength length: Int) -> CellFormatting {
        guard !isEmpty else { return self }
        var out: [String: [Span]] = [:]
        for (name, list) in spans {
            out[name] = list.compactMap { span in
                let start = max(0, min(span.location, length))
                let end = max(start, min(span.location + span.length, length))
                return end > start ? Span(start, end - start) : nil
            }
        }
        return CellFormatting(out)
    }
}

/// A cell's text style, as saved: a LineStyle without its line, and nothing at all for body text.
public struct CellStyle: Codable, Equatable {
    public var values: [String: JSONValue]

    public init(_ values: [String: JSONValue] = [:]) { self.values = values }
    public init(from decoder: Decoder) throws { values = try decoder.singleValueContainer().decode([String: JSONValue].self) }
    public func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        try c.encode(values)
    }

    public static func checklist(checked: Bool) -> CellStyle { CellStyle(["style": .string("checklist"), "checked": .bool(checked)]) }

    /// What it's shown as: a checkbox, a quote, a heading, or (with any style a cell can't have) body text.
    public var stored: StoredLineStyle {
        switch values["style"] {
        case .string("checklist"): return StoredLineStyle(marker: values["checked"] == .bool(true) ? .checked : .unchecked)
        case .string("quote"): return StoredLineStyle(marker: .quote)
        case .string("heading"):
            guard case .int(let level)? = values["level"] else { return StoredLineStyle(heading: 1) }
            return StoredLineStyle(heading: min(max(level, 1), HeadingParser.maxLevel))
        default: return StoredLineStyle()
        }
    }
}

/// What a table holds: its cells, row by row, and how it's set out.
public struct TableContent: Codable, Equatable {
    /// The most rows, and the most columns, that can be frozen.
    public static let maxFrozen = 3

    /// The cells' text, row by row. Always rectangular, with at least one cell.
    public var cells: [[String]]
    /// The image each cell holds instead of text, if any, row by row; the same shape as `cells`.
    public var images: [[TableImage?]]
    /// Each cell's bold, italic and so on, in the same shape as `cells`. Set a cell's text with
    /// `setText` to keep the two in step.
    public var formatting: [[CellFormatting]]
    /// Each cell's text style, in the same shape as `cells`.
    public var styles: [[CellStyle]]
    /// The link chips in each cell, the same shape as `cells`. Each is a U+FFFC in its cell's
    /// text, at its `location` there.
    public var links: [[[NoteLink]]]
    /// The `:paste` widgets in each cell, the same shape as `cells`, each a U+FFFC in its
    /// cell's text, at its `location` there, as links are.
    public var widgets: [[[NoteWidget]]]
    /// The date stamps in each cell, the same shape as `cells`, likewise.
    public var stamps: [[[NoteStamp]]]
    /// The widest each column is drawn, in points. Nil: the default maximum. A column is only
    /// as wide as its widest cell needs, up to this.
    public var columnWidths: [Double?]
    /// The tallest each row is drawn, in points. Nil: as tall as its cells need.
    public var rowHeights: [Double?]
    /// How many rows, from the top, stay in view while the rest scrolls under them.
    public var frozenRows: Int
    /// How many columns, from the left, stay in view while the rest scrolls under them.
    public var frozenColumns: Int

    public init(cells: [[String]] = [[""]], formatting: [[CellFormatting]]? = nil, styles: [[CellStyle]]? = nil, images: [[TableImage?]]? = nil,
                links: [[[NoteLink]]]? = nil, widgets: [[[NoteWidget]]]? = nil, stamps: [[[NoteStamp]]]? = nil,
                columnWidths: [Double?]? = nil, rowHeights: [Double?]? = nil,
                frozenRows: Int = 0, frozenColumns: Int = 0) {
        self.cells = cells
        self.formatting = formatting ?? []
        self.styles = styles ?? []
        self.images = images ?? []
        self.links = links ?? []
        self.widgets = widgets ?? []
        self.stamps = stamps ?? []
        self.columnWidths = columnWidths ?? []
        self.rowHeights = rowHeights ?? []
        self.frozenRows = frozenRows
        self.frozenColumns = frozenColumns
        normalize()
    }

    public var rowCount: Int { cells.count }
    public var columnCount: Int { cells.first?.count ?? 0 }

    /// Makes the table rectangular, at least 1×1, with a size setting for every row and
    /// column, and no more frozen than there is or than is allowed.
    public mutating func normalize() {
        if cells.isEmpty { cells = [[""]] }
        let columns = max(1, cells.map(\.count).max() ?? 1)
        cells = cells.map { $0 + Array(repeating: "", count: columns - $0.count) }
        // Formatting takes the cells' shape, and covers no more than each cell's text.
        formatting = cells.indices.map { r in
            let row = r < formatting.count ? formatting[r] : []
            return (0..<columns).map { c in
                c < row.count ? row[c].clamped(toLength: (cells[r][c] as NSString).length) : CellFormatting()
            }
        }
        styles = cells.indices.map { r in
            let row = r < styles.count ? Array(styles[r].prefix(columns)) : []
            return row + Array(repeating: CellStyle(), count: columns - row.count)
        }
        images = cells.indices.map { r in
            let row = r < images.count ? Array(images[r].prefix(columns)) : []
            return row + Array(repeating: nil, count: columns - row.count)
        }
        normalizeObjects()
        columnWidths = Array((columnWidths + Array(repeating: nil, count: max(0, columns - columnWidths.count))).prefix(columns))
        rowHeights = Array((rowHeights + Array(repeating: nil, count: max(0, cells.count - rowHeights.count))).prefix(cells.count))
        frozenRows = min(max(0, frozenRows), Self.maxFrozen, cells.count)
        frozenColumns = min(max(0, frozenColumns), Self.maxFrozen, columns)
    }

    public mutating func insertRow(at index: Int) {
        let i = min(max(0, index), rowCount)
        cells.insert(Array(repeating: "", count: columnCount), at: i)
        links.insert(Array(repeating: [], count: columnCount), at: i)
        widgets.insert(Array(repeating: [], count: columnCount), at: i)
        stamps.insert(Array(repeating: [], count: columnCount), at: i)
        formatting.insert(Array(repeating: CellFormatting(), count: columnCount), at: i)
        styles.insert(Array(repeating: CellStyle(), count: columnCount), at: i)
        images.insert(Array(repeating: nil, count: columnCount), at: i)
        rowHeights.insert(nil, at: i)
        if i < frozenRows { frozenRows = min(frozenRows + 1, Self.maxFrozen) }
        normalize()
    }

    public mutating func insertColumn(at index: Int) {
        let i = min(max(0, index), columnCount)
        for r in cells.indices {
            cells[r].insert("", at: i)
            formatting[r].insert(CellFormatting(), at: i)
            styles[r].insert(CellStyle(), at: i)
        }
        for r in images.indices { images[r].insert(nil, at: i) }
        for r in links.indices { links[r].insert([], at: i) }
        for r in widgets.indices { widgets[r].insert([], at: i) }
        for r in stamps.indices { stamps[r].insert([], at: i) }
        columnWidths.insert(nil, at: i)
        if i < frozenColumns { frozenColumns = min(frozenColumns + 1, Self.maxFrozen) }
        normalize()
    }

    /// Removes a row, unless it's the only one.
    public mutating func removeRow(at index: Int) {
        guard rowCount > 1, cells.indices.contains(index) else { return }
        cells.remove(at: index)
        links.remove(at: index)
        widgets.remove(at: index)
        stamps.remove(at: index)
        formatting.remove(at: index)
        styles.remove(at: index)
        images.remove(at: index)
        rowHeights.remove(at: index)
        if index < frozenRows { frozenRows -= 1 }
        normalize()
    }

    /// Removes a column, unless it's the only one.
    public mutating func removeColumn(at index: Int) {
        guard columnCount > 1, (0..<columnCount).contains(index) else { return }
        for r in cells.indices {
            cells[r].remove(at: index)
            formatting[r].remove(at: index)
            styles[r].remove(at: index)
        }
        for r in images.indices { images[r].remove(at: index) }
        for r in links.indices { links[r].remove(at: index) }
        for r in widgets.indices { widgets[r].remove(at: index) }
        for r in stamps.indices { stamps[r].remove(at: index) }
        columnWidths.remove(at: index)
        if index < frozenColumns { frozenColumns -= 1 }
        normalize()
    }

    /// Moves the row at `from` so it ends up at index `to`. Freezing stays with the
    /// positions, not the rows.
    public mutating func moveRow(_ from: Int, to: Int) {
        guard cells.indices.contains(from), cells.indices.contains(to), from != to else { return }
        cells.insert(cells.remove(at: from), at: to)
        links.insert(links.remove(at: from), at: to)
        widgets.insert(widgets.remove(at: from), at: to)
        stamps.insert(stamps.remove(at: from), at: to)
        formatting.insert(formatting.remove(at: from), at: to)
        styles.insert(styles.remove(at: from), at: to)
        images.insert(images.remove(at: from), at: to)
        rowHeights.insert(rowHeights.remove(at: from), at: to)
    }

    public mutating func moveColumn(_ from: Int, to: Int) {
        let columns = 0..<columnCount
        guard columns.contains(from), columns.contains(to), from != to else { return }
        for r in cells.indices {
            cells[r].insert(cells[r].remove(at: from), at: to)
            formatting[r].insert(formatting[r].remove(at: from), at: to)
            styles[r].insert(styles[r].remove(at: from), at: to)
        }
        for r in images.indices { images[r].insert(images[r].remove(at: from), at: to) }
        for r in links.indices { links[r].insert(links[r].remove(at: from), at: to) }
        for r in widgets.indices { widgets[r].insert(widgets[r].remove(at: from), at: to) }
        for r in stamps.indices { stamps[r].insert(stamps[r].remove(at: from), at: to) }
        columnWidths.insert(columnWidths.remove(at: from), at: to)
    }

    /// Removes empty columns from the right and empty rows from the bottom, stopping at the
    /// first that has text, or that holds the cell being edited (`keeping`). Returns whether
    /// anything was removed.
    @discardableResult
    public mutating func pruneEmptyEdges(keepingRow: Int? = nil, keepingColumn: Int? = nil) -> Bool {
        var pruned = false
        while columnCount > 1, columnCount - 1 > (keepingColumn ?? -1),
              cells.indices.allSatisfy({ isEmpty(row: $0, column: columnCount - 1) }) {
            removeColumn(at: columnCount - 1)
            pruned = true
        }
        while rowCount > 1, rowCount - 1 > (keepingRow ?? -1),
              (0..<columnCount).allSatisfy({ isEmpty(row: rowCount - 1, column: $0) }) {
            removeRow(at: rowCount - 1)
            pruned = true
        }
        return pruned
    }

    /// Whether a cell holds neither text nor an image.
    public func isEmpty(row: Int, column: Int) -> Bool {
        cells[row][column].isEmpty && image(row: row, column: column) == nil
    }

    /// The image the cell holds, if any.
    public func image(row: Int, column: Int) -> TableImage? {
        row < images.count && column < images[row].count ? images[row][column] : nil
    }

    /// Puts `image` in the cell in place of its text (or, given nil, takes the image out).
    public mutating func setImage(_ image: TableImage?, row: Int, column: Int) {
        normalize()
        images[row][column] = image
        if image != nil {
            cells[row][column] = ""
            formatting[row][column] = CellFormatting()
            links[row][column] = []
            widgets[row][column] = []
            stamps[row][column] = []
        }
    }

    /// Every image in the table, row by row.
    public var allImages: [TableImage] { images.flatMap { $0.compactMap { $0 } } }


    /// Whether any cell has bold, italic or the like.
    public var hasFormatting: Bool { formatting.contains { $0.contains { !$0.isEmpty } } }

    /// Sets a cell's text and formatting, taking out any image it held.
    public mutating func setText(_ text: String, formatting cellFormatting: CellFormatting = CellFormatting(),
                                 row: Int, column: Int) {
        cells[row][column] = text
        formatting[row][column] = cellFormatting.clamped(toLength: (text as NSString).length)
        // Text takes the place of an image, and has no chips unless set from attributed text.
        if row < images.count, column < images[row].count { images[row][column] = nil }
        if row < links.count, column < links[row].count { links[row][column] = [] }
        if row < widgets.count, column < widgets[row].count { widgets[row][column] = [] }
        if row < stamps.count, column < stamps[row].count { stamps[row][column] = [] }
    }
}

/// An image in a table cell. The file is in the `ImageStore`, as for images in the note's text.
/// It has no width of its own: it always fills its column, whose maximum width sets how big it is.
public struct TableImage: Codable, Hashable {
    /// The image's file name in the `ImageStore`.
    public var file: String
    public var background: NoteImage.Background?
    /// Nil: the whole image is shown.
    public var crop: NoteImage.Crop?
    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()

    public init(file: String, background: NoteImage.Background? = nil, crop: NoteImage.Crop? = nil) {
        self.file = file
        self.background = background
        self.crop = crop
    }

    enum CodingKeys: String, CodingKey, CaseIterable { case file, background, crop }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        file = try c.decode(String.self, forKey: .file)
        background = try? c.decodeIfPresent(NoteImage.Background.self, forKey: .background)
        crop = (try? c.decodeIfPresent(NoteImage.Crop.self, forKey: .crop))?.flatMap(\.loaded)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(file, forKey: .file)
        try c.encodeIfPresent(background, forKey: .background)
        try c.encodeIfPresent(crop, forKey: .crop)
        try extras.encode(to: encoder)
    }
}

/// A table saved in a note. In the text it is a single attachment character (U+FFFC) at
/// `location`, on a line of its own.
public struct NoteTable: Codable, Equatable {
    public var location: Int
    public var content: TableContent
    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()

    public init(location: Int, content: TableContent) {
        self.location = location
        self.content = content
    }

    enum CodingKeys: String, CodingKey, CaseIterable { case location, cells, formatting, styles, images, links, widgets, stamps, columnWidths, rowHeights, frozenRows, frozenColumns }

    /// An image saved with its cell's position.
    private struct PlacedImage: Codable {
        var row: Int
        var column: Int
        var image: TableImage

        enum CodingKeys: String, CodingKey { case row, column }

        init(row: Int, column: Int, image: TableImage) {
            self.row = row
            self.column = column
            self.image = image
        }

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            row = try c.decode(Int.self, forKey: .row)
            column = try c.decode(Int.self, forKey: .column)
            image = try TableImage(from: decoder)
            image.extras.values["row"] = nil
            image.extras.values["column"] = nil
        }

        func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: CodingKeys.self)
            try c.encode(row, forKey: .row)
            try c.encode(column, forKey: .column)
            try image.encode(to: encoder)
        }
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        location = try c.decode(Int.self, forKey: .location)
        let cells = (try? c.decodeIfPresent([[String]].self, forKey: .cells)) ?? [[""]]
        var images: [[TableImage?]] = cells.map { Array(repeating: nil, count: $0.count) }
        for placed in (try? c.decodeIfPresent([PlacedImage].self, forKey: .images)) ?? []
        where images.indices.contains(placed.row) && images[placed.row].indices.contains(placed.column) {
            images[placed.row][placed.column] = placed.image
        }
        content = TableContent(cells: cells,
                               formatting: try? c.decodeIfPresent([[CellFormatting]].self, forKey: .formatting),
                               styles: try? c.decodeIfPresent([[CellStyle]].self, forKey: .styles),
                               images: images,
                               links: CellLink.grid((try? c.decodeIfPresent([CellLink].self, forKey: .links)) ?? [], shape: cells),
                               widgets: CellObject.grid((try? c.decodeIfPresent([CellObject<NoteWidget>].self, forKey: .widgets)) ?? [],
                                                        shape: cells),
                               stamps: CellObject.grid((try? c.decodeIfPresent([CellObject<NoteStamp>].self, forKey: .stamps)) ?? [],
                                                       shape: cells),
                               columnWidths: try? c.decodeIfPresent([Double?].self, forKey: .columnWidths),
                               rowHeights: try? c.decodeIfPresent([Double?].self, forKey: .rowHeights),
                               frozenRows: (try? c.decodeIfPresent(Int.self, forKey: .frozenRows)) ?? 0,
                               frozenColumns: (try? c.decodeIfPresent(Int.self, forKey: .frozenColumns)) ?? 0)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(location, forKey: .location)
        try c.encode(content.cells, forKey: .cells)
        let links = CellLink.list(content.links)
        if !links.isEmpty { try c.encode(links, forKey: .links) }
        let widgets = CellObject.list(content.widgets)
        if !widgets.isEmpty { try c.encode(widgets, forKey: .widgets) }
        let stamps = CellObject.list(content.stamps)
        if !stamps.isEmpty { try c.encode(stamps, forKey: .stamps) }
        var placed: [PlacedImage] = []
        for (r, row) in content.images.enumerated() {
            for (column, image) in row.enumerated() {
                if let image { placed.append(PlacedImage(row: r, column: column, image: image)) }
            }
        }
        if !placed.isEmpty { try c.encode(placed, forKey: .images) }
        // Only tables with formatting have it, so tables without stay as they always were.
        if content.hasFormatting { try c.encode(content.formatting, forKey: .formatting) }
        if content.styles.contains(where: { $0.contains { !$0.values.isEmpty } }) { try c.encode(content.styles, forKey: .styles) }
        if content.columnWidths.contains(where: { $0 != nil }) { try c.encode(content.columnWidths, forKey: .columnWidths) }
        if content.rowHeights.contains(where: { $0 != nil }) { try c.encode(content.rowHeights, forKey: .rowHeights) }
        if content.frozenRows > 0 { try c.encode(content.frozenRows, forKey: .frozenRows) }
        if content.frozenColumns > 0 { try c.encode(content.frozenColumns, forKey: .frozenColumns) }
        try extras.encode(to: encoder)
    }
}
