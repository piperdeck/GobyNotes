import AppKit
import SticklerCore

/// Conversions between persisted notes, the editor's attributed text, and the pasteboard.
enum NoteDocument {
    // MARK: Note <-> attributed string

    static func attributedString(_ note: Note) -> NSMutableAttributedString {
        let s = attributedString(text: note.text, bold: note.bold, italic: note.italic, strikethrough: note.strikethrough,
                                 highlights: note.highlights,
                                 links: note.links, images: note.images, widgets: note.widgets, tables: note.tables,
                                 stamps: note.stamps, tags: note.tagObjects)
        HeadingLinks.apply(note.anchors, to: s)
        SmartChecklists.apply(note.checklist, to: s)
        apply(note.styles, to: s)
        let ns = s.string as NSString
        for start in note.collapsed where start >= 0 && start < ns.length {
            let para = ns.paragraphRange(for: NSRange(location: start, length: 0))
            if para.location == start { s.addAttribute(.stCollapsed, value: true, range: para) }
        }
        return s
    }

    static func attributedString(text: String, bold: [Span], italic: [Span], strikethrough: [Span] = [], highlights: [Highlight] = [], links: [NoteLink] = [],
                                 images: [NoteImage] = [], widgets: [NoteWidget] = [], tables: [NoteTable] = [],
                                 stamps: [NoteStamp] = [], tags: [NoteTag] = []) -> NSMutableAttributedString {
        let s = NSMutableAttributedString(string: text)
        apply(.stBold, spans: bold, to: s)
        apply(.stItalic, spans: italic, to: s)
        apply(.stStrikethrough, spans: strikethrough, to: s)
        apply(highlights, to: s)
        let ns = s.string as NSString
        // Each object goes on its U+FFFC character, if it's still there.
        func attach(_ location: Int, _ attachment: @autoclosure () -> NSTextAttachment) {
            guard location >= 0, location < ns.length, ns.character(at: location) == 0xFFFC else { return }
            s.addAttribute(.attachment, value: attachment(), range: NSRange(location: location, length: 1))
        }
        for link in links { attach(link.location, LinkChipAttachment(LinkChip(link))) }
        for image in images { attach(image.location, ImageAttachment(ImageBlock(image))) }
        for widget in widgets {
            attach(widget.location, widget.kind == .numlist
                ? NumlistAttachment(NumlistBlock(widget)) : WidgetAttachment(WidgetBlock(widget)))
        }
        for table in tables { attach(table.location, TableAttachment(TableBlock(table))) }
        for stamp in stamps { attach(stamp.location, StampAttachment(StampBlock(stamp))) }
        for tag in tags where tag.location >= 0 && tag.location < ns.length && ns.character(at: tag.location) == 0xFFFC {
            let attachment = TagAttachment(name: tag.name)
            attachment.extras = tag.extras
            attach(tag.location, attachment)
            // Tags can't be formatted.
            s.removeAttribute(.stBold, range: NSRange(location: tag.location, length: 1))
            s.removeAttribute(.stItalic, range: NSRange(location: tag.location, length: 1))
        }
        return s
    }

    /// The tables in `s`, with their locations.
    static func tables(in s: NSAttributedString) -> [NoteTable] {
        s.attachments(TableAttachment.self).map { $0.attachment.block.noteTable(at: $0.location) }
    }

    /// `s` with each of `objects` (a location and what to write there) written out as text in
    /// place of its object, keeping the attributes around it less `dropping`.
    private static func spellingOut(_ s: NSAttributedString, _ objects: [(location: Int, text: String)],
                                    dropping keys: [NSAttributedString.Key] = []) -> NSAttributedString {
        guard !objects.isEmpty else { return s }
        let out = NSMutableAttributedString(attributedString: s)
        for (location, text) in objects.reversed() {
            var attrs = out.attributes(at: location, effectiveRange: nil)
            for key in [.attachment] + keys { attrs[key] = nil }
            out.replaceCharacters(in: NSRange(location: location, length: 1), with: NSAttributedString(string: text, attributes: attrs))
        }
        return out
    }

    /// Each table spelled out as a Markdown table, for other apps.
    static func flatteningTables(_ s: NSAttributedString) -> NSAttributedString {
        spellingOut(s, tables(in: s).map { ($0.location, $0.content.markdown) },
                    dropping: [.stBold, .stItalic, .stHighlight, .stStrikethrough])
    }

