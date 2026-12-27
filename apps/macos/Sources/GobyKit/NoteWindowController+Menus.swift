import AppKit
import GobySync
import GobyCore

extension NoteWindowController {
    // MARK: Menus

    func textStyleMenu() -> NSMenu {
        let menu = NSMenu(title: "Text Style")
        let current = textView.focused.currentTextStyle
        for style in NoteTextView.TextStyle.allCases where (textView.editingTable == nil || style.fitsCell) && (textView.editingChecklist == nil || style.fitsChecklist) {
            let item = NSMenuItem(title: style.rawValue, action: #selector(chooseTextStyle(_:)), keyEquivalent: "")
            item.representedObject = style.rawValue
            item.state = style == current ? .on : .off
            item.target = self
            menu.addItem(item)
        }
        return menu
    }

    @objc func chooseTextStyle(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String, let style = NoteTextView.TextStyle(rawValue: raw) else { return }
        textView.focused.applyTextStyle(style)
    }

    func fontMenu() -> NSMenu {
        let menu = MainMenu.fontMenu()
        menu.items.forEach { $0.target = self }
        return menu
    }

    /// Highlight colors for the note's text, from its title bar.
    func highlightColorMenu() -> NSMenu {
        let menu = NoteTextView.highlightColorMenu()
        menu.items.forEach { $0.target = textView.focused }
        return menu
    }

    func colorMenu() -> NSMenu {
        let menu = MainMenu.colorMenu()
        menu.items.forEach { $0.target = self }
        return menu
    }

    /// The ⋯ menu: whatever the bar had no room for, then note-wide actions.
    func moreMenu(hidden: [NoteTitleBar.Item]) -> NSMenu {
        let menu = NSMenu(title: "More")
        for item in NoteTitleBar.Item.visualOrder where hidden.contains(item) {
            switch item {
            case .undo:
                let entry = NSMenuItem(title: canUndo ? undoTitle : item.title, action: #selector(undoInNote(_:)),
                                       keyEquivalent: "")
                entry.target = self
                menu.addItem(entry)
            case .bold, .italic, .strikethrough, .code, .highlight:
                let entry = NSMenuItem(title: item.title, action: item.action, keyEquivalent: "")
                entry.target = textView.focused
                menu.addItem(entry)
                if item == .highlight { menu.addItem(submenuItem(highlightColorMenu())) }
            case .textStyle:
                menu.addItem(submenuItem(textStyleMenu()))
            case .font:
                menu.addItem(submenuItem(fontMenu()))
            case .color:
                menu.addItem(submenuItem(colorMenu()))
            }
        }
        if !menu.items.isEmpty { menu.addItem(.separator()) }
        for (name, action) in [("Set Title…", #selector(editTitle(_:))), ("Copy Link to This Note", #selector(copyNoteLink(_:))),
                               ("Export…", #selector(exportNote(_:))),
                               ("Show in Finder", #selector(showInFinder(_:)))] {
            let entry = NSMenuItem(title: name, action: action, keyEquivalent: "")
            entry.target = self
            menu.addItem(entry)
        }
        if MainActor.assumeIsolated({ SyncSession.shared.account != nil }) {
            let share = NSMenuItem(title: "Share…", action: #selector(shareNote(_:)), keyEquivalent: "")
            share.target = self
            menu.addItem(share)
        }
        if Settings.shared.readerLayout, Settings.shared.readerContents {
            let contents = NSMenuItem(title: Settings.shared.contentsHidden(for: note.id) ? "Show Table of Contents" : "Hide Table of Contents",
                                      action: #selector(toggleReaderContents(_:)), keyEquivalent: "")
            contents.target = self
            menu.addItem(contents)
        }
        menu.addItem(.separator())
        let archive = NSMenuItem(title: "Archive", action: #selector(archiveNote(_:)), keyEquivalent: "")
        archive.target = self
        menu.addItem(archive)
        let trash = NSMenuItem(title: "Move to Trash", action: #selector(moveToTrash(_:)), keyEquivalent: "")
        trash.target = self
        // Red, like other destructive actions, in the menu's own font.
        trash.attributedTitle = NSAttributedString(string: trash.title, attributes: [
            .foregroundColor: NSColor.systemRed, .font: NSFont.menuFont(ofSize: 0),
        ])
        menu.addItem(trash)
        return menu
    }

    /// Shows or hides the headings in the margin, for this note on this Mac.
    @objc func toggleReaderContents(_ sender: Any?) {
        Settings.shared.setContentsHidden(!Settings.shared.contentsHidden(for: note.id), for: note.id)
    }

    /// The Archive button, Note ▸ Archive or ⌃⌘A: closes the window and keeps the note out of
    /// sight in the archive. In an archived note opened from the archive, takes it out of the
    /// archive instead, leaving it open.
    @objc func archiveNote(_ sender: Any?) {
        guard note.isArchived else { return notes?.archive([note.id]) ?? () }
        note = note.moved(to: .windowed)
        syncNote()
        if store.save(note) { isDirty = false }
        refreshBar()
    }

    /// The ⋯ menu's Move to Trash: closes the window and puts the note in the trash, where
    /// it stays for 30 days.
    @objc func moveToTrash(_ sender: Any?) {
        notes?.trash([note.id])
    }

    /// Note ▸ Star (⌃⌘S): stars or unstars the note.
    @objc func toggleStarred(_ sender: Any?) {
        notes?.setStarred([note.id], !note.starred)
    }

    /// Stars or unstars the note.
    func setStarred(_ starred: Bool) {
        guard note.isActive, note.starred != starred else { return }
        note.starred = starred
        syncNote()
        if store.save(note) { isDirty = false }
    }

    /// Copies a link to this note, which pasted into a note becomes a chip.
    @objc func copyNoteLink(_ sender: Any?) {
        NoteTextView.copyLink(to: NoteLinkTarget(note: note.id))
    }

    private func submenuItem(_ menu: NSMenu) -> NSMenuItem {
        let item = NSMenuItem(title: menu.title, action: nil, keyEquivalent: "")
        item.submenu = menu
        return item
    }
}

extension NoteWindowController: NSMenuItemValidation {
    public func validateMenuItem(_ item: NSMenuItem) -> Bool {
        let size = textView.style.fontSize
        switch item.action {
        case #selector(makeTextBigger(_:)):
            return size < NoteStyle.sizes.last!
        case #selector(makeTextSmaller(_:)):
            return size > NoteStyle.sizes.first!
        case #selector(makeTextStandardSize(_:)):
            return size != CGFloat(Settings.shared.defaultFontSize)
        case #selector(undoInNote(_:)):
            return canUndo
        case #selector(togglePinned(_:)):
            item.state = isPinned ? .on : .off
            return true
        case #selector(toggleCollapsed(_:)):
            item.title = isCollapsed ? "Expand Note" : "Collapse Note"
            return true
        case #selector(toggleStarred(_:)):
            item.title = note.starred ? "Unstar" : "Star"
            return note.isActive
        case #selector(archiveNote(_:)):
            item.title = note.isArchived ? "Unarchive" : "Archive"
            return true
        case #selector(setNoteColor(_:)):
            item.state = item.representedObject as? String == note.color.rawValue ? .on : .off
            return true
        case #selector(setNoteFont(_:)):
            item.state = item.representedObject as? String == textView.style.family.rawValue ? .on : .off
            return true
        default:
            return true
        }
    }
}
