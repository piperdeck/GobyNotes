import AppKit
import SticklerCore

extension TableContent {
    /// Whether the chips, widgets and stamps in `s` are the ones the cell holds.
    func objectsMatch(_ s: NSAttributedString, row: Int, column: Int) -> Bool {
        NoteDocument.links(in: s) == (hasLinks(row: row, column: column) ? links[row][column] : [])
            && NoteDocument.widgets(in: s) == (hasWidgets(row: row, column: column) ? widgets[row][column] : [])
            && NoteDocument.stamps(in: s) == (hasStamps(row: row, column: column) ? stamps[row][column] : [])
    }

    /// A cell's text with each chip as a `LinkChipAttachment`, each widget as a
    /// `WidgetAttachment` and each stamp as a `StampAttachment` (fresh ones, so editing them
    /// doesn't touch the table), and no fonts.
    func attributedCell(row: Int, column: Int) -> NSMutableAttributedString {
        let s = NSMutableAttributedString(string: cells[row][column])
        if hasLinks(row: row, column: column) {
            for link in links[row][column] {
                s.addAttribute(.attachment, value: LinkChipAttachment(LinkChip(cellLink: link)),
                               range: NSRange(location: link.location, length: 1))
            }
        }
        if hasWidgets(row: row, column: column) {
            for widget in widgets[row][column] {
                s.addAttribute(.attachment, value: WidgetAttachment(WidgetBlock(widget)),
                               range: NSRange(location: widget.location, length: 1))
            }
        }
        if hasStamps(row: row, column: column) {
            for stamp in stamps[row][column] {
                s.addAttribute(.attachment, value: StampAttachment(StampBlock(stamp)),
                               range: NSRange(location: stamp.location, length: 1))
            }
        }
        return s
    }

    /// The widgets and stamps in a cell, each as the text it's written as for other apps
    /// (`:paste`, `[2026-11-19 14:30]`), by location.
    private func spelledObjects(row: Int, column: Int) -> [(location: Int, text: String)] {
        (hasWidgets(row: row, column: column) ? widgets[row][column].map { ($0.location, $0.text) } : [])
            + (hasStamps(row: row, column: column) ? stamps[row][column].map { ($0.location, $0.text) } : [])
    }

    /// A cell's text set in its fonts, formatting and chips and all. The chips are fresh ones,
    /// so hovering one doesn't touch the table's layout.
    func displayText(row: Int, column: Int, fonts: CellFonts) -> NSAttributedString {
        CellText.styled(attributedText(row: row, column: column), fonts: fonts.styled(styles[row][column].stored))
    }

    /// Sets a cell's text, formatting and chips from text with `LinkChipAttachment`s in it.
    mutating func setCell(_ s: NSAttributedString, row: Int, column: Int) {
        setText(s, row: row, column: column)
    }