    /// Turns Markdown tables (a `| header |` line, a `| --- |` line, then `| … |` rows) back
    /// into tables, e.g. in pasted text.
    static func makeTables(in s: NSMutableAttributedString) {
        let ns = s.string as NSString
        var lines: [(range: NSRange, content: NSRange, text: String)] = []
        for para in ns.paragraphs() {
            let prefix = LineParser.parse(s, paragraphRange: para)
            // Chips already made of the links in it are read as the Markdown links they were.
            lines.append((para, NSRange(location: para.location, length: prefix.contentEnd - para.location),
                          chipsAsMarkdown(s.attributedSubstring(from: prefix.contentRange))))
        }
        var found: [(NSRange, TableContent)] = []
        var i = 0
        while i < lines.count {
            var j = i
            while j < lines.count, lines[j].text.trimmingCharacters(in: .whitespaces).hasPrefix("|") { j += 1 }
            if j - i >= 2, let content = TableContent.parseMarkdown(lines[i..<j].map(\.text)) {
                let range = NSRange(location: lines[i].range.location, length: NSMaxRange(lines[j - 1].content) - lines[i].range.location)
                found.append((range, content))
                i = j
            } else {
                i = max(j, i + 1)
            }
        }
        for (range, content) in found.reversed() {
            var attrs = s.attributes(at: range.location, effectiveRange: nil)
            attrs[.stBold] = nil
            attrs[.stItalic] = nil
            attrs[.stHighlight] = nil
            attrs[.stStrikethrough] = nil
            let block = TableBlock(content)
            block.needsLookUp = !content.allLinks.isEmpty
            s.replaceCharacters(in: range, with: TableAttachment.string(for: block, attributes: attrs))
        }
    }

    /// The widgets in `s`, with their locations. Numbered list items are widgets too.
    static func widgets(in s: NSAttributedString) -> [NoteWidget] {
        s.attachments(NSTextAttachment.self).compactMap { location, attachment in
            (attachment as? WidgetAttachment)?.block.noteWidget(at: location)
                ?? (attachment as? NumlistAttachment)?.block.noteWidget(at: location)
        }
    }

    /// Each widget spelled out as text (`:sum`), for other apps. Numbered list items are left
    /// for `markdownExport`, which writes them as `1. `.
    static func flatteningWidgets(_ s: NSAttributedString) -> NSAttributedString {
        spellingOut(s, widgets(in: s).filter { $0.kind != .numlist }.map { ($0.location, $0.text) })
    }

    /// Turns lines that spell a widget (`:sum`, `:count ↑`…, or a Markdown rule like `---`) back
    /// into widgets, e.g. in pasted text. Lines in code blocks stay as they are.
    static func makeWidgets(in s: NSMutableAttributedString) {
        let ns = s.string as NSString
        var found: [(NSRange, NoteWidget.Kind, NoteWidget.Direction)] = []
        let code = CodeParser.fencedBlocks(s)
        for para in ns.paragraphs() {
            let prefix = LineParser.parse(s, paragraphRange: para)
            if prefix.marker == nil, !code.contains(where: { NSLocationInRange(para.location, $0) }),
               let (kind, direction) = NoteWidget.parse(ns.substring(with: prefix.contentRange)),
               kind != .numlist {
                found.append((NSRange(location: para.location, length: prefix.contentEnd - para.location), kind, direction))
            }
        }
        for (range, kind, direction) in found.reversed() {
            let attrs = s.attributes(at: range.location, effectiveRange: nil)
            s.replaceCharacters(in: range, with: WidgetAttachment.string(for: WidgetBlock(kind: kind, direction: direction),
                                                                         attributes: attrs))
        }
    }

    /// The date stamps in `s`, with their locations.
    static func stamps(in s: NSAttributedString) -> [NoteStamp] {
        s.attachments(StampAttachment.self).map { $0.attachment.block.noteStamp(at: $0.location) }
    }

    /// Each date stamp written out between square brackets (`[2026-11-19 14:30]`), in the
    /// format chosen in Settings, for other apps.
    static func flatteningStamps(_ s: NSAttributedString) -> NSAttributedString {
        spellingOut(s, stamps(in: s).map { ($0.location, $0.text) })
    }

    /// Turns dates and times between square brackets (`[2026-11-19 14:30]`, `[2026-11-19]`,
    /// or the format chosen in Settings) back into stamps, e.g. in pasted text.
    static func makeStamps(in s: NSMutableAttributedString) {
        let matches = StampFormat.bracketPattern.matches(in: s.string, range: NSRange(location: 0, length: s.length))
        for match in matches.reversed() {
            let ns = s.string as NSString
            guard let (kind, date) = StampFormat.parseAny(ns.substring(with: match.range(at: 1))) else { continue }
            var attrs = s.attributes(at: match.range.location, effectiveRange: nil)
            attrs[.stBold] = nil
            attrs[.stItalic] = nil
            s.replaceCharacters(in: match.range, with: StampAttachment.string(for: StampBlock(kind: kind, date: date), attributes: attrs))
        }
    }

    /// The images in `s`, with their locations.
    static func images(in s: NSAttributedString) -> [NoteImage] {
        s.attachments(ImageAttachment.self).map { $0.attachment.block.noteImage(at: $0.location) }
    }

