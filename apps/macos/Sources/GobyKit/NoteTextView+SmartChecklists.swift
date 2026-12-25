import AppKit
import GobyCore

/// Old Done sections, from before checklist widgets: a note someone else has shared can still have one until a device that
/// can edit it makes it a widget, and it's shown as it was. Also the items in a checklist widget's Done.
extension NoteTextView {
    var isChangingHistory: Bool { undoManager.map { $0.isUndoing || $0.isRedoing } ?? false }

    // MARK: Tidying

    /// After an edit, the checklists are put in order once it's settled, in the same undo step
    /// as the edit: undone on its own, putting them in order would leave its groups half
    /// joined (a Done section in the middle of a group, swallowing the lines after it).
    func scheduleChecklistTidy() {
        guard !checklistTidyScheduled else { return }
        checklistTidyScheduled = true
        // At the end of this pass of the run loop, just before the undo manager closes the
        // event's undo group.
        RunLoop.main.perform(#selector(runScheduledChecklistTidy), target: self, argument: nil,
                             order: Self.checklistTidyOrdering, modes: [.default, .eventTracking, .modalPanel])
    }

    /// Before `NSUndoCloseGroupingRunLoopOrdering` (350000), which ends the event's undo group.
    static let checklistTidyOrdering = 340_000

    @objc func runScheduledChecklistTidy() {
        if checklistTidyScheduled, composing == nil { settleNativeEdits() }
    }

    /// Copies follow their items, and headers count their items.
    func refreshChecklistDisplay() {
        guard ownedStorage.length > 0, let layoutManager else { return }
        for location in SmartChecklists.refreshCopies(in: ownedStorage) {
            let range = NSRange(location: location, length: 1)
            layoutManager.invalidateLayout(forCharacterRange: range, actualCharacterRange: nil)
            layoutManager.invalidateDisplay(forCharacterRange: range)
        }
        for section in doneSections {
            guard let block = doneBlock(at: section.header) else { continue }
            var count = 0
            for start in LineParser.paragraphStarts(ns, covering: section.range) {
                let line = LineParser.parse(ownedStorage, paragraphContaining: start)
                if line.marker == .checked { count += 1 }
            }
            if block.count != count {
                block.count = count
                layoutManager.invalidateDisplay(forCharacterRange: NSRange(location: section.header, length: ns.paragraphRange(for: NSRange(location: section.header, length: 0)).length))
            }
        }
    }

    public override func shouldChangeText(inRanges affectedRanges: [NSValue], replacementStrings: [String]?) -> Bool {
        if nativeEdit == nil { selectionBeforeEdit = coreSelection }
        isAskingAppKit = true
        defer { isAskingAppKit = false }
        guard super.shouldChangeText(inRanges: affectedRanges, replacementStrings: replacementStrings) else { return false }
        proposeTextEdit(affectedRanges.map(\.rangeValue), replacementStrings)
        keepAnchors(affectedRanges.map(\.rangeValue), replacementStrings)
        return true
    }

    public override func shouldChangeText(in affectedCharRange: NSRange, replacementString: String?) -> Bool {
        if nativeEdit == nil { selectionBeforeEdit = coreSelection }
        isAskingAppKit = true
        defer { isAskingAppKit = false }
        guard super.shouldChangeText(in: affectedCharRange, replacementString: replacementString) else { return false }
        proposeTextEdit([affectedCharRange], replacementString.map { [$0] })
        keepAnchors([affectedCharRange], replacementString.map { [$0] })
        return true
    }

    // MARK: Done headers

    func doneBlock(at location: Int) -> DoneBlock? {
        guard location >= 0, location < ownedStorage.length else { return nil }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: location)
        guard prefix.marker == nil, prefix.contentRange.length == 1 else { return nil }
        return (ownedStorage.attribute(.attachment, at: prefix.contentStart, effectiveRange: nil) as? DoneAttachment)?.block
    }

    /// The header line at `point`, if there is one: its paragraph, the header's frame and its
    /// ⋯ button's, in view coordinates.
    func doneHeader(at point: NSPoint) -> (paragraph: NSRange, cell: NSRect, menu: NSRect)? {
        guard ownedStorage.length > 0, let container = textContainer else { return nil }
        let p = NSPoint(x: max(0, point.x - textContainerOrigin.x), y: point.y - textContainerOrigin.y)
        let index = noteLayoutManager.characterIndex(for: p, in: container, fractionOfDistanceBetweenInsertionPoints: nil)
        guard index < ownedStorage.length else { return nil }
        let para = ns.paragraphRange(for: NSRange(location: index, length: 0))
        let prefix = LineParser.parse(ownedStorage, paragraphRange: para)
        guard doneBlock(at: para.location) != nil else { return nil }
        let glyphs = noteLayoutManager.glyphRange(forCharacterRange: NSRange(location: prefix.contentStart, length: 1), actualCharacterRange: nil)
        let cell = noteLayoutManager.boundingRect(forGlyphRange: glyphs, in: container)
            .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
        guard point.y >= cell.minY - 2, point.y <= cell.maxY + 2, point.x <= cell.maxX + 4 else { return nil }
        let font = WidgetCell.font(at: prefix.contentStart, in: noteLayoutManager)
        guard let doneCell = (ownedStorage.attribute(.attachment, at: prefix.contentStart, effectiveRange: nil) as? DoneAttachment)?
            .attachmentCell as? DoneCell else { return nil }
        return (para, cell, doneCell.menuRect(inCell: cell, font: font).insetBy(dx: -3, dy: -3))
    }

    /// The Done section under `point` (its header or one of its items), by its header's block.
    func hoveredDoneSection(at point: NSPoint) -> DoneBlock? {
        guard ownedStorage.length > 0, let container = textContainer else { return nil }
        if let header = doneHeader(at: point) { return doneBlock(at: header.paragraph.location) }
        let p = NSPoint(x: max(0, point.x - textContainerOrigin.x), y: point.y - textContainerOrigin.y)
        var fraction: CGFloat = 0
        let index = noteLayoutManager.characterIndex(for: p, in: container, fractionOfDistanceBetweenInsertionPoints: &fraction)
        guard index < ownedStorage.length else { return nil }
        let glyph = noteLayoutManager.glyphIndexForCharacter(at: index)
        let line = noteLayoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        guard p.y >= line.minY, p.y < line.maxY else { return nil }
        guard let section = doneSections.first(where: { NSLocationInRange(index, $0.range) }) else { return nil }
        return doneBlock(at: section.header)
    }

    func setHoveredDone(_ block: DoneBlock?) {
        guard block !== hoveredDone else { return }
        hoveredDone?.isHovered = false
        block?.isHovered = true
        hoveredDone = block
        needsDisplay = true
        chevronView.needsDisplay = true
    }

}

