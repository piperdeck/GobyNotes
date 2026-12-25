import AppKit
import GobyCore
import GobyRust

/// A note as an HTML document, for HTML and PDF export. The HTML says what each part of the note
/// is (headings, lists, checkboxes, quotes, code, tables, widgets…) and leaves how it looks to
/// two stylesheets: Goby's own (`ExportStyles.base`), then the user's (`ExportStyles.userCSS`).
/// The structure it writes is set out at the top of the user's stylesheet.
enum NoteHTML {
    /// The whole note as a standalone HTML page, with `stylesheets` embedded in order and images
    /// embedded as data URLs.
    @MainActor
    static func document(for note: Note, stylesheets: [String]) -> String {
        let palette = NotePalette.hex(note.color).0
        var out = "<!DOCTYPE html>\n<html lang=\"\(escape(Locale.current.language.languageCode?.identifier ?? "en"))\""
        out += " style=\"--note-color: \(cssColor(palette));\">\n<head>\n<meta charset=\"utf-8\">\n"
        out += "<meta name=\"generator\" content=\"Goby\">\n"
        out += "<title>\(escape(note.title.isEmpty ? "Note" : note.title))</title>\n"
        for (i, css) in stylesheets.enumerated() {
            out += "<style id=\"\(i == 0 ? "goby" : "user-\(i)")\">\n\(css.replacingOccurrences(of: "</style", with: "<\\/style"))\n</style>\n"
        }
        out += "</head>\n<body>\n\(body(for: note))</body>\n</html>\n"
        return out
    }

    /// The note itself: an `<article class="note">` holding its contents.
    @MainActor
    static func body(for note: Note) -> String {
        let renderer = Renderer(note: note)
        var out = "<article class=\"note\" data-color=\"\(note.color.rawValue)\" data-font=\"\(note.font.rawValue)\">\n"
        let custom = note.customTitle.trimmingCharacters(in: .whitespacesAndNewlines)
        if !custom.isEmpty { out += "<header class=\"note-title\">\(escape(custom))</header>\n" }
        out += renderer.render()
        out += "</article>\n"
        return out
    }

    static func escape(_ s: String) -> String {
        var out = ""
        out.reserveCapacity(s.utf16.count)
        for c in s.unicodeScalars {
            switch c {
            case "&": out += "&amp;"
            case "<": out += "&lt;"
            case ">": out += "&gt;"
            case "\"": out += "&quot;"
            default: out.unicodeScalars.append(c)
            }
        }
        return out
    }

    static func cssColor(_ hex: UInt32) -> String { String(format: "#%06X", hex) }

    // MARK: - Blocks

    /// One line of the note, or a run of lines that go together (a code block, a quote).
    fileprivate struct Block {
        enum Kind {
            case blank
            case paragraph
            case heading(Int)
            case bullet, unchecked, checked
            case numbered(NumberedLists.Item?)
            /// A fenced code block: every line from its opening fence through its closing one.
            case code([LinePrefix])
            /// Consecutive quote lines.
            case quote(QuoteRun)
            case table(TableContent)
            case widget(WidgetBlock)
            case image(ImageBlock)
            case done
        }

        var kind: Kind
        var line: LinePrefix
        var indent: Int { line.indent }

        var listFamily: String? {
            switch kind {
            case .bullet, .unchecked, .checked: return "ul"
            case .numbered: return "ol"
            default: return nil
            }
        }

        var isBlank: Bool { if case .blank = kind { return true } else { return false } }
    }

    @MainActor
    fileprivate final class Renderer {
        let s: NSAttributedString
        /// Its structure, from the core.
        let core: OpenNote
        let ns: NSString
        let headings: [Int: NoteHeading]
        let answers: [Int: String]
        /// Each numbered item, by its paragraph's start.
        let numbered: [Int: NumberedLists.Item]
        let widgetValues: [Int: String]
        let detector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue)

