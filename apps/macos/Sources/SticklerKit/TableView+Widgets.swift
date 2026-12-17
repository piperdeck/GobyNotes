import AppKit
import SticklerCore

// Date stamps and `:paste` widgets in table cells. A stamp works as it does in a note's text:
// click it to pick another day, right-click it for its menu. A `:paste` is clicked for its
// options, and its arrow turns it to the next of the four directions, clockwise.

/// What a click in a cell lands on.
enum CellObjectKind: Equatable {
    case chip
    case stamp
    /// A widget: its arrow, or the rest of it.
    case widget(arrow: Bool)
}

/// A stamp or widget in a cell, for a menu item to act on.
final class CellObjectBox: NSObject {
    let cell: TableView.Cell
    let index: Int
    init(_ cell: TableView.Cell, _ index: Int) {
        self.cell = cell
        self.index = index
    }
}

extension TableView {
    // MARK: Finding them

    /// The object drawn under `point` (in the table's coordinates) in a cell that isn't being
    /// edited: its cell, its index in the cell's text, where it's drawn, and its attachment and font.
    func drawnObject(at point: NSPoint) -> (cell: Cell, index: Int, rect: NSRect, attachment: NSTextAttachment, font: NSFont)? {
        guard case .cell(let cell)? = hit(at: point), cell != active,
              content.hasLinks(row: cell.row, column: cell.column) || content.hasWidgets(row: cell.row, column: cell.column)
                || content.hasStamps(row: cell.row, column: cell.column)
        else { return nil }
        let r = rect(of: cell)
        let m = layout.metrics
        let origin = NSPoint(x: r.minX + m.padX, y: r.minY + m.padY + contentShift(of: cell))
        let text = content.displayText(row: cell.row, column: cell.column, fonts: m.fonts)
        guard let found = CellText.attachment(in: text, width: r.width - 2 * m.padX,
                                              at: NSPoint(x: point.x - origin.x, y: point.y - origin.y)),
              found.rect.offsetBy(dx: origin.x, dy: origin.y).intersects(r),
              let attachment = text.attribute(.attachment, at: found.index, effectiveRange: nil) as? NSTextAttachment
        else { return nil }
        let font = text.attribute(.font, at: found.index, effectiveRange: nil) as? NSFont ?? m.fonts.regular
        return (cell, found.index, found.rect.offsetBy(dx: origin.x, dy: origin.y), attachment, font)
    }

    /// The object under `point` (in the table's coordinates), in a drawn cell or in the
    /// cell being edited, and what part of it.
    func cellObject(at point: NSPoint) -> (cell: Cell, index: Int, rect: NSRect, kind: CellObjectKind)? {
        var found: (cell: Cell, index: Int, rect: NSRect, attachment: NSTextAttachment, font: NSFont)?
        if let cell = active, !editorClip.isHidden, editorClip.frame.contains(point),
           let hit = editor.attachmentHit(at: editor.convert(point, from: self)) {
            found = (cell, hit.index, convert(hit.rect, from: editor), hit.attachment, hit.font)
        } else {
            found = drawnObject(at: point)
        }
        guard let found else { return nil }
        switch found.attachment {
        case is LinkChipAttachment:
            return (found.cell, found.index, found.rect, .chip)
        case is StampAttachment:
            return (found.cell, found.index, found.rect, .stamp)
        case let widget as WidgetAttachment:
            guard let widgetCell = widget.attachmentCell as? WidgetCell else { return nil }
            var onArrow = false
            if let arrow = widgetCell.arrowRect(inCell: found.rect, font: found.font) {
                let target = NSRect(x: arrow.minX - 4, y: found.rect.minY, width: found.rect.maxX - arrow.minX + 4,
                                    height: found.rect.height)
                onArrow = target.contains(point)
            }
            return (found.cell, found.index, found.rect, .widget(arrow: onArrow))
        default:
            return nil
        }
    }

    /// Whether a click at `point` would act on a stamp or widget (so the pointer is a hand).
    func isOverCellWidgetOrStamp(_ point: NSPoint) -> Bool {
        guard textView?.isEditable == true, let hit = cellObject(at: point) else { return false }
        return hit.kind != .chip
    }

    // MARK: Clicking them

