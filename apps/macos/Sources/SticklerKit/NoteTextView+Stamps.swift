import AppKit
import SticklerCore

/// Date stamps (`:now`, `:today`) in the editor. Unlike widgets they sit inline, in the text,
/// like link chips: typing `:now ` anywhere a word could start makes one.
extension NoteTextView {
    // MARK: Finding stamps

    /// The stamp drawn under `point` (view coordinates), with its index and rect.
    func stamp(at point: NSPoint) -> (index: Int, attachment: StampAttachment, rect: NSRect)? {
        guard let hit = attachment(StampAttachment.self, at: point), hit.rect.contains(point) else { return nil }
        return (hit.index, hit.attachment, hit.rect)
    }

    func setHoveredStamp(_ attachment: StampAttachment?) {
        guard attachment !== hoveredStamp else { return }
        for (candidate, on) in [(hoveredStamp, false), (attachment, true)] {
            guard let candidate, let cell = candidate.attachmentCell as? StampCell else { continue }
            cell.isHovered = on
            if let index = location(of: candidate) {
                noteLayoutManager.invalidateDisplay(forCharacterRange: NSRange(location: index, length: 1))
            }
        }
        hoveredStamp = attachment
    }

    func location(of attachment: StampAttachment) -> Int? { ownedStorage.location(of: attachment) }

    // MARK: Changing stamps

    /// Shows the date picker for the stamp at `index`.
    func showStampEditor(at index: Int) {
        guard isEditable, index < ownedStorage.length,
              let attachment = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? StampAttachment
        else { return }
        if let window, !window.isKeyWindow || window.firstResponder !== self {
            if !NSApp.isActive { NSApp.activate() }
            window.makeKeyAndOrderFront(nil)
            window.makeFirstResponder(self)
        }
        scrollRangeToVisible(NSRange(location: index, length: 1))
        let value = StampEditor.Value(kind: attachment.block.kind, date: attachment.block.date)
        Self.presentStampEditor(self, value, rect(forCharacterAt: index)) { [weak self] value in
            self?.setStamp(at: index, kind: value.kind, date: value.date)
        }
    }

    /// Shows the stamp popover. Checks swap it out so no popover appears.
    nonisolated(unsafe) static var presentStampEditor: (NoteTextView, StampEditor.Value, NSRect,
                                                        @escaping (StampEditor.Value) -> Void) -> Void = { view, value, rect, change in
        StampEditor.show(value, relativeTo: rect, of: view, onChange: change)
    }

    /// Changes the stamp at `index`, as one undoable step.
    func setStamp(at index: Int, kind: NoteStamp.Kind? = nil, date: Date? = nil) {
        guard isEditable, index < ownedStorage.length,
              let old = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? StampAttachment else { return }
        let block = old.block.duplicate()
        block.kind = kind ?? block.kind
        block.date = date ?? block.date
        guard block.kind != old.block.kind || block.date != old.block.date else { return }
        let actionName = block.kind.changeName(from: old.block.kind)
        let range = NSRange(location: index, length: 1)
        let selection = selectedRange()
        let attrs = Self.withoutDerivedKeys(ownedStorage.attributes(at: index, effectiveRange: nil))
        let replacement = StampAttachment.string(for: block, attributes: attrs)
        breakUndoCoalescing()
        guard shouldChangeText(in: range, replacementString: replacement.string) else { return }
        ownedStorage.replaceCharacters(in: range, with: replacement)
        didChangeText()
        undoManager?.setActionName(actionName)
        breakUndoCoalescing()
        setSelectedRange(selection)
    }

    // MARK: Right-click menu

    /// The menu for a right-clicked stamp: change it, set it to now, or turn it into the other kind.
    func stampMenu(for event: NSEvent) -> NSMenu? {
        guard isEditable, let hit = stamp(at: convert(event.locationInWindow, from: nil)) else { return nil }
        return hit.attachment.block.kind.menu(target: self, object: hit.attachment, actions: [
            #selector(editStampFromMenu(_:)), #selector(setStampToNow(_:)), #selector(switchStampKind(_:)), #selector(copyStampText(_:)),
        ])
    }

    private func stampIndex(_ sender: Any?) -> (Int, StampAttachment)? {
        guard let attachment = (sender as? NSMenuItem)?.representedObject as? StampAttachment,
              let index = location(of: attachment) else { return nil }
        return (index, attachment)
    }

    @objc func editStampFromMenu(_ sender: Any?) {
        guard let (index, _) = stampIndex(sender) else { return }
        // After the menu has closed, so the popover isn't dismissed with it.
        DispatchQueue.main.async { [weak self] in self?.showStampEditor(at: index) }
    }

    @objc func setStampToNow(_ sender: Any?) {
        guard let (index, _) = stampIndex(sender) else { return }
        setStamp(at: index, date: Date())
    }

    @objc func switchStampKind(_ sender: Any?) {
        guard let (index, attachment) = stampIndex(sender) else { return }
        setStamp(at: index, kind: attachment.block.kind.other)
    }

    @objc func copyStampText(_ sender: Any?) {
        guard let (index, attachment) = stampIndex(sender) else { return }
        let pboard = NSPasteboard.general
        pboard.clearContents()
        pboard.setString(attachment.block.noteStamp(at: index).text, forType: .string)
    }
}

// Shared by stamps in a note's text and in table cells.
extension NoteStamp.Kind {
    /// The undo name for a stamp changed from `old` to this kind (or, the kind kept, to another date).
    func changeName(from old: NoteStamp.Kind) -> String {
        self != old ? (showsTime ? "Show Time" : "Hide Time") : (showsTime ? "Change Date and Time" : "Change Date")
    }

    /// The right-click menu for a stamp of this kind. `actions` are change, set to now, switch
    /// kind and copy as text, each sent to `target` with `object` as the item's represented object.
    func menu(target: AnyObject, object: Any, actions: [Selector]) -> NSMenu {
        let titles = [showsTime ? "Change Date and Time…" : "Change Date…", showsTime ? "Set to Now" : "Set to Today",
                      showsTime ? "Change to \(NoteWidget.character)today (Date Only)" : "Change to \(NoteWidget.character)now (Date and Time)", "Copy as Text"]
        let menu = NSMenu()
        for (n, (title, action)) in zip(titles, actions).enumerated() {
            if n == 2 || n == 3 { menu.addItem(.separator()) }
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            item.target = target
            item.representedObject = object
        }
        return menu
    }
}