        /// Each table, by where it is, for sums that look in tables.
        static func tableCells(in s: NSAttributedString) -> [Int: TableContent] {
            var cells: [Int: TableContent] = [:]
            s.enumerateAttribute(.attachment, in: NSRange(location: 0, length: s.length), options: []) { value, range, _ in
                guard let table = value as? TableAttachment else { return }
                cells[range.location] = table.block.content
            }
            return cells
        }

        init(note: Note) {
            let s = NoteDocument.attributedString(text: note.text, bold: note.bold, italic: note.italic,
                                                  strikethrough: note.strikethrough, highlights: note.highlights,
                                                  links: note.links, images: note.images, widgets: note.widgets,
                                                  tables: note.tables, stamps: note.stamps, tags: note.tagObjects)
            NoteDocument.apply(note.styles, to: s)
            SmartChecklists.apply(note.checklist, to: s)
            let headingList = HeadingLinks.headings(of: note)
            self.s = HeadingLinks.localizingLinks(s, noteID: note.id, headings: headingList)
            core = self.s.coreNote
            numbered = core.numberedItems()
            ns = s.string as NSString
            headings = Dictionary(headingList.map { ($0.location, $0) }, uniquingKeysWith: { a, _ in a })

            let found = s.attachments(WidgetAttachment.self).map { ($0.location, $0.attachment.block) }
            let results = WidgetEngine.evaluate(core, widgets: found.map {
                WidgetEngine.Widget(location: $0.0, kind: $0.1.kind, direction: $0.1.direction,
                                    count: $0.1.count, math: $0.1.math, sum: $0.1.sum, json: $0.1.json)
            }, tables: Self.tableCells(in: s).mapValues(\.cells), headingCells: Self.tableCells(in: s).mapValues(\.headingCells), folded: FoldParser.merged(core.foldSections(of: s.foldedParagraphs).map(\.hidden)))
            widgetValues = results.values
            answers = Dictionary(results.answers.map { ($0.location, $0.text) }, uniquingKeysWith: { a, _ in a })
        }

        func render() -> String {
            renderBlocks(blocks()[...], parentIndent: -1)
        }

        // MARK: Reading the lines

        func blocks() -> [Block] {
            let fenced = core.fencedRanges
            var out: [Block] = []
            var loc = 0
            while loc < ns.length {
                let para = ns.paragraphRange(for: NSRange(location: loc, length: 0))
                let prefix = LineParser.parse(s, paragraphRange: para)
                if let block = fenced.first(where: { $0.location == para.location }) {
                    var lines: [LinePrefix] = []
                    var l = block.location
                    while l < NSMaxRange(block) {
                        let p = ns.paragraphRange(for: NSRange(location: l, length: 0))
                        lines.append(LineParser.parse(s, paragraphRange: p).droppingQuote)
                        l = NSMaxRange(p)
                    }
                    out.append(Block(kind: .code(lines), line: prefix.droppingQuote))
                    loc = NSMaxRange(block)
                    continue
                }
                if prefix.isQuote, let run = core.quoteRuns(touching: NSRange(location: para.location, length: 0), in: s)
                    .first(where: { $0.lines.first?.start == para.location }) {
                    var line = prefix
                    line.indent = run.base
                    out.append(Block(kind: .quote(run), line: line))
                    loc = NSMaxRange(run.lines.last!.paragraphRange)
                    continue
                }
                out.append(Block(kind: kind(of: prefix), line: prefix))
                loc = NSMaxRange(para)
            }
            return out
        }