    /// Acts on a click on a stamp or widget at `point` (in the table's coordinates): picks
    /// another day for a stamp, turns a widget's arrow, or shows a widget's options. Returns
    /// whether it did.
    func handleCellObjectClick(at point: NSPoint, event: NSEvent) -> Bool {
        guard textView?.isEditable == true, event.clickCount == 1,
              event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty,
              let hit = cellObject(at: point) else { return false }
        switch hit.kind {
        case .chip:
            return false
        case .stamp:
            showStampEditor(in: hit.cell, at: hit.index, rect: hit.rect)
        case .widget(arrow: true):
            turnWidget(in: hit.cell, at: hit.index)
        case .widget(arrow: false):
            showPasteOptions(in: hit.cell, at: hit.index, rect: hit.rect)
        }
        return true
    }

    /// The stamp at `index` in `cell`'s text.
    func stamp(in cell: Cell, at index: Int) -> NoteStamp? {
        guard cell.row < content.rowCount, cell.column < content.columnCount,
              content.hasStamps(row: cell.row, column: cell.column) else { return nil }
        return content.stamps[cell.row][cell.column].first { $0.location == index }
    }

    /// The widget at `index` in `cell`'s text.
    func widget(in cell: Cell, at index: Int) -> NoteWidget? {
        guard cell.row < content.rowCount, cell.column < content.columnCount,
              content.hasWidgets(row: cell.row, column: cell.column) else { return nil }
        return content.widgets[cell.row][cell.column].first { $0.location == index }
    }

    /// Changes the stamp at `index` in `cell`, as one undoable step.
    func setStamp(in cell: Cell, at index: Int, kind: NoteStamp.Kind? = nil, date: Date? = nil) {
        guard let old = stamp(in: cell, at: index) else { return }
        var new = old
        new.kind = kind ?? old.kind
        new.date = date ?? old.date
        guard new != old else { return }
        update(new.kind.changeName(from: old.kind)) { content in
            guard let i = content.stamps[cell.row][cell.column].firstIndex(where: { $0.location == index }) else { return }
            content.stamps[cell.row][cell.column][i] = new
        }
    }

    /// Changes the widget at `index` in `cell`, as one undoable step.
    func changeWidget(in cell: Cell, at index: Int, actionName: String, _ change: (inout NoteWidget) -> Void) {
        update(actionName) { content in
            guard let i = content.widgets[cell.row][cell.column].firstIndex(where: { $0.location == index }) else { return }
            change(&content.widgets[cell.row][cell.column][i])
        }
    }

    /// Turns the widget at `index` in `cell` to point the next way round, clockwise.
    func turnWidget(in cell: Cell, at index: Int) {
        guard let widget = widget(in: cell, at: index), widget.kind.hasDirection else { return }
        // Going back and forth, it only goes along the row: right or left (the core's rule).
        let next = widget.turned(inCell: true).direction
        changeWidget(in: cell, at: index, actionName: "Look " + next.title) { $0 = $0.pointing(next) }
    }

    /// Shows the date picker for the stamp at `index` in `cell`, drawn at `rect`.
    func showStampEditor(in cell: Cell, at index: Int, rect: NSRect) {
        guard let textView, let stamp = stamp(in: cell, at: index) else { return }
        let value = StampEditor.Value(kind: stamp.kind, date: stamp.date)
        NoteTextView.presentStampEditor(textView, value, textView.convert(rect, from: self)) { [weak self] value in
            self?.setStamp(in: cell, at: index, kind: value.kind, date: value.date)
        }
    }

    /// Shows whether the `:paste` at `index` in `cell` inserts, overwrites or goes back and forth.
    func showPasteOptions(in cell: Cell, at index: Int, rect: NSRect) {
        guard let textView, let widget = widget(in: cell, at: index), widget.kind == .paste else { return }
        NoteTextView.presentCellPasteOptions(textView, widget.paste ?? .init(), textView.convert(rect, from: self)) { [weak self] options in
            self?.setPasteOptions(options, in: cell, at: index)
        }
    }

