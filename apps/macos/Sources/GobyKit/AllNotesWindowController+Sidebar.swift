import AppKit
import GobyCore

extension AllNotesWindowController {
    // MARK: Sidebar

    func makeSidebarController() -> NSViewController {
        for table in [sectionTable, tagTable] {
            let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("main"))
            column.resizingMask = .autoresizingMask
            table.addTableColumn(column)
            table.headerView = nil
            table.style = .sourceList
            table.rowHeight = 28
            table.dataSource = self
            table.delegate = self
            table.backgroundColor = .clear
            table.intercellSpacing = NSSize(width: 0, height: 2)
        }
        sectionTable.allowsEmptySelection = true
        sectionTable.registerForDraggedTypes([.gobyNotes])
        sectionTable.setDraggingSourceOperationMask(.move, forLocal: true)
        tagTable.allowsEmptySelection = true
        tagTable.target = self
        tagTable.action = #selector(tagClicked(_:))
        tagTable.registerForDraggedTypes([.gobyTag])
        tagTable.setDraggingSourceOperationMask(.move, forLocal: true)
        tagTable.onEscape = { [weak self] in self?.selectTag(nil) }
        tagTable.menu = tagMenu

        let sectionScroll = FixedScrollView()
        sectionScroll.documentView = sectionTable
        sectionScroll.drawsBackground = false
        sectionScroll.hasVerticalScroller = false
        sectionScroll.verticalScrollElasticity = .none
        sectionScroll.horizontalScrollElasticity = .none
        sectionScroll.automaticallyAdjustsContentInsets = false

        tagsHeader.font = .systemFont(ofSize: 11, weight: .semibold)
        tagsHeader.textColor = .secondaryLabelColor

        tagSortButton.isBordered = false
        tagSortButton.bezelStyle = .accessoryBarAction
        (tagSortButton.cell as? NSPopUpButtonCell)?.arrowPosition = .noArrow
        tagSortButton.toolTip = "Sort Tags"
        tagSortButton.menu = NSMenu()
        tagSortButton.menu?.delegate = self
        let icon = NSMenuItem(title: "", action: nil, keyEquivalent: "")
        icon.image = NSImage(systemSymbolName: "arrow.up.arrow.down", accessibilityDescription: "Sort Tags")?
            .withSymbolConfiguration(.init(pointSize: 11, weight: .medium))
        tagSortButton.menu?.addItem(icon)

        let tagScroll = NSScrollView()
        tagScroll.documentView = tagTable
        tagScroll.drawsBackground = false
        tagScroll.hasVerticalScroller = true
        tagScroll.autohidesScrollers = true
        tagScroll.automaticallyAdjustsContentInsets = false

        settingsButton.isBordered = false
        settingsButton.bezelStyle = .accessoryBarAction
        settingsButton.image = NSImage(systemSymbolName: "gearshape", accessibilityDescription: "Settings")?
            .withSymbolConfiguration(.init(pointSize: 14, weight: .regular))
        settingsButton.imagePosition = .imageOnly
        settingsButton.contentTintColor = .secondaryLabelColor
        settingsButton.toolTip = "Goby Settings (⌘,)"
        settingsButton.target = self
        settingsButton.action = #selector(showSettings(_:))