    /// `s` without its images, for other apps.
    static func removingImages(_ s: NSAttributedString) -> NSAttributedString {
        let images = images(in: s)
        guard !images.isEmpty else { return s }
        let out = NSMutableAttributedString(attributedString: s)
        for image in images.reversed() {
            // An image's line goes with it.
            var range = NSRange(location: image.location, length: 1)
            let ns = out.string as NSString
            if NSMaxRange(range) < ns.length, ns.character(at: NSMaxRange(range)) == 0x0A,
               range.location == 0 || ns.character(at: range.location - 1) == 0x0A {
                range.length += 1
            }
            out.deleteCharacters(in: range)
        }
        return out
    }

    /// `s` as other apps should get it: without images, and with widgets, tables and date
    /// stamps spelled out.
    static func forOtherApps(_ s: NSAttributedString) -> NSAttributedString {
        flatteningStamps(flatteningTables(flatteningWidgets(removingImages(SmartChecklists.flattening(s)))))
    }

    /// The link chips in `s`, with their locations.
    static func links(in s: NSAttributedString) -> [NoteLink] {
        s.attachments(LinkChipAttachment.self).map { $0.attachment.chip.noteLink(at: $0.location) }
    }

    private static func apply(_ key: NSAttributedString.Key, spans: [Span], to s: NSMutableAttributedString) {
        for span in spans {
            let start = max(0, min(span.location, s.length))
            let end = max(start, min(span.location + span.length, s.length))
            if end > start { s.addAttribute(key, value: true, range: NSRange(location: start, length: end - start)) }
        }
    }

    private static func apply(_ highlights: [Highlight], to s: NSMutableAttributedString) {
        for highlight in highlights {
            let start = max(0, min(highlight.location, s.length))
            let end = max(start, min(highlight.location + highlight.length, s.length))
            if end > start {
                s.addAttribute(.stHighlight, value: highlight.color.rawValue, range: NSRange(location: start, length: end - start))
            }
        }
    }

    /// The highlighted ranges in `s`, each run of one color as one highlight.
    static func highlights(in s: NSAttributedString) -> [Highlight] {
        var highlights: [Highlight] = []
        s.enumerateAttribute(.stHighlight, in: NSRange(location: 0, length: s.length), options: []) { value, range, _ in
            guard let raw = value as? String else { return }
            let color = HighlightColor(rawValue: raw) ?? .yellow
            if let last = highlights.last, last.color == color, last.location + last.length == range.location {
                highlights[highlights.count - 1].length += range.length
            } else {
                highlights.append(Highlight(range.location, range.length, color))
            }
        }
        return highlights
    }

    static func spans(of key: NSAttributedString.Key, in s: NSAttributedString) -> [Span] {
        var spans: [Span] = []
        s.enumerateAttribute(key, in: NSRange(location: 0, length: s.length), options: []) { value, range, _ in
            guard value != nil else { return }
            if let last = spans.last, last.location + last.length == range.location {
                spans[spans.count - 1].length += range.length
            } else {
                spans.append(Span(range))
            }
        }
        return spans
    }

    // MARK: Pasteboard

    /// Stickler's own format: text, bold, italic, strikethrough, highlights, link chips and images, so they survive copy and paste.
    static let noteFragmentType = NSPasteboard.PasteboardType("app.stickler.note-fragment")
    static let readableTypes: [NSPasteboard.PasteboardType] = [noteFragmentType, .rtf, .rtfd, .string]

    static func fragmentData(for s: NSAttributedString) -> Data? {
        try? JSONEncoder().encode(content(of: s))
    }

    /// A note holding what `s` holds: its text, formatting, and every object in it, each at
    /// its place in `s`. (Everything but what's collapsed, which the editor keeps track of.)
    static func content(of s: NSAttributedString) -> Note {
        let tags = tagAttachments(in: s)
        var s = s
        if !tags.isEmpty {
            // Tags can't be bold or italic, even inside a selection made so.
            let plain = NSMutableAttributedString(attributedString: s)
            for tag in tags { plain.removeAttribute(.stBold, range: NSRange(location: tag.location, length: 1)); plain.removeAttribute(.stItalic, range: NSRange(location: tag.location, length: 1)) }
            plain.trailingLineStyle = s.trailingLineStyle
            s = plain
        }
        var note = Note(text: s.string, bold: spans(of: .stBold, in: s), italic: spans(of: .stItalic, in: s),
             strikethrough: spans(of: .stStrikethrough, in: s), highlights: highlights(in: s),
             links: links(in: s), images: images(in: s), widgets: widgets(in: s), tables: tables(in: s), stamps: stamps(in: s),
             anchors: HeadingLinks.anchors(in: s), checklist: SmartChecklists.marks(in: s))
        note.styles = styles(in: s)
        note.tagObjects = tags.map { var tag = NoteTag(location: $0.location, name: $0.attachment.name); tag.extras = $0.attachment.extras; return tag }
        return note
    }

    // MARK: Line styles