    /// Changes how the `:paste` at `index` in `cell` writes, as one undoable step. Going back
    /// and forth, one pointing up or down turns to point right.
    func setPasteOptions(_ options: NoteWidget.PasteOptions, in cell: Cell, at index: Int) {
        guard let old = widget(in: cell, at: index), old.kind == .paste, old.paste ?? .init() != options else { return }
        let was = old.paste ?? .init()
        let actionName: String
        if let across = options.backAndForth {
            actionName = was.backAndForth == nil ? "Paste Back and Forth"
                : was.crossedCount > 0 && options.crossedCount == 0 ? "Reset Paste Position"
                : "Paste \(across) Cells to a Row"
        } else {
            actionName = options.overwrite ? "Overwrite Cells" : "Insert Cells"
        }
        changeWidget(in: cell, at: index, actionName: actionName) {
            $0 = $0.setting("paste", to: options)
            if $0.paste == .init() { $0.paste = nil }
            if options.backAndForth != nil, ![.left, .right].contains($0.direction) { $0 = $0.pointing(.right) }
        }
    }

    // MARK: Right-click menu

    /// The menu for a right-clicked stamp at `point`: as in a note's text.
    func stampMenu(at point: NSPoint) -> NSMenu? {
        guard textView?.isEditable == true, let hit = cellObject(at: point), hit.kind == .stamp,
              let stamp = stamp(in: hit.cell, at: hit.index) else { return nil }
        lastStampMenuRect = hit.rect
        return stamp.kind.menu(target: self, object: CellObjectBox(hit.cell, hit.index), actions: [
            #selector(editCellStampFromMenu(_:)), #selector(setCellStampToNow(_:)), #selector(switchCellStampKind(_:)),
            #selector(copyCellStampText(_:)),
        ])
    }

    private func menuStamp(_ sender: Any?) -> (CellObjectBox, NoteStamp)? {
        guard let box = (sender as? NSMenuItem)?.representedObject as? CellObjectBox,
              let stamp = stamp(in: box.cell, at: box.index) else { return nil }
        return (box, stamp)
    }

    @objc func editCellStampFromMenu(_ sender: Any?) {
        guard let (box, _) = menuStamp(sender) else { return }
        let rect = lastStampMenuRect
        // After the menu has closed, so the popover isn't dismissed with it.
        DispatchQueue.main.async { [weak self] in self?.showStampEditor(in: box.cell, at: box.index, rect: rect) }
    }

    @objc func setCellStampToNow(_ sender: Any?) {
        guard let (box, _) = menuStamp(sender) else { return }
        setStamp(in: box.cell, at: box.index, date: Date())
    }

    @objc func switchCellStampKind(_ sender: Any?) {
        guard let (box, stamp) = menuStamp(sender) else { return }
        setStamp(in: box.cell, at: box.index, kind: stamp.kind.other)
    }

    @objc func copyCellStampText(_ sender: Any?) {
        guard let (_, stamp) = menuStamp(sender) else { return }
        let pboard = NSPasteboard.general
        pboard.clearContents()
        pboard.setString(stamp.text, forType: .string)
    }

    // MARK: Drawing

    /// Redraws the `:paste` in `cell`, whose dot pulses while the note watches the clipboard.
    func redrawPulse(in cell: Cell) {
        guard cell.row < content.rowCount, cell.column < content.columnCount else { return }
        if cell == active, !editorClip.isHidden {
            editor.needsDisplay = true
        } else {
            setNeedsDisplay(rect(of: cell))
        }
    }
}

extension NoteTextView {
    /// Shows the paste options popover for a `:paste` in a table cell. Checks swap it out so
    /// no popover appears.
    nonisolated(unsafe) static var presentCellPasteOptions: (NoteTextView, NoteWidget.PasteOptions, NSRect,
                                                             @escaping (NoteWidget.PasteOptions) -> Void) -> Void = { view, options, rect, change in
        PasteOptionsEditor.show(options, inTable: true, relativeTo: rect, of: view, onChange: change)
    }
}

// MARK: - In the cell editor

extension TableCellEditor {
    /// The object under `point` (in the editor's coordinates), with its index, where it's
    /// drawn, and its font.
    func attachmentHit(at point: NSPoint) -> (index: Int, attachment: NSTextAttachment, rect: NSRect, font: NSFont)? {
        guard let storage = textStorage, storage.length > 0, let container = textContainer, let layout = layoutManager else { return nil }
        let p = NSPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        let glyph = layout.glyphIndex(for: p, in: container, fractionOfDistanceThroughGlyph: nil)
        guard glyph < layout.numberOfGlyphs else { return nil }
        let index = layout.characterIndexForGlyph(at: glyph)
        guard index < storage.length,
              let attachment = storage.attribute(.attachment, at: index, effectiveRange: nil) as? NSTextAttachment else { return nil }
        let rect = layout.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
        guard rect.contains(p) else { return nil }
        let font = storage.attribute(.font, at: index, effectiveRange: nil) as? NSFont ?? fonts.regular
        return (index, attachment, rect.offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y), font)
    }
}