        let view = NSView()
        for v in [sectionScroll, tagsHeader, tagSortButton, tagScroll, settingsButton] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(v)
        }
        sectionHeight = sectionScroll.heightAnchor.constraint(equalToConstant: 100)
        sectionHeight.priority = .required
        NSLayoutConstraint.activate([
            sectionScroll.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 8),
            sectionScroll.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            sectionScroll.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            sectionHeight,
            tagsHeader.topAnchor.constraint(equalTo: sectionScroll.bottomAnchor, constant: 16),
            tagsHeader.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 20),
            tagSortButton.centerYAnchor.constraint(equalTo: tagsHeader.centerYAnchor),
            tagSortButton.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -12),
            tagScroll.topAnchor.constraint(equalTo: tagsHeader.bottomAnchor, constant: 4),
            tagScroll.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tagScroll.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tagScroll.bottomAnchor.constraint(equalTo: settingsButton.topAnchor, constant: -6),
            settingsButton.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            settingsButton.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -12),
            settingsButton.widthAnchor.constraint(equalToConstant: 28),
            settingsButton.heightAnchor.constraint(equalToConstant: 24),
        ])
        let controller = NSViewController()
        controller.view = view
        return controller
    }

    func numberOfRows(in tableView: NSTableView) -> Int {
        tableView === sectionTable ? AllNotesSection.allCases.count : tags.count
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let id = NSUserInterfaceItemIdentifier("SidebarCell")
        let cell = tableView.makeView(withIdentifier: id, owner: nil) as? SidebarCellView ?? SidebarCellView(identifier: id)
        if tableView === sectionTable {
            let section = AllNotesSection.allCases[row]
            cell.configure(title: section.title, symbol: section.symbol, count: store.notes(in: section.state).count)
        } else {
            let tag = tags[row]
            cell.configure(title: tag.name, symbol: "number", count: tag.count, tint: TagColors.ink(for: tag.name))
        }
        return cell
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        guard !updatingSidebar else { return }
        if notification.object as? NSTableView === sectionTable {
            let row = sectionTable.selectedRow
            guard AllNotesSection.allCases.indices.contains(row) else { return }
            setSection(AllNotesSection.allCases[row])
        } else if notification.object as? NSTableView === tagTable, NSApp.currentEvent?.type == .keyDown {
            // Moving through the tags with the arrow keys filters by each in turn.
            let row = tagTable.selectedRow
            selectTag(tags.indices.contains(row) ? tags[row].key : nil)
        }
    }

    /// Clicking a tag filters by it; clicking it again shows every note again.
    @objc private func tagClicked(_ sender: Any?) {
        let row = tagTable.clickedRow
        guard tags.indices.contains(row) else { return selectTag(nil) }
        let key = tags[row].key
        selectTag(key == selectedTag ? nil : key)
    }

    /// Shows the notes with the tag `key`, or (nil) goes back to the section chosen last.
    func selectTag(_ key: String?) {
        guard key != selectedTag else { return }
        selectedTag = key
        collectionView.deselectAll(nil)
        updateToolbarActions()
        reload()
    }

    func setSection(_ new: AllNotesSection) {
        guard new != section || selectedTag != nil else { return }
        section = new
        selectedTag = nil
        collectionView.deselectAll(nil)
        updateToolbarActions()
        reload()
    }

    /// The section whose actions apply: the chosen one, or Active Notes in a tag's view
    /// (where archive and unarchive go by the notes themselves).
    var actionSection: AllNotesSection { selectedTag == nil ? section : .active }

    func fitSectionTable() {
        let rows = sectionTable.numberOfRows
        guard rows > 0 else { return }
        let first = sectionTable.rect(ofRow: 0), last = sectionTable.rect(ofRow: rows - 1)
        // The source-list style's padding is the same below the rows as above them.
        let height = ceil(last.maxY + first.minY)
        if sectionHeight.constant != height { sectionHeight.constant = height }
    }

    /// Shows the new order of tags. When only their order changed (a new sort, or a tag
    /// dragged), they slide to their new places.
    func updateTagTable(from old: [SidebarTag]) {
        let oldKeys = old.map(\.key), newKeys = tags.map(\.key)
        guard oldKeys != newKeys, oldKeys.count == newKeys.count, Set(oldKeys) == Set(newKeys),
              tagTable.numberOfRows == oldKeys.count else { return tagTable.reloadData() }
        var working = oldKeys
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0.3
            context.allowsImplicitAnimation = true
            tagTable.beginUpdates()
            for (i, key) in newKeys.enumerated() {
                guard let from = working.firstIndex(of: key), from != i else { continue }
                tagTable.moveRow(at: from, to: i)
                working.insert(working.remove(at: from), at: i)
            }
            tagTable.endUpdates()
        }
        tagTable.reloadData(forRowIndexes: IndexSet(integersIn: 0..<newKeys.count), columnIndexes: [0])
    }

    // Dragging notes onto a section moves them there; dragging a tag puts it in a new place.

    func tableView(_ tableView: NSTableView, pasteboardWriterForRow row: Int) -> NSPasteboardWriting? {
        guard tableView === tagTable, tags.indices.contains(row) else { return nil }
        let item = NSPasteboardItem()
        item.setString(tags[row].key, forType: .gobyTag)
        return item
    }

    func tableView(_ tableView: NSTableView, validateDrop info: NSDraggingInfo, proposedRow row: Int,
                   proposedDropOperation operation: NSTableView.DropOperation) -> NSDragOperation {
        if tableView === sectionTable {
            guard info.draggingPasteboard.types?.contains(.gobyNotes) == true,
                  AllNotesSection.allCases.indices.contains(row) else { return [] }
            if operation == .above { tableView.setDropRow(row, dropOperation: .on) }
            return AllNotesSection.allCases[row] == section && selectedTag == nil ? [] : .move
        }
        guard info.draggingPasteboard.types?.contains(.gobyTag) == true else { return [] }
        if operation == .on { tableView.setDropRow(row, dropOperation: .above) }
        return .move
    }

    func tableView(_ tableView: NSTableView, acceptDrop info: NSDraggingInfo, row: Int,
                   dropOperation: NSTableView.DropOperation) -> Bool {
        if tableView === sectionTable {
            let ids = Self.noteIDs(on: info.draggingPasteboard)
            guard !ids.isEmpty, AllNotesSection.allCases.indices.contains(row) else { return false }
            move(ids, to: AllNotesSection.allCases[row])
            return true
        }
        guard let key = info.draggingPasteboard.string(forType: .gobyTag) else { return false }
        moveTag(key, toRow: row)
        return true
    }

    /// Puts a tag at `row` in the sidebar, switching the tags to the manual order.
    func moveTag(_ key: String, toRow row: Int) {
        var order = tags.map(\.key)
        // The rest of the manual order (tags no note has now) keeps its place after these.
        let others = manualTagOrder.filter { !order.contains($0) }
        guard let from = order.firstIndex(of: key) else { return }
        order.remove(at: from)
        order.insert(key, at: min(from < row ? row - 1 : row, order.count))
        manualTagOrder = order + others
        tagSort = .manual
        reload()
    }

    func updateTagMenu(_ menu: NSMenu) {
        menu.removeAllItems()
        let row = tagTable.clickedRow
        guard tags.indices.contains(row) else { return }
        let name = tags[row].name
        menu.addItem(withTitle: "Rename #\(name)…", action: #selector(askToRenameTag(_:)), keyEquivalent: "").target = self
        let color = NSMenuItem(title: "Tag Color", action: nil, keyEquivalent: "")
        color.submenu = TagColors.menu(for: name)
        menu.addItem(color)
        menu.addItem(.separator())
        let delete = menu.addItem(withTitle: "Delete #\(name)…", action: #selector(confirmDeleteTag(_:)), keyEquivalent: "")
        delete.target = self
        delete.attributedTitle = NSAttributedString(string: delete.title, attributes: [
            .foregroundColor: NSColor.systemRed, .font: NSFont.menuFont(ofSize: 0),
        ])
        for item in menu.items { item.representedObject = name }
    }

    /// Asks for a tag's new name, then renames it in every note.
    @objc func askToRenameTag(_ sender: NSMenuItem) {
        guard let old = sender.representedObject as? String, let window else { return }
        let alert = NSAlert()
        alert.messageText = "Rename #\(old)"
        alert.informativeText = "It’s renamed in every note it’s in."
        let field = NSTextField(string: old)
        field.frame = NSRect(x: 0, y: 0, width: 240, height: 24)
        alert.accessoryView = field
        alert.addButton(withTitle: "Rename")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            guard let new = Self.tagName(field.stringValue) else { return NSSound.beep() }
            self?.renameTag(old, to: new)
        }
    }

    func renameTag(_ old: String, to new: String) {
        guard new != old else { return }
        notes?.renameTag(old, to: new)
        let oldKey = TagParser.key(old), newKey = TagParser.key(new)
        manualTagOrder = manualTagOrder.map { $0 == oldKey ? newKey : $0 }.reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }
        if selectedTag == oldKey { selectedTag = newKey }
        reload()
    }

    /// Asks, then takes a tag out of every note it's in.
    @objc func confirmDeleteTag(_ sender: NSMenuItem) {
        guard let name = sender.representedObject as? String, let window else { return }
        let count = store.notes.values.filter { $0.tags.contains { TagParser.key($0) == TagParser.key(name) } }.count
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "Delete #\(name)?"
        alert.informativeText = count == 1 ? "It’s taken out of the 1 note it’s in." : "It’s taken out of the \(count) notes it’s in."
        alert.addButton(withTitle: "Delete").hasDestructiveAction = true
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { [weak self] response in
            if response == .alertFirstButtonReturn { self?.deleteTag(name) }
        }
    }

    func deleteTag(_ name: String) {
        notes?.deleteTag(name)
        manualTagOrder.removeAll { $0 == TagParser.key(name) }
        reload()
    }

    /// `text` as a tag's name, without a `#`, if it can be one.
    static func tagName(_ text: String) -> String? {
        var name = text.trimmingCharacters(in: .whitespacesAndNewlines)
        while name.hasPrefix("#") { name.removeFirst() }
        let ns = "#" + name as NSString
        guard let span = TagParser.spans(ns, in: NSRange(location: 0, length: ns.length)).first, span.length == ns.length else { return nil }
        return name
    }

    /// Asks for a tag, new or one already used, and adds it to the selected notes.
    @objc func addTagToNotes(_ sender: Any?) {
        let ids = targetIDs
        guard !ids.isEmpty, let window else { return NSSound.beep() }
        let alert = NSAlert()
        alert.messageText = ids.count == 1 ? "Add a Tag to the Note" : "Add a Tag to \(ids.count) Notes"
        alert.informativeText = "It goes after the tags on the first line, or on a new first line of its own."
        let field = NSComboBox(frame: NSRect(x: 0, y: 0, width: 240, height: 26))
        field.completes = true
        field.placeholderString = "#tag"
        field.addItems(withObjectValues: TagCount.counting(store.tagLists()).map { "#" + $0.name })
        field.numberOfVisibleItems = 10
        alert.accessoryView = field
        alert.addButton(withTitle: "Add")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            guard let name = Self.tagName(field.stringValue) else { return NSSound.beep() }
            self?.addTag(name, to: ids)
        }
    }

    func addTag(_ name: String, to ids: [UUID]) {
        // Spelled as it is already, if it's used anywhere.
        let existing = TagCount.counting(store.tagLists()).first { TagParser.key($0.name) == TagParser.key(name) }?.name
        notes?.addTag(existing ?? name, to: ids)
        reload()
    }

    @objc func setNotesColor(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String, let color = NoteColor(rawValue: raw) else { return }
        let ids = targetIDs
        guard !ids.isEmpty else { return NSSound.beep() }
        notes?.setColor(ids, color)
    }

    func notesColorMenu() -> NSMenu {
        let menu = NSMenu(title: "Color")
        let current = Set(targetNotes.map(\.color))
        for color in NoteColor.allCases {
            let item = menu.addItem(withTitle: color.displayName, action: #selector(setNotesColor(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = color.rawValue
            item.state = current == [color] ? .on : current.contains(color) ? .mixed : .off
            item.showInTitle(NotePalette.swatch(color))
        }
        return menu
    }

    @objc func chooseTagSort(_ sender: NSMenuItem) {
        guard let sort = TagSort(rawValue: sender.representedObject as? String ?? "") else { return }
        setTagSort(sort)
    }

    func setTagSort(_ sort: TagSort) {
        if sort == .manual, tagSort != .manual {
            // Manual starts from the order the tags are in now.
            let shown = tags.map(\.key)
            manualTagOrder = shown + manualTagOrder.filter { !shown.contains($0) }
        }
        tagSort = sort
        reload()
    }
}