        private func kind(of prefix: LinePrefix) -> Block.Kind {
            switch prefix.marker {
            case .bullet: return .bullet
            case .unchecked: return .unchecked
            case .checked: return .checked
            case .numbered:
                return .numbered(numbered[prefix.start])
            case .quote, nil: break
            }
            let content = prefix.contentRange
            if content.length == 0 { return .blank }
            if ns.substring(with: content).trimmingCharacters(in: .whitespaces).isEmpty { return .blank }
            if content.length == 1, ns.character(at: content.location) == 0xFFFC {
                switch s.attribute(.attachment, at: content.location, effectiveRange: nil) {
                case let table as TableAttachment: return .table(table.block.content)
                case let widget as WidgetAttachment: return .widget(widget.block)
                case let image as ImageAttachment: return .image(image.block)
                case is DoneAttachment: return .done
                default: break
                }
            }
            let level = HeadingParser.level(ns, prefix)
            return level > 0 ? .heading(level) : .paragraph
        }

        // MARK: Nesting

        /// Renders blocks that sit under a parent indented `parentIndent` (−1 at the top). Each
        /// block holds the blocks after it that are indented further, up to the next that isn't.
        /// Neighbouring list items of one kind share a list.
        func renderBlocks(_ blocks: ArraySlice<Block>, parentIndent: Int) -> String {
            var out = ""
            var i = blocks.startIndex
            var openList: String?
            func closeList() {
                if let list = openList { out += "</\(list)>\n" }
                openList = nil
            }
            while i < blocks.endIndex {
                let block = blocks[i]
                var j = i + 1
                while j < blocks.endIndex, !blocks[j].isBlank, blocks[j].indent > block.indent { j += 1 }
                let children = blocks[(i + 1)..<j]
                // Indentation with nothing above it to hang from.
                let extra = block.indent - parentIndent - 1
                if block.isBlank {
                    closeList()
                } else if let family = block.listFamily {
                    if openList != family {
                        closeList()
                        let cls = family == "ol" ? "list numbered" : "list"
                        out += "<\(family) class=\"\(cls)\"\(indentAttribute(extra))>\n"
                        openList = family
                    }
                    out += listItem(block)
                    if !children.isEmpty { out += "\n" + renderBlocks(children, parentIndent: block.indent) }
                    out += "</li>\n"
                } else {
                    closeList()
                    out += element(block, extra: extra)
                    if !children.isEmpty {
                        out += "<div class=\"indented\">\n" + renderBlocks(children, parentIndent: block.indent) + "</div>\n"
                    }
                }
                i = j
            }
            closeList()
            return out
        }

        private func indentAttribute(_ extra: Int) -> String {
            extra > 0 ? " data-indent=\"\(extra)\" style=\"--indent: \(extra);\"" : ""
        }

        private func listItem(_ block: Block) -> String {
            let text = inline(block.line.contentRange)
            switch block.kind {
            case .bullet:
                return "<li class=\"bullet\">\(text)"
            case .unchecked, .checked:
                let checked: Bool = { if case .checked = block.kind { return true } else { return false } }()
                return "<li class=\"task\(checked ? " checked" : "")\"><span class=\"checkbox\" aria-hidden=\"true\"></span>"
                    + "<span class=\"task-text\">\(text)</span>"
            case .numbered(let item):
                var shape = ""
                if let p = item?.format.punctuation, p == .circle || p == .square { shape = " " + p.rawValue }
                let number = item?.number ?? 1
                let label = item?.label ?? "\(number)."
                return "<li class=\"numbered-item\" value=\"\(number)\"><span class=\"marker\(shape)\">\(escape(label))</span>"
                    + "<span class=\"item-text\">\(text)</span>"
            default:
                return "<li>\(text)"
            }
        }

        private func element(_ block: Block, extra: Int) -> String {
            let indent = indentAttribute(extra)
            switch block.kind {
            case .blank, .bullet, .unchecked, .checked, .numbered:
                return ""
            case .paragraph:
                return "<p\(indent)>\(inline(block.line.contentRange))</p>\n"
            case .heading(let level):
                let content = block.line.contentRange
                let id = headings[block.line.start].map { " id=\"\(escape($0.slug))\"" } ?? ""
                return "<h\(level)\(id)\(indent)>\(inline(content))</h\(level)>\n"
            case .code(let lines):
                return codeBlock(lines, indent: indent)
            case .quote(let run):
                return quote(run.lines[...], level: run.base, indent: indent)
            case .table(let content):
                return table(content, indent: indent)
            case .widget(let widget):
                return self.widget(widget, at: block.line.contentStart, indent: indent)
            case .image(let image):
                return figure(image, extra: extra)
            case .done:
                return "<p class=\"done-header\"\(indent)>Done</p>\n"
            }
        }