    /// A note's text with its lines' styles, for reading its lines (`LineParser`).
    static func styledText(of note: Note) -> NSAttributedString {
        let s = NSMutableAttributedString(string: note.text)
        apply(note.styles, to: s)
        return s
    }

    /// Gives each paragraph of `s` its style from `styles` (by line), or body text.
    static func apply(_ styles: [LineStyle], to s: NSMutableAttributedString) {
        let ns = s.string as NSString
        var byLine = Dictionary(styles.map { ($0.line, LineStyleValue($0)) }, uniquingKeysWith: { a, _ in a })
        var k = 0
        for para in ns.paragraphs() {
            s.addAttribute(.stLineStyle, value: byLine.removeValue(forKey: k) ?? .body, range: para)
            k += 1
        }
        // An empty last line's style has no character to carry it.
        s.trailingLineStyle = s.lastParagraphStart == ns.length ? byLine[k] ?? .body : .body
    }

    /// Each paragraph's style in `s` that isn't body text, by line.
    static func styles(in s: NSAttributedString) -> [LineStyle] {
        let ns = s.string as NSString
        var starts = Array(ns.paragraphs()).map(\.location)
        if s.lastParagraphStart == ns.length { starts.append(ns.length) }
        return starts.enumerated().compactMap { k, start in
            guard let value = s.lineStyle(atParagraph: start), !value.isBody else { return nil }
            var style = value.style
            style.line = k
            return style
        }
    }

    /// Replaces each chip with what other apps should see: its Markdown, or its bare address
    /// when the chip is all there is.
    static func flatteningChips(_ s: NSAttributedString) -> NSAttributedString {
        let links = links(in: s)
        guard !links.isEmpty else { return s }
        let out = NSMutableAttributedString(attributedString: s)
        let loneChip = links.count == 1 && s.length == 1
        for link in links.reversed() {
            var attrs = out.attributes(at: link.location, effectiveRange: nil)
            attrs[.attachment] = nil
            attrs[.link] = URL(string: link.url)
            let text = loneChip ? link.url : "[\(link.displayTitle)](\(link.url))"
            out.replaceCharacters(in: NSRange(location: link.location, length: 1),
                                  with: NSAttributedString(string: text, attributes: attrs))
        }
        return out
    }

    /// Table cell text as other apps should get it: chips as `flatteningChips` has them, and
    /// widgets and date stamps spelled out (`:paste`, `[2026-11-19 14:30]`).
    static func flatteningCellObjects(_ s: NSAttributedString) -> NSAttributedString {
        flatteningChips(flatteningWidgets(flatteningStamps(s)))
    }

    /// The text of `s` with each chip as the Markdown link it was made from, `[title](address)`
    /// (with its title as it is, even empty).
    static func chipsAsMarkdown(_ s: NSAttributedString) -> String {
        let out = NSMutableString(string: s.string)
        for link in links(in: s).reversed() {
            out.replaceCharacters(in: NSRange(location: link.location, length: 1), with: "[\(link.title)](\(link.url))")
        }
        return out as String
    }

    /// For RTF: each chip becomes its title, linked to its address.
    static func linkingChips(_ s: NSAttributedString) -> NSAttributedString {
        let links = links(in: s)
        guard !links.isEmpty else { return s }
        let out = NSMutableAttributedString(attributedString: s)
        for link in links.reversed() {
            var attrs = out.attributes(at: link.location, effectiveRange: nil)
            attrs[.attachment] = nil
            attrs[.link] = URL(string: link.url)
            out.replaceCharacters(in: NSRange(location: link.location, length: 1),
                                  with: NSAttributedString(string: link.displayTitle, attributes: attrs))
        }
        return out
    }