/// The sidebar's lists: Escape clears the tag filter.
final class SidebarTableView: NSTableView {
    var onEscape: (() -> Void)?

    override func cancelOperation(_ sender: Any?) {
        if let onEscape { onEscape() } else { super.cancelOperation(sender) }
    }
}

final class SidebarCellView: NSTableCellView {
    private let icon = NSImageView()
    private let label = NSTextField(labelWithString: "")
    private let countLabel = NSTextField(labelWithString: "")

    init(identifier: NSUserInterfaceItemIdentifier) {
        super.init(frame: .zero)
        self.identifier = identifier
        icon.symbolConfiguration = .init(pointSize: 13, weight: .regular)
        icon.contentTintColor = .controlAccentColor
        label.lineBreakMode = .byTruncatingTail
        label.font = .systemFont(ofSize: 13)
        countLabel.font = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        countLabel.textColor = .secondaryLabelColor
        countLabel.alignment = .right
        for v in [icon, label, countLabel] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            addSubview(v)
        }
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        countLabel.setContentHuggingPriority(.required, for: .horizontal)
        textField = label
        imageView = icon
        NSLayoutConstraint.activate([
            icon.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 4),
            icon.centerYAnchor.constraint(equalTo: centerYAnchor),
            icon.widthAnchor.constraint(equalToConstant: 18),
            label.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 6),
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
            countLabel.leadingAnchor.constraint(greaterThanOrEqualTo: label.trailingAnchor, constant: 6),
            countLabel.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -6),
            countLabel.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func configure(title: String, symbol: String, count: Int, tint: NSColor = .controlAccentColor) {
        icon.contentTintColor = tint
        label.stringValue = title
        icon.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
        countLabel.stringValue = count > 0 ? "\(count)" : ""
    }
}
