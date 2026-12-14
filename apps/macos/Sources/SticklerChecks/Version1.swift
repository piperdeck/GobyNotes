import Foundation
@testable import SticklerCore

// A note back in formatVersion 1's form, which checks compare with text written with markers. The app never writes
// formatVersion 1: the Rust core reads it (`Note(version1:)`).
extension FormatV2 {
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
    /// This note in formatVersion 1's form: markers and heading marks in its text.
    var version1: Note {
        var note = self
        FormatV2(self).applyVersion1(to: &note)
        return note
    }
}
