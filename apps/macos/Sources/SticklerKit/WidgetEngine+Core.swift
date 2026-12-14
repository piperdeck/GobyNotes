import Foundation
import SticklerCore
import SticklerRust

// What every widget shows comes from the Rust core (core/src/widgets.rs; specs/initiatives/rust-core.md, step 6): the
// open editor asks its own `OpenNote`, and other text gets one made for it.

extension WidgetEngine {
    /// What every widget shows in `source`: attributed text with its styles, a note's lines, or text in formatVersion
    /// 1's form (`MarkedText`, its styles in its characters). `tables` holds each table's cells' text, by the table's
    /// location; `folded` is the text collapsed sections hide.
    public static func evaluate(_ source: LineSource, widgets: [Widget], tables: [Int: [[String]]] = [:], folded: [NSRange] = []) -> Results {
        if source is MarkedText {
            return Results(widgetsInMarkedText(text: source.lineText as String, widgets: widgets.map(\.coreInput),
                                               tables: coreTables(tables), folded: coreRanges(folded)))
        }
        return evaluate(coreNote(of: source), widgets: widgets, tables: tables, folded: folded)
    }

    /// What every widget shows in the note `core` keeps. `objects` is the text of the objects in headings (tags, date
    /// stamps, link chips) by location, for tables of contents.
    public static func evaluate(_ core: OpenNote, widgets: [Widget], tables: [Int: [[String]]] = [:], folded: [NSRange] = [],
                                objects: [Int: String] = [:]) -> Results {
        Results(core.widgets(widgets: widgets.map(\.coreInput), tables: coreTables(tables), folded: coreRanges(folded),
                             objects: objects.map { ObjectText(location: UInt32($0.key), text: $0.value) }))
    }

    private static func coreTables(_ tables: [Int: [[String]]]) -> [TableCells] {
        tables.map { TableCells(location: UInt32($0.key), cells: $0.value) }
    }

    private static func coreRanges(_ ranges: [NSRange]) -> [TextSpan] {
        ranges.map { TextSpan(location: UInt32($0.location), length: UInt32($0.length)) }
    }
}
