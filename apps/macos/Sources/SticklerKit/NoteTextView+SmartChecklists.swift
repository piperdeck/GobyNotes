import AppKit
import SticklerCore

/// Smart checklists in the editor: checking an item moves it (and everything under it) to its
/// group's Done section, which can be expanded and unchecked from but not otherwise edited.
extension NoteTextView {
    var isChangingHistory: Bool { undoManager.map { $0.isUndoing || $0.isRedoing } ?? false }

    // MARK: Tidying

    /// Brings the text in line with the setting, outside the undo history: with smart
    /// checklists on, checked items go into Done sections; off, Done sections are taken apart.
    func conformChecklists() {
        sentSettings = nil
        updateCoreSettings()
    }

    /// Puts the note's checklist groups in order as one undoable change, keeping the selection
    /// on the lines it was on. `checkingCopies` are copies (by id) to check, with their items.
    func tidyChecklists() {
        settleNativeEdits()
    }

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

    // MARK: Keeping Done sections as they are

    /// Whether an edit may go ahead: it may not cut into a Done section, only leave it be or
    /// take it all, and the header has to stay at the start of its line.
    func allowsChecklistEdit(_ ranges: [NSRange], _ strings: [String]?) -> Bool {
        guard smartChecklistsEnabled, !isTidyingChecklists, ownedStorage.length > 0 else { return true }
        let sections = doneSections
        guard !sections.isEmpty else { return true }
        let ns = self.ns
        for (i, r) in ranges.enumerated() {
            let replacement = strings.flatMap { i < $0.count ? $0[i] as NSString : nil }
            for section in sections {
                let start = section.range.location, end = NSMaxRange(section.range)
                if r.length > 0, r.location <= start, NSMaxRange(r) >= end { continue }
                if NSMaxRange(r) <= start {
                    guard NSMaxRange(r) == start, let replacement else { continue }
                    let before: unichar? = replacement.length > 0 ? replacement.character(at: replacement.length - 1)
                        : r.location > 0 ? ns.character(at: r.location - 1) : nil
                    if let before, !LineParser.isNewline(before) { return false }
                    continue
                }
                if r.location >= end {
                    if r.location == end, end > 0, !LineParser.isNewline(ns.character(at: end - 1)),
                       let replacement, replacement.length > 0, !LineParser.isNewline(replacement.character(at: 0)) { return false }
                    continue
                }
                return false
            }
        }
        return true
    }

    public override func shouldChangeText(inRanges affectedRanges: [NSValue], replacementStrings: [String]?) -> Bool {
        if nativeEdit == nil { selectionBeforeEdit = coreSelection }
        // Like text that can't be edited on a web page, a Done section just doesn't change: no beep.
        isAskingAppKit = true
        defer { isAskingAppKit = false }
        guard allowsChecklistEdit(affectedRanges.map(\.rangeValue), replacementStrings),
              super.shouldChangeText(inRanges: affectedRanges, replacementStrings: replacementStrings) else { return false }
        proposeTextEdit(affectedRanges.map(\.rangeValue), replacementStrings)
        keepAnchors(affectedRanges.map(\.rangeValue), replacementStrings)
        return true
    }

    public override func shouldChangeText(in affectedCharRange: NSRange, replacementString: String?) -> Bool {
        if nativeEdit == nil { selectionBeforeEdit = coreSelection }
        isAskingAppKit = true
        defer { isAskingAppKit = false }
        guard allowsChecklistEdit([affectedCharRange], replacementString.map { [$0] }),
              super.shouldChangeText(in: affectedCharRange, replacementString: replacementString) else { return false }
        proposeTextEdit([affectedCharRange], replacementString.map { [$0] })
        keepAnchors([affectedCharRange], replacementString.map { [$0] })
        return true
    }

    // MARK: Checking

    func isCopy(_ prefix: LinePrefix) -> Bool { copyBlock(of: prefix) != nil }

