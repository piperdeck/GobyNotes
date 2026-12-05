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
        guard ownedStorage.length > 0 else { return }
        let sel = selectedRange()
        var range = NSRange(location: 0, length: ownedStorage.length)
        let replacement: NSAttributedString
        var selection = NSRange(location: min(sel.location, ownedStorage.length), length: 0)
        if smartChecklistsEnabled {
            guard let change = SmartChecklists.normalized(ownedStorage, selection: [sel]) else { return refreshChecklistDisplay() }
            range = change.range
            replacement = change.replacement
            selection = change.selection.first ?? selection
        } else {
            guard let dissolved = SmartChecklists.dissolved(ownedStorage) else { return }
            replacement = dissolved
            selection.location = min(selection.location, dissolved.length)
        }
        isTidyingChecklists = true
        ownedStorage.beginEditing()
        ownedStorage.replaceCharacters(in: range, with: replacement)
        ownedStorage.endEditing()
        didChangeText()
        isTidyingChecklists = false
        undoManager?.removeAllActions()
        setSelectedRange(NSRange(location: min(selection.location, ns.length), length: min(selection.length, ns.length - min(selection.location, ns.length))))
    }

    /// Puts the note's checklist groups in order as one undoable change, keeping the selection
    /// on the lines it was on. `checkingCopies` are copies (by id) to check, with their items.
    func tidyChecklists(checkingCopies: Set<String> = []) {
        checklistTidyScheduled = false
        guard smartChecklistsEnabled, !isTidyingChecklists, !hasMarkedText(), ownedStorage.length > 0 else { return }
        guard let change = SmartChecklists.normalized(ownedStorage, selection: selectedRanges.map(\.rangeValue),
                                                      checkingCopies: checkingCopies) else { return }
        isTidyingChecklists = true
        defer { isTidyingChecklists = false }
        guard shouldChangeText(in: change.range, replacementString: change.replacement.string) else { return }
        ownedStorage.beginEditing()
        ownedStorage.replaceCharacters(in: change.range, with: change.replacement)
        ownedStorage.endEditing()
        didChangeText()
        let selection = change.selection.isEmpty ? [NSRange(location: min(selectedRange().location, ns.length), length: 0)] : change.selection
        setSelectedRanges(selection.map { NSValue(range: $0) }, affinity: .downstream, stillSelecting: false)
    }

    /// After an edit, the checklists are put in order once it's settled, in the same undo step
    /// as the edit: undone on its own, putting them in order would leave its groups half
    /// joined (a Done section in the middle of a group, swallowing the lines after it).
    func scheduleChecklistTidy() {
        guard smartChecklistsEnabled, !checklistTidyScheduled, !isTidyingChecklists, !isChangingHistory else { return }
        checklistTidyScheduled = true
        // At the end of this pass of the run loop, just before the undo manager closes the
        // event's undo group.
        RunLoop.main.perform(#selector(runScheduledChecklistTidy), target: self, argument: nil,
                             order: Self.checklistTidyOrdering, modes: [.default, .eventTracking, .modalPanel])
    }

    /// Puts the checklists in order now, if an edit has left that to do: straight after the
    /// key press, click or menu command that made the edit, so it's in the same undo group.
    /// (The run loop can close the event's group before the scheduled tidy gets its turn.)
    func flushChecklistTidy() {
        guard checklistTidyScheduled else { return }
        runScheduledChecklistTidy()
    }

    /// Before `NSUndoCloseGroupingRunLoopOrdering` (350000), which ends the event's undo group.
    static let checklistTidyOrdering = 340_000

    @objc func runScheduledChecklistTidy() {
        guard checklistTidyScheduled else { return }
        let undo = undoManager
        // Outside an event there's no group open to join, so it's a step of its own.
        let opened = undo.map { $0.groupingLevel == 0 } ?? false
        if opened { undo?.beginUndoGrouping() }
        breakUndoCoalescing()
        signpost("Checklist tidy") { tidyChecklists() }
        breakUndoCoalescing()
        if opened { undo?.endUndoGrouping() }
        // Collapsed lines left alone while the tidy was waiting are seen to now.
        refreshFolds()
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
        guard smartChecklistsEnabled, !isTidyingChecklists, !isChangingHistory, ownedStorage.length > 0 else { return true }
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
        // Like text that can't be edited on a web page, a Done section just doesn't change: no beep.
        guard allowsChecklistEdit(affectedRanges.map(\.rangeValue), replacementStrings),
              super.shouldChangeText(inRanges: affectedRanges, replacementStrings: replacementStrings) else { return false }
        proposeTextEdit(affectedRanges.map(\.rangeValue), replacementStrings)
        return true
    }

    public override func shouldChangeText(in affectedCharRange: NSRange, replacementString: String?) -> Bool {
        guard allowsChecklistEdit([affectedCharRange], replacementString.map { [$0] }),
              super.shouldChangeText(in: affectedCharRange, replacementString: replacementString) else { return false }
        proposeTextEdit([affectedCharRange], replacementString.map { [$0] })
        return true
    }

    /// A move of `block` past `neighbor` that keeps Done sections with their groups: a group's
    /// lines all moving together bring its Done section along, a line moving up from below a
    /// group hops over all of it, the last item moving down hops out over the Done section (and an
    /// item coming back up hops in over it), and a
    /// Done section on its own is hopped over whole. Nil when the move would part a Done section
    /// from its group, or split one.
    func checklistMove(_ block: NSRange, past neighbor: NSRange, up: Bool) -> (block: NSRange, neighbor: NSRange)? {
        guard smartChecklistsEnabled else { return (block, neighbor) }
        let lines = SmartChecklists.lines(in: ownedStorage)
        var block = block, neighbor = neighbor
        for group in SmartChecklists.groups(lines) {
            guard let h = group.lines.first(where: { lines[$0].isHeader }) else { continue }
            let start = lines[group.lines.lowerBound].range.location
            let whole = NSRange(location: start, length: NSMaxRange(lines[group.lines.upperBound - 1].range) - start)
            let done = NSRange(location: lines[h].range.location, length: NSMaxRange(whole) - lines[h].range.location)
            let active = NSRange(location: start, length: done.location - start)
            // All of a group's items moving bring its Done section with them.
            if active.length > 0, block.location <= active.location, NSMaxRange(block) >= NSMaxRange(active),
               NSMaxRange(block) < NSMaxRange(done) {
                block = NSUnionRange(block, done)
                if !up {
                    guard NSMaxRange(block) < ns.length else { return nil }
                    neighbor = ns.paragraphRange(for: NSRange(location: NSMaxRange(block), length: 0))
                }
            }
        }
        for group in SmartChecklists.groups(lines) {
            guard let h = group.lines.first(where: { lines[$0].isHeader }) else { continue }
            let start = lines[group.lines.lowerBound].range.location
            let whole = NSRange(location: start, length: NSMaxRange(lines[group.lines.upperBound - 1].range) - start)
            let done = NSRange(location: lines[h].range.location, length: NSMaxRange(whole) - lines[h].range.location)
            let blockInside = NSIntersectionRange(block, whole).length > 0
            if blockInside {
                // Inside a group, lines move among its items, but never into or out of its Done section.
                let containsDone = block.location <= done.location && NSMaxRange(block) >= NSMaxRange(done)
                if NSIntersectionRange(block, done).length > 0, !containsDone { return nil }
                if !containsDone, NSIntersectionRange(neighbor, done).length > 0 {
                    // The last of the group's items moving down leaves the checklist: it hops over the
                    // Done section and the line after it (with whatever's nested under that), since
                    // an item just under the Done section would still be part of the group, and be
                    // tidied back above it. Nested items stay in; there's nowhere out at the note's end.
                    guard !up, LineParser.parse(ownedStorage, paragraphContaining: block.location).indent == group.base,
                          NSMaxRange(whole) < ns.length else { return nil }
                    let next = ns.paragraphRange(for: NSRange(location: NSMaxRange(whole), length: 0))
                    let end = indentChildrenEnd(of: next)
                    neighbor = NSRange(location: NSMaxRange(block), length: end - NSMaxRange(block))
                    return (block, neighbor)
                }
                continue
            }
            // An item moving up to just under a Done section would be part of its group, so it
            // hops over the Done section too, back among the group's items (as it left them).
            let first = LineParser.parse(ownedStorage, paragraphContaining: block.location)
            if up, neighbor.location == NSMaxRange(whole), first.marker?.isCheckbox == true, first.indent == group.base {
                neighbor = NSRange(location: done.location, length: block.location - done.location)
                continue
            }
            guard NSIntersectionRange(neighbor, done).length > 0 || (done.location == whole.location && NSIntersectionRange(neighbor, whole).length > 0) else { continue }
            // From outside, a group with a Done section (or a Done section on its own) is hopped over whole.
            if up {
                neighbor = NSRange(location: whole.location, length: block.location - whole.location)
            } else {
                neighbor = NSRange(location: NSMaxRange(block), length: NSMaxRange(whole) - NSMaxRange(block))
            }
        }
        return (block, neighbor)
    }

    // MARK: Checking

    func isCopy(_ prefix: LinePrefix) -> Bool { copyBlock(of: prefix) != nil }

    func copyBlock(of prefix: LinePrefix) -> CopyBlock? {
        guard prefix.marker?.isCheckbox == true, prefix.contentRange.length > 0 else { return nil }
        return (ownedStorage.attribute(.attachment, at: prefix.contentStart, effectiveRange: nil) as? CopyAttachment)?.block
    }

    /// Checking always checks everything under an item too, and moves it all to the Done
    /// section. Checking a copy checks its item. Unchecking (from the Done section) moves an item
    /// back, with only what's under it too when `withChildren`.
    func toggleSmartCheckboxes(_ boxes: [LinePrefix], withChildren: Bool) {
        let copies = boxes.compactMap { copyBlock(of: $0)?.id }
        let items = boxes.filter { !isCopy($0) }
        let checkAll = !copies.isEmpty || items.contains { $0.marker == .unchecked }
        var targets = items
        if checkAll || withChildren {
            var seen = Set(targets.map(\.start))
            for box in items {
                for child in descendants(of: box) where child.marker?.isCheckbox == true && !isCopy(child) && seen.insert(child.start).inserted {
                    targets.append(child)
                }
            }
        }
        targets = targets.filter { $0.marker != (checkAll ? .checked : .unchecked) }.sorted { $0.start < $1.start }
        let edits = targets.map { (NSRange(location: $0.markerLocation + 1, length: 1), checkAll ? "x" : " ") }
        isTidyingChecklists = true
        if !edits.isEmpty { applyEdits(edits, selection: selectedRange()) }
        isTidyingChecklists = false
        tidyChecklists(checkingCopies: checkAll ? Set(copies) : [])
        undoManager?.setActionName(checkAll ? "Check" : "Uncheck")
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
        var edits: [(NSRange, String)] = []
        for start in LineParser.paragraphStarts(ns, covering: section.range) {
            let line = LineParser.parse(ownedStorage, paragraphContaining: start)
            if line.marker == .checked { edits.append((NSRange(location: line.markerLocation + 1, length: 1), " ")) }
        }
        guard !edits.isEmpty else { return }
        isTidyingChecklists = true
        applyEdits(edits, selection: selectedRange())
        isTidyingChecklists = false
        tidyChecklists()
        undoManager?.setActionName("Uncheck All Items")
    }

    func deleteChecked(in section: SmartChecklists.DoneSection) {
        let sel = selectedRange()
        let caret = NSLocationInRange(sel.location, section.range) ? section.range.location : nil
        isTidyingChecklists = true
        applyEdits([(section.range, "")], selection: caret.map { NSRange(location: max(0, $0 - 1), length: 0) })
        isTidyingChecklists = false
        tidyChecklists()
        undoManager?.setActionName("Delete Checked Items")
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
        guard glyph < lm.numberOfGlyphs, let box = lm.markerRect(forCharacterAt: prefix.markerLocation) else { return nil }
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
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: start)
        var range = prefix.paragraphRange
        if let last = descendants(of: prefix).last { range = NSUnionRange(range, last.paragraphRange) }
        // The last line of the note takes the line break before it along.
        if NSMaxRange(range) == ns.length, range.location > 0, !LineParser.isNewline(ns.character(at: ns.length - 1)) {
            range = NSRange(location: range.location - 1, length: range.length + 1)
        }
        hoveredDoneItem = nil
        isTidyingChecklists = true
        applyEdits([(range, "")], selection: selectedRange().location >= range.location ? nil : selectedRange())
        isTidyingChecklists = false
        tidyChecklists()
        undoManager?.setActionName("Delete Item")
        needsDisplay = true
    }

    /// Whether `line`, outside any Done section, would be taken into the one just above it once
    /// indented by `delta`: it starts right where the section ends and would then be nested in it.
    func wouldJoinDoneSection(_ line: LinePrefix, indentedBy delta: Int) -> Bool {
        guard smartChecklistsEnabled, line.start > 0,
              let section = doneSections.first(where: { NSMaxRange($0.range) == line.start })
        else { return false }
        if FoldParser.isBlank(ns, line) { return false }
        let base = LineParser.parse(ownedStorage, paragraphContaining: section.header).indent
        return line.indent + delta > base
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

    /// Delete at the end of a Done header deletes the whole section; on an empty line just
    /// after one, it deletes that line and goes to the end of the header. True when handled.
    func deleteBackwardAroundDone() -> Bool {
        let sel = selectedRange()
        guard smartChecklistsEnabled, sel.length == 0, selectedRanges.count == 1, !hasMarkedText() else { return false }
        let sections = doneSections
        let prefix = linePrefix(containing: sel.location)
        if let section = sections.first(where: { $0.header == prefix.start }), sel.location == prefix.contentEnd {
            deleteChecked(in: section)
            return true
        }
        guard prefix.length == 0, prefix.isContentEmpty, sel.location == prefix.start,
              let section = sections.first(where: { NSMaxRange($0.range) == prefix.start }) else { return false }
        let headerEnd = LineParser.parse(ownedStorage, paragraphContaining: section.header).contentEnd
        if prefix.paragraphRange.length > 0 {
            applyEdits([(prefix.paragraphRange, "")], selection: NSRange(location: headerEnd, length: 0), actionName: "Delete Line")
        } else {
            // The note's last line stays, so there's always somewhere to type below a Done section.
            setSelectedRange(NSRange(location: headerEnd, length: 0))
        }
        return true
    }
}
