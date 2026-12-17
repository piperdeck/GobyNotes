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

    /// What every widget shows in the note `core` keeps. `headingCells` are the tables' cells that are headings; `objects` is the text of the objects in headings (tags, date
    /// stamps, link chips) by location, for tables of contents.
    public static func evaluate(_ core: OpenNote, widgets: [Widget], tables: [Int: [[String]]] = [:], headingCells: [Int: [CellSpot]] = [:], folded: [NSRange] = [],
                                objects: [Int: String] = [:]) -> Results {
        Results(core.widgets(widgets: widgets.map(\.coreInput), tables: coreTables(tables, headingCells), folded: coreRanges(folded),
                             objects: objects.map { ObjectText(location: UInt32($0.key), text: $0.value) }))
    }

    private static func coreTables(_ tables: [Int: [[String]]], _ headings: [Int: [CellSpot]] = [:]) -> [TableCells] {
        tables.map { TableCells(location: UInt32($0.key), cells: $0.value, headings: headings[$0.key] ?? []) }
    }

    private static func coreRanges(_ ranges: [NSRange]) -> [TextSpan] {
        ranges.map { TextSpan(location: UInt32($0.location), length: UInt32($0.length)) }
    }
}

// Changing a widget's options is an action of the core's (`widget_with_option`, rust-core step 6): it writes the
// options' group as every app does, keeps keys this version doesn't know, and applies a paste's rules.
extension NoteWidget {
    /// This widget with `group`'s options (`sum`, `count`, `math`, `paste`) as `options`, set through the core an option
    /// at a time: options no longer there first (going back and forth stops before overwriting can), then those changed.
    func setting<T: Encodable>(_ group: String, to options: T) -> NoteWidget {
        guard let data = try? JSONEncoder().encode(self),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let new = (try? JSONEncoder().encode(options)).flatMap({ try? JSONSerialization.jsonObject(with: $0) as? [String: Any] })
        else { return self }
        let old = object[group] as? [String: Any] ?? [:]
        var json = String(decoding: data, as: UTF8.self)
        for key in old.keys.sorted() where new[key] == nil {
            json = widgetWithOption(widget: json, key: "\(group).\(key)", value: "null")
        }
        for key in new.keys.sorted() where !((old[key] as AnyObject?)?.isEqual(new[key]) ?? false) {
            guard let value = try? JSONSerialization.data(withJSONObject: new[key]!, options: .fragmentsAllowed) else { continue }
            json = widgetWithOption(widget: json, key: "\(group).\(key)", value: String(decoding: value, as: UTF8.self))
        }
        return (try? JSONDecoder().decode(NoteWidget.self, from: Data(json.utf8))) ?? self
    }

    /// This widget after a tap on its arrow (in a table cell when `inCell`), as the core turns it.
    func turned(inCell: Bool) -> NoteWidget {
        guard let data = try? JSONEncoder().encode(self) else { return self }
        let json = widgetTurned(widget: String(decoding: data, as: UTF8.self), inCell: inCell)
        return (try? JSONDecoder().decode(NoteWidget.self, from: Data(json.utf8))) ?? self
    }

    /// This widget pointing `direction`'s way, set through the core.
    func pointing(_ direction: Direction) -> NoteWidget {
        guard let data = try? JSONEncoder().encode(self) else { return self }
        let json = widgetWithOption(widget: String(decoding: data, as: UTF8.self), key: "direction", value: "\"\(direction.rawValue)\"")
        return (try? JSONDecoder().decode(NoteWidget.self, from: Data(json.utf8))) ?? self
    }
}

extension WidgetBlock {
    /// Takes `widget`'s direction and options.
    func take(_ widget: NoteWidget) {
        direction = widget.direction
        count = widget.count ?? .words
        math = widget.math ?? .init()
        paste = widget.paste ?? .init()
        sum = widget.sum ?? .init()
        extras = widget.extras
    }
}