/// Whether the note a `:paste` is drawn in is watching the clipboard, so its dot pulses.
extension WidgetCell {
    static func isWatching(in view: NSView?) -> Bool {
        switch view {
        case let note as NoteTextView: return note.clipboardWatch.isRunning
        case let table as TableView: return table.textView?.clipboardWatch.isRunning == true
        case let editor as TableCellEditor: return editor.table?.textView?.clipboardWatch.isRunning == true
        default: return false
        }
    }
}

// MARK: - Typing them

extension TableCellEditor: CompletionMenuHost {
    /// What's offered for the text at the caret: `:now` and `:today` where a word could start
    /// (after a colon and the letters typed so far), and in a cell holding nothing but `:` and
    /// letters, `:paste` too.
    func cellCompletionCandidate() -> WidgetCompletion? {
        guard let table, table.textView?.isEditable == true, !table.hasExtraCursors, table.activeImage == nil,
              !hasMarkedText(), selectedRanges.count == 1 else { return nil }
        let sel = selectedRange()
        guard sel.length == 0, sel.location > 0 else { return nil }
        let ns = string as NSString
        guard !CodeParser.inlineSpans(ns, in: NSRange(location: 0, length: ns.length))
            .contains(where: { sel.location > $0.location && sel.location < NSMaxRange($0) }) else { return nil }
        // The word being typed: letters back from the caret, after a colon.
        var start = sel.location
        while start > 0, let c = Unicode.Scalar(ns.character(at: start - 1)), CharacterSet.letters.contains(c) { start -= 1 }
        guard start > 0, ns.character(at: start - 1) == NoteWidget.character.utf16.first else { return nil }
        let colon = start - 1
        if colon > 0 {
            // Only where a word could start: after a space or a line break, or an opening bracket or quote.
            guard let before = Unicode.Scalar(ns.character(at: colon - 1)),
                  CharacterSet.whitespacesAndNewlines.contains(before) || "([{\"'“‘".unicodeScalars.contains(before)
            else { return nil }
        }
        if sel.location < ns.length, let next = Unicode.Scalar(ns.character(at: sel.location)),
           CharacterSet.alphanumerics.contains(next) { return nil }
        let query = ns.substring(with: NSRange(location: start, length: sel.location - start))
        let alone = colon == 0 && sel.location == ns.length
        // Mid-text, a stamp needs a letter or two typed first, as in a note.
        guard alone || !query.isEmpty else { return nil }
        let matches = NoteMacro.all.filter { macro in
            guard macro.offeredName(for: query) != nil else { return false }
            switch macro {
            case .stamp: return true
            case .widget(let kind): return alone && TableContent.cellWidgetKinds.contains(kind)
            case .table: return false
            }
        }
        guard !matches.isEmpty else { return nil }
        return WidgetCompletion(range: NSRange(location: colon, length: sel.location - colon), query: query,
                                matches: matches, selected: 0)
    }

    /// Shows, updates or hides the list to match the text at the caret.
    func updateCellCompletion() {
        var next = cellCompletionCandidate()
        if let dismissed = dismissedCellCompletion {
            if let candidate = next, candidate.range == dismissed.range, candidate.query == dismissed.query {
                next = nil
            } else {
                dismissedCellCompletion = nil
            }
        }
        // Keep the highlighted row while it still matches.
        if let current = cellCompletion, var candidate = next, let kept = candidate.matches.firstIndex(of: current.selectedMacro) {
            candidate.selected = kept
            next = candidate
        }
        guard next != cellCompletion else { return }
        cellCompletion = next
        showCellCompletion()
    }

    func hideCellCompletion() {
        guard cellCompletion != nil else { return }
        cellCompletion = nil
        showCellCompletion()
    }

