import AppKit
import GobyCore
import GobyRust

extension NoteTextView {
    // MARK: Finding tables

    /// Every table in the note, with its location.
    var tableAttachments: [(location: Int, attachment: TableAttachment)] { noteAttachments(TableAttachment.self) }

    func location(of block: TableBlock) -> Int? {
        tableAttachments.first { $0.1.block === block }?.0
    }

    func tableView(for block: TableBlock) -> TableView? { tableViews[ObjectIdentifier(block)] }

    /// The view of the table at character `index`.
    func tableView(at index: Int) -> TableView? {
        guard index >= 0, index < ownedStorage.length,
              let attachment = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? TableAttachment else { return nil }
        return tableView(for: attachment.block)
    }

    /// The table whose cells cover `point` (view coordinates), if any.
    func tableView(atPoint point: NSPoint) -> TableView? {
        tableViews.values.first { !$0.isHidden && $0.frame.contains(point) && $0.tableArea.contains($0.convert(point, from: self)) }
    }

    /// The table a cell of which is being edited, or whose cells are selected.
    var editingTable: TableView? {
        let responder = window?.firstResponder
        guard let table = (responder as? TableCellEditor)?.table ?? responder as? TableView, table.textView === self else { return nil }
        return table
    }

    // MARK: Keeping table views over their tables

    /// Lays each table's view over its character, makes views for new tables, and drops the
    /// views of tables that are gone.
    func positionTables() {
        guard !isPositioningTables else { return }
        isPositioningTables = true
        defer { isPositioningTables = false }
        tablePositioningScheduled = false
        positionChecklists()
        let found = tableAttachments
        hasTables = !found.isEmpty
        if hasTables, let container = textContainer { noteLayoutManager.ensureLayout(for: container) }
        let selection = selectedRanges.count == 1 ? selectedRange() : NSRange(location: NSNotFound, length: 0)
        var kept = Set<ObjectIdentifier>()
        for (index, attachment) in found {
            let id = ObjectIdentifier(attachment.block)
            guard kept.insert(id).inserted else { continue }
            let view: TableView
            if let existing = tableViews[id] {
                view = existing
            } else {
                view = TableView(block: attachment.block, textView: self)
                addSubview(view, positioned: .below, relativeTo: chevronView)
                tableViews[id] = view
            }
            view.isHidden = noteLayoutManager.isFolded(index)
            view.fonts = CellFonts(style)
            let line = rect(forCharacterAt: index)
            let frame = NSRect(x: 0, y: line.minY, width: bounds.width, height: view.layout.size.height)
            if view.frame != frame { view.frame = frame }
            // With Reader Layout, a table wider than the column is centred in the note.
            let tableWidth = view.layout.size.width
            view.contentX = readerColumnInset > 0 && tableWidth > line.width
                ? max(textContainerInset.width, ((bounds.width - tableWidth) / 2).rounded())
                : line.minX
            view.isSelectedAsObject = selection == NSRange(location: index, length: 1)
        }
        for (id, view) in tableViews where !kept.contains(id) {
            if window?.firstResponder === view.editor { window?.makeFirstResponder(self) }
            view.deactivate()
            view.removeFromSuperview()
            tableViews[id] = nil
        }
    }