    /// Plain-text-plus-bold/italic/strikethrough RTF for other apps, at the note's size, with no colors.
    /// Rewrites list markers as Markdown for other apps: "• " → "- ", "[ ] " → "- [ ] ",
    /// "[x] " → "- [x] ", and a numbered item as its number, "3. " (as numbers, whatever the
    /// list looks like). Quote lines are already Markdown ("> "); one nested in another
    /// (indented deeper) gets a "> " for each level in place of its tabs, as in "> > ".
    /// Pasting back into a note turns them into markers again.
    /// `trailing` is the style of an empty last line, which copies of `s` don't keep.
    static func markdownExport(_ s: NSAttributedString, trailing: LineStyleValue? = nil) -> NSAttributedString {
        let s = NSMutableAttributedString(attributedString: s)
        s.trailingLineStyle = trailing
        let out = NSMutableAttributedString(attributedString: s)
        let ns = s.string as NSString
        var edits: [(NSRange, String)] = []
        let all = NSRange(location: 0, length: ns.length)
        var nested = Set<Int>()
        let scanned = NumberedLists.scan(s)
        let numbers = NumberedLists.evaluate(s, items: scanned.items, ends: scanned.ends)
        for run in QuoteParser.runs(s, touching: all, isCode: QuoteParser.codeTest(s)) {
            for line in run.lines where line.indent > run.base {
                nested.insert(line.start)
                let range = NSRange(location: line.start + run.base, length: line.contentStart - line.start - run.base)
                edits.append((range, String(repeating: Marker.quote.text, count: line.indent - run.base + 1)))
            }
        }
        var paragraphs = Array(ns.paragraphs())
        if trailing != nil, s.lastParagraphStart == ns.length { paragraphs.append(NSRange(location: ns.length, length: 0)) }
        for para in paragraphs {
            let prefix = LineParser.parse(s, paragraphRange: para)
            if prefix.heading > 0 {
                edits.append((NSRange(location: prefix.contentStart, length: 0), String(repeating: "#", count: prefix.heading) + " "))
            }
            if let marker = prefix.marker, let range = prefix.markerRange {
                switch marker {
                case .bullet: edits.append((range, "- "))
                case .unchecked: edits.append((range, "- [ ] "))
                case .checked: edits.append((range, "- [x] "))
                // A quote line kept beside the text gets its "> " (a nested one got all of its own above).
                case .quote: if range.length == 0, !nested.contains(prefix.start) { edits.append((range, Marker.quote.text)) }
                case .numbered:
                    // An item copied out of the editor keeps its number there; otherwise it's counted in `s`.
                    let number = (prefix.start < s.length ? s.attribute(.stNumlistNumber, at: prefix.start, effectiveRange: nil) as? Int : nil)
                        ?? numbers[prefix.start]?.number
                    edits.append((range, "\(max(1, number ?? 1)). "))
                }
            }
        }
        edits.sort { $0.0.location < $1.0.location }
        for (range, text) in edits.reversed() {
            let attrs = range.location < out.length ? out.attributes(at: range.location, effectiveRange: nil) : [:]
            out.replaceCharacters(in: range, with: NSAttributedString(string: text, attributes: attrs))
        }
        return out
    }

    // MARK: Export

    /// The whole note as a Markdown text file: lists, headings, code, bold, italic,
    /// strikethrough (`~~…~~`), highlights (`==…==`), links as `[title](address)`, widgets as their names and tables as
    /// Markdown tables. Images are left out. Collapsed paragraphs are written out in full.
    static func markdown(for note: Note) -> String {
        let s = attributedString(text: note.text, bold: note.bold, italic: note.italic, strikethrough: note.strikethrough,
                                 highlights: note.highlights,
                                 links: note.links, images: note.images, widgets: note.widgets, tables: note.tables,
                                 stamps: note.stamps, tags: note.tagObjects)
        apply(note.styles, to: s)
        SmartChecklists.apply(note.checklist, to: s)
        // Links to headings in this note go to them by their Markdown names.
        let local = HeadingLinks.localizingLinks(expandingTags(s), noteID: note.id, headings: HeadingLinks.headings(of: note))
        var text = markdownExport(flatteningChips(forOtherApps(emphasizing(local))), trailing: s.trailingLineStyle).string
        if !text.isEmpty, !text.hasSuffix("\n") { text += "\n" }
        return text
    }

    /// Writes highlights as `==` around the text they cover (and nothing else), for plain text
    /// in other apps, which gets bold and italic from the rich text alongside it.
    static func markingHighlights(_ s: NSAttributedString) -> NSAttributedString {
        emphasizing(s, marks: [(.stHighlight, "==")])
    }

    /// Writes highlights, bold, italic and strikethrough as `==`, `**`, `*` and `~~` around the
    /// text they cover, line by line (Markdown emphasis can't span lines), keeping list markers,
    /// heading marks and the spaces at either end of a run outside the marks. Highlights go outermost.
    static func emphasizing(_ s: NSAttributedString,
                            marks: [(NSAttributedString.Key, String)] = [(.stHighlight, "=="), (.stBold, "**"), (.stItalic, "*"),
                                                                  (.stStrikethrough, "~~")])
        -> NSAttributedString {
        let ns = s.string as NSString
        var inserts: [(Int, String)] = []
        for para in ns.paragraphs() {
            let prefix = LineParser.parse(s, paragraphRange: para)
            inserts += emphasisMarks(s, marks: marks, from: prefix.contentStart, to: prefix.contentEnd)
        }
        guard !inserts.isEmpty else { return s }
        let out = NSMutableAttributedString(attributedString: s)
        for (index, text) in inserts.reversed() {
            var attrs = index < out.length ? out.attributes(at: index, effectiveRange: nil) : [:]
            attrs[.attachment] = nil
            out.insert(NSAttributedString(string: text, attributes: attrs), at: index)
        }
        return out
    }

