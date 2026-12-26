import AppKit
import GobyCore
import GobySync

/// The parts of All Notes: active notes (with a window or without), the archive, and the trash.
enum AllNotesSection: Int, CaseIterable {
    case active, archive, trash

    var title: String {
        switch self {
        case .active: return "Active Notes"
        case .archive: return "Archive"
        case .trash: return "Trash"
        }
    }

    var symbol: String {
        switch self {
        case .active: return "note.text"
        case .archive: return "archivebox"
        case .trash: return "trash"
        }
    }

    var state: Note.State {
        switch self {
        case .active: return .active
        case .archive: return .archived
        case .trash: return .trashed
        }
    }

    init(_ state: Note.State) {
        switch state {
        case .windowed, .active: self = .active
        case .archived: self = .archive
        case .trashed: self = .trash
        }
    }
}

/// How All Notes lists notes, and how it orders them and their tags. Remembered between launches.
enum AllNotesLayout: String { case list, grid }

enum AllNotesSort: String, CaseIterable {
    case modified, created, stamped

    var title: String {
        switch self {
        case .modified: return "Date Last Modified"
        case .created: return "Date Created"
        case .stamped: return "Date Stamped"
        }
    }

    /// The date notes are ordered by, newest first. Notes with no date stamp go after those with one.
    func date(of note: Note) -> Date? {
        switch self {
        case .modified: return note.modifiedAt
        case .created: return note.createdAt
        case .stamped: return note.latestStamp
        }
    }
}

enum TagSort: String, CaseIterable {
    case alphabetical, count, recent, manual

    var title: String {
        switch self {
        case .alphabetical: return "Alphabetical"
        case .count: return "Most Notes"
        case .recent: return "Last Used"
        case .manual: return "Manual"
        }
    }
}

/// A tag in the sidebar: how many of the section's notes use it, and when one of them last changed.
struct SidebarTag: Equatable {
    var name: String
    var count: Int
    var lastUsed: Date
    var key: String { TagParser.key(name) }

    /// The tags of `notes`, each spelled as in the most recently changed note that uses it,
    /// in `order` (`manual` gives the order for `.manual`; tags missing from it go last,
    /// alphabetically).
    static func tags(of notes: [Note], sortedBy order: TagSort, manual: [String] = []) -> [SidebarTag] {
        var byKey: [String: SidebarTag] = [:]
        for note in notes.sorted(by: { $0.modifiedAt > $1.modifiedAt }) {
            for key in Set(note.tags.map(TagParser.key)) {
                if byKey[key] != nil {
                    byKey[key]!.count += 1
                } else {
                    let name = note.tags.first { TagParser.key($0) == key }!
                    byKey[key] = SidebarTag(name: name, count: 1, lastUsed: note.modifiedAt)
                }
            }
        }
        let alphabetical = byKey.values.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        switch order {
        case .alphabetical:
            return alphabetical
        case .count:
            return alphabetical.sorted { $0.count > $1.count }
        case .recent:
            return alphabetical.sorted { $0.lastUsed > $1.lastUsed }
        case .manual:
            let rank = Dictionary(manual.enumerated().map { ($1, $0) }, uniquingKeysWith: { a, _ in a })
            return alphabetical.enumerated().sorted { a, b in
                let ra = rank[a.element.key] ?? Int.max, rb = rank[b.element.key] ?? Int.max
                return ra != rb ? ra < rb : a.offset < b.offset
            }.map(\.element)
        }
    }
}

extension NSPasteboard.PasteboardType {
    /// Notes dragged within All Notes, as their ids, one per line.
    static let gobyNotes = NSPasteboard.PasteboardType("app.gobynotes.notes")
    /// A tag dragged to a new place in All Notes' sidebar.
    static let gobyTag = NSPasteboard.PasteboardType("app.gobynotes.tag")
}