// MARK: - Checked items

extension NoteTextView {
    /// The checked item (in a checklist widget's Done) on the line at `point`'s height, by its paragraph.
    func doneItem(at point: NSPoint) -> LinePrefix? {
        guard let doneOf, doneOf.note.isEditable, ownedStorage.length > 0, let container = textContainer else { return nil }
        let p = NSPoint(x: max(0, point.x - textContainerOrigin.x), y: point.y - textContainerOrigin.y)
        let index = noteLayoutManager.characterIndex(for: p, in: container, fractionOfDistanceBetweenInsertionPoints: nil)
        guard index < ownedStorage.length else { return nil }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: index)
        guard prefix.marker == .checked, !doneOf.isContext(prefix) else { return nil }
        let glyphs = noteLayoutManager.glyphRange(forCharacterRange: prefix.paragraphRange, actualCharacterRange: nil)
        var band = NSRect.null
        noteLayoutManager.enumerateLineFragments(forGlyphRange: glyphs) { rect, _, _, _, _ in band = band.union(rect) }
        return !band.isNull && p.y >= band.minY && p.y < band.maxY ? prefix : nil
    }

    /// The ✕ that deletes the checked item on the line starting at `start`, at the right of
    /// its first line, in view coordinates.
    func doneItemDeleteRect(forParagraph start: Int) -> NSRect? {
        guard start < ownedStorage.length, let container = textContainer else { return nil }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: start)
        let lm = noteLayoutManager
        let glyph = lm.glyphIndexForCharacter(at: prefix.markerLocation)
        guard glyph < lm.numberOfGlyphs, let box = lm.markerRect(for: prefix) else { return nil }
        let line = lm.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil, withoutAdditionalLayout: true)
        let side = (style.checkboxDiameter * 0.8).rounded()
        return NSRect(x: line.maxX - container.lineFragmentPadding - side, y: (box.midY - side / 2).rounded(), width: side, height: side)
            .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    func setHoveredDoneItem(_ start: Int?) {
        guard start != hoveredDoneItem else { return }
        for old in [hoveredDoneItem, start].compactMap({ $0 }) {
            if let rect = doneItemDeleteRect(forParagraph: old) { chevronView.setNeedsDisplay(rect.insetBy(dx: -2, dy: -2)) }
        }
        hoveredDoneItem = start
    }

    /// Whether `point` is on the ✕ of the checked item under the pointer.
    func doneItemDelete(at point: NSPoint) -> Int? {
        guard let item = doneItem(at: point),
              let rect = doneItemDeleteRect(forParagraph: item.start), rect.insetBy(dx: -4, dy: -4).contains(point) else { return nil }
        return item.start
    }

    func drawDoneItemDelete(in dirtyRect: NSRect) {
        guard let start = hoveredDoneItem, start < ownedStorage.length,
              let rect = doneItemDeleteRect(forParagraph: start), rect.intersects(dirtyRect) else { return }
        let r = rect.insetBy(dx: rect.width * 0.22, dy: rect.height * 0.22)
        let cross = NSBezierPath()
        cross.move(to: NSPoint(x: r.minX, y: r.minY))
        cross.line(to: NSPoint(x: r.maxX, y: r.maxY))
        cross.move(to: NSPoint(x: r.minX, y: r.maxY))
        cross.line(to: NSPoint(x: r.maxX, y: r.minY))
        cross.lineWidth = 1.5
        cross.lineCapStyle = .round
        Theme.checkboxStroke.setStroke()
        cross.stroke()
    }

    public override func moveWordRight(_ sender: Any?) {
        stoppingAtPunctuation { super.moveWordRight(sender) }
    }

    public override func moveWordForward(_ sender: Any?) {
        stoppingAtPunctuation { super.moveWordForward(sender) }
    }

    /// A move by words from a checklist item with only punctuation left after the caret, that would go on into the next item
    /// (past its checkbox), stops at the end of the line instead: past what's left of it.
    private func stoppingAtPunctuation(_ move: () -> Void) {
        let old = selectedRange()
        move()
        guard selectedRanges.count == 1, old.length == 0 else { return }
        let new = selectedRange().location
        let line = LineParser.parse(ownedStorage, paragraphContaining: old.location)
        guard line.contentEnd > old.location, new > line.contentEnd else { return }
        let rest = ns.substring(with: NSRange(location: old.location, length: line.contentEnd - old.location))
        let onlyPunctuation = rest.unicodeScalars.allSatisfy { !CharacterSet.alphanumerics.contains($0) }
        guard onlyPunctuation, line.marker?.isCheckbox == true else { return }
        setSelectedRange(NSRange(location: line.contentEnd, length: 0))
    }

}