    func copyBlock(of prefix: LinePrefix) -> CopyBlock? {
        guard prefix.marker?.isCheckbox == true, prefix.contentRange.length > 0 else { return nil }
        return (ownedStorage.attribute(.attachment, at: prefix.contentStart, effectiveRange: nil) as? CopyAttachment)?.block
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

    /// The ⋯ menu of the Done section whose header starts at `header`.
    func showDoneMenu(header: Int, at rect: NSRect) {
        let menu = NSMenu()
        let uncheck = NSMenuItem(title: "Uncheck All Items", action: #selector(uncheckAllDone(_:)), keyEquivalent: "")
        let delete = NSMenuItem(title: "Delete Checked Items", action: #selector(deleteCheckedDone(_:)), keyEquivalent: "")
        for item in [uncheck, delete] {
            item.target = self
            item.representedObject = header
            menu.addItem(item)
        }
        menu.popUp(positioning: nil, at: NSPoint(x: rect.minX, y: rect.maxY + 2), in: self)
    }

    private func doneSection(for sender: Any?) -> SmartChecklists.DoneSection? {
        guard let header = (sender as? NSMenuItem)?.representedObject as? Int else { return nil }
        return doneSections.first { $0.header == header }
    }

    @objc func uncheckAllDone(_ sender: Any?) {
        guard let section = doneSection(for: sender) else { return }
        uncheckAll(in: section)
    }

    @objc func deleteCheckedDone(_ sender: Any?) {
        guard let section = doneSection(for: sender) else { return }
        deleteChecked(in: section)
    }

    func uncheckAll(in section: SmartChecklists.DoneSection) {
        perform(.uncheckDone(at: UInt32(section.header)), name: "Uncheck All Items")
    }

    func deleteChecked(in section: SmartChecklists.DoneSection) {
        perform(.deleteDone(at: UInt32(section.header)), name: "Delete Checked Items")
    }
}

// MARK: - Deleting checked items, and keeping the caret off them

extension NoteTextView {
    /// The checked item (in an open Done section) on the line at `point`'s height, by its paragraph.
    func doneItem(at point: NSPoint) -> LinePrefix? {
        guard ownedStorage.length > 0, let container = textContainer else { return nil }
        let p = NSPoint(x: max(0, point.x - textContainerOrigin.x), y: point.y - textContainerOrigin.y)
        let index = noteLayoutManager.characterIndex(for: p, in: container, fractionOfDistanceBetweenInsertionPoints: nil)
        guard index < ownedStorage.length, !foldedRanges.contains(where: { NSLocationInRange(index, $0) }) else { return nil }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: index)
        guard prefix.marker == .checked, !isCopy(prefix),
              doneSections.contains(where: {
                  NSLocationInRange(prefix.start, $0.range) && prefix.start > $0.header }) else { return nil }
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
        guard isEditable, let item = doneItem(at: point),
              let rect = doneItemDeleteRect(forParagraph: item.start), rect.insetBy(dx: -4, dy: -4).contains(point) else { return nil }
        return item.start
    }

    func drawDoneItemDelete(in dirtyRect: NSRect) {
        guard isEditable, let start = hoveredDoneItem, start < ownedStorage.length,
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

    /// Deletes the checked item on the line starting at `start`, with everything under it.
    func deleteDoneItem(at start: Int) {
        hoveredDoneItem = nil
        perform(.deleteDoneItem(at: UInt32(start)), name: "Delete Item")
        needsDisplay = true
    }

    /// A caret can't sit on a Done section's items: one that would goes past the section, or
    /// back to the end of its header, whichever way it was going. A click there (or a drag
    /// that comes back to where it started) doesn't move the caret at all, so it never shows
    /// on the item, even while the button is down. Selections are left alone.
    func keepingCaretOffDoneItems(_ ranges: [NSValue], from oldRanges: [NSValue], byMouse: Bool) -> [NSValue] {
        let old = oldRanges.first?.rangeValue.location ?? 0
        guard smartChecklistsEnabled, ranges.count == 1, let r = ranges.first?.rangeValue, r.length == 0 else { return ranges }
        guard let section = doneSections.first(where: {
            let items = NSMaxRange(ns.paragraphRange(for: NSRange(location: $0.header, length: 0)))
            // The end of the note is on the section's last item when the section ends the note
            // (on a line of its own); after a line below the section, it's on that line.
            return r.location >= items && (r.location < NSMaxRange($0.range)
                || (r.location == ns.length && NSMaxRange($0.range) == ns.length
                    && !LineParser.isNewline(ns.character(at: ns.length - 1))))
        }) else { return ranges }
        if byMouse { return oldRanges }
        let headerEnd = LineParser.parse(ownedStorage, paragraphContaining: section.header).contentEnd
        let after = NSMaxRange(section.range)
        let canGoAfter = after < ns.length || (after == ns.length && LineParser.isNewline(ns.character(at: after - 1)))
        let target = r.location > old && canGoAfter ? after : headerEnd
        return [NSValue(range: NSRange(location: target, length: 0))]
    }

    public override func moveWordRight(_ sender: Any?) {
        stoppingBeforeDone { super.moveWordRight(sender) }
    }

    public override func moveWordForward(_ sender: Any?) {
        stoppingBeforeDone { super.moveWordForward(sender) }
    }

    /// A move by words from a line with text still after the caret, that would go on past the
    /// line's end into a Done section below (whose header and items aren't words to stop at),
    /// or from a checklist item with only punctuation left (into the next item, past its
    /// checkbox), stops at the end of the line instead: past what's left of it.
    private func stoppingBeforeDone(_ move: () -> Void) {
        let old = selectedRange()
        move()
        guard selectedRanges.count == 1, old.length == 0 else { return }
        let new = selectedRange().location
        let line = LineParser.parse(ownedStorage, paragraphContaining: old.location)
        guard line.contentEnd > old.location, new > line.contentEnd else { return }
        let rest = ns.substring(with: NSRange(location: old.location, length: line.contentEnd - old.location))
        let onlyPunctuation = rest.unicodeScalars.allSatisfy { !CharacterSet.alphanumerics.contains($0) }
        let intoDone = smartChecklistsEnabled && doneSections.contains(where: {
            $0.header >= NSMaxRange(line.paragraphRange) && $0.header <= new
        })
        guard intoDone || (onlyPunctuation && line.marker?.isCheckbox == true) else { return }
        setSelectedRange(NSRange(location: line.contentEnd, length: 0))
    }

}