    /// A table cell's text with its highlights, bold, italic and strikethrough written as `==`,
    /// `**`, `*` and `~~`. Code is never highlighted or struck through, so those marks stay off it.
    static func emphasizedCell(_ s: NSAttributedString) -> String {
        let out = NSMutableString(string: s.string)
        let marked = NSMutableAttributedString(attributedString: s)
        let ns = s.string as NSString
        for span in CodeParser.inlineSpans(ns, in: NSRange(location: 0, length: ns.length)) {
            marked.removeAttribute(.stHighlight, range: span)
            marked.removeAttribute(.stStrikethrough, range: span)
        }
        for (index, text) in emphasisMarks(marked, marks: [(.stHighlight, "=="), (.stBold, "**"), (.stItalic, "*"),
                                                           (.stStrikethrough, "~~")],
                                           from: 0, to: s.length).reversed() { out.insert(text, at: index) }
        return out as String
    }

    /// Where the marks (such as `**` and `*`) go for the formatting between `start` and `end`,
    /// which is all on one line. Marks open only on a word, never on a space, so they hug the text.
    private static func emphasisMarks(_ s: NSAttributedString, marks: [(NSAttributedString.Key, String)],
                                      from start: Int, to end: Int) -> [(Int, String)] {
        guard start < end else { return [] }
        let none = [Bool](repeating: false, count: marks.count)
        let ns = s.string as NSString
        var inserts: [(Int, String)] = []
        // Which marks each character has. Spaces take what both sides share, so marks hug words.
        var flags: [[Bool]] = []
        for i in start..<end {
            let attachment = s.attribute(.attachment, at: i, effectiveRange: nil)
            if attachment != nil && !(attachment is LinkChipAttachment) {
                flags.append(none)
            } else {
                flags.append(marks.map { s.attribute($0.0, at: i, effectiveRange: nil) != nil })
            }
        }
        let isSpace = (start..<end).map { i -> Bool in
            let c = ns.character(at: i)
            return c == 0x20 || c == 0x09 || c == 0xA0 || c == 0x2028
        }
        for i in flags.indices where isSpace[i] {
            let before = flags[..<i].indices.last { !isSpace[$0] }.map { flags[$0] } ?? none
            let after = flags[(i + 1)...].indices.first { !isSpace[$0] }.map { flags[$0] } ?? none
            flags[i] = zip(before, after).map { $0 && $1 }
        }
        // Opens and closes marks at each change, closing in the reverse of the order opened.
        var open: [String] = []
        func transition(at index: Int, to next: [Bool], opening: Bool) {
            var text = ""
            let want = zip(next, marks.map(\.1)).map { ($0, $1) }
            // Close down to the first open mark that should no longer be open.
            if let firstWrong = open.firstIndex(where: { mark in !(want.first { $0.1 == mark }!.0) }) {
                for mark in open[firstWrong...].reversed() { text += mark }
                open.removeSubrange(firstWrong...)
            }
            for (on, mark) in want where opening && on && !open.contains(mark) {
                text += mark
                open.append(mark)
            }
            if !text.isEmpty { inserts.append((index, text)) }
        }
        for (offset, f) in flags.enumerated() {
            transition(at: start + offset, to: f, opening: !isSpace[offset])
        }
        transition(at: end, to: none, opening: false)
        return inserts
    }

    static func rtfData(for s: NSAttributedString, fontSize: CGFloat) -> Data? {
        let style = NoteStyle(fontSize: fontSize)
        let out = NSMutableAttributedString(string: s.string)
        s.enumerateAttributes(in: NSRange(location: 0, length: s.length), options: []) { attrs, range, _ in
            out.addAttribute(.font, value: style.font(bold: attrs[.stBold] != nil, italic: attrs[.stItalic] != nil), range: range)
            if attrs[.stStrikethrough] != nil {
                out.addAttribute(.strikethroughStyle, value: NSUnderlineStyle.single.rawValue, range: range)
            }
            if let link = attrs[.link] { out.addAttribute(.link, value: link, range: range) }
            // Highlights are the one color that goes along, as a background behind the text.
            if let raw = attrs[.stHighlight] as? String, let color = HighlightColor(rawValue: raw),
               !(s.string as NSString).substring(with: range).allSatisfy(\.isNewline) {
                out.addAttribute(.backgroundColor, value: color.richTextColor, range: range)
            }
        }
        return out.rtf(from: NSRange(location: 0, length: out.length),
                       documentAttributes: [.documentType: NSAttributedString.DocumentType.rtf])
    }

    static func read(from pboard: NSPasteboard, type: NSPasteboard.PasteboardType) -> NSMutableAttributedString? {
        if type == noteFragmentType, let data = pboard.data(forType: noteFragmentType),
           let note = try? JSONDecoder().decode(Note.self, from: data) {
            let s = attributedString(note)
            // A pasted item and its copy belong to each other, not to the ones they were copied from.
            SmartChecklists.renewingIDs(s)
            return s
        }
        var source: NSAttributedString?
        if type == .rtf, let data = pboard.data(forType: .rtf) {
            source = NSAttributedString(rtf: data, documentAttributes: nil)
        } else if type == .rtfd, let data = pboard.data(forType: .rtfd) {
            source = NSAttributedString(rtfd: data, documentAttributes: nil)
        }
        if source == nil, let string = pboard.string(forType: .string) {
            source = NSAttributedString(string: string)
        }
        return source.map(sanitized)
    }