        // MARK: Kinds of block

        private func codeBlock(_ lines: [LinePrefix], indent: String) -> String {
            guard let open = lines.first else { return "" }
            let fence = ns.substring(with: open.contentRange)
            let language = fence.dropFirst(3).trimmingCharacters(in: .whitespaces)
            let body = lines.dropFirst().dropLast().map { line -> String in
                // Lines keep any indentation beyond the fence's.
                let start = line.start + min(line.indent, open.indent)
                return plain(NSRange(location: start, length: max(0, line.contentEnd - start)))
            }
            let lang = language.isEmpty ? "" : " data-language=\"\(escape(language))\""
            let code = language.isEmpty ? "<code>" : "<code class=\"language-\(escape(language))\">"
            return "<pre class=\"code-block\"\(lang)\(indent)>\(code)\(body.joined(separator: "\n"))</code></pre>\n"
        }

        /// Quote lines; a line indented deeper than the quote it's in is quoted inside it.
        private func quote(_ lines: ArraySlice<LinePrefix>, level: Int, indent: String = "") -> String {
            var out = "<blockquote\(indent)>\n"
            var i = lines.startIndex
            while i < lines.endIndex {
                if lines[i].indent > level {
                    var j = i
                    while j < lines.endIndex, lines[j].indent > level { j += 1 }
                    out += quote(lines[i..<j], level: level + 1)
                    i = j
                } else {
                    let line = lines[i]
                    if !line.isContentEmpty { out += "<p>\(inline(line.contentRange))</p>\n" }
                    i += 1
                }
            }
            return out + "</blockquote>\n"
        }

        private func table(_ content: TableContent, indent: String) -> String {
            var out = "<table class=\"table\"\(indent)>\n"
            for row in 0..<content.rowCount {
                if row == 0 { out += "<thead>\n" } else if row == 1 { out += "<tbody>\n" }
                out += "<tr>"
                let cellTag = row == 0 ? "th" : "td"
                for column in 0..<content.columnCount {
                    let style = content.styles[row][column].stored
                    let isTask = style.marker?.isCheckbox == true && content.image(row: row, column: column) == nil
                    out += isTask ? "<\(cellTag) class=\"task\(style.marker == .checked ? " checked" : "")\"><span class=\"checkbox\" aria-hidden=\"true\"></span>" : "<\(cellTag)>"
                    if row < content.images.count, column < content.images[row].count, let image = content.images[row][column] {
                        out += imageTag(image.block, cls: "cell-image")
                    } else {
                        let text = cellText(content.attributedText(row: row, column: column))
                        out += style.heading > 0 ? "<strong>\(text)</strong>" : isTask ? "<span class=\"task-text\">\(text)</span>" : text
                    }
                    out += "</\(cellTag)>"
                }
                out += "</tr>\n"
                if row == 0 { out += "</thead>\n" }
            }
            if content.rowCount > 1 { out += "</tbody>\n" }
            return out + "</table>\n"
        }

        private func cellText(_ cell: NSAttributedString) -> String {
            let renderer = InlineRenderer(s: cell, answers: [:], detector: detector)
            return renderer.render(NSRange(location: 0, length: cell.length))
        }

