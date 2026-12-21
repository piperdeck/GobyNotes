import Foundation

// Link chips in table cells. A chip is a U+FFFC in its cell's text, as it is in a note's, and
// is described in the table's `links`, cell by cell.

/// Something that sits on a U+FFFC in a cell's text, at its `location` there: a link chip,
/// a widget or a date stamp.
protocol CellPlaced: Codable, Equatable {
    var location: Int { get }
    var extras: UnknownKeys { get set }
}

extension NoteLink: CellPlaced {}
extension NoteWidget: CellPlaced {}
extension NoteStamp: CellPlaced {}

/// An object saved in a table: the cell it's in, and the object, whose `location` is within
/// that cell's text. Saved as one flat object, `{"row": 0, "column": 1, "location": 4, "url": …}`.
struct CellObject<Value: CellPlaced>: Codable {
    var row: Int
    var column: Int
    public var value: Value

    enum CodingKeys: String, CodingKey { case row, column }

    init(row: Int, column: Int, value: Value) {
        self.row = row
        self.column = column
        self.value = value
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        row = try c.decode(Int.self, forKey: .row)
        column = try c.decode(Int.self, forKey: .column)
        value = try Value(from: decoder)
        // Its cell's keys aren't the value's own.
        value.extras.values["row"] = nil
        value.extras.values["column"] = nil
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(row, forKey: .row)
        try c.encode(column, forKey: .column)
        try value.encode(to: encoder)
    }

    /// Every object in `grid`, cell by cell.
    static func list(_ grid: [[[Value]]]) -> [CellObject] {
        grid.enumerated().flatMap { r, row in
            row.enumerated().flatMap { c, cell in cell.map { CellObject(row: r, column: c, value: $0) } }
        }
    }

    /// The objects put back in their cells, for a table with cells shaped like `shape`.
    /// Objects in cells that aren't there are dropped.
    static func grid(_ list: [CellObject], shape: [[String]]) -> [[[Value]]] {
        var grid = shape.map { Array(repeating: [Value](), count: $0.count) }
        for item in list where grid.indices.contains(item.row) && grid[item.row].indices.contains(item.column) {
            grid[item.row][item.column].append(item.value)
        }
        return grid
    }
}

typealias CellLink = CellObject<NoteLink>

extension TableContent {
    /// Gives `links`, `widgets` and `stamps` the cells' shape, and keeps only objects that sit
    /// on a U+FFFC in their cell's text, in order, one to a character (links first, then
    /// widgets, then stamps). Widgets other than `:paste` don't belong in cells.
    mutating func normalizeObjects() {
        var claimed = cells.map { $0.map { _ in Set<Int>() } }
        func normalized<T: CellPlaced>(_ grid: [[[T]]], keep: (T) -> Bool = { _ in true }) -> [[[T]]] {
            cells.indices.map { r in
                let row = r < grid.count ? grid[r] : []
                return cells[r].indices.map { c in
                    guard c < row.count, !row[c].isEmpty else { return [] }
                    let text = cells[r][c] as NSString
                    return row[c].sorted { $0.location < $1.location }.filter {
                        keep($0) && $0.location >= 0 && $0.location < text.length && text.character(at: $0.location) == 0xFFFC
                            && claimed[r][c].insert($0.location).inserted
                    }
                }
            }
        }
        links = normalized(links)
        // Widgets of a kind this version doesn't know stay where they were saved, too.
        widgets = normalized(widgets) { Self.cellWidgetKinds.contains($0.kind) || $0.kind == .unknown }
        stamps = normalized(stamps)
    }

    /// The widgets a cell can hold.
    public static let cellWidgetKinds: Set<NoteWidget.Kind> = [.paste]

    /// Whether the cell holds any link chips.
    public func hasLinks(row: Int, column: Int) -> Bool {
        row < links.count && column < links[row].count && !links[row][column].isEmpty
    }

    /// Every link chip in the table, row by row.
    public var allLinks: [NoteLink] { links.flatMap { $0.flatMap { $0 } } }

    /// Whether the cell holds any widgets.
    public func hasWidgets(row: Int, column: Int) -> Bool {
        row < widgets.count && column < widgets[row].count && !widgets[row][column].isEmpty
    }

    /// Whether the cell holds any date stamps.
    public func hasStamps(row: Int, column: Int) -> Bool {
        row < stamps.count && column < stamps[row].count && !stamps[row][column].isEmpty
    }

    /// Every date stamp in the table, row by row.
    public var allStamps: [NoteStamp] { stamps.flatMap { $0.flatMap { $0 } } }
}