    /// Keeps only characters, bold, italic and strikethrough; normalizes newlines and drops attachments.
    static func sanitized(_ source: NSAttributedString) -> NSMutableAttributedString {
        let out = NSMutableAttributedString(string: source.string)
        source.enumerateAttributes(in: NSRange(location: 0, length: source.length), options: []) { attrs, range, _ in
            var bold = attrs[.stBold] != nil
            var italic = attrs[.stItalic] != nil
            if let font = attrs[.font] as? NSFont {
                let traits = font.fontDescriptor.symbolicTraits
                bold = bold || traits.contains(.bold) || isHeavy(font)
                italic = italic || traits.contains(.italic)
            }
            if bold { out.addAttribute(.stBold, value: true, range: range) }
            if italic { out.addAttribute(.stItalic, value: true, range: range) }
            let struck = (attrs[.strikethroughStyle] as? Int).map { $0 != 0 } ?? false
            if struck || attrs[.stStrikethrough] != nil { out.addAttribute(.stStrikethrough, value: true, range: range) }
        }
        let text = out.mutableString
        for (target, replacement) in [("\r\n", "\n"), ("\r", "\n"), ("\u{2028}", "\n"), ("\u{2029}", "\n"),
                                      ("\u{FFFC}", ""), ("\u{0}", "")] {
            text.replaceOccurrences(of: target, with: replacement, options: [.literal],
                                    range: NSRange(location: 0, length: text.length))
        }
        return out
    }