        private func widget(_ widget: WidgetBlock, at location: Int, indent: String) -> String {
            let value = widgetValues[location] ?? ""
            let attrs = "class=\"widget \(widget.kind.name)\" data-direction=\"\(widget.direction.rawValue)\""
            switch widget.kind {
            case .hr:
                return "<hr\(indent)>\n"
            case .sum:
                return "<div \(attrs)\(indent)><span class=\"label\">Sum</span> "
                    + "<span class=\"value\">\(escape(value.isEmpty ? "0" : value))</span></div>\n"
            case .count:
                return "<div \(attrs)\(indent)><span class=\"label\">Count</span> <span class=\"unit\">\(escape(widget.count.unit))</span> "
                    + "<span class=\"value\">\(escape(value.isEmpty ? "0" : value))</span></div>\n"
            case .math:
                return "<div \(attrs)\(indent)><span class=\"label\">Math</span></div>\n"
            case .end:
                return "<div \(attrs)\(indent)><span class=\"label\">end</span></div>\n"
            case .paste:
                return "<div \(attrs)\(indent)><span class=\"label\">Paste</span></div>\n"
            case .numlist:
                return ""
            case .toc:
                // A list of links to the note's headings, indented by level.
                let listed = headings.values.sorted { $0.location < $1.location }
                let base = listed.map(\.level).min() ?? 1
                var out = "<nav \(attrs)\(indent)><ul>\n"
                for heading in listed {
                    out += "<li class=\"level-\(heading.level - base + 1)\"><a href=\"#\(escape(heading.slug))\">\(escape(heading.text))</a></li>\n"
                }
                return out + "</ul></nav>\n"
            case .checklist:
                // Every item, in the list's order.
                guard let items = widget.items else { return "" }
                return "<div class=\"widget checklist\"\(indent)>\n" + Renderer(note: items).render() + "</div>\n"
            case .unknown:
                return "<div \(attrs)\(indent)><span class=\"label\">Unknown Widget: \(escape(widget.name))</span></div>\n"
            }
        }

        private func figure(_ image: ImageBlock, extra: Int) -> String {
            var style: [String] = []
            if extra > 0 { style.append("--indent: \(extra);") }
            if let width = image.maxWidth { style.append("--max-width: \(Int(width.rounded()))px;") }
            let indentData = extra > 0 ? " data-indent=\"\(extra)\"" : ""
            let styleAttr = style.isEmpty ? "" : " style=\"\(style.joined(separator: " "))\""
            return "<figure class=\"image \(image.alignment.rawValue)\"\(indentData)\(styleAttr)>\(imageTag(image, cls: nil))</figure>\n"
        }

        // MARK: Text

        func inline(_ range: NSRange) -> String {
            InlineRenderer(s: s, answers: answers, detector: detector).render(range)
        }

