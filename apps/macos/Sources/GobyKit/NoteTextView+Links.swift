import AppKit

extension NoteTextView {
    // MARK: Link chips

    typealias ChipEditorPresenter = (NoteTextView, LinkChip, Bool, NSRect, @escaping (LinkChipEditor.Result?) -> Void) -> Void

    /// Shows the chip editor. Checks swap it out so no popover appears.
    nonisolated(unsafe) static var presentChipEditor: ChipEditorPresenter = { view, chip, isNew, rect, finish in
        view.chipPopover = LinkChipEditor.show(for: chip, isNew: isNew, relativeTo: rect, of: view,
                                               suggestions: { [weak view] in view?.linkSuggestions() ?? [] },
                                               openAddress: { [weak view] address in view?.open(LinkChip(url: address)) },
                                               onFinish: finish)
    }

    /// Where ⌘K looks for an address to start the new chip with.
    nonisolated(unsafe) static var linkPasteboard: NSPasteboard = .general

    /// Whether the caret, or any part of the selection, is code.
    var isSelectionInCode: Bool {
        let sel = selectedRange()
        return sel.length == 0 ? isCaretInCode : !codeRanges(overlapping: sel).isEmpty
    }

    /// The attachment of type `A` whose character is under `point` (view coordinates): its
    /// character and glyph index, and the rect of its glyph, in view coordinates. It may be
    /// smaller than that rect: callers check what's really been hit.
    func attachment<A: NSTextAttachment>(_: A.Type, at point: NSPoint) -> (index: Int, glyph: Int, attachment: A, rect: NSRect)? {
        guard ownedStorage.length > 0, let container = textContainer else { return nil }
        let p = NSPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        let glyph = noteLayoutManager.glyphIndex(for: p, in: container, fractionOfDistanceThroughGlyph: nil)
        guard glyph < noteLayoutManager.numberOfGlyphs else { return nil }
        let index = noteLayoutManager.characterIndexForGlyph(at: glyph)
        guard index < ownedStorage.length,
              let attachment = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? A else { return nil }
        let rect = noteLayoutManager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
            .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
        return (index, glyph, attachment, rect)
    }

    /// The chip drawn under `point` (in view coordinates), with its character index.
    func chip(at point: NSPoint) -> (Int, LinkChipAttachment)? {
        guard let hit = attachment(LinkChipAttachment.self, at: point), hit.rect.contains(point) else { return nil }
        return (hit.index, hit.attachment)
    }