    /// `==text==`, as some Markdown editors write highlighted text: two equals signs on either
    /// side, hugging the text, all on one line, and not part of a longer run of `=`.
    static let highlightPattern = try! NSRegularExpression(pattern: #"(?<![=\\])==(?=[^\s=])([^\n]*?[^\s=\\])==(?!=)"#)

    /// Turns `==text==` into highlighted text (in the default color), e.g. in pasted text.
    /// Code is left as it is.
    static func makeHighlights(in s: NSMutableAttributedString) {
        let ns = s.string as NSString
        let code = CodeParser.fencedBlocks(s) + ns.paragraphs().flatMap {
            CodeParser.inlineSpans(ns, in: LineParser.parse(s, paragraphRange: $0).contentRange)
        }
        let matches = highlightPattern.matches(in: s.string, range: NSRange(location: 0, length: ns.length))
        for match in matches.reversed() where !code.contains(where: { NSIntersectionRange($0, match.range).length > 0 }) {
            let inner = match.range(at: 1)
            s.addAttribute(.stHighlight, value: HighlightColor.yellow.rawValue, range: inner)
            s.deleteCharacters(in: NSRange(location: NSMaxRange(inner), length: 2))
            s.deleteCharacters(in: NSRange(location: match.range.location, length: 2))
        }
    }

    /// Turns pasted web addresses into chips: a paste that is only an address, and any
    /// Markdown links `[title](https://…)`. Returns the chips made, so their pages can be looked up.
    @discardableResult
    static func makeChips(in s: NSMutableAttributedString) -> [LinkChip] {
        if let url = LinkChip.webURL(in: s.string) {
            let chip = LinkChip(url: url.absoluteString)
            let attrs = s.length > 0 ? s.attributes(at: 0, effectiveRange: nil) : [:]
            s.setAttributedString(LinkChipAttachment.string(for: chip, attributes: attrs))
            return [chip]
        }
        let trimmed = s.string.trimmingCharacters(in: .whitespacesAndNewlines)
        if NoteLinkTarget(trimmed) != nil {
            let attrs = s.length > 0 ? s.attributes(at: 0, effectiveRange: nil) : [:]
            s.setAttributedString(LinkChipAttachment.string(for: LinkChip(url: trimmed), attributes: attrs))
            return []
        }
        var chips: [LinkChip] = []
        let matches = LinkChip.markdownPattern.matches(in: s.string, range: NSRange(location: 0, length: s.length))
        for match in matches.reversed() {
            let ns = s.string as NSString
            let url = ns.substring(with: match.range(at: 2))
            var title = ns.substring(with: match.range(at: 1))
            // A link to a note or heading titled just what it links to keeps following it.
            if let target = NoteLinkTarget(url), NoteTextView.noteLinks?.title(for: target) == title { title = "" }
            let chip = LinkChip(url: url, title: title)
            let attrs = s.attributes(at: match.range.location, effectiveRange: nil)
            s.replaceCharacters(in: match.range, with: LinkChipAttachment.string(for: chip, attributes: attrs))
            chips.insert(chip, at: 0)
        }
        return chips
    }

    private static func isHeavy(_ font: NSFont) -> Bool {
        let traits = font.fontDescriptor.object(forKey: .traits) as? [NSFontDescriptor.TraitKey: Any]
        let weight = (traits?[.weight] as? NSNumber)?.doubleValue ?? 0
        return weight >= Double(NSFont.Weight.semibold.rawValue) - 0.01
    }

    enum FirstLineMode { case convert, strip, keep }

    private static let checkboxPattern = try! NSRegularExpression(
        pattern: #"^([ \t]*)(?:[-*+•◦▪‣⁃]\s+)?\[([ xX])\][ \t]+"#)
    private static let bulletPattern = try! NSRegularExpression(
        pattern: #"^([ \t]*)[-*+•◦▪‣⁃][ \t]+"#)
    private static let orderedPattern = try! NSRegularExpression(
        pattern: #"^([ \t]*)\d{1,9}[.)][ \t]+"#)

    /// ">", "> > " and the like: a Markdown quote, as deep as it has ">"s.
    private static let quotePattern = try! NSRegularExpression(
        pattern: #"^([ \t]*)((?:>[ \t]?)+)"#)

    /// Turns Markdown-ish list lines ("- item", "* item", "- [ ] task", "1. step") into note
    /// markers, converting leading spaces to indentation levels, and Markdown quotes (">quote",
    /// "> > nested") into quote lines, each ">" after the first nesting one level deeper.
    /// Lines in fenced code are left alone. A numbered marker gets its item once it's in the
    /// note (see `NumberedLists.attachMissing`).
    static func normalizeLists(_ s: NSMutableAttributedString, firstLine: FirstLineMode) {
        let ns = s.string as NSString
        struct Match { var range: NSRange; var whitespace: String; var marker: Marker; var line: Int; var nesting = 0 }
        var matches: [Match] = []
        var loc = 0
        var lineNumber = 0
        let isCode = QuoteParser.codeTest(s)
        while loc < ns.length || (loc == 0 && ns.length == 0) {
            let para = ns.paragraphRange(for: NSRange(location: loc, length: 0))
            let prefix = LineParser.parse(s, paragraphRange: para)
            let line = ns.substring(with: NSRange(location: para.location, length: prefix.contentEnd - para.location))
            let lineRange = NSRange(location: 0, length: (line as NSString).length)
            if ns.length > 0, isCode(para.location) {
                // Code stays exactly as it is.
            } else if let m = quotePattern.firstMatch(in: line, range: lineRange) {
                let marks = (line as NSString).substring(with: m.range(at: 2)).filter { $0 == ">" }.count
                matches.append(Match(range: NSRange(location: para.location, length: m.range.length),
                                     whitespace: (line as NSString).substring(with: m.range(at: 1)),
                                     marker: .quote, line: lineNumber, nesting: marks - 1))
            } else if let m = checkboxPattern.firstMatch(in: line, range: lineRange) {
                let mark = (line as NSString).substring(with: m.range(at: 2)) == " " ? Marker.unchecked : .checked
                matches.append(Match(range: NSRange(location: para.location, length: m.range.length),
                                     whitespace: (line as NSString).substring(with: m.range(at: 1)),
                                     marker: mark, line: lineNumber))
            } else if let m = bulletPattern.firstMatch(in: line, range: lineRange) {
                matches.append(Match(range: NSRange(location: para.location, length: m.range.length),
                                     whitespace: (line as NSString).substring(with: m.range(at: 1)),
                                     marker: .bullet, line: lineNumber))
            } else if let m = orderedPattern.firstMatch(in: line, range: lineRange) {
                matches.append(Match(range: NSRange(location: para.location, length: m.range.length),
                                     whitespace: (line as NSString).substring(with: m.range(at: 1)),
                                     marker: .numbered, line: lineNumber))
            }
            lineNumber += 1
            guard NSMaxRange(para) > loc else { break }
            loc = NSMaxRange(para)
        }
        guard !matches.isEmpty else { return }

        let spaceCounts = matches.map { $0.whitespace.filter { $0 == " " }.count }.filter { $0 > 0 }
        let unit = max(2, min(4, spaceCounts.min() ?? 4))

        for match in matches.reversed() {
            if match.line == 0 && firstLine == .keep { continue }
            let replacement: String
            if match.line == 0 && firstLine == .strip {
                replacement = ""
            } else {
                let tabs = match.whitespace.filter { $0 == "\t" }.count
                let spaces = match.whitespace.filter { $0 == " " }.count
                let level = min(LineParser.maxIndent, tabs + spaces / unit + match.nesting)
                replacement = String(repeating: "\t", count: level) + match.marker.text
            }
            let attrs = match.range.length > 0 ? s.attributes(at: match.range.location, effectiveRange: nil) : [:]
            s.replaceCharacters(in: match.range, with: NSAttributedString(string: replacement, attributes: attrs))
        }
    }
}