    /// Sets a cell to `text` as it would be pasted into it: an address on its own, or a
    /// Markdown link `[title](https://…)`, becomes a chip, and `[ ] ` or `[x] ` at its start a checkbox. Returns
    /// whether it made any chips.
    @discardableResult
    mutating func setPasted(_ text: String, row: Int, column: Int) -> Bool {
        let box = text.range(of: #"^(- )?\[[ xX]\] "#, options: .regularExpression)
        setCell(TableCellEditor.chipping(box.map { String(text[$0.upperBound...]) } ?? text), row: row, column: column)
        styles[row][column] = box.map { .checklist(checked: text[$0].lowercased().contains("x")) } ?? CellStyle()
        return hasLinks(row: row, column: column)
    }

    /// Sets a cell to pasted formatted text. Text with links in it becomes chips (losing its bold
    /// and italic, which the links' Markdown would have thrown out of line); other text keeps its
    /// formatting, and any chips it already has.
    mutating func setPasted(_ s: NSAttributedString, row: Int, column: Int) {
        if NoteDocument.links(in: s).isEmpty, TableCellEditor.chipping(s.string).containsAttachments {
            setPasted(s.string, row: row, column: column)
        } else {
            setText(s, row: row, column: column)
            styles[row][column] = CellStyle()
        }
    }

    /// Cells read from Markdown (or other text), whose links become chips.
    init(markdownCells rows: [[String]]) {
        self.init(cells: rows)
        for r in cells.indices {
            for c in cells[r].indices { setPasted(cells[r][c], row: r, column: c) }
        }
    }

    /// A cell's text for a Markdown table: bold and italic as `**` and `*`, chips as Markdown
    /// links, `[title](address)`, a checkbox as `[ ] ` or `[x] ` and a heading in bold.
    func markdownCell(row: Int, column: Int) -> String {
        let s = NSMutableAttributedString(attributedString: attributedText(row: row, column: column))
        var objects = spelledObjects(row: row, column: column)
        if hasLinks(row: row, column: column) {
            objects += links[row][column].map { ($0.location, "[\($0.displayTitle)](\($0.url))") }
        }
        for (location, text) in objects.sorted(by: { $0.location > $1.location }) {
            var attrs = s.attributes(at: location, effectiveRange: nil)
            attrs[.attachment] = nil
            s.replaceCharacters(in: NSRange(location: location, length: 1), with: NSAttributedString(string: text, attributes: attrs))
        }
        let style = styles[row][column].stored
        if style.heading > 0 { s.addAttribute(.stBold, value: true, range: NSRange(location: 0, length: s.length)) }
        let box = style.marker == .checked ? "[x] " : style.marker == .unchecked ? "[ ] " : ""
        return box + NoteDocument.emphasizedCell(s)
    }

    /// A cell's text as archive search sees it: chips as their titles and addresses, and
    /// widgets and stamps as they're written for other apps.
    func searchText(row: Int, column: Int) -> String {
        var objects = spelledObjects(row: row, column: column)
        if hasLinks(row: row, column: column) {
            objects += links[row][column].map { ($0.location, "\($0.displayTitle) \($0.url)") }
        }
        guard !objects.isEmpty else { return cells[row][column] }
        let out = NSMutableString(string: cells[row][column])
        for (location, text) in objects.sorted(by: { $0.location > $1.location }) {
            out.replaceCharacters(in: NSRange(location: location, length: 1), with: text)
        }
        return out as String
    }

    /// Every cell's text as archive search sees it.
    public var searchableCells: [String] {
        cells.indices.flatMap { r in cells[r].indices.map { searchText(row: r, column: $0) } }
    }
}

extension LinkChip {
    /// A live chip for a link in a table cell. Icons decoded once are shared, since a table's
    /// cells are drawn from their saved form.
    convenience init(cellLink link: NoteLink) {
        self.init(url: link.url, title: link.title, icon: link.icon.flatMap(LinkChip.icon(from:)))
    }

    nonisolated(unsafe) private static let decodedIcons = NSCache<NSData, NSImage>()

    static func icon(from data: Data) -> NSImage? {
        if let cached = decodedIcons.object(forKey: data as NSData) { return cached }
        guard let image = NSImage(data: data) else { return nil }
        decodedIcons.setObject(image, forKey: data as NSData)
        return image
    }
}

// MARK: - Chips in the table

extension TableView {
    /// The chip drawn under `point` (in the table's coordinates) in a cell that isn't being
    /// edited: its cell, its index in the cell's text, and where it's drawn.
    func chip(at point: NSPoint) -> (cell: Cell, index: Int, rect: NSRect)? {
        guard let found = drawnObject(at: point), found.attachment is LinkChipAttachment else { return nil }
        return (found.cell, found.index, found.rect)
    }

    /// The link of the chip at `index` in a cell's text.
    func link(in cell: Cell, at index: Int) -> NoteLink? {
        guard cell.row < content.rowCount, cell.column < content.columnCount,
              content.hasLinks(row: cell.row, column: cell.column) else { return nil }
        return content.links[cell.row][cell.column].first { $0.location == index }
    }

    func open(_ link: NoteLink) {
        guard !link.url.isEmpty, let url = URL(string: link.url) else { NSSound.beep(); return }
        NSWorkspace.shared.open(url)
    }

    /// Opens the chip's editor for the chip at `index` in `cell`. The cell is entered first, so
    /// the popover points at the chip in the cell's editor.
    func editChip(in cell: Cell, at index: Int, isNew: Bool) {
        guard let textView, textView.isEditable else { return }
        if active != cell { activate(cell, caret: .end) }
        guard let attachment = editor.chipAttachment(at: index) else { return }
        if let window, !window.isKeyWindow || window.firstResponder !== editor {
            if !NSApp.isActive { NSApp.activate() }
            window.makeKeyAndOrderFront(nil)
            window.makeFirstResponder(editor)
        }
        let rect = textView.convert(editor.rect(forCharacterAt: index), from: editor)
        let chip = attachment.chip
        NoteTextView.presentChipEditor(textView, chip, isNew, rect) { [weak self] result in
            self?.finishEditingChip(chip, in: cell, at: index, isNew: isNew, result: result)
        }
    }