        /// Text as it is, for code: only attachments are spelled out.
        func plain(_ range: NSRange) -> String {
            var out = ""
            var run = range.location
            for i in range.location..<NSMaxRange(range) where ns.character(at: i) == 0xFFFC {
                out += escape(ns.substring(with: NSRange(location: run, length: i - run)))
                out += escape(attachmentText(s.attribute(.attachment, at: i, effectiveRange: nil)))
                run = i + 1
            }
            return out + escape(ns.substring(with: NSRange(location: run, length: NSMaxRange(range) - run)))
        }
    }

    // MARK: - Inline text

    /// Bold, italic, strikethrough, highlights, inline code, links, tags, date stamps and math
    /// answers within one line (or one table cell).
    @MainActor
    fileprivate struct InlineRenderer {
        let s: NSAttributedString
        let answers: [Int: String]
        let detector: NSDataDetector?
        var ns: NSString { s.string as NSString }

        init(s: NSAttributedString, answers: [Int: String], detector: NSDataDetector?) {
            self.s = s
            self.answers = answers
            self.detector = detector
        }

        func render(_ range: NSRange) -> String {
            guard range.length > 0 else { return "" }
            let code = CodeParser.inlineSpans(ns, in: range)
            // Web addresses written out, outside code, and not running through chips.
            let urls = (detector?.matches(in: s.string, range: range) ?? []).filter { match in
                match.url != nil && !code.contains { NSIntersectionRange($0, match.range).length > 0 }
                    && ns.substring(with: match.range).utf16.allSatisfy { $0 != 0xFFFC }
            }
            enum Piece { case code(NSRange), url(NSRange, URL) }
            var pieces: [(NSRange, Piece)] = code.map { ($0, .code($0)) }
            pieces += urls.map { ($0.range, .url($0.range, $0.url!)) }
            pieces.sort { $0.0.location < $1.0.location }

            var out = ""
            var loc = range.location
            for (pieceRange, piece) in pieces where pieceRange.location >= loc {
                out += formatted(NSRange(location: loc, length: pieceRange.location - loc))
                switch piece {
                case .code(let r):
                    out += "<code>" + codeText(r) + "</code>"
                case .url(let r, let url):
                    out += "<a class=\"link url\" href=\"\(escape(url.absoluteString))\">" + formatted(r) + "</a>"
                }
                loc = NSMaxRange(pieceRange)
            }
            out += formatted(NSRange(location: loc, length: NSMaxRange(range) - loc))
            return out
        }

        /// Inline code without its backticks (and the one space Markdown allows inside them).
        private func codeText(_ r: NSRange) -> String {
            var start = r.location, end = NSMaxRange(r)
            while start < end, ns.character(at: start) == 0x60 { start += 1 }
            while end > start, ns.character(at: end - 1) == 0x60 { end -= 1 }
            var text = ns.substring(with: NSRange(location: start, length: end - start))
            if text.count > 1, text.hasPrefix(" "), text.hasSuffix(" ") { text = String(text.dropFirst().dropLast()) }
            return escape(text.replacingOccurrences(of: "\u{FFFC}", with: ""))
        }

        /// Text with its bold, italic, strikethrough and highlights.
        func formatted(_ range: NSRange) -> String {
            guard range.length > 0 else { return "" }
            var out = ""
            var runs: [([NSAttributedString.Key: Any], NSRange)] = []
            s.enumerateAttributes(in: range, options: []) { attrs, run, _ in runs.append((attrs, run)) }
            for (attrs, run) in runs {
                var inner = ""
                var start = run.location
                func flush(to end: Int) {
                    if end > start { inner += escape(ns.substring(with: NSRange(location: start, length: end - start))) }
                }
                for i in run.location..<NSMaxRange(run) {
                    let c = ns.character(at: i)
                    if c == 0xFFFC || c == 0x2028 || answers[i] != nil {
                        flush(to: i)
                        if c == 0xFFFC {
                            inner += attachment(attrs[.attachment])
                        } else if c == 0x2028 {
                            inner += "<br>"
                        } else {
                            inner += escape(ns.substring(with: NSRange(location: i, length: 1)))
                        }
                        if let answer = answers[i] { inner += " <span class=\"math-answer\">\(escape(answer))</span>" }
                        start = i + 1
                    }
                }
                flush(to: NSMaxRange(run))
                out += wrap(inner, attrs)
            }
            return out
        }

        private func wrap(_ inner: String, _ attrs: [NSAttributedString.Key: Any]) -> String {
            guard !inner.isEmpty else { return "" }
            var out = inner
            if attrs[.stItalic] != nil { out = "<em>\(out)</em>" }
            if attrs[.stBold] != nil { out = "<strong>\(out)</strong>" }
            if attrs[.stStrikethrough] != nil { out = "<s>\(out)</s>" }
            if let color = attrs[.stHighlight] as? String {
                out = "<mark class=\"\(escape(HighlightColor(rawValue: color)?.rawValue ?? "yellow"))\">\(out)</mark>"
            }
            return out
        }

        private func attachment(_ value: Any?) -> String {
            switch value {
            case let link as LinkChipAttachment:
                let chip = link.chip
                let kind = chip.url.hasPrefix("#") ? "heading" : NoteLinkTarget(chip.url) != nil ? "note" : "web"
                let title = chip.url.hasPrefix("#") ? chip.title : LinkChip.displayTitle(title: chip.title, url: chip.url)
                var icon = ""
                if kind == "web", let image = chip.icon, let data = pngData(image) {
                    icon = "<img class=\"icon\" alt=\"\" src=\"data:image/png;base64,\(data.base64EncodedString())\">"
                }
                return "<a class=\"link chip \(kind)\" href=\"\(escape(chip.url))\">\(icon)\(escape(title))</a>"
            case let stamp as StampAttachment:
                let iso = ISO8601DateFormatter.string(from: stamp.block.date, timeZone: .current,
                                                      formatOptions: stamp.block.kind.showsTime ? [.withInternetDateTime] : [.withFullDate])
                return "<time class=\"stamp \(stamp.block.kind.name)\" datetime=\"\(iso)\">\(escape(stamp.block.displayText))</time>"
            case let copy as CopyAttachment:
                let source = copy.block.source
                return InlineRenderer(s: source, answers: [:], detector: detector)
                    .render(NSRange(location: 0, length: source.length))
            case let image as ImageAttachment:
                return imageTag(image.block, cls: "inline-image")
            case let widget as WidgetAttachment where widget.block.kind == .paste:
                // In a table cell, as it is on a line of its own.
                return "<span class=\"widget paste\" data-direction=\"\(widget.block.direction.rawValue)\"><span class=\"label\">Paste</span></span>"
            case let widget as WidgetAttachment:
                return "<span class=\"widget \(widget.block.kind.name)\">\(escape(widget.block.shown.value))</span>"
            case let tag as TagAttachment:
                return "<span class=\"tag\">\(escape(tag.text))</span>"
            case is DoneAttachment:
                return "Done"
            default:
                return escape(attachmentText(value))
            }
        }
    }

    // MARK: - Helpers

    fileprivate static func attachmentText(_ value: Any?) -> String {
        switch value {
        case let link as LinkChipAttachment: return LinkChip.displayTitle(title: link.chip.title, url: link.chip.url)
        case let stamp as StampAttachment: return stamp.block.displayText
        case let copy as CopyAttachment: return copy.block.source.string
        case let tag as TagAttachment: return tag.text
        default: return ""
        }
    }

    /// An `<img>` with the image embedded: its own file when it's shown whole, else the part shown.
    @MainActor
    fileprivate static func imageTag(_ image: ImageBlock, cls: String?) -> String {
        let clsAttr = cls.map { " class=\"\($0)\"" } ?? ""
        let background = image.background.map { " data-background=\"\($0.rawValue)\"" } ?? ""
        guard let src = dataURL(for: image) else { return "<span\(clsAttr) data-missing=\"true\"></span>" }
        let size = image.naturalSize
        return "<img\(clsAttr)\(background) alt=\"\" width=\"\(Int(size.width.rounded()))\" height=\"\(Int(size.height.rounded()))\" src=\"\(src)\">"
    }

    @MainActor
    fileprivate static func dataURL(for image: ImageBlock) -> String? {
        let types = ["png": "image/png", "jpg": "image/jpeg", "jpeg": "image/jpeg", "gif": "image/gif", "webp": "image/webp"]
        let url = ImageStore.shared.url(for: image.file)
        if image.crop == nil, let mime = types[url.pathExtension.lowercased()], let data = try? Data(contentsOf: url) {
            return "data:\(mime);base64,\(data.base64EncodedString())"
        }
        guard let shown = image.shownImage, let data = pngData(shown) else { return nil }
        return "data:image/png;base64,\(data.base64EncodedString())"
    }

    fileprivate static func pngData(_ image: NSImage) -> Data? {
        guard let tiff = image.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff) else { return nil }
        return rep.representation(using: .png, properties: [:])
    }
}