    /// Repositions the tables once the current event is done, after a layout that may have
    /// moved them.
    func setNeedsTablePositioning() {
        guard hasTables || hasChecklists, !tablePositioningScheduled else { return }
        tablePositioningScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self, self.tablePositioningScheduled else { return }
            self.positionTables()
        }
    }

    /// After a table's contents or settings changed: lays the note out around its new size,
    /// and (unless `notify` is false, mid-drag) tells the note it changed, so it's saved.
    func tableDidChange(_ block: TableBlock, notify: Bool = true) {
        if let index = location(of: block) {
            // (Laying out its line again has TextKit lay out every line after it.)
            let isResized = !isLaidOutToSize(index)
            if isResized { noteLayoutManager.invalidateLayout(forCharacterRange: NSRange(location: index, length: 1), actualCharacterRange: nil) }
            positionTables()
            if isResized { needsDisplay = true }
        }
        tableView(for: block)?.contentDidChange()
        if notify { recordTable(block) }
        // An animated image may have come into the table, or gone.
        updateImageAnimation()
        // So may a `:paste`.
        updateClipboardWatch()
        if notify { NotificationCenter.default.post(name: NSText.didChangeNotification, object: self) }
        // Sums and counts that look in tables follow their cells.
        if notify, widgetAttachments.contains(where: {
            $0.1.block.kind == .sum && !$0.1.block.sum.ignoreTables || $0.1.block.kind == .count && !$0.1.block.count.ignoreTables
        }) {
            refreshWidgets(inLists: true)
        }
    }

    /// The table's next change is an undo step called `actionName`. (Other changes to it are none.)
    func registerTableUndo(actionName: String) {
        noteUndo.part()
        tableStep = (.step, actionName)
    }

    /// Gives the core the table as it now is.
    func recordTable(_ block: TableBlock, cellsBefore: [CellCaret] = [], cellsAfter: [CellCaret] = []) {
        guard let index = location(of: block) else { return }
        let step = tableStep ?? (.unrecorded, "")
        tableStep = nil
        flushRestyle()
        recordObject(at: index, how: step.how, name: step.name, cellsBefore: cellsBefore, cellsAfter: cellsAfter)
    }

    /// Before a table starts editing a cell, any other table stops.
    func tableWillActivate(_ table: TableView) {
        for other in tableViews.values where other !== table { other.deactivate() }
        hideCompletionMenu()
    }

    /// Redraws the table outlined as the selection, when that changes.
    func refreshTableSelection() {
        guard hasTables || hasChecklists else { return }
        let selection = selectedRanges.count == 1 ? selectedRange() : NSRange(location: NSNotFound, length: 0)
        for view in checklistViews.values { view.isSelectedAsObject = selection == NSRange(location: view.at, length: 1) }
        for (index, attachment) in tableAttachments {
            tableView(for: attachment.block)?.isSelectedAsObject = selection == NSRange(location: index, length: 1)
        }
    }

    // MARK: Moving in and out of tables

    /// Leaves a table for the line after it (at its start) or before it (at its end). Where
    /// there's no line of text there (the note ends, or the line holds an image or widget), a new
    /// empty line is made. Leaving by an arrow key into another table goes into that table instead,
    /// in the same column.
    func leaveTable(_ table: TableView, below: Bool, byArrow: Bool = false) {
        guard let index = location(of: table.block) else { return }
        let column = table.active?.column ?? 0
        table.deactivate()
        leaveBlock(at: index, below: below, column: column, byArrow: byArrow)
    }

    /// Leaves the table or checklist widget at `index`, as `leaveTable` says.
    func leaveBlock(at index: Int, below: Bool, column: Int, byArrow: Bool) {
        window?.makeFirstResponder(self)
        func enter(at index: Int) -> Bool {
            if let list = checklistView(at: index), !list.isHidden { list.enter(fromAbove: below); return true }
            guard let next = tableView(at: index), !next.isHidden else { return false }
            let row = below ? 0 : next.content.rowCount - 1
            next.activate(TableView.Cell(row: row, column: min(column, next.content.columnCount - 1)), caret: below ? .start : .end)
            return true
        }
        if below {
            let after = index + 1
            guard after < ns.length, ns.character(at: after) == 0x0A else {
                applyEdits([(NSRange(location: after, length: 0), "\n")], selection: NSRange(location: after + 1, length: 0))
                return scrollRangeToVisible(selectedRange())
            }
            let next = after + 1
            if byArrow, enter(at: next) { return }
            if isBlockLine(at: next) {
                applyEdits([(NSRange(location: next, length: 0), "\n")], selection: NSRange(location: next, length: 0))
            } else {
                setSelectedRange(NSRange(location: next, length: 0))
            }
        } else if index == 0 {
            applyEdits([(NSRange(location: 0, length: 0), "\n")], selection: NSRange(location: 0, length: 0))
        } else {
            let previous = ns.paragraphRange(for: NSRange(location: index - 1, length: 0)).location
            if byArrow, enter(at: previous) { return }
            if isBlockLine(at: previous) {
                applyEdits([(NSRange(location: index, length: 0), "\n")], selection: NSRange(location: index, length: 0))
            } else {
                setSelectedRange(NSRange(location: index - 1, length: 0))
            }
        }
        scrollRangeToVisible(selectedRange())
    }

    /// Whether the line starting at `index` is an image, widget or table, where the caret can't sit.
    func isBlockLine(at index: Int) -> Bool {
        guard index < ownedStorage.length else { return false }
        return isLineBlock(at: index) || ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) is ImageAttachment
    }

    /// Escape in a cell selects the whole table, as one thing (so Delete removes it).
    func selectTable(_ table: TableView) {
        guard let index = location(of: table.block) else { return }
        table.deactivate()
        window?.makeFirstResponder(self)
        setSelectedRange(NSRange(location: index, length: 1))
    }

    func deleteTable(_ table: TableView) {
        guard let index = location(of: table.block) else { return }
        table.deactivate()
        window?.makeFirstResponder(self)
        // Its line goes with it.
        var range = NSRange(location: index, length: 1)
        if NSMaxRange(range) < ns.length, ns.character(at: NSMaxRange(range)) == 0x0A,
           index == 0 || ns.character(at: index - 1) == 0x0A {
            range.length += 1
        }
        asSeparateUndoStep {
            applyEdits([(range, "")], selection: NSRange(location: index, length: 0), actionName: "Delete Table")
        }
    }

    /// The table that is the whole selection, if one is.
    var selectedTable: (Int, TableAttachment)? {
        let sel = selectedRange()
        guard selectedRanges.count == 1, sel.length == 1,
              let attachment = ownedStorage.attribute(.attachment, at: sel.location, effectiveRange: nil) as? TableAttachment
        else { return nil }
        return (sel.location, attachment)
    }

    /// → at the end of the line before a table goes to the start of its first cell; ← at the
    /// start of the line after one goes to the end of its last cell. Returns false otherwise.
    func enterTableSideways(right: Bool) -> Bool {
        let sel = selectedRange()
        guard isEditable, hasTables || hasChecklists, !hasExtraCursors, selectedRanges.count == 1, sel.length == 0, !hasMarkedText() else { return false }
        let loc = sel.location
        let index: Int
        if right {
            guard loc < ns.length, LineParser.isNewline(ns.character(at: loc)) else { return false }
            index = loc + 1
        } else {
            let line = LineParser.parse(ownedStorage, paragraphContaining: loc)
            guard loc <= line.contentStart, line.start > 0 else { return false }
            index = ns.paragraphRange(for: NSRange(location: line.start - 1, length: 0)).location
        }
        if index < ns.length, let list = checklistView(onLineOf: index), !list.isHidden {
            list.enter(fromAbove: right)
            return true
        }
        guard let table = tableView(at: index), !table.isHidden else { return false }
        let content = table.content
        let cell = right ? TableView.Cell(row: 0, column: 0)
                         : TableView.Cell(row: content.rowCount - 1, column: content.columnCount - 1)
        table.activate(cell, caret: right ? .start : .end)
        return true
    }

    /// After the caret moved up or down a line: if it landed on a table's line, it goes into
    /// the table instead, in the first row coming from above or the last coming from below.
    /// `x` is where it was, in the view.
    func enterTableIfCaretLanded(from before: NSRange, down: Bool, x: CGFloat? = nil) {
        let sel = selectedRange()
        guard isEditable, hasTables || hasChecklists, !hasExtraCursors, selectedRanges.count == 1, sel.length == 0, sel.location <= ns.length,
              ns.length > 0 else { return }
        let para = ns.paragraphRange(for: NSRange(location: min(sel.location, ns.length), length: 0))
        // Moving off the table's own line (from beside the table) doesn't go back in.
        if NSLocationInRange(before.location, para) { return }
        if let list = checklistView(onLineOf: para.location), !list.isHidden { return list.enter(fromAbove: down, x: x) }
        guard para.location < ns.length, let table = tableView(at: para.location), !table.isHidden else { return }
        table.activate(TableView.Cell(row: down ? 0 : table.content.rowCount - 1, column: 0))
    }
}
