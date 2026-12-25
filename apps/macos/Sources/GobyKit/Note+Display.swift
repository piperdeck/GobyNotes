import Foundation
import GobyCore

/// What a note shows as its title, preview and search text. These use link titles and stamp
/// formats that come from the app, so they live here rather than in GobyCore.
extension Note {
    /// The text with each link chip replaced by its title, each date stamp by its date and each tag by `#name`,
    /// and images, widgets and tables left out, but for checklist widgets' items, each a line, for titles, previews and search.
    public var displayText: String { textWithItems.replacingOccurrences(of: Self.itemBreak, with: "\n") }

    /// Ends a checklist widget's items in `textWithItems`, where a line break ends a line of the note itself.
    private static let itemBreak = "\u{2029}"

    private var textWithItems: String {
        let checklistObjects = checklist.filter { $0.kind != .item }
        guard !links.isEmpty || !images.isEmpty || !widgets.isEmpty || !tables.isEmpty || !stamps.isEmpty
            || !checklistObjects.isEmpty || !tagObjects.isEmpty else { return text }
        let ns = text as NSString
        let replacements = (links.map { ($0.location, $0.displayTitle) } + images.map { ($0.location, "") }
                            + widgets.map { ($0.location, $0.items?.displayText.replacingOccurrences(of: "\n", with: Self.itemBreak) ?? "") } + tables.map { ($0.location, "") }
                            + stamps.map { ($0.location, $0.displayText) } + tagObjects.map { ($0.location, "#" + $0.name) }
                            + checklistObjects.map { ($0.location, $0.kind == .done ? "Done" : $0.text ?? "") })
            .sorted { $0.0 < $1.0 }
        var out = ""
        var loc = 0
        for (location, replacement) in replacements
        where location >= loc && location < ns.length && ns.character(at: location) == 0xFFFC {
            out += ns.substring(with: NSRange(location: loc, length: location - loc)) + replacement
            loc = location + 1
        }
        return out + ns.substring(from: loc)
    }


    /// Whether every word in `terms` appears in the note's text, link titles or addresses, or tables.
    /// A term like `#name` instead matches a note with a tag that starts with `name`.
    public func matches(_ terms: [String]) -> Bool {
        let cells = tables.flatMap(\.content.searchableCells)
        let urls = links.map(\.url) + widgets.flatMap { $0.items?.links.map(\.url) ?? [] }
        let haystack = ([displayText] + urls + cells + stamps.map(\.text)).joined(separator: "\n")
        return terms.allSatisfy { term in
            if term.count > 1, term.hasPrefix("#") { return hasTag(startingWith: String(term.dropFirst())) }
            return haystack.range(of: term, options: [.caseInsensitive, .diacriticInsensitive]) != nil
        }
    }

    public var isBlank: Bool {
        images.isEmpty && widgets.isEmpty && tables.isEmpty && stamps.isEmpty && displayTextLines.allSatisfy { $0.text.isEmpty }
    }

    /// The lines of `displayText`, trimmed, each with its heading level (0 for none).
    private var displayTextLines: [(text: String, heading: Int)] {
        let levels = Dictionary(styles.filter { $0.style == "heading" }.map { ($0.line, $0.level ?? 1) }, uniquingKeysWith: { a, _ in a })
        return textWithItems.components(separatedBy: "\n").enumerated().flatMap { k, line in
            line.components(separatedBy: Self.itemBreak).map { ($0.trimmingCharacters(in: .whitespaces), levels[k] ?? 0) }
        }
    }

    private var trimmedCustomTitle: String { customTitle.trimmingCharacters(in: .whitespacesAndNewlines) }

    /// The custom title if there is one, otherwise the first non-empty line without list
    /// markers or heading marks.
    public var title: String {
        let custom = trimmedCustomTitle
        guard custom.isEmpty else { return custom }
        // A note of nothing but tags is titled by them.
        return displayLines.first ?? displayTextLines.first { !$0.text.isEmpty }?.text ?? ""
    }

    /// The note's lines, leaving out empty lines and lines of nothing but tags (tags often sit on a line of their own
    /// at the top).
    var displayLines: [String] {
        displayTextLines.map(\.text).filter { !$0.isEmpty && !Note.isOnlyTags($0) }
    }

    static func isOnlyTags(_ line: String) -> Bool {
        let ns = line as NSString
        let spans = TagParser.spans(ns, in: NSRange(location: 0, length: ns.length))
        guard !spans.isEmpty else { return false }
        var rest = line
        for span in spans.reversed() { rest = (rest as NSString).replacingCharacters(in: span, with: "") }
        return rest.trimmingCharacters(in: .whitespaces).isEmpty
    }

    /// A title the note really has: one set by hand, or a heading on its first line. Nil when
    /// its first line is just the start of its text.
    public var explicitTitle: String? {
        let custom = trimmedCustomTitle
        if !custom.isEmpty { return custom }
        guard let first = displayTextLines.first(where: { !$0.text.isEmpty && !Note.isOnlyTags($0.text) }), first.heading > 0
        else { return nil }
        return first.text
    }

    /// The note's text, flattened for a preview: everything after an explicit title, or all
    /// of it when it has none.
    public var previewText: String { previewLines.joined(separator: "  ") }

    /// The lines `previewText` is made of.
    public var previewLines: [String] {
        if !trimmedCustomTitle.isEmpty { return displayLines }
        return Array(explicitTitle == nil ? displayLines[...] : displayLines.dropFirst())
    }
}