    /// Applies what was done in the chip editor, as `NoteTextView.finishEditing` does in a note's
    /// text: a new chip is filled in place, so one undo removes it; changes to one already there
    /// are their own undoable step.
    func finishEditingChip(_ chip: LinkChip, in cell: Cell, at recordedIndex: Int, isNew: Bool, result: LinkChipEditor.Result?) {
        // The chip may have moved in its text while the editor was open.
        let index = active == cell ? editor.location(of: chip) ?? recordedIndex : recordedIndex
        guard let old = link(in: cell, at: index) else { return }
        // Wherever the editor left the keyboard, typing carries on in the cell: just after the
        // chip, or where it was, if it went.
        defer { returnToCell(cell, caretAt: link(in: cell, at: index) != nil ? index + 1 : index) }
        let range = NSRange(location: index, length: 1)
        guard let result, !result.url.isEmpty else {
            // Escape on a new chip, or an emptied address: the chip goes.
            guard isNew || result != nil else { return }
            if isNew, let undo = textView?.undoManager, undo.canUndo, undo.undoActionName == NoteTextView.insertLinkActionName {
                undo.undo()
            } else {
                update("Remove Link") { content in
                    let s = content.attributedCell(row: cell.row, column: cell.column)
                    s.replaceCharacters(in: range, with: "")
                    content.setCell(s, row: cell.row, column: cell.column)
                }
            }
            return
        }
        let urlChanged = result.url != old.url
        var title = result.title
        // A title that came from the old page is looked up again for the new one.
        if urlChanged && !isNew && title == old.title { title = "" }
        var icon = result.iconEdited ? result.icon.flatMap(LinkChip.pngData) : old.icon
        if urlChanged && !result.iconEdited { icon = nil }
        let lookUpTitle = title.isEmpty
        let lookUpIcon = icon == nil && (urlChanged || result.iconEdited || isNew)
        let new = NoteLink(location: index, url: result.url, title: title, icon: icon)
        func apply(_ content: inout TableContent) {
            guard let i = content.links[cell.row][cell.column].firstIndex(where: { $0.location == index }) else { return }
            content.links[cell.row][cell.column][i] = new
        }
        if new == old {
            // Nothing changed (a new chip kept the address it started with).
        } else if isNew {
            // Part of the step that inserted it.
            apply(&block.content)
            textView?.tableDidChange(block)
        } else {
            update("Edit Link", apply)
        }
        if lookUpTitle || lookUpIcon { lookUp(new.url, title: lookUpTitle, icon: lookUpIcon) }
    }

    /// Edits `cell` again, with the caret at `location` in its text and the keyboard in it.
    func returnToCell(_ cell: Cell, caretAt location: Int) {
        guard let textView, textView.isEditable, cell.row < content.rowCount, cell.column < content.columnCount,
              let window else { return }
        // Not when the editor was closed by working somewhere else: another window, or other text.
        if let key = NSApp.keyWindow, key !== window, !key.className.contains("Popover") { return }
        let responder = window.firstResponder
        guard responder == nil || responder === window || responder === textView || responder === editor else { return }
        if active != cell { activate(cell, caret: .end) }
        if window.firstResponder !== editor { window.makeFirstResponder(editor) }
        let length = (editor.string as NSString).length
        editor.setSelectedRange(NSRange(location: min(max(0, location), length), length: 0))
    }

    /// Fills in the missing titles and icons of the table's chips for `address`, from its page,
    /// when they arrive. This isn't an undoable step: the chips simply gain what they lacked.
    func lookUp(_ address: String, title: Bool = true, icon: Bool = true) {
        guard let url = URL(string: address), ["http", "https"].contains(url.scheme?.lowercased() ?? "") else { return }
        LinkMetadata.fetch(url) { [weak self] result in
            guard let self else { return }
            let foundTitle = result.title?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            let foundIcon = icon ? result.icon.flatMap(LinkChip.pngData) : nil
            var content = self.content
            var changed = false
            for r in content.links.indices {
                for c in content.links[r].indices {
                    for i in content.links[r][c].indices where content.links[r][c][i].url == address {
                        if title, !foundTitle.isEmpty, content.links[r][c][i].title.isEmpty {
                            content.links[r][c][i].title = foundTitle
                            changed = true
                        }
                        if let foundIcon, content.links[r][c][i].icon == nil {
                            content.links[r][c][i].icon = foundIcon
                            changed = true
                        }
                    }
                }
            }
            guard changed else { return }
            self.block.content = content
            self.textView?.tableDidChange(self.block)
        }
    }

