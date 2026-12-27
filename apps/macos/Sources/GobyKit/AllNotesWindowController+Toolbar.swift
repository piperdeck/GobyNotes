import AppKit

extension AllNotesWindowController {
    // MARK: Toolbar

    /// The buttons for the selected notes, which depend on the section.
    private func actionIdentifiers(for section: AllNotesSection) -> [NSToolbarItem.Identifier] {
        switch section {
        case .active: return [.allNotesStar, .allNotesArchive, .allNotesTrash]
        case .archive: return [.allNotesOpen, .allNotesUnarchive, .allNotesTrash]
        case .trash: return [.allNotesRestore, .allNotesDelete, .allNotesEmptyTrash]
        }
    }

    private static let allActionIdentifiers: Set<NSToolbarItem.Identifier> = [
        .allNotesStar, .allNotesArchive, .allNotesTrash, .allNotesOpen, .allNotesUnarchive, .allNotesRestore,
        .allNotesDelete, .allNotesEmptyTrash,
    ]

    func updateToolbarActions() {
        guard let toolbar = window?.toolbar else { return }
        let wanted = actionIdentifiers(for: actionSection)
        guard toolbar.items.map(\.itemIdentifier).filter(Self.allActionIdentifiers.contains) != wanted else { return }
        for i in toolbar.items.indices.reversed() where Self.allActionIdentifiers.contains(toolbar.items[i].itemIdentifier) {
            toolbar.removeItem(at: i)
        }
        let at = (toolbar.items.firstIndex { $0.itemIdentifier == .allNotesSearch }) ?? toolbar.items.count
        for (n, id) in wanted.enumerated() { toolbar.insertItem(withItemIdentifier: id, at: at + n) }
    }

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [.allNotesNew, .sidebarTrackingSeparator, .allNotesLayout, .allNotesSort, .flexibleSpace]
            + actionIdentifiers(for: actionSection) + [.allNotesSearch]
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [.allNotesNew, .sidebarTrackingSeparator, .allNotesLayout, .allNotesSort, .flexibleSpace, .allNotesSearch] + Array(Self.allActionIdentifiers)
    }

    func toolbar(_ toolbar: NSToolbar, itemForItemIdentifier identifier: NSToolbarItem.Identifier,
                 willBeInsertedIntoToolbar flag: Bool) -> NSToolbarItem? {
        switch identifier {
        case .allNotesSearch: return searchItem
        case .allNotesSort: return sortItem
        case .allNotesLayout: return layoutItem
        case .allNotesNew:
            return makeItem(identifier, label: "New Note", symbol: "square.and.pencil", tip: "New note (⌘N)",
                            action: #selector(newNote(_:)))
        case .allNotesStar:
            return makeItem(identifier, label: "Star", symbol: "star", tip: "Star the selected notes, keeping them first (⌃⌘S)",
                            action: #selector(toggleStarred(_:)))
        case .allNotesArchive:
            return makeItem(identifier, label: "Archive", symbol: "archivebox", tip: "Archive the selected notes (⌃⌘A)",
                            action: #selector(archiveNote(_:)))
        case .allNotesTrash:
            return makeItem(identifier, label: "Trash", symbol: "trash", tip: "Move the selected notes to the trash (⌘⌫)",
                            action: #selector(moveToTrash(_:)))
        case .allNotesOpen:
            return makeItem(identifier, label: "Open", symbol: "macwindow", tip: "Open the selected notes in windows, keeping them in the archive (⌘O)",
                            action: #selector(openSelectedNotes(_:)))
        case .allNotesUnarchive:
            return makeItem(identifier, label: "Unarchive", symbol: "arrow.up.bin",
                            tip: "Move the selected notes back to Active Notes (⌃⌘A)", action: #selector(moveToActive(_:)))
        case .allNotesRestore:
            let item = NSMenuToolbarItem(itemIdentifier: identifier)
            item.label = "Put Back"
            item.toolTip = "Put the selected notes back in Active Notes, or in the archive"
            item.image = NSImage(systemSymbolName: "arrow.uturn.backward", accessibilityDescription: "Put Back")
            item.target = self
            item.action = #selector(moveToActive(_:))
            let menu = NSMenu()
            menu.addItem(withTitle: "Put Back in Active Notes", action: #selector(moveToActive(_:)), keyEquivalent: "").target = self
            menu.addItem(withTitle: "Put Back in Archive", action: #selector(moveToArchive(_:)), keyEquivalent: "").target = self
            item.menu = menu
            return item
        case .allNotesDelete:
            return makeItem(identifier, label: "Delete", symbol: "trash.slash", tip: "Delete the selected notes permanently",
                            action: #selector(deletePermanently(_:)))
        case .allNotesEmptyTrash:
            return makeItem(identifier, label: "Empty Trash", symbol: "xmark.bin", tip: "Delete every note in the trash permanently",
                            action: #selector(emptyTrash(_:)))
        default:
            return nil
        }
    }

    private func makeItem(_ identifier: NSToolbarItem.Identifier, label: String, symbol: String, tip: String,
                          action: Selector) -> NSToolbarItem {
        let item = NSToolbarItem(itemIdentifier: identifier)
        item.label = label
        item.paletteLabel = label
        item.toolTip = tip
        item.image = NSImage(systemSymbolName: symbol, accessibilityDescription: label)
        item.isBordered = true
        item.target = self
        item.action = action
        return item
    }
}

extension NSToolbarItem.Identifier {
    static let allNotesSearch = NSToolbarItem.Identifier("allNotesSearch")
    static let allNotesSort = NSToolbarItem.Identifier("allNotesSort")
    static let allNotesLayout = NSToolbarItem.Identifier("allNotesLayout")
    static let allNotesNew = NSToolbarItem.Identifier("allNotesNew")
    static let allNotesStar = NSToolbarItem.Identifier("allNotesStar")
    static let allNotesArchive = NSToolbarItem.Identifier("allNotesArchive")
    static let allNotesTrash = NSToolbarItem.Identifier("allNotesTrash")
    static let allNotesOpen = NSToolbarItem.Identifier("allNotesOpen")
    static let allNotesUnarchive = NSToolbarItem.Identifier("allNotesUnarchive")
    static let allNotesRestore = NSToolbarItem.Identifier("allNotesRestore")
    static let allNotesDelete = NSToolbarItem.Identifier("allNotesDelete")
    static let allNotesEmptyTrash = NSToolbarItem.Identifier("allNotesEmptyTrash")
}