    /// Where the character at `index` is drawn, in view coordinates.
    func rect(forCharacterAt index: Int) -> NSRect {
        guard let container = textContainer else { return .zero }
        let glyphs = noteLayoutManager.glyphRange(forCharacterRange: NSRange(location: index, length: 1), actualCharacterRange: nil)
        return noteLayoutManager.boundingRect(forGlyphRange: glyphs, in: container)
            .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    /// The character index of `chip`, if it's still in the text.
    func location(of chip: LinkChip) -> Int? { ownedStorage.location(of: LinkChipAttachment.self) { $0.chip === chip } }

    private func redraw(_ chip: LinkChip, relayout: Bool) {
        guard let index = location(of: chip) else { return }
        let range = NSRange(location: index, length: 1)
        if relayout { noteLayoutManager.invalidateLayout(forCharacterRange: range, actualCharacterRange: nil) }
        noteLayoutManager.invalidateDisplay(forCharacterRange: range)
    }

    func setHoveredChip(_ index: Int?) {
        let attachment = index.flatMap { ownedStorage.attribute(.attachment, at: $0, effectiveRange: nil) as? LinkChipAttachment }
        guard attachment !== hoveredChip else { return }
        for (candidate, on) in [(hoveredChip, false), (attachment, true)] {
            guard let candidate, let cell = candidate.attachmentCell as? LinkChipCell else { continue }
            cell.isHovered = on
            redraw(candidate.chip, relayout: false)
        }
        hoveredChip = attachment
        toolTip = attachment?.chip.url
    }

    func open(_ chip: LinkChip) {
        if let target = NoteLinkTarget(chip.url) { return follow(target) }
        guard !chip.url.isEmpty, let url = URL(string: chip.url) else { NSSound.beep(); return }
        NSWorkspace.shared.open(url)
    }

    /// ⌘K: makes a new chip at the caret and opens its editor, starting from the address on the
    /// clipboard if there is one. Selected text becomes the title (or the address, if it is one).
    /// With just a chip selected, edits that chip.
    @objc public func insertLink(_ sender: Any?) {
        guard isEditable, selectedRanges.count == 1, !isSelectionInCode else { NSSound.beep(); return }
        let sel = selectedRange()
        if sel.length == 1,
           let attachment = ownedStorage.attribute(.attachment, at: sel.location, effectiveRange: nil) as? LinkChipAttachment {
            editChip(attachment, at: sel.location, isNew: false)
            return
        }
        var url = Self.linkPasteboard.string(forType: .string).flatMap(LinkChip.webURL(in:))?.absoluteString ?? ""
        var title = ""
        if sel.length > 0 {
            let selected = ns.substring(with: sel).replacingOccurrences(of: "\u{FFFC}", with: "")
            if let typed = LinkChip.webURL(in: selected) {
                url = typed.absoluteString
            } else if !selected.contains(where: \.isNewline) {
                title = selected.trimmingCharacters(in: .whitespaces)
            }
        }
        let chip = LinkChip(url: url, title: title)
        let replacement = LinkChipAttachment.string(for: chip, attributes: attributesForInsertion(at: sel))
        var inserted = false
        asSeparateUndoStep {
            guard shouldChangeText(in: sel, replacementString: replacement.string) else { return }
            ownedStorage.replaceCharacters(in: sel, with: replacement)
            didChangeText()
            undoManager?.setActionName(Self.insertLinkActionName)
            setSelectedRange(NSRange(location: sel.location + 1, length: 0))
            inserted = true
        }
        guard inserted, let attachment = ownedStorage.attribute(.attachment, at: sel.location, effectiveRange: nil)
                as? LinkChipAttachment else { return }
        editChip(attachment, at: sel.location, isNew: true)
    }

    static let insertLinkActionName = "Insert Link"

    func editChip(_ attachment: LinkChipAttachment, at index: Int, isNew: Bool) {
        guard isEditable else { return }
        // Right-clicking a chip in another note doesn't focus that note, so bring it forward
        // first; otherwise the popover can open behind the note that was in front.
        if let window, !window.isKeyWindow || window.firstResponder !== self {
            if !NSApp.isActive { NSApp.activate() }
            window.makeKeyAndOrderFront(nil)
            window.makeFirstResponder(self)
        }
        scrollRangeToVisible(NSRange(location: index, length: 1))
        Self.presentChipEditor(self, attachment.chip, isNew, rect(forCharacterAt: index)) { [weak self] result in
            self?.chipPopover = nil
            self?.finishEditing(attachment, isNew: isNew, result: result)
        }
    }

    /// Applies what was done in the chip editor. A new chip is filled in place, so a single
    /// undo removes it; changes to an existing chip are their own undoable step.
    func finishEditing(_ attachment: LinkChipAttachment, isNew: Bool, result: LinkChipEditor.Result?) {
        let old = attachment.chip
        guard let index = location(of: old) else { return }
        guard let result, !result.url.isEmpty else {
            // Escape on a new chip, or an emptied address: the chip goes.
            if isNew || result != nil { removeChip(at: index, undoingInsert: isNew) }
            return
        }
        let urlChanged = result.url != old.url
        var title = result.title
        // A title that came from the old page is looked up again for the new one.
        if urlChanged && !isNew && title == old.title { title = "" }
        var icon = result.iconEdited ? result.icon.flatMap(LinkChip.thumbnail) : old.icon
        if urlChanged && !result.iconEdited { icon = nil }
        let lookUpTitle = title.isEmpty
        let lookUpIcon = icon == nil && (urlChanged || result.iconEdited || isNew)

        let target: LinkChip
        if isNew {
            old.url = result.url
            old.title = title
            old.icon = icon
            target = old
            redraw(old, relayout: true)
            onChipChange?()
        } else {
            guard urlChanged || title != old.title || result.iconEdited else { return }
            target = LinkChip(url: result.url, title: title, icon: icon)
            let range = NSRange(location: index, length: 1)
            let attrs = Self.withoutDerivedKeys(ownedStorage.attributes(at: index, effectiveRange: nil))
            let replacement = LinkChipAttachment.string(for: target, attributes: attrs)
            asSeparateUndoStep {
                guard shouldChangeText(in: range, replacementString: replacement.string) else { return }
                ownedStorage.replaceCharacters(in: range, with: replacement)
                didChangeText()
                undoManager?.setActionName("Edit Link")
            }
        }
        if lookUpTitle || lookUpIcon { lookUp(target, title: lookUpTitle, icon: lookUpIcon) }
    }

    private func removeChip(at index: Int, undoingInsert: Bool) {
        if undoingInsert, let undo = undoManager, undo.canUndo, undo.undoActionName == Self.insertLinkActionName {
            undo.undo()
            return
        }
        applyEdits([(NSRange(location: index, length: 1), "")], selection: NSRange(location: index, length: 0),
                   actionName: "Remove Link")
    }

    /// Fills in a chip's missing title and icon from its page, when they arrive.
    func lookUp(_ chip: LinkChip, title: Bool, icon: Bool) {
        let requested = chip.url
        guard let url = URL(string: requested), ["http", "https"].contains(url.scheme?.lowercased() ?? "") else { return }
        LinkMetadata.fetch(url) { [weak self] result in
            guard chip.url == requested else { return }
            var changed = false
            if title, chip.title.isEmpty,
               let found = result.title?.trimmingCharacters(in: .whitespacesAndNewlines), !found.isEmpty {
                chip.title = found
                changed = true
            }
            if icon, chip.icon == nil, let found = result.icon.flatMap(LinkChip.thumbnail) {
                chip.icon = found
                changed = true
            }
            guard changed, let self, self.location(of: chip) != nil else { return }
            self.redraw(chip, relayout: true)
            self.onChipChange?()
        }
    }
}
