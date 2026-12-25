import AppKit
import GobyCore

/// Changes from another device (or someone else's), put into the text where they happened (spec,
/// "Live editing"), so the caret, the scroll position and Undo stay where they are.
extension NoteTextView {
    /// `receive`, for a note as `NoteDocument.attributedString` makes it.
    func applyChange(from content: NSAttributedString) {
        settleNativeEdits()
        editingChecklist?.list.settleNativeEdits()
        guard let data = try? NoteStore.encoder.encode(NoteDocument.content(of: NoteDocument.styled(content))) else { return }
        receive(String(decoding: data, as: UTF8.self))
    }

    /// Makes the text what the note in `file` holds: this note as it now is, with changes from elsewhere in it and
    /// everything done here too (save first). Undo still takes back only what was done here.
    func receive(_ file: String) {
        updateCoreSettings()
        let table = tableViews.values.first { $0.active != nil }
        let cells = table?.coreCursors ?? []
        let steps = core.undoCount()
        let at = table.flatMap { location(of: $0.block) }.map(UInt32.init)
        // A library's editor takes in what reached the note's documents, from their patches, so each change goes where
        // it was made; `file` is then only what the window shows.
        guard let result = try? (isBound ? core.catchUp(selection: coreSelection, table: at, cells: cells)
                                         : core.receive(file: file, selection: coreSelection, table: at, cells: cells)) else { return }
        noteUndo.dropped(Int(steps) - Int(core.undoCount()))
        guard !result.changes.isEmpty else { return }
        // The first line in view stays where it is when the change is above it.
        let first = firstVisibleCharacter()
        let anchor = first.map { (at: UInt32($0), y: lineTop(at: $0)) }
        let selection = coreSelection
        var moved = result
        if table != nil { moved.selection = [] }
        isReceiving = true
        apply(moved, sent: selection)
        isReceiving = false
        if let table {
            if result.cells.isEmpty { table.deactivate() } else if result.cells != cells { table.placeCursors(result.cells) }
        }
        if let anchor, let before = anchor.y, let clip = enclosingScrollView?.contentView {
            let at = result.changes.reduce(anchor.at) { p, c in
                p < c.location || (p == c.location && c.length > 0) ? p : p >= c.location + c.length ? p - c.length + UInt32(c.text.utf16.count) : c.location
            }
            if let after = lineTop(at: Int(at)), after != before {
                clip.setBoundsOrigin(NSPoint(x: clip.bounds.origin.x, y: clip.bounds.origin.y + after - before))
                enclosingScrollView?.reflectScrolledClipView(clip)
            }
        }
    }

    private func firstVisibleCharacter() -> Int? {
        guard let layoutManager, let container = textContainer, enclosingScrollView != nil else { return nil }
        let point = NSPoint(x: 0, y: visibleRect.minY - textContainerOrigin.y)
        let glyph = layoutManager.glyphIndex(for: point, in: container)
        return glyph < layoutManager.numberOfGlyphs ? layoutManager.characterIndexForGlyph(at: glyph) : nil
    }

    private func lineTop(at index: Int) -> CGFloat? {
        guard let layoutManager, index < ownedStorage.length else { return nil }
        let glyph = layoutManager.glyphIndexForCharacter(at: index)
        return layoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil).minY
    }
}