/// Goby's home window: every note, as a list or a grid, with a sidebar for choosing
/// active notes, the archive or the trash, and for filtering by tag.
final class AllNotesWindowController: NSWindowController, NSWindowDelegate, NSToolbarDelegate, NSSearchFieldDelegate,
    NSMenuItemValidation, NSToolbarItemValidation, NSMenuDelegate,
    NSCollectionViewDataSource, NSCollectionViewDelegate, NSCollectionViewDelegateFlowLayout,
    NSTableViewDataSource, NSTableViewDelegate {

    private let store: NoteStore
    private weak var notes: NotesController?

    // MARK: Remembered choices

    private static let defaults = UserDefaults.standard

    /// Whether All Notes was open when Goby last quit (it is unless it was closed).
    static var wasOpen: Bool {
        get { defaults.object(forKey: "AllNotesOpen") as? Bool ?? true }
        set { defaults.set(newValue, forKey: "AllNotesOpen") }
    }

    private(set) var layoutMode = AllNotesLayout(rawValue: defaults.string(forKey: "AllNotesLayout") ?? "") ?? .grid {
        didSet { Self.defaults.set(layoutMode.rawValue, forKey: "AllNotesLayout") }
    }
    private(set) var sort = AllNotesSort(rawValue: defaults.string(forKey: "AllNotesSort") ?? "") ?? .modified {
        didSet { Self.defaults.set(sort.rawValue, forKey: "AllNotesSort") }
    }
    private(set) var tagSort = TagSort(rawValue: defaults.string(forKey: "AllNotesTagSort") ?? "") ?? .count {
        didSet { Self.defaults.set(tagSort.rawValue, forKey: "AllNotesTagSort") }
    }
    private var manualTagOrder = defaults.stringArray(forKey: "AllNotesTagOrder") ?? [] {
        didSet { Self.defaults.set(manualTagOrder, forKey: "AllNotesTagOrder") }
    }

    // MARK: State

    /// Active Notes, Archive or Trash: what's shown unless a tag is chosen.
    private(set) var section: AllNotesSection = .active
    /// The tag whose view is shown instead of a section, as its key, if any.
    private(set) var selectedTag: String?
    private var terms: [String] = []
    /// The notes shown, in order.
    private(set) var results: [Note] = []
    /// The collection view's sections: runs of `results`, with a heading or a small gap before each.
    private(set) var groups: [NoteGroup] = []
    /// The sidebar's tags (those of active and archived notes), in order.
    private(set) var tags: [SidebarTag] = []
    private var reloadPending = false

    // MARK: Views

    let collectionView = AllNotesCollectionView()
    private let collectionScroll = NSScrollView()
    let sectionTable = SidebarTableView()
    let tagTable = SidebarTableView()
    private let tagSortButton = NSPopUpButton(frame: .zero, pullsDown: true)
    private let tagsHeader = NSTextField(labelWithString: "Tags")
    /// Opens Goby's settings, from the sidebar's bottom left corner.
    let settingsButton = NSButton()
    private let emptyTitle = NSTextField(labelWithString: "")
    private let emptyDetail = NSTextField(labelWithString: "")
    private let emptyStack = NSStackView()
    private let searchItem = NSSearchToolbarItem(itemIdentifier: .allNotesSearch)
    private lazy var sortItem = makeSortItem()
    private lazy var layoutItem = makeLayoutItem()

    init(store: NoteStore, notes: NotesController) {
        self.store = store
        self.notes = notes
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 600),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                              backing: .buffered, defer: true)
        window.title = "All Notes"
        window.isReleasedWhenClosed = false
        window.tabbingMode = .disallowed
        window.minSize = NSSize(width: 560, height: 360)
        window.toolbarStyle = .unified
        super.init(window: window)
        window.delegate = self

        let split = NSSplitViewController()
        let sidebar = NSSplitViewItem(sidebarWithViewController: makeSidebarController())
        sidebar.minimumThickness = 190
        sidebar.maximumThickness = 320
        sidebar.canCollapse = false
        split.addSplitViewItem(sidebar)
        let content = NSSplitViewItem(viewController: makeContentController())
        content.minimumThickness = 340
        split.addSplitViewItem(content)
        window.contentViewController = split
        window.setContentSize(NSSize(width: 900, height: 600))

        let toolbar = NSToolbar(identifier: "GobyAllNotesToolbar")
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        window.toolbar = toolbar

        searchItem.searchField.placeholderString = "Search"
        searchItem.searchField.delegate = self
        searchItem.searchField.sendsSearchStringImmediately = true
        searchItem.searchField.target = self
        searchItem.searchField.action = #selector(searchChanged(_:))

        window.center()
        window.setFrameAutosaveName("GobyAllNotesWindow")
        NotificationCenter.default.addObserver(self, selector: #selector(storeChanged(_:)),
                                               name: .noteStoreDidChange, object: store)
        NotificationCenter.default.addObserver(self, selector: #selector(storeChanged(_:)),
                                               name: .tagColorsDidChange, object: nil)
        NotificationCenter.default.addObserver(self, selector: #selector(imageArrived(_:)),
                                               name: .noteImageDidArrive, object: nil)
        reload()
        sectionTable.selectRowIndexes([section.rawValue], byExtendingSelection: false)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func show(makeKey: Bool) {
        Self.wasOpen = true
        if makeKey {
            showWindow(nil)
            window?.makeKeyAndOrderFront(nil)
            window?.makeFirstResponder(collectionView)
        } else {
            window?.orderFront(nil)
        }
    }

    func windowWillClose(_ notification: Notification) {
        // Closed by hand, it stays closed at the next launch (quitting doesn't close it).
        Self.wasOpen = false
    }

    // MARK: Sidebar

    private func makeSidebarController() -> NSViewController {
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
    private var actionSection: AllNotesSection { selectedTag == nil ? section : .active }

    private var updatingSidebar = false

    /// The height of Active Notes, Archive and Trash: always all of them, so they never scroll.
    private var sectionHeight = NSLayoutConstraint()

    private func fitSectionTable() {
        let rows = sectionTable.numberOfRows
        guard rows > 0 else { return }
        let first = sectionTable.rect(ofRow: 0), last = sectionTable.rect(ofRow: rows - 1)
        // The source-list style's padding is the same below the rows as above them.
        let height = ceil(last.maxY + first.minY)
        if sectionHeight.constant != height { sectionHeight.constant = height }
    }

    /// Shows the new order of tags. When only their order changed (a new sort, or a tag
    /// dragged), they slide to their new places.
    private func updateTagTable(from old: [SidebarTag]) {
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

    /// The right-click menu for a tag in the sidebar.
    private lazy var tagMenu: NSMenu = {
        let menu = NSMenu(title: "Tag")
        menu.delegate = self
        return menu
    }()

    private func updateTagMenu(_ menu: NSMenu) {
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

    private func notesColorMenu() -> NSMenu {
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

    @objc private func chooseTagSort(_ sender: NSMenuItem) {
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

    // MARK: Content

    private func makeContentController() -> NSViewController {
        collectionView.collectionViewLayout = makeFlowLayout()
        collectionView.isSelectable = true
        collectionView.allowsMultipleSelection = true
        collectionView.allowsEmptySelection = true
        collectionView.backgroundColors = [.clear]
        collectionView.dataSource = self
        collectionView.delegate = self
        collectionView.register(NoteGridItem.self, forItemWithIdentifier: NoteGridItem.identifier)
        collectionView.register(NoteListItem.self, forItemWithIdentifier: NoteListItem.identifier)
        collectionView.register(NoteGroupHeader.self, forSupplementaryViewOfKind: NSCollectionView.elementKindSectionHeader,
                                withIdentifier: NoteGroupHeader.identifier)
        collectionView.setDraggingSourceOperationMask(.move, forLocal: true)
        collectionView.setDraggingSourceOperationMask([], forLocal: false)
        collectionView.controller = self

        collectionScroll.documentView = collectionView
        // Scrolling slides notes under the pointer, so hover is worked out again as it goes.
        collectionScroll.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(collectionScrolled(_:)),
                                               name: NSView.boundsDidChangeNotification, object: collectionScroll.contentView)
        collectionScroll.hasVerticalScroller = true
        collectionScroll.autohidesScrollers = true
        collectionScroll.drawsBackground = true
        collectionScroll.backgroundColor = .textBackgroundColor
        collectionScroll.automaticallyAdjustsContentInsets = true

        emptyTitle.font = .systemFont(ofSize: 17, weight: .semibold)
        emptyTitle.textColor = .secondaryLabelColor
        emptyTitle.alignment = .center
        emptyDetail.font = .systemFont(ofSize: 13)
        emptyDetail.textColor = .tertiaryLabelColor
        emptyDetail.alignment = .center
        emptyStack.setViews([emptyTitle, emptyDetail], in: .center)
        emptyStack.orientation = .vertical
        emptyStack.spacing = 6

        let view = NSView()
        for v in [collectionScroll, emptyStack] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(v)
        }
        NSLayoutConstraint.activate([
            collectionScroll.topAnchor.constraint(equalTo: view.topAnchor),
            collectionScroll.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            collectionScroll.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            collectionScroll.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            emptyStack.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            emptyStack.centerYAnchor.constraint(equalTo: view.safeAreaLayoutGuide.centerYAnchor),
            emptyStack.leadingAnchor.constraint(greaterThanOrEqualTo: view.leadingAnchor, constant: 24),
        ])
        let controller = NSViewController()
        controller.view = view
        return controller
    }

    private func makeFlowLayout() -> NSCollectionViewFlowLayout {
        let layout = NSCollectionViewFlowLayout()
        switch layoutMode {
        case .grid:
            layout.sectionInset = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
            layout.minimumInteritemSpacing = 16
            layout.minimumLineSpacing = 0
        case .list:
            layout.sectionInset = NSEdgeInsets(top: 8, left: 12, bottom: 12, right: 12)
            layout.minimumInteritemSpacing = 0
            layout.minimumLineSpacing = 2
        }
        return layout
    }

    func setLayout(_ mode: AllNotesLayout) {
        guard mode != layoutMode else { return }
        layoutMode = mode
        collectionView.collectionViewLayout = makeFlowLayout()
        reload()  // starred notes have a gap of their own only in the grid
        DispatchQueue.main.async { [weak self] in self?.refreshHover() }
        (layoutItem.view as? NSSegmentedControl)?.selectedSegment = mode == .list ? 0 : 1
    }

    func numberOfSections(in collectionView: NSCollectionView) -> Int { max(1, groups.count) }

    func collectionView(_ collectionView: NSCollectionView, numberOfItemsInSection section: Int) -> Int {
        groups.indices.contains(section) ? groups[section].range.count : 0
    }

    /// Where in `results` the item at `path` is.
    func index(of path: IndexPath) -> Int? {
        guard groups.indices.contains(path.section) else { return nil }
        let i = groups[path.section].range.lowerBound + path.item
        return groups[path.section].range.contains(i) ? i : nil
    }

    func indexPath(of index: Int) -> IndexPath? {
        guard let g = groups.firstIndex(where: { $0.range.contains(index) }) else { return nil }
        return IndexPath(item: index - groups[g].range.lowerBound, section: g)
    }

    func collectionView(_ collectionView: NSCollectionView, itemForRepresentedObjectAt indexPath: IndexPath) -> NSCollectionViewItem {
        let i = index(of: indexPath)!
        let note = results[i]
        let isWindowed = note.state == .windowed
        let section = AllNotesSection(note.state)
        switch layoutMode {
        case .grid:
            let item = collectionView.makeItem(withIdentifier: NoteGridItem.identifier, for: indexPath) as! NoteGridItem
            item.configure(note, section: section, isWindowed: isWindowed, controller: self)
            return item
        case .list:
            let item = collectionView.makeItem(withIdentifier: NoteListItem.identifier, for: indexPath) as! NoteListItem
            item.configure(note, section: section, isWindowed: isWindowed, isLast: i == groups[indexPath.section].range.upperBound - 1,
                           controller: self)
            return item
        }
    }

    func collectionView(_ collectionView: NSCollectionView, viewForSupplementaryElementOfKind kind: NSCollectionView.SupplementaryElementKind,
                        at indexPath: IndexPath) -> NSView {
        let header = collectionView.makeSupplementaryView(ofKind: kind, withIdentifier: NoteGroupHeader.identifier, for: indexPath) as! NoteGroupHeader
        header.label.stringValue = groups.indices.contains(indexPath.section) ? groups[indexPath.section].title ?? "" : ""
        header.inset = layoutMode == .grid ? 20 : 16
        return header
    }

    func collectionView(_ collectionView: NSCollectionView, layout collectionViewLayout: NSCollectionViewLayout,
                        referenceSizeForHeaderInSection section: Int) -> NSSize {
        guard groups.indices.contains(section), groups[section].title != nil else { return .zero }
        return NSSize(width: collectionView.bounds.width, height: section == 0 ? 36 : 44)
    }

    func collectionView(_ collectionView: NSCollectionView, layout collectionViewLayout: NSCollectionViewLayout,
                        insetForSectionAt section: Int) -> NSEdgeInsets {
        var inset = (collectionViewLayout as? NSCollectionViewFlowLayout)?.sectionInset ?? NSEdgeInsetsZero
        guard groups.indices.contains(section) else { return inset }
        if groups[section].title != nil { inset.top = 4 }
        // A run that follows on (unstarred notes after starred ones) is set off by a small gap.
        if groups[section].followsOn { inset.top = Self.starredGap }
        if section + 1 < groups.count, groups[section + 1].followsOn { inset.bottom = 0 }
        return inset
    }

    /// The gap between starred and unstarred notes in the grid.
    static let starredGap: CGFloat = 14

    func collectionView(_ collectionView: NSCollectionView, layout collectionViewLayout: NSCollectionViewLayout,
                        sizeForItemAt indexPath: IndexPath) -> NSSize {
        switch layoutMode {
        case .grid:
            return NoteGridItem.size(forWidth: collectionView.bounds.width)
        case .list:
            let width = max(1, collectionView.bounds.width - 25)
            let note = index(of: indexPath).map { results[$0] }
            return NSSize(width: width, height: NoteListItem.height(for: note))
        }
    }

    func collectionView(_ collectionView: NSCollectionView, canDragItemsAt indexPaths: Set<IndexPath>, with event: NSEvent) -> Bool { true }

    func collectionView(_ collectionView: NSCollectionView, pasteboardWriterForItemAt indexPath: IndexPath) -> NSPasteboardWriting? {
        guard let i = index(of: indexPath) else { return nil }
        let item = NSPasteboardItem()
        item.setString(results[i].id.uuidString, forType: .gobyNotes)
        return item
    }

    static func noteIDs(on pboard: NSPasteboard) -> [UUID] {
        (pboard.pasteboardItems ?? []).compactMap { $0.string(forType: .gobyNotes).flatMap(UUID.init(uuidString:)) }
    }

    func collectionView(_ collectionView: NSCollectionView, didSelectItemsAt indexPaths: Set<IndexPath>) { refreshToolbar() }
    func collectionView(_ collectionView: NSCollectionView, didDeselectItemsAt indexPaths: Set<IndexPath>) { refreshToolbar() }

    @objc private func collectionScrolled(_ notification: Notification) { refreshHover() }

    /// Puts each note's hover look right for where the pointer is now.
    func refreshHover() {
        for item in collectionView.visibleItems() { (item.view as? HoverView)?.refreshHover() }
    }

    private func refreshToolbar() { window?.toolbar?.validateVisibleItems() }

    // MARK: Data

    @objc private func storeChanged(_ notification: Notification) {
        // Saves come in bursts (a note being typed in, several notes moved at once).
        guard !reloadPending else { return }
        reloadPending = true
        DispatchQueue.main.async { [weak self] in
            self?.reloadPending = false
            self?.reload()
        }
    }

    /// An image's file came through sync: the notes with it are drawn again, with it.
    @objc private func imageArrived(_ notification: Notification) {
        guard let file = notification.object as? String else { return }
        let notes = store.notes.values.filter { $0.imageFiles.contains(file) }
        guard !notes.isEmpty else { return }
        notes.forEach { NotePreviewRenderer.shared.forget($0.id) }
        storeChanged(notification)
    }

    func reload() {
        let selected = selectedIDs
        let tagged = store.activeNotes + store.archivedNotes
        let oldTags = tags
        tags = SidebarTag.tags(of: tagged, sortedBy: tagSort, manual: manualTagOrder)
        if let key = selectedTag, !tags.contains(where: { $0.key == key }) {
            // No note has the tag any more: back to the section.
            selectedTag = nil
            updateToolbarActions()
        }
        let tag = selectedTag
        let sort = sort
        // A tag's view has its active notes, then its archived ones, each under a heading.
        let parts: [AllNotesSection] = tag == nil ? [section] : [.active, .archive]
        var all: [Note] = []
        results = []
        groups = []
        for part in parts {
            let notes = store.notes(in: part.state).filter { tag == nil || $0.tags.contains { TagParser.key($0) == tag } }
            all += notes
            let shown = notes.filter { terms.isEmpty || $0.matches(terms) }.sorted { a, b in
                if a.starred != b.starred { return a.starred }
                switch (sort.date(of: a), sort.date(of: b)) {
                case let (x?, y?) where x != y: return x > y
                case (_?, nil): return true
                case (nil, _?): return false
                default: return a.modifiedAt > b.modifiedAt
                }
            }
            guard !shown.isEmpty else { continue }
            let start = results.count
            results += shown
            let starred = layoutMode == .grid ? shown.prefix(while: \.starred).count : 0
            let title = tag == nil ? nil : part.title
            if starred > 0, starred < shown.count {
                groups.append(NoteGroup(range: start..<start + starred, title: title))
                groups.append(NoteGroup(range: start + starred..<results.count, followsOn: true))
            } else {
                groups.append(NoteGroup(range: start..<results.count, title: title))
            }
        }
        collectionView.reloadData()
        select(selected)

        updatingSidebar = true
        sectionTable.reloadData()
        if tag == nil {
            sectionTable.selectRowIndexes([section.rawValue], byExtendingSelection: false)
        } else {
            sectionTable.deselectAll(nil)
        }
        fitSectionTable()
        updateTagTable(from: oldTags)
        if let row = tags.firstIndex(where: { $0.key == tag }) {
            tagTable.selectRowIndexes([row], byExtendingSelection: false)
        } else {
            tagTable.deselectAll(nil)
        }
        updatingSidebar = false
        tagsHeader.isHidden = tags.isEmpty
        tagSortButton.isHidden = tags.isEmpty

        let total = all.count == 1 ? "1 note" : "\(all.count) notes"
        let title = tags.first { $0.key == tag }.map { "#" + $0.name } ?? section.title
        window?.subtitle = title + "  ·  " + (terms.isEmpty ? total : "\(results.count) of \(total)")
        updateEmptyState(total: all.count)
        refreshToolbar()
    }

    private func updateEmptyState(total: Int) {
        var title: String?, detail: String?
        if results.isEmpty {
            if total == 0, selectedTag == nil {
                switch section {
                case .active: (title, detail) = ("No Notes", "Press ⌘N to start one.")
                case .archive: (title, detail) = ("No Archived Notes", "Archived notes are kept here, out of sight.")
                case .trash: (title, detail) = ("Trash Is Empty", "Notes in the trash are deleted after \(Note.trashDays) days.")
                }
            } else {
                (title, detail) = ("No Results", "No notes here match.")
            }
        }
        emptyTitle.stringValue = title ?? ""
        emptyDetail.stringValue = detail ?? ""
        emptyDetail.isHidden = detail == nil
        emptyStack.isHidden = title == nil
    }

    var selectedIDs: [UUID] {
        collectionView.selectionIndexPaths.compactMap(index(of:)).sorted().map { results[$0].id }
    }

    func select(_ ids: [UUID]) {
        let wanted = Set(ids)
        collectionView.selectionIndexPaths = Set(results.indices.filter { wanted.contains(results[$0].id) }.compactMap(indexPath(of:)))
    }

    /// Notes the current action applies to: the clicked one if it's outside the selection.
    var targetIDs: [UUID] {
        if let clicked = collectionView.clickedIndex, let i = index(of: clicked),
           !collectionView.selectionIndexPaths.contains(clicked) {
            return [results[i].id]
        }
        return selectedIDs
    }

    private var targetNotes: [Note] { targetIDs.compactMap(store.note) }

    // MARK: Actions

    @objc func searchChanged(_ sender: NSSearchField) {
        terms = sender.stringValue.split(whereSeparator: \.isWhitespace).map(String.init)
        reload()
    }

    /// Down-arrow or Return in the search field moves into the results.
    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if selector == #selector(NSResponder.moveDown(_:)) || selector == #selector(NSResponder.insertNewline(_:)) {
            guard !results.isEmpty else { return true }
            window?.makeFirstResponder(collectionView)
            if collectionView.selectionIndexPaths.isEmpty { select([results[0].id]) }
            return true
        }
        return false
    }

    @objc func showSettings(_ sender: Any?) {
        SettingsWindowController.shared.show()
        NSApp.activate()
    }

    @objc func newNote(_ sender: Any?) {
        if section != .active || selectedTag != nil { setSection(.active) }
        notes?.newNote()
    }

    /// Double-click, Return or ⌘O: opens the notes in windows of their own, bringing them back
    /// from the archive or the trash.
    @objc func openSelectedNotes(_ sender: Any?) {
        let ids = targetIDs
        guard !ids.isEmpty else { return NSSound.beep() }
        notes?.restore(ids)
    }

    func open(_ id: UUID) { notes?.restore([id]) }

    /// ⌃⌘S, or the star on a note: stars the notes, or unstars them if they all are.
    @objc func toggleStarred(_ sender: Any?) {
        let targets = targetNotes.filter(\.isActive)
        guard !targets.isEmpty else { return NSSound.beep() }
        notes?.setStarred(targets.map(\.id), !targets.allSatisfy(\.starred))
    }

    func toggleStar(_ id: UUID) {
        guard let note = store.note(id), note.isActive else { return }
        notes?.setStarred([id], !note.starred)
    }

    /// ⌃⌘A, or the archive button: archives active notes, and brings archived ones back.
    @objc func archiveNote(_ sender: Any?) {
        let ids = targetIDs
        guard !ids.isEmpty else { return NSSound.beep() }
        let archived = !targetNotes.isEmpty && targetNotes.allSatisfy(\.isArchived)
        move(ids, to: archived ? .active : .archive)
    }

    func toggleArchived(_ id: UUID) {
        guard let note = store.note(id) else { return }
        move([id], to: note.isArchived ? .active : .archive)
    }

    @objc func moveToTrash(_ sender: Any?) {
        let ids = targetIDs
        guard !ids.isEmpty else { return NSSound.beep() }
        if actionSection == .trash { return deletePermanently(sender) }
        move(ids, to: .trash)
    }

    @objc func moveToActive(_ sender: Any?) { moveTargets(to: .active) }
    @objc func moveToArchive(_ sender: Any?) { moveTargets(to: .archive) }

    private func moveTargets(to section: AllNotesSection) {
        let ids = targetIDs
        guard !ids.isEmpty else { return NSSound.beep() }
        move(ids, to: section)
    }

    func move(_ ids: [UUID], to destination: AllNotesSection) {
        // Notes already open in a window stay open when they're made active.
        let staying = ids.filter { store.note($0).map { AllNotesSection($0.state) == destination } ?? true }
        let moving = ids.filter { !staying.contains($0) }
        guard !moving.isEmpty else { return }
        notes?.move(moving, to: destination.state)
    }

    /// Deletes notes in the trash for good, after asking.
    @objc func deletePermanently(_ sender: Any?) {
        let targets = targetNotes
        guard !targets.isEmpty else { return NSSound.beep() }
        confirmDeletion(of: targets.map(\.id),
                        message: targets.count == 1 ? Self.deleteMessage(for: targets[0]) : "Delete \(targets.count) notes permanently?")
    }

    @objc func emptyTrash(_ sender: Any?) {
        let ids = store.trashedNotes.map(\.id)
        guard !ids.isEmpty else { return NSSound.beep() }
        confirmDeletion(of: ids, message: ids.count == 1 ? "Delete the note in the trash permanently?"
            : "Delete the \(ids.count) notes in the trash permanently?")
    }

    private static func deleteMessage(for note: Note) -> String {
        let title = note.title
        return title.isEmpty ? "Delete this note permanently?" : "Delete “\(String(title.prefix(40)))” permanently?"
    }

    private func confirmDeletion(of ids: [UUID], message: String) {
        guard let window else { return }
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = message
        alert.informativeText = "This can’t be undone."
        alert.addButton(withTitle: "Delete").hasDestructiveAction = true
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { [weak self] response in
            if response == .alertFirstButtonReturn { self?.notes?.deletePermanently(ids) }
        }
    }

    /// Share…: who the note is shared with, through Goby Server.
    @objc func shareNote(_ sender: Any?) {
        guard let note = targetNotes.first else { return NSSound.beep() }
        MainActor.assumeIsolated { SharePanel.show(note: note.id, title: note.title) }
    }

    /// ⌘E: one note to a file, several into a folder, named by their titles.
    @objc func exportNote(_ sender: Any?) {
        let targets = targetNotes
        guard !targets.isEmpty else { return NSSound.beep() }
        NoteExport.exportMany(targets, from: window)
    }

    /// Edit ▸ Delete.
    @objc func delete(_ sender: Any?) { moveToTrash(sender) }

    /// Edit ▸ Find… focuses the search field.
    @objc override func performTextFinderAction(_ sender: Any?) {
        searchItem.beginSearchInteraction()
    }

    @objc private func chooseSort(_ sender: NSMenuItem) {
        guard let sort = AllNotesSort(rawValue: sender.representedObject as? String ?? "") else { return }
        setSort(sort)
    }

    func setSort(_ new: AllNotesSort) {
        sort = new
        reload()
    }

    @objc private func layoutChanged(_ sender: NSSegmentedControl) {
        setLayout(sender.selectedSegment == 0 ? .list : .grid)
    }

    /// The right-click menu for the notes the click is on.
    func contextMenu() -> NSMenu {
        let menu = NSMenu()
        func add(_ title: String, _ action: Selector, _ key: String = "", _ modifiers: NSEvent.ModifierFlags = [.command],
                 destructive: Bool = false) {
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: key)
            item.keyEquivalentModifierMask = modifiers
            item.target = self
            if destructive {
                item.attributedTitle = NSAttributedString(string: title, attributes: [
                    .foregroundColor: NSColor.systemRed, .font: NSFont.menuFont(ofSize: 0),
                ])
            }
        }
        let targets = targetNotes
        let plural = targets.count > 1
        func addTagAndColor() {
            add(plural ? "Add Tag to Notes…" : "Add Tag…", #selector(addTagToNotes(_:)))
            let color = NSMenuItem(title: "Color", action: nil, keyEquivalent: "")
            color.submenu = notesColorMenu()
            menu.addItem(color)
        }
        let archived = !targets.isEmpty && targets.allSatisfy(\.isArchived)
        switch archived ? .archive : actionSection {
        case .active:
            add(plural ? "Open in Windows" : "Open in Window", #selector(openSelectedNotes(_:)), "o")
            add(targets.allSatisfy(\.starred) ? "Unstar" : "Star", #selector(toggleStarred(_:)), "s", [.command, .control])
            menu.addItem(.separator())
            addTagAndColor()
            menu.addItem(.separator())
            if !plural, MainActor.assumeIsolated({ SyncSession.shared.account != nil }) { add("Share…", #selector(shareNote(_:))) }
            add("Export…", #selector(exportNote(_:)), "e")
            menu.addItem(.separator())
            add("Archive", #selector(archiveNote(_:)), "a", [.command, .control])
            add("Move to Trash", #selector(moveToTrash(_:)), "\u{8}", destructive: true)
        case .archive:
            add(plural ? "Open in Windows" : "Open in Window", #selector(openSelectedNotes(_:)), "o")
            add("Unarchive", #selector(moveToActive(_:)), "a", [.command, .control])
            menu.addItem(.separator())
            addTagAndColor()
            menu.addItem(.separator())
            add("Export…", #selector(exportNote(_:)), "e")
            menu.addItem(.separator())
            add("Move to Trash", #selector(moveToTrash(_:)), "\u{8}", destructive: true)
        case .trash:
            add("Put Back in Active Notes", #selector(moveToActive(_:)))
            add("Put Back in Archive", #selector(moveToArchive(_:)))
            menu.addItem(.separator())
            add("Export…", #selector(exportNote(_:)), "e")
            menu.addItem(.separator())
            add("Delete Permanently…", #selector(deletePermanently(_:)), "\u{8}", destructive: true)
            add("Empty Trash…", #selector(emptyTrash(_:)))
        }
        return menu
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(toggleStarred(_:)):
            let targets = targetNotes
            if item.menu?.supermenu != nil || item.menu === NSApp.mainMenu {
                item.title = !targets.isEmpty && targets.allSatisfy(\.starred) ? "Unstar" : "Star"
            }
            return actionSection == .active && targets.contains(where: \.isActive)
        case #selector(archiveNote(_:)):
            let targets = targetNotes
            let archived = !targets.isEmpty && targets.allSatisfy(\.isArchived)
            if item.menu?.supermenu != nil { item.title = archived ? "Unarchive" : "Archive" }
            return actionSection != .trash && !targets.isEmpty
        case #selector(addTagToNotes(_:)), #selector(setNotesColor(_:)),
             #selector(openSelectedNotes(_:)), #selector(moveToTrash(_:)), #selector(delete(_:)), #selector(exportNote(_:)),
             #selector(moveToActive(_:)), #selector(moveToArchive(_:)), #selector(deletePermanently(_:)):
            return !targetIDs.isEmpty
        case #selector(emptyTrash(_:)):
            return !store.trashedNotes.isEmpty
        case #selector(performTextFinderAction(_:)):
            return item.tag == NSTextFinder.Action.showFindInterface.rawValue
        default:
            return true
        }
    }

    func validateToolbarItem(_ item: NSToolbarItem) -> Bool {
        switch item.itemIdentifier {
        case .allNotesNew, .allNotesSort: return true
        case .allNotesEmptyTrash: return !store.trashedNotes.isEmpty
        case .allNotesStar:
            let targets = targetNotes
            let starred = !targets.isEmpty && targets.allSatisfy(\.starred)
            item.image = NSImage(systemSymbolName: starred ? "star.fill" : "star", accessibilityDescription: "Star")
            item.label = starred ? "Unstar" : "Star"
            return !targets.isEmpty
        default: return !selectedIDs.isEmpty
        }
    }

    // MARK: Menus

    func menuNeedsUpdate(_ menu: NSMenu) {
        if menu === sortItem.menu { return updateSortMenu(menu) }
        if menu === tagSortButton.menu { return updateTagSortMenu(menu) }
        if menu === tagMenu { return updateTagMenu(menu) }
    }

    private func updateSortMenu(_ menu: NSMenu) {
        menu.removeAllItems()
        let header = NSMenuItem(title: "Sort By", action: nil, keyEquivalent: "")
        header.isEnabled = false
        menu.addItem(header)
        for option in AllNotesSort.allCases {
            let item = menu.addItem(withTitle: option.title, action: #selector(chooseSort(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = option.rawValue
            item.state = option == sort ? .on : .off
        }
    }

    private func updateTagSortMenu(_ menu: NSMenu) {
        // A pull-down's first item is its title.
        while menu.items.count > 1 { menu.removeItem(at: 1) }
        let header = NSMenuItem(title: "Sort Tags By", action: nil, keyEquivalent: "")
        header.isEnabled = false
        menu.addItem(header)
        for option in TagSort.allCases {
            let item = menu.addItem(withTitle: option.title, action: #selector(chooseTagSort(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = option.rawValue
            item.state = option == tagSort ? .on : .off
            if option == .manual { item.toolTip = "Drag tags into the order you like" }
        }
    }

    private func makeSortItem() -> NSMenuToolbarItem {
        let item = NSMenuToolbarItem(itemIdentifier: .allNotesSort)
        item.label = "Sort"
        item.paletteLabel = "Sort"
        item.toolTip = "Sort notes"
        item.image = NSImage(systemSymbolName: "arrow.up.arrow.down", accessibilityDescription: "Sort")
        item.showsIndicator = true
        let menu = NSMenu()
        menu.delegate = self
        item.menu = menu
        return item
    }

    private func makeLayoutItem() -> NSToolbarItem {
        let item = NSToolbarItem(itemIdentifier: .allNotesLayout)
        item.label = "View"
        item.paletteLabel = "View as List or Grid"
        let control = NSSegmentedControl(images: [
            NSImage(systemSymbolName: "list.bullet", accessibilityDescription: "List")!,
            NSImage(systemSymbolName: "square.grid.2x2", accessibilityDescription: "Grid")!,
        ], trackingMode: .selectOne, target: self, action: #selector(layoutChanged(_:)))
        control.setToolTip("List", forSegment: 0)
        control.setToolTip("Grid", forSegment: 1)
        control.selectedSegment = layoutMode == .list ? 0 : 1
        item.view = control
        return item
    }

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

    private func updateToolbarActions() {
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

private extension NSToolbarItem.Identifier {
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

// MARK: - Views

/// The notes. Return opens the selected ones, Delete puts them in the trash, and a right-click
/// offers what can be done with them.
/// A run of notes in All Notes: under a heading (Active Notes or Archive, in a tag's view),
/// or following on from the run before, after a small gap (unstarred notes, in the grid).
struct NoteGroup {
    var range: Range<Int>
    var title: String?
    var followsOn = false
}

/// The heading over a run of notes.
final class NoteGroupHeader: NSView, NSCollectionViewElement {
    static let identifier = NSUserInterfaceItemIdentifier("NoteGroupHeader")
    let label = NSTextField(labelWithString: "")
    private var leading: NSLayoutConstraint!
    var inset: CGFloat = 20 { didSet { leading.constant = inset } }

    override init(frame: NSRect) {
        super.init(frame: frame)
        label.font = .systemFont(ofSize: 13, weight: .semibold)
        label.textColor = .secondaryLabelColor
        label.translatesAutoresizingMaskIntoConstraints = false
        addSubview(label)
        leading = label.leadingAnchor.constraint(equalTo: leadingAnchor, constant: inset)
        NSLayoutConstraint.activate([leading, label.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -6)])
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }
}

final class AllNotesCollectionView: NSCollectionView {
    weak var controller: AllNotesWindowController?
    /// The item a right-click landed on, while its menu is open.
    private(set) var clickedIndex: IndexPath?

    override func keyDown(with event: NSEvent) {
        let mods = event.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting([.numericPad, .function])
        switch event.keyCode {
        case 36 where mods.isEmpty, 76 where mods.isEmpty:  // Return, Enter
            controller?.openSelectedNotes(nil)
        case 51 where mods.isEmpty || mods == .command, 117 where mods.isEmpty || mods == .command:  // Delete, Forward Delete, ⌘⌫
            controller?.moveToTrash(nil)
        default:
            super.keyDown(with: event)
        }
    }

    override func setFrameSize(_ newSize: NSSize) {
        let widthChanged = newSize.width != frame.width
        super.setFrameSize(newSize)
        // List rows span the width, and grid cards grow to fill their columns.
        if widthChanged { collectionViewLayout?.invalidateLayout() }
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        let point = convert(event.locationInWindow, from: nil)
        guard let path = indexPathForItem(at: point), let controller else { return nil }
        clickedIndex = path
        return controller.contextMenu()
    }

    override func didCloseMenu(_ menu: NSMenu, with event: NSEvent?) {
        super.didCloseMenu(menu, with: event)
        // The menu's action runs before this, so it still sees the clicked note.
        DispatchQueue.main.async { [weak self] in self?.clickedIndex = nil }
    }

    override func mouseDown(with event: NSEvent) {
        super.mouseDown(with: event)
        if event.clickCount == 2 {
            let point = convert(event.locationInWindow, from: nil)
            if indexPathForItem(at: point) != nil { controller?.openSelectedNotes(nil) }
        }
    }
}

/// A scroll view that never scrolls (its content always fits), passing scrolling on to the
/// views around it.
final class FixedScrollView: NSScrollView {
    override func scrollWheel(with event: NSEvent) { nextResponder?.scrollWheel(with: event) }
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

/// The star and archive buttons on a note in All Notes, shown while the pointer is over it
/// (the star stays while the note is starred).
final class NoteItemButtons: NSStackView {
    let star = NoteItemButton(symbol: "star", label: "Star")
    let archive = NoteItemButton(symbol: "archivebox", label: "Archive")
    var onStar: (() -> Void)?
    var onArchive: (() -> Void)?

    init() {
        super.init(frame: .zero)
        orientation = .horizontal
        spacing = 2
        setViews([star, archive], in: .trailing)
        star.target = self
        star.action = #selector(starClicked)
        archive.target = self
        archive.action = #selector(archiveClicked)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    @objc private func starClicked() { onStar?() }
    @objc private func archiveClicked() { onArchive?() }

    func configure(section: AllNotesSection, starred: Bool, hovered: Bool) {
        star.setSymbol(starred ? "star.fill" : "star")
        star.contentTintColor = starred ? .systemYellow : .secondaryLabelColor
        star.toolTip = starred ? "Unstar (⌃⌘S)" : "Star, to keep it first (⌃⌘S)"
        star.isHidden = section != .active || !(starred || hovered)
        archive.setSymbol(section == .archive ? "arrow.up.bin" : "archivebox")
        archive.toolTip = section == .archive ? "Unarchive, back to Active Notes (⌃⌘A)" : "Archive (⌃⌘A)"
        archive.isHidden = section == .trash || !hovered
    }
}

final class NoteItemButton: NSButton {
    init(symbol: String, label: String) {
        super.init(frame: NSRect(x: 0, y: 0, width: 24, height: 22))
        isBordered = false
        imagePosition = .imageOnly
        refusesFirstResponder = true
        contentTintColor = .secondaryLabelColor
        setAccessibilityLabel(label)
        setSymbol(symbol)
        translatesAutoresizingMaskIntoConstraints = false
        widthAnchor.constraint(equalToConstant: 24).isActive = true
        heightAnchor.constraint(equalToConstant: 22).isActive = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func setSymbol(_ symbol: String) {
        image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 12, weight: .medium))
    }
}

/// A view that reports the pointer entering and leaving it.
class HoverView: NSView {
    var onHover: ((Bool) -> Void)?
    /// Whether the pointer was last known to be over the view.
    private(set) var isPointerInside = false

    private func setPointerInside(_ inside: Bool) {
        guard inside != isPointerInside else { return }
        isPointerInside = inside
        onHover?(inside)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
                                       owner: self, userInfo: nil))
    }

    override func mouseEntered(with event: NSEvent) { setPointerInside(true) }
    override func mouseExited(with event: NSEvent) { setPointerInside(false) }

    /// Looks again at where the pointer is. Scrolling moves views under a pointer that stays
    /// still, and AppKit doesn't always say it left them.
    func refreshHover() {
        guard let window, window.isKeyWindow, !isHiddenOrHasHiddenAncestor else { return setPointerInside(false) }
        let point = convert(window.mouseLocationOutsideOfEventStream, from: nil)
        let visible = visibleRect
        setPointerInside(!visible.isEmpty && visible.contains(point) && bounds.contains(point))
    }

    /// A view reused for another note starts out without the pointer.
    func resetHover() { setPointerInside(false) }

    /// Only buttons take clicks themselves; anywhere else, the click is the note's, so it
    /// selects, drags or opens it.
    override func hitTest(_ point: NSPoint) -> NSView? {
        guard let hit = super.hitTest(point) else { return nil }
        var view: NSView? = hit
        while let v = view, v !== self {
            if v is NSButton { return hit }
            view = v.superview
        }
        return self
    }

    /// The pointer stays an arrow over a note, text and all.
    /// Not within a few points of the window's edges, though: there the resize pointer
    /// belongs, and a cursor rect over it makes the two take turns, so the window can't be resized.
    override func resetCursorRects() {
        guard let content = window?.contentView else { return }
        let rect = bounds.intersection(convert(content.bounds.insetBy(dx: 6, dy: 6), from: content))
        if !rect.isEmpty { addCursorRect(rect, cursor: .arrow) }
    }
}

/// A note as a card in the grid: the top of the note as it looks, on its own paper.
final class NoteGridItem: NSCollectionViewItem {
    /// Whether the star and archive buttons are showing, as they do while the pointer is over the card.
    var isHovered: Bool { hovered }

    static let identifier = NSUserInterfaceItemIdentifier("NoteGridItem")
    /// The smallest a card gets; cards grow from this to fill the row.
    static let cardSize = NSSize(width: 180, height: 162)
    /// Room under the card for the note's title and date.
    static let captionHeight: CGFloat = 46
    static let size = NSSize(width: cardSize.width, height: cardSize.height + captionHeight)

    /// The size of each card in a grid `width` wide (less its insets and spacing), as many to
    /// a row as fit, no wider than 1.4 times the smallest.
    static func size(forWidth width: CGFloat) -> NSSize {
        let inset: CGFloat = 40, spacing: CGFloat = 16
        let room = width - inset
        let columns = max(1, floor((room + spacing) / (cardSize.width + spacing)))
        let cardWidth = min(cardSize.width * 1.4, max(cardSize.width, floor((room - spacing * (columns - 1)) / columns) - 1))
            .clamped(below: max(1, room - 1))
        return NSSize(width: cardWidth, height: (cardWidth * cardSize.height / cardSize.width).rounded() + captionHeight)
    }

    private let card = CardView()
    let titleLabel = NSTextField(labelWithString: "")
    private let dateLabel = NSTextField(labelWithString: "")
    private let buttons = NoteItemButtons()
    private var note: Note?
    private var section: AllNotesSection = .active
    private var hovered = false

    override func loadView() {
        let root = HoverView(frame: NSRect(origin: .zero, size: Self.size))
        titleLabel.font = .systemFont(ofSize: 12, weight: .semibold)
        titleLabel.alignment = .center
        titleLabel.lineBreakMode = .byTruncatingTail
        dateLabel.font = .systemFont(ofSize: 11)
        dateLabel.textColor = .secondaryLabelColor
        dateLabel.alignment = .center
        dateLabel.lineBreakMode = .byTruncatingTail
        let caption = NSStackView(views: [titleLabel, dateLabel])
        caption.orientation = .vertical
        caption.spacing = 2
        for v in [card, caption, buttons] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        for label in [titleLabel, dateLabel] {
            label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        }
        NSLayoutConstraint.activate([
            card.topAnchor.constraint(equalTo: root.topAnchor),
            card.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            card.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            card.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -Self.captionHeight),
            caption.topAnchor.constraint(equalTo: card.bottomAnchor, constant: 6),
            caption.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 4),
            caption.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -4),
            buttons.topAnchor.constraint(equalTo: card.topAnchor, constant: 5),
            buttons.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -5),
        ])
        root.onHover = { [weak self] inside in
            self?.hovered = inside
            self?.refreshButtons()
        }
        view = root
    }

    func configure(_ note: Note, section: AllNotesSection, isWindowed: Bool, controller: AllNotesWindowController) {
        self.note = note
        self.section = section
        card.note = note
        card.isWindowed = isWindowed
        // The title, if it has one, then the date.
        let title = note.explicitTitle.map(NoteListItem.withoutTags)
        titleLabel.stringValue = title ?? ""
        titleLabel.isHidden = title == nil
        dateLabel.stringValue = NoteListItem.caption(for: note, section: section)
        let id = note.id
        buttons.onStar = { [weak controller] in controller?.toggleStar(id) }
        buttons.onArchive = { [weak controller] in controller?.toggleArchived(id) }
        refreshButtons()
        view.setAccessibilityLabel(note.title.isEmpty ? "Untitled Note" : note.title)
    }

    private func refreshButtons() {
        buttons.configure(section: section, starred: note?.starred ?? false, hovered: hovered)
    }

    override var isSelected: Bool {
        didSet { card.isSelected = isSelected }
    }

    override var highlightState: NSCollectionViewItem.HighlightState {
        didSet { card.isSelected = isSelected || highlightState == .forSelection }
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        (view as? HoverView)?.resetHover()
        hovered = false
        refreshButtons()
    }
}

/// The card: a rendering of the top of the note, with a selection ring.
final class CardView: NSView {
    var note: Note? { didSet { needsDisplay = true } }
    var isSelected = false { didSet { needsDisplay = true } }
    /// Notes open in windows show a small window badge.
    var isWindowed = false { didSet { needsDisplay = true } }

    override var isFlipped: Bool { true }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let note else { return }
        let rect = bounds.insetBy(dx: 2, dy: 2)
        let shape = NSBezierPath(roundedRect: rect, xRadius: 8, yRadius: 8)
        NSGraphicsContext.saveGraphicsState()
        let shadow = NSShadow()
        shadow.shadowColor = NSColor.black.withAlphaComponent(0.18)
        shadow.shadowBlurRadius = 2
        shadow.shadowOffset = NSSize(width: 0, height: -1)
        shadow.set()
        NotePalette.of(note.color).paper.setFill()
        shape.fill()
        NSGraphicsContext.restoreGraphicsState()
        NSGraphicsContext.saveGraphicsState()
        shape.addClip()
        if let image = NotePreviewRenderer.shared.image(of: note, appearance: effectiveAppearance) {
            image.draw(in: NSRect(x: rect.minX, y: rect.minY, width: rect.width, height: rect.width * image.size.height / image.size.width),
                       from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        }
        NSGraphicsContext.restoreGraphicsState()
        if isWindowed, let badge = NSImage(systemSymbolName: "macwindow", accessibilityDescription: "Open in a window")?
            .withSymbolConfiguration(.init(pointSize: 10, weight: .medium)) {
            let size = badge.size
            let at = NSRect(x: rect.maxX - size.width - 8, y: rect.maxY - size.height - 7, width: size.width, height: size.height)
            NSColor.secondaryLabelColor.set()
            badge.isTemplate = true
            let tinted = NSImage(size: size, flipped: false) { r in
                badge.draw(in: r)
                NSColor.secondaryLabelColor.set()
                r.fill(using: .sourceAtop)
                return true
            }
            tinted.draw(in: at, from: .zero, operation: .sourceOver, fraction: 0.8, respectFlipped: true, hints: nil)
        }
        if isSelected {
            NSColor.controlAccentColor.setStroke()
            let ring = NSBezierPath(roundedRect: bounds.insetBy(dx: 1.5, dy: 1.5), xRadius: 9, yRadius: 9)
            ring.lineWidth = 3
            ring.stroke()
        } else {
            NSColor.separatorColor.setStroke()
            shape.lineWidth = 0.5
            shape.stroke()
        }
    }
}

/// A note as a row in the list: its title (if it has one) with its tags beside it, as much of
/// its text as fits, and thumbnails of its images. Rows are divided by a hairline.
final class NoteListItem: NSCollectionViewItem {
    static let identifier = NSUserInterfaceItemIdentifier("NoteListItem")
    static let thumbnailSize: CGFloat = 40
    static let maxThumbnails = 6
    static let titleLineHeight: CGFloat = 17
    static let textLineHeight: CGFloat = 16
    static let padY: CGFloat = 10
    /// Where the text starts, after the color dot.
    static let textX: CGFloat = 34

    static func height(for note: Note?) -> CGFloat {
        guard let note else { return 56 }
        var height = padY * 2 + titleLineHeight + 3 + textLineHeight
        if !note.imageFiles.isEmpty { height += thumbnailSize + 7 }
        return height
    }

    /// The date shown with a note: when it was changed, archived or put in the trash (with
    /// how long it has left there).
    static func caption(for note: Note, section: AllNotesSection) -> String {
        switch section {
        case .active:
            // A note someone else shared with this person says whose it is.
            if let entry = MainActor.assumeIsolated({ SyncSession.shared.notes[note.id] }), entry.role != "owner", let owner = entry.owner {
                return "Shared by \(owner.displayName) · " + shortDate(note.modifiedAt)
            }
            return shortDate(note.modifiedAt)
        case .archive:
            return "Archived " + shortDate(note.archivedAt ?? note.modifiedAt)
        case .trash:
            guard let purge = note.purgeDate else { return shortDate(note.modifiedAt) }
            let days = max(0, Calendar.current.dateComponents([.day], from: Calendar.current.startOfDay(for: Date()),
                                                              to: Calendar.current.startOfDay(for: purge)).day ?? 0)
            return days <= 1 ? "Deleted tomorrow" : "Deleted in \(days) days"
        }
    }

    static func shortDate(_ date: Date) -> String {
        let calendar = Calendar.current
        if calendar.isDateInToday(date) { return date.formatted(date: .omitted, time: .shortened) }
        if calendar.isDateInYesterday(date) { return "Yesterday" }
        if calendar.isDate(date, equalTo: Date(), toGranularity: .year) {
            return date.formatted(.dateTime.month(.abbreviated).day())
        }
        return date.formatted(date: .numeric, time: .omitted)
    }

    /// `text` without its tags, unless that leaves nothing.
    static func withoutTags(_ text: String) -> String {
        var out = text
        for span in TagParser.allSpans(StyledLines(text, styles: [])).reversed() {
            out = (out as NSString).replacingCharacters(in: span, with: "")
        }
        let trimmed = out.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return trimmed.isEmpty ? text : trimmed
    }

    /// A note's tags, each once whatever case it's written in.
    static func uniqueTags(_ note: Note) -> [String] {
        var seen = Set<String>()
        return note.tags.filter { seen.insert(TagParser.key($0)).inserted }
    }

    private let row = ListRowView()

    override func loadView() { view = row }

    func configure(_ note: Note, section: AllNotesSection, isWindowed: Bool, isLast: Bool, controller: AllNotesWindowController) {
        row.configure(note, section: section, isWindowed: isWindowed, isLast: isLast)
        let id = note.id
        row.buttons.onStar = { [weak controller] in controller?.toggleStar(id) }
        row.buttons.onArchive = { [weak controller] in controller?.toggleArchived(id) }
    }

    var tagNames: [String] { row.tagPills.tags }

    override var isSelected: Bool {
        didSet { row.isSelected = isSelected }
    }

    override var highlightState: NSCollectionViewItem.HighlightState {
        didSet { row.isSelected = isSelected || highlightState == .forSelection }
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        row.resetHover()
        row.isHovered = false
    }
}

/// The row's views, laid out by hand: the title and tags share the first line, and the text
/// takes whatever lines are left.
final class ListRowView: HoverView {
    let swatch = NSImageView()
    let titleLabel = NSTextField(labelWithString: "")
    let tagPills = TagPillsView()
    let snippetLabel = NSTextField(wrappingLabelWithString: "")
    private let dateLabel = NSTextField(labelWithString: "")
    private let windowBadge = NSImageView()
    private var thumbnails: [NSImageView] = []
    let buttons = NoteItemButtons()
    private var section: AllNotesSection = .active
    private var starred = false
    private var isLast = false

    var isSelected = false { didSet { needsDisplay = true } }
    var isHovered = false {
        didSet {
            needsDisplay = true
            buttons.configure(section: section, starred: starred, hovered: isHovered)
            needsLayout = true
        }
    }

    override var isFlipped: Bool { true }

    init() {
        super.init(frame: NSRect(x: 0, y: 0, width: 400, height: 56))
        titleLabel.font = .systemFont(ofSize: 13, weight: .semibold)
        titleLabel.lineBreakMode = .byTruncatingTail
        snippetLabel.font = .systemFont(ofSize: 12)
        snippetLabel.textColor = .secondaryLabelColor
        // Text in a row can't be selected: a click anywhere on it selects the note.
        snippetLabel.isSelectable = false
        snippetLabel.lineBreakMode = .byWordWrapping
        snippetLabel.cell?.wraps = true
        snippetLabel.cell?.truncatesLastVisibleLine = true
        dateLabel.font = .systemFont(ofSize: 11)
        dateLabel.textColor = .secondaryLabelColor
        dateLabel.alignment = .right
        windowBadge.image = NSImage(systemSymbolName: "macwindow", accessibilityDescription: "Open in a window")
        windowBadge.symbolConfiguration = .init(pointSize: 10, weight: .medium)
        windowBadge.contentTintColor = .tertiaryLabelColor
        windowBadge.toolTip = "Open in a window"
        buttons.translatesAutoresizingMaskIntoConstraints = true
        for v in [swatch, titleLabel, tagPills, snippetLabel, dateLabel, windowBadge, buttons] as [NSView] { addSubview(v) }
        onHover = { [weak self] inside in self?.isHovered = inside }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func configure(_ note: Note, section: AllNotesSection, isWindowed: Bool, isLast: Bool) {
        self.section = section
        self.starred = note.starred
        self.isLast = isLast
        swatch.image = NotePalette.brightSwatch(note.color, diameter: 12)
        let title = note.explicitTitle.map(NoteListItem.withoutTags)
        titleLabel.stringValue = title ?? ""
        titleLabel.isHidden = title == nil
        tagPills.tags = NoteListItem.uniqueTags(note)
        let hasFirstLine = title != nil || !tagPills.tags.isEmpty
        // Tags are shown as pills, so the text leaves them out.
        let text = note.previewLines.map(NoteListItem.withoutTags).joined(separator: "  ")
        snippetLabel.stringValue = text.isEmpty ? (title == nil && tagPills.tags.isEmpty ? "Empty note" : "No additional text") : text
        snippetLabel.textColor = text.isEmpty ? .tertiaryLabelColor : .secondaryLabelColor
        // With nothing on the first line, the text starts there, and runs on to the second.
        snippetLabel.maximumNumberOfLines = hasFirstLine ? 1 : 2
        dateLabel.stringValue = NoteListItem.caption(for: note, section: section)
        windowBadge.isHidden = !isWindowed
        thumbnails.forEach { $0.removeFromSuperview() }
        thumbnails = note.imageFiles.prefix(NoteListItem.maxThumbnails).map(Self.thumbnail)
        thumbnails.forEach(addSubview)
        buttons.configure(section: section, starred: starred, hovered: isHovered)
        setAccessibilityLabel(title ?? (note.title.isEmpty ? "Untitled Note" : note.title))
        needsLayout = true
        needsDisplay = true
    }

    private static func thumbnail(_ file: String) -> NSImageView {
        let view = NSImageView()
        view.image = NotePreviewRenderer.shared.thumbnail(file, size: NoteListItem.thumbnailSize)
        view.imageScaling = .scaleProportionallyUpOrDown
        view.wantsLayer = true
        view.layer?.cornerRadius = 4
        view.layer?.masksToBounds = true
        view.layer?.borderWidth = 0.5
        view.layer?.borderColor = NSColor.separatorColor.cgColor
        return view
    }

    override func layout() {
        super.layout()
        let L = NoteListItem.self
        let width = bounds.width
        swatch.frame = NSRect(x: 12, y: L.padY + 3, width: 12, height: 12)
        dateLabel.sizeToFit()
        let dateWidth = ceil(dateLabel.frame.width)
        dateLabel.frame = NSRect(x: width - 14 - dateWidth, y: L.padY, width: dateWidth, height: L.titleLineHeight)
        windowBadge.frame = NSRect(x: width - 14 - 16, y: L.padY + L.titleLineHeight + 4, width: 16, height: 12)
        let buttonsSize = buttons.fittingSize
        buttons.frame = NSRect(x: dateLabel.frame.minX - 6 - buttonsSize.width, y: L.padY - 3,
                               width: buttonsSize.width, height: buttonsSize.height)
        let fixedRight = buttons.isHiddenOrEmpty ? dateLabel.frame.minX : buttons.frame.minX
        let right = fixedRight - 10
        let textWidth = max(0, right - L.textX)
        var y = L.padY
        let hasFirstLine = !titleLabel.isHidden || !tagPills.tags.isEmpty
        if hasFirstLine {
            var x = L.textX
            if !titleLabel.isHidden {
                // The title takes what it needs, leaving the tags at least a little room.
                let wanted = ceil(titleLabel.fittingSize.width)
                let room = tagPills.tags.isEmpty ? textWidth : max(textWidth * 0.6, textWidth - tagPills.intrinsicContentSize.width - 8)
                let w = min(wanted, room)
                titleLabel.frame = NSRect(x: x, y: y, width: w, height: L.titleLineHeight)
                x += w + 8
            }
            tagPills.frame = NSRect(x: x, y: y, width: max(0, right - x), height: L.titleLineHeight)
            y += L.titleLineHeight + 3
        } else {
            tagPills.frame = .zero
        }
        let lines = CGFloat(snippetLabel.maximumNumberOfLines)
        snippetLabel.preferredMaxLayoutWidth = textWidth
        snippetLabel.frame = NSRect(x: L.textX - 2, y: y, width: textWidth + 2, height: lines * L.textLineHeight + (lines > 1 ? 2 : 0))
        y = L.padY + L.titleLineHeight + 3 + L.textLineHeight + 7
        var x = L.textX
        for thumb in thumbnails {
            thumb.frame = NSRect(x: x, y: y, width: L.thumbnailSize, height: L.thumbnailSize)
            x += L.thumbnailSize + 6
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        let shape = NSBezierPath(roundedRect: bounds.insetBy(dx: 0, dy: 1), xRadius: 7, yRadius: 7)
        if isSelected {
            NSColor.controlAccentColor.withAlphaComponent(0.22).setFill()
            shape.fill()
        } else if isHovered {
            NSColor.labelColor.withAlphaComponent(0.05).setFill()
            shape.fill()
        }
        // A hairline between rows.
        if !isLast {
            NSColor.separatorColor.setFill()
            let scale = window?.backingScaleFactor ?? 2
            NSRect(x: NoteListItem.textX, y: bounds.maxY - 1 / scale, width: bounds.width - NoteListItem.textX - 12, height: 1 / scale).fill()
        }
    }
}

private extension CGFloat {
    /// No more than `limit`.
    func clamped(below limit: CGFloat) -> CGFloat { Swift.min(self, limit) }
}

private extension NSView {
    /// Whether the view shows nothing: hidden, or a stack whose views are all hidden.
    var isHiddenOrEmpty: Bool {
        if isHidden { return true }
        if let stack = self as? NSStackView { return stack.arrangedSubviews.allSatisfy(\.isHidden) }
        return false
    }
}

/// Tags drawn as small pills in their colors, as many as fit.
final class TagPillsView: NSView {
    var tags: [String] = [] {
        didSet {
            invalidateIntrinsicContentSize()
            needsDisplay = true
        }
    }

    static let font = NSFont.systemFont(ofSize: 11, weight: .semibold)
    static let padX: CGFloat = 6
    static let gap: CGFloat = 4

    override var isFlipped: Bool { true }

    private static func width(of tag: String) -> CGFloat {
        ceil(("#" + tag as NSString).size(withAttributes: [.font: font]).width) + padX * 2
    }

    override var intrinsicContentSize: NSSize {
        let total = tags.map(Self.width).reduce(0, +) + CGFloat(max(0, tags.count - 1)) * Self.gap
        return NSSize(width: total, height: 17)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        var x: CGFloat = 0
        let height: CGFloat = 16
        let y = ((bounds.height - height) / 2).rounded()
        for tag in tags {
            let w = Self.width(of: tag)
            guard x + w <= bounds.width else { break }
            let pill = NSRect(x: x, y: y, width: w, height: height)
            TagColors.fill(for: tag).setFill()
            NSBezierPath(roundedRect: pill, xRadius: height / 2, yRadius: height / 2).fill()
            let text = NSMutableAttributedString(string: "#" + tag, attributes: [
                .font: Self.font, .foregroundColor: NSColor.black.withAlphaComponent(0.78),
            ])
            text.addAttribute(.foregroundColor, value: NSColor.black.withAlphaComponent(0.4), range: NSRange(location: 0, length: 1))
            let size = text.size()
            text.draw(at: NSPoint(x: pill.minX + Self.padX, y: pill.midY - size.height / 2))
            x += w + Self.gap
        }
    }
}

// MARK: - Previews

/// Draws the top of a note as it looks in its window, for the grid, and makes thumbnails
/// of images for the list. Each note keeps one picture (for each of light and dark) until it
/// changes, up to a limit, past which the least used are drawn again when next shown.
final class NotePreviewRenderer {
    static let shared = NotePreviewRenderer()

    /// Notes are laid out this wide, then scaled down to the card.
    static let renderWidth: CGFloat = 300

    /// A note's picture, with the key of the note as it was drawn.
    private final class Preview {
        let key: String
        let image: NSImage
        init(key: String, image: NSImage) { self.key = key; self.image = image }
    }
    /// By note and appearance, so a note that changes replaces its old picture.
    private let previews: NSCache<NSString, Preview> = {
        let cache = NSCache<NSString, Preview>()
        cache.totalCostLimit = 64 << 20  // bytes of pixels: a screenful of cards, and more
        return cache
    }()
    private let thumbnails = NSCache<NSString, NSImage>()
    private lazy var window: NSWindow = {
        let window = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: Self.renderWidth, height: 400),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSView(frame: NSRect(x: 0, y: 0, width: Self.renderWidth, height: 400))
        return window
    }()
    private lazy var textView: NoteTextView = {
        let view = NoteTextView(frame: NSRect(x: 0, y: 0, width: Self.renderWidth, height: 400))
        view.isEditable = false
        view.isSelectable = false
        view.textContainerInset = NSSize(width: NoteWindowController.margin, height: NoteWindowController.margin - 3)
        window.contentView?.addSubview(view)
        return view
    }()

    private func key(_ note: Note, dark: Bool) -> String {
        "\(note.id)|\(TagColors.version)|\(note.modifiedAt.timeIntervalSinceReferenceDate)|\(note.color.rawValue)|\(note.font.rawValue)|\(note.fontSize)|\(note.text.hashValue)|\(dark)"
    }

    /// Drops a note's pictures, for a change its key doesn't show.
    func forget(_ note: UUID) {
        for dark in [true, false] { previews.removeObject(forKey: "\(note)|\(dark)" as NSString) }
    }

    func image(of note: Note, appearance: NSAppearance) -> NSImage? {
        let dark = Theme.isDark(appearance)
        let key = key(note, dark: dark)
        let slot = "\(note.id)|\(dark)" as NSString
        if let cached = previews.object(forKey: slot), cached.key == key { return cached.image }
        let height = (Self.renderWidth * NoteGridItem.cardSize.height / NoteGridItem.cardSize.width).rounded(.up)
        window.appearance = appearance
        let view = textView
        view.appearance = appearance
        view.noteID = note.id
        view.setFrameSize(NSSize(width: Self.renderWidth, height: height))
        view.setContent(NoteDocument.attributedString(note), style: NoteStyle(fontSize: CGFloat(note.fontSize), family: note.font))
        view.palette = NotePalette.of(note.color)
        view.setFrameSize(NSSize(width: Self.renderWidth, height: max(view.frame.height, height)))
        view.layoutSubtreeIfNeeded()
        let rect = NSRect(x: 0, y: 0, width: Self.renderWidth, height: height)
        guard let rep = view.bitmapImageRepForCachingDisplay(in: rect) else { return nil }
        var image: NSImage?
        appearance.performAsCurrentDrawingAppearance {
            view.cacheDisplay(in: rect, to: rep)
            let result = NSImage(size: rect.size)
            result.addRepresentation(rep)
            image = result
        }
        if let image { previews.setObject(Preview(key: key, image: image), forKey: slot, cost: rep.bytesPerRow * rep.pixelsHigh) }
        return image
    }

    func thumbnail(_ file: String, size: CGFloat) -> NSImage? {
        let key = "\(file)|\(size)" as NSString
        if let cached = thumbnails.object(forKey: key) { return cached }
        guard let full = ImageStore.shared.image(for: file), full.size.width > 0, full.size.height > 0 else { return nil }
        // A square from the middle of the image, at twice the size for Retina screens, drawn
        // once into pixels of its own so the whole image needn't be kept for it.
        let side = size * 2
        // Decoded only as big as the square needs: its shorter side fills the square.
        let long = max(full.size.width, full.size.height) / min(full.size.width, full.size.height)
        let image = ImageStore.shared.scaled(file, maxPixels: Int((side * long).rounded(.up))) ?? full
        let pixels = Int(side.rounded(.up))
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8,
                                         samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                                         bytesPerRow: 0, bitsPerPixel: 0) else { return nil }
        rep.size = NSSize(width: side, height: side)
        let scale = max(side / image.size.width, side / image.size.height)
        let drawn = NSSize(width: image.size.width * scale, height: image.size.height * scale)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        image.draw(in: NSRect(x: (side - drawn.width) / 2, y: (side - drawn.height) / 2, width: drawn.width, height: drawn.height))
        NSGraphicsContext.restoreGraphicsState()
        let thumb = NSImage(size: rep.size)
        thumb.addRepresentation(rep)
        thumbnails.setObject(thumb, forKey: key)
        return thumb
    }
}
