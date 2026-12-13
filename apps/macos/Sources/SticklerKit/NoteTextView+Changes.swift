import AppKit
import SticklerCore

/// Changes from another device (or someone else's), put into the text where they happened (spec,
/// "Live editing"), so the caret, the scroll position and Undo stay where they are.
extension NoteTextView {
    /// Replaces only the characters that differ from `content` (the note as `NoteDocument.attributedString`
    /// makes it), as one edit that Undo doesn't record. Undo is kept when the change starts after
    /// everything this view's own edits touched, and cleared otherwise, since its offsets would be wrong.
    /// shortcut: the edit is found by the text before and after it that didn't change, so two changes
    /// at once become one span, and formatting changed outside it isn't picked up (the caller checks the
    /// result and replaces everything then); a change Automerge reports as patches would be exact.
    func applyChange(from content: NSAttributedString) {
        let content = NoteDocument.styled(content)
        let old = ns, new = content.string as NSString
        var prefix = 0, suffix = 0
        while prefix < min(old.length, new.length), old.character(at: prefix) == new.character(at: prefix) { prefix += 1 }
        while suffix < min(old.length, new.length) - prefix,
              old.character(at: old.length - 1 - suffix) == new.character(at: new.length - 1 - suffix) { suffix += 1 }
        let range = NSRange(location: prefix, length: old.length - suffix - prefix)
        let replacement = content.attributedSubstring(from: NSRange(location: prefix, length: new.length - suffix - prefix))
        guard range.length > 0 || replacement.length > 0 else { return takeLineStyles(from: content) }
        let delta = replacement.length - range.length
        func map(_ at: Int) -> Int {
            if at <= range.location { return at }
            if at >= NSMaxRange(range) { return at + delta }
            return range.location + replacement.length
        }
        let selections = selectedRanges.map(\.rangeValue).map { r in
            NSValue(range: NSRange(location: map(r.location), length: map(NSMaxRange(r)) - map(r.location)))
        }
        // The first line in view stays where it is when the change is above it.
        let scrollAnchor = firstVisibleCharacter().map { (at: $0, y: lineTop(at: $0)) }

        if range.location < undoReach {
            undoManager?.removeAllActions()
            undoReach = 0
        } else {
            breakUndoCoalescing()
        }
        isApplyingChange = true
        undoManager?.disableUndoRegistration()
        ownedStorage.beginEditing()
        ownedStorage.replaceCharacters(in: range, with: replacement)
        ownedStorage.endEditing()
        undoManager?.enableUndoRegistration()
        isApplyingChange = false
        takeLineStyles(from: content)
        flushRestyle()
        setSelectedRanges(selections, affinity: .downstream, stillSelecting: false)

        if let anchor = scrollAnchor, anchor.at >= NSMaxRange(range), let clip = enclosingScrollView?.contentView,
           let before = anchor.y, let after = lineTop(at: map(anchor.at)), after != before {
            clip.setBoundsOrigin(NSPoint(x: clip.bounds.origin.x, y: clip.bounds.origin.y + after - before))
            enclosingScrollView?.reflectScrolledClipView(clip)
        }
    }

    /// Gives each line the style it has in `content` (the same text), as a change Undo doesn't record.
    private func takeLineStyles(from content: NSAttributedString) {
        guard content.length == ns.length else { return }
        var changes: [(NSRange, LineStyleValue)] = []
        for para in ns.paragraphs() {
            if let style = content.lineStyle(atParagraph: para.location), style != ownedStorage.lineStyle(atParagraph: para.location) {
                changes.append((para, style))
            }
        }
        let trailing = content.trailingLineStyle
        guard !changes.isEmpty || (trailing != nil && trailing != ownedStorage.trailingLineStyle) else { return }
        isApplyingChange = true
        undoManager?.disableUndoRegistration()
        ownedStorage.beginEditing()
        for (para, style) in changes { ownedStorage.addAttribute(.stLineStyle, value: style, range: para) }
        ownedStorage.endEditing()
        if let trailing, trailing != ownedStorage.trailingLineStyle { setTrailingLineStyle(trailing) }
        undoManager?.enableUndoRegistration()
        isApplyingChange = false
        flushRestyle()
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