    /// Looks up the pages of chips that came in without their titles or icons (pasted ones).
    func lookUpMissing(in cells: [NoteLink]) {
        var seen = Set<String>()
        for link in cells where (link.title.isEmpty || link.icon == nil) && seen.insert(link.url).inserted {
            lookUp(link.url, title: link.title.isEmpty, icon: link.icon == nil)
        }
    }
}

// MARK: - Chips in the cell editor

extension TableCellEditor {
    /// `text` as it goes into a cell when pasted: an address on its own, or
    /// each Markdown link `[title](https://…)`, as a chip; each date and time in square
    /// brackets as a stamp; and a cell that's just `:paste` as a paste widget.
    static func chipping(_ text: String) -> NSMutableAttributedString {
        if let (kind, direction) = NoteWidget.parse(text), TableContent.cellWidgetKinds.contains(kind) {
            return NSMutableAttributedString(attributedString:
                WidgetAttachment.string(for: WidgetBlock(kind: kind, direction: direction), attributes: [:]))
        }
        let s = NSMutableAttributedString(string: text)
        NoteDocument.makeChips(in: s)
        NoteDocument.makeStamps(in: s)
        return s
    }

    func chipAttachment(at index: Int) -> LinkChipAttachment? {
        guard let storage = textStorage, index >= 0, index < storage.length else { return nil }
        return storage.attribute(.attachment, at: index, effectiveRange: nil) as? LinkChipAttachment
    }

    /// The character index of `chip`, if it's still in the cell's text.
    func location(of chip: LinkChip) -> Int? { textStorage?.location(of: LinkChipAttachment.self) { $0.chip === chip } }

    /// The chip under `point` (in the editor's coordinates), with its character index.
    func chip(at point: NSPoint) -> (Int, LinkChipAttachment)? {
        guard let storage = textStorage, storage.length > 0, let container = textContainer, let layout = layoutManager else { return nil }
        let p = NSPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        let glyph = layout.glyphIndex(for: p, in: container, fractionOfDistanceThroughGlyph: nil)
        guard glyph < layout.numberOfGlyphs else { return nil }
        let index = layout.characterIndexForGlyph(at: glyph)
        guard let attachment = chipAttachment(at: index) else { return nil }
        let rect = layout.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
        return rect.contains(p) ? (index, attachment) : nil
    }

    /// Where the character at `index` is drawn, in the editor's coordinates.
    func rect(forCharacterAt index: Int) -> NSRect {
        guard let container = textContainer, let layout = layoutManager else { return .zero }
        let glyphs = layout.glyphRange(forCharacterRange: NSRange(location: index, length: 1), actualCharacterRange: nil)
        return layout.boundingRect(forGlyphRange: glyphs, in: container).offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    /// ⌘K in a cell: makes a new chip at the caret and opens its editor, as in a note's text,
    /// starting from the address on the clipboard. Selected text becomes its title (or its
    /// address, if it is one). With just a chip selected, edits that chip.
    @objc func insertLink(_ sender: Any?) {
        guard let table, let cell = table.active, let storage = textStorage else { NSSound.beep(); return }
        let sel = selectedRange()
        if sel.length == 1, chipAttachment(at: sel.location) != nil {
            table.editChip(in: cell, at: sel.location, isNew: false)
            return
        }
        var url = NoteTextView.linkPasteboard.string(forType: .string).flatMap(LinkChip.webURL(in:))?.absoluteString ?? ""
        var title = ""
        if sel.length > 0 {
            let selected = (storage.string as NSString).substring(with: sel).replacingOccurrences(of: "\u{FFFC}", with: "")
                .replacingOccurrences(of: CellText.softBreak, with: " ")
            if let typed = LinkChip.webURL(in: selected) {
                url = typed.absoluteString
            } else {
                title = selected.trimmingCharacters(in: .whitespaces)
            }
        }
        // Its own undoable step, apart from any typing before or after it.
        table.perform(.pasteNote(note: NoteTextView.noteJSON(LinkChipAttachment.string(for: LinkChip(url: url, title: title)))),
                      name: NoteTextView.insertLinkActionName, alone: true)
        table.editChip(in: cell, at: sel.location, isNew: true)
    }

    /// What's copied (or dragged) for other apps: chips as Markdown links, or a chip on its
    /// own as its address. Pasted into a cell, they become chips again.
    override func writeSelection(to pboard: NSPasteboard, types: [NSPasteboard.PasteboardType]) -> Bool {
        guard let storage = textStorage else { return false }
        let sel = selectedRange()
        guard sel.length > 0, NSMaxRange(sel) <= storage.length else { return false }
        pboard.clearContents()
        return pboard.setString(NoteDocument.flatteningCellObjects(storage.attributedSubstring(from: sel)).string, forType: .string)
    }
}