    private func showCellCompletion() {
        let content = cellCompletion.map { completion in
            CompletionMenu.Content(
                rows: completion.matches.map { macro in
                    let offered = macro.offeredName(for: completion.query) ?? macro.name
                    let detail = offered == macro.name ? macro.summary : "\(macro.summary) (\(NoteWidget.character)\(macro.name))"
                    return CompletionMenu.Row(title: NoteWidget.character + offered, detail: detail)
                },
                selected: completion.selected, anchor: completion.range.location)
        }
        Self.presentCompletionMenu(self, content)
    }

    /// Shows the list. Checks swap it out so no popover appears.
    nonisolated(unsafe) static var presentCompletionMenu: (TableCellEditor, CompletionMenu.Content?) -> Void = { view, content in
        CompletionMenu.update(for: view, content: content)
    }

    func completionAnchor(_ content: CompletionMenu.Content) -> NSRect { rect(forCharacterAt: content.anchor) }

    func chooseCompletion(at index: Int) {
        guard let completion = cellCompletion, completion.matches.indices.contains(index) else { return }
        insertMacro(completion.matches[index], replacing: completion.range)
    }

    /// Handles a key while the list is showing. Returns false to handle it normally.
    func handleCellCompletionCommand(_ selector: Selector) -> Bool {
        guard var completion = cellCompletion else { return false }
        let count = completion.matches.count
        switch selector {
        case #selector(moveDown(_:)):
            completion.selected = (completion.selected + 1) % count
        case #selector(moveUp(_:)):
            completion.selected = (completion.selected + count - 1) % count
        case #selector(insertNewline(_:)), #selector(insertTab(_:)), #selector(insertLineBreak(_:)):
            chooseCompletion(at: completion.selected)
            return true
        case #selector(cancelOperation(_:)), #selector(complete(_:)):
            dismissedCellCompletion = cellCompletion
            hideCellCompletion()
            return true
        default:
            return false
        }
        cellCompletion = completion
        showCellCompletion()
        return true
    }

    /// The command a key stands for while the list is showing, if it's one the list takes.
    func cellCompletionSelector(for event: NSEvent) -> Selector? {
        guard cellCompletion != nil, event.modifierFlags.intersection([.shift, .control, .option, .command]).isEmpty else { return nil }
        switch event.keyCode {
        case 125: return #selector(moveDown(_:))
        case 126: return #selector(moveUp(_:))
        case 36, 76: return #selector(insertNewline(_:))
        case 48: return #selector(insertTab(_:))
        case 53: return #selector(cancelOperation(_:))
        default: return nil
        }
    }

    /// Typing a space right after a whole name (`:now `) makes it.
    func completeCellMacro(onTyping typed: String) -> Bool {
        guard typed == " ", let candidate = cellCompletionCandidate(),
              let macro = NoteMacro.named(candidate.query), candidate.matches.contains(macro) else { return false }
        insertMacro(macro, replacing: candidate.range)
        return true
    }

    /// Replaces `range` (the typed `:name`) with a stamp of the present moment and a space, or
    /// with a `:paste`, as an undoable step of its own.
    func insertMacro(_ macro: NoteMacro, replacing range: NSRange) {
        dismissedCellCompletion = nil
        hideCellCompletion()
        guard let table, let storage = textStorage else { return }
        let out: NSMutableAttributedString
        let actionName: String
        switch macro {
        case .stamp(let kind):
            out = StampAttachment.string(for: StampBlock(kind: kind, date: Date()))
            let end = NSMaxRange(range)
            if !(end < storage.length && (storage.string as NSString).character(at: end) == 0x20) {
                out.append(NSAttributedString(string: " "))
            }
            actionName = kind.showsTime ? "Insert Date and Time" : "Insert Date"
        case .widget(let kind) where TableContent.cellWidgetKinds.contains(kind):
            out = WidgetAttachment.string(for: WidgetBlock(kind: kind))
            actionName = "Insert Widget"
        default:
            return
        }
        // Not bold or italic, whatever's around it.
        var attrs = typingAttributes
        for key in CellFormatting.keys { attrs[key] = nil }
        out.addAttributes(attrs, range: NSRange(location: 0, length: out.length))
        table.commitSession()
        insertText(out, replacementRange: range)
        setSelectedRange(NSRange(location: range.location + out.length, length: 0))
        table.textView?.undoManager?.setActionName(actionName)
        table.commitSession()
    }
}
