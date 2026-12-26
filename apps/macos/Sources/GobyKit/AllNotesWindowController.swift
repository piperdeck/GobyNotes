import AppKit
import GobySync
import UniformTypeIdentifiers
import GobyCore

/// Goby's home window: every note, as a list or a grid, with a sidebar for choosing
/// active notes, the archive or the trash, and for filtering by tag.
final class AllNotesWindowController: NSWindowController, NSWindowDelegate, NSToolbarDelegate, NSSearchFieldDelegate,
    NSMenuItemValidation, NSToolbarItemValidation, NSMenuDelegate,
    NSCollectionViewDataSource, NSCollectionViewDelegate, NSCollectionViewDelegateFlowLayout,
    NSTableViewDataSource, NSTableViewDelegate {

    let store: NoteStore
    weak var notes: NotesController?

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
    var tagSort = TagSort(rawValue: defaults.string(forKey: "AllNotesTagSort") ?? "") ?? .count {
        didSet { Self.defaults.set(tagSort.rawValue, forKey: "AllNotesTagSort") }
    }
    var manualTagOrder = defaults.stringArray(forKey: "AllNotesTagOrder") ?? [] {
        didSet { Self.defaults.set(manualTagOrder, forKey: "AllNotesTagOrder") }
    }

    // MARK: State

    /// Active Notes, Archive or Trash: what's shown unless a tag is chosen.
    var section: AllNotesSection = .active
    /// The tag whose view is shown instead of a section, as its key, if any.
    var selectedTag: String?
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
    let tagSortButton = NSPopUpButton(frame: .zero, pullsDown: true)
    let tagsHeader = NSTextField(labelWithString: "Tags")
    /// Opens Goby's settings, from the sidebar's bottom left corner.
    let settingsButton = NSButton()
    private let emptyTitle = NSTextField(labelWithString: "")
    private let emptyDetail = NSTextField(labelWithString: "")
    private let emptyStack = NSStackView()
    let searchItem = NSSearchToolbarItem(itemIdentifier: .allNotesSearch)
    lazy var sortItem = makeSortItem()
    lazy var layoutItem = makeLayoutItem()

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

    /// The right-click menu for a tag in the sidebar.
    lazy var tagMenu: NSMenu = {
        let menu = NSMenu(title: "Tag")
        menu.delegate = self
        return menu
    }()
    var updatingSidebar = false
    /// The height of Active Notes, Archive and Trash: always all of them, so they never scroll.
    var sectionHeight = NSLayoutConstraint()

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

    var targetNotes: [Note] { targetIDs.compactMap(store.note) }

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

}
