import AppKit
import Combine
import GobyCore
import GobySync

/// Owns the open note windows and moves notes between windows, All Notes, the archive and the trash.
public final class NotesController {
    public let store: NoteStore
    private(set) var controllers: [UUID: NoteWindowController] = [:]
    private var allNotesController: AllNotesWindowController?
    private var purgeTimer: Timer?
    private var peersWatch: AnyCancellable?
    private var notesWatch: AnyCancellable?
    private var settingsWatch: NSObjectProtocol?
    private var storeWatch: NSObjectProtocol?
    /// The synced settings as last sent or taken, to send only what changes (`format/Settings.md`).
    private var lastSettings: [String: Any] = [:]
    private var applyingSettings = false

    public init(store: NoteStore) {
        self.store = store
        NoteTextView.noteLinks = self
        storeWatch = NotificationCenter.default.addObserver(forName: .noteStoreDidChange, object: store, queue: nil) { [weak self] n in
            guard let id = n.userInfo?["id"] as? UUID, n.userInfo?["fromCore"] as? Bool == true else { return }
            self?.closeIfDeleted(id)
        }
    }

    deinit { if let storeWatch { NotificationCenter.default.removeObserver(storeWatch) } }

    public var hasOpenNotes: Bool { !controllers.isEmpty }

    // MARK: Launch

    public func start() {
        store.load()
        ImageStore.shared = ImageStore(directory: ImageStore.directory(besideNotesIn: store.directory))
        // Images no note uses any more (deleted, or in notes deleted from the archive) go at
        // launch, when no undo can bring them back. Not if some note couldn't be read, though.
        if !store.hadUnreadableNotes {
            ImageStore.shared.removeUnused(keeping: Set(store.notes.values.flatMap(\.imageFiles)))
        }
        // Signed in to Goby Server: picks up the connection (and any changes made offline).
        lastSettings = SyncedSettings.json()
        settingsWatch = NotificationCenter.default.addObserver(forName: UserDefaults.didChangeNotification, object: nil, queue: .main) { [weak self] _ in
            self?.settingsDidChange()
        }
        MainActor.assumeIsolated {
            SyncSession.shared.configure(store: store, imagesDirectory: ImageStore.shared.directory, delegate: self)
            peersWatch = SyncSession.shared.$peers.receive(on: DispatchQueue.main).sink { [weak self] peers in
                for (id, controller) in self?.controllers ?? [:] { controller.showPeers(peers[id] ?? []) }
            }
            notesWatch = SyncSession.shared.$notes.receive(on: DispatchQueue.main).sink { [weak self] notes in
                for (id, controller) in self?.controllers ?? [:] { controller.isReadOnly = notes[id]?.role == "viewer" }
            }
        }
        store.purgeTrash()
        // Trash is emptied of notes past their time while Goby runs, too.
        purgeTimer = Timer.scheduledTimer(withTimeInterval: 3600, repeats: true) { [weak self] _ in
            self?.store.purgeTrash()
        }
        for note in store.openNotes {
            show(note, makeKey: false)
        }
        // All Notes is the home window: shown at launch unless it was closed when Goby last
        // quit, and always when there's no note window to show.
        if store.isFirstLaunch || controllers.isEmpty || AllNotesWindowController.wasOpen {
            showAllNotes(makeKey: controllers.isEmpty)
        }
        if store.isFirstLaunch {
            show(makeWelcomeNote(), makeKey: true)
        } else if let front = store.openNotes.last, let window = controllers[front.id]?.window {
            window.makeKeyAndOrderFront(nil)
        }
    }

    // MARK: Opening

    /// A new note, in a window: empty, or holding `content` (with its id).
    @discardableResult
    public func newNote(content: Note? = nil) -> NoteWindowController {
        let settings = Settings.shared
        var note = content ?? Note()
        note.fontSize = settings.defaultFontSize
        note.color = settings.defaultColor
        note.font = settings.defaultFont
        let others = controllers.values.compactMap { $0.window?.frame }
        if let key = keyNoteController, let window = key.window {
            // Beside the note being used, or as near to it as there's room.
            let frame = window.frame
            let visible = (window.screen ?? NSScreen.main)?.visibleFrame ?? frame
            let size = Self.fitting(settings.defaultNoteSize, in: visible)
            let preferred = NSPoint(x: frame.maxX + Self.noteGap, y: frame.maxY - size.height)
            note.frame = Self.freeSpot(for: size, near: preferred, in: visible, avoiding: others)
        } else {
            let visible = (NSScreen.main ?? NSScreen.screens.first)?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1280, height: 800)
            let size = Self.fitting(settings.defaultNoteSize, in: visible)
            let preferred = NSPoint(x: visible.midX - size.width / 2, y: visible.maxY - size.height - 120)
            note.frame = Self.freeSpot(for: size, near: preferred, in: visible, avoiding: others)
        }
        store.save(note)
        return show(note, makeKey: true)
    }

    @discardableResult
    private func show(_ note: Note, makeKey: Bool) -> NoteWindowController {
        if let existing = controllers[note.id] {
            existing.window?.makeKeyAndOrderFront(nil)
            return existing
        }
        var note = note
        note.frame = Self.onScreen(note.frame ?? NSRect(origin: .zero, size: Settings.shared.defaultNoteSize))
        let controller = NoteWindowController(note: note, store: store)
        controller.notes = self
        controllers[note.id] = controller
        controller.installSyncIndicator()
        controller.reportPresence()
        controller.isReadOnly = MainActor.assumeIsolated { SyncSession.shared.notes[note.id]?.role == "viewer" }
        if makeKey {
            controller.window?.makeKeyAndOrderFront(nil)
        } else {
            controller.window?.orderFront(nil)
        }
        return controller
    }

    private var keyNoteController: NoteWindowController? {
        if let key = NSApp.keyWindow?.windowController as? NoteWindowController { return key }
        return NSApp.orderedWindows.lazy.compactMap { $0.windowController as? NoteWindowController }.first
    }

    /// Space left between a new note and the notes around it.
    static let noteGap: CGFloat = 12

    /// Where to put a new note of `size`: the spot nearest `preferred` that covers no other
    /// note, or failing that, the one that covers the least. Always on screen.
    static func freeSpot(for size: NSSize, near preferred: NSPoint, in visible: NSRect, avoiding others: [NSRect]) -> NSRect {
        let bounds = visible.insetBy(dx: 8, dy: 8)
        let maxX = max(bounds.minX, bounds.maxX - size.width), maxY = max(bounds.minY, bounds.maxY - size.height)
        func clamp(_ p: NSPoint) -> NSPoint {
            NSPoint(x: min(max(p.x, bounds.minX), maxX), y: min(max(p.y, bounds.minY), maxY))
        }
        // Candidates: the preferred spot, spots snug against each note, and a grid over the screen.
        var candidates = [clamp(preferred)]
        for other in others {
            let o = other.insetBy(dx: -noteGap, dy: -noteGap)
            candidates += [NSPoint(x: o.maxX, y: other.maxY - size.height), NSPoint(x: o.minX - size.width, y: other.maxY - size.height),
                           NSPoint(x: other.minX, y: o.minY - size.height), NSPoint(x: other.minX, y: o.maxY)].map(clamp)
        }
        let step: CGFloat = 24
        var y = maxY
        while y >= bounds.minY {
            var x = bounds.minX
            while x <= maxX {
                candidates.append(NSPoint(x: x, y: y))
                x += step
            }
            y -= step
        }
        func covered(_ p: NSPoint) -> CGFloat {
            let rect = NSRect(origin: p, size: size).insetBy(dx: -noteGap / 2, dy: -noteGap / 2)
            return others.reduce(0) { total, other in
                let overlap = rect.intersection(other)
                return total + (overlap.isNull ? 0 : overlap.width * overlap.height)
            }
        }
        func distance(_ p: NSPoint) -> CGFloat { hypot(p.x - preferred.x, p.y - preferred.y) }
        let best = candidates.min { a, b in
            let ca = covered(a), cb = covered(b)
            return ca != cb ? ca < cb : distance(a) < distance(b)
        } ?? clamp(preferred)
        return NSRect(origin: best, size: size)
    }

    /// `size`, made no bigger than the screen area it goes on (less a small margin).
    static func fitting(_ size: NSSize, in visible: NSRect) -> NSSize {
        let room = visible.insetBy(dx: 8, dy: 8).size
        return NSSize(width: max(min(size.width, room.width), NoteWindowController.minContentSize.width),
                      height: max(min(size.height, room.height), NoteWindowController.minContentSize.height))
    }

    /// Keeps a saved frame reachable if the display layout changed since it was stored.
    static func onScreen(_ frame: NSRect) -> NSRect {
        let screens = NSScreen.screens
        guard !screens.isEmpty else { return frame }
        let reachable = screens.contains { screen in
            let overlap = screen.visibleFrame.intersection(frame)
            return overlap.width >= 80 && overlap.height >= 40 && frame.maxY <= screen.frame.maxY + 1
        }
        if reachable { return frame }
        let visible = (NSScreen.main ?? screens[0]).visibleFrame
        let size = NSSize(width: min(frame.width, visible.width), height: min(frame.height, visible.height))
        return NSRect(x: visible.midX - size.width / 2, y: visible.midY - size.height / 2, width: size.width, height: size.height)
    }

    // MARK: Moving notes between states

    /// Called when a note window is closed: blank notes are discarded, everything else stays
    /// active, listed in All Notes.
    func close(_ controller: NoteWindowController) {
        let note = controller.finalNote()
        controllers[note.id] = nil
        if note.isBlank {
            store.delete(note.id)
        } else {
            // An archived note opened from the archive stays there.
            store.save(note.isArchived ? note : note.moved(to: .active))
        }
    }

    /// The note as it stands: from its window while it has one, so pending edits come along.
    private func current(_ id: UUID) -> Note? {
        controllers[id]?.finalNote() ?? store.note(id)
    }

    /// Moves notes to `state`, closing the windows of any that leave the desktop and opening
    /// windows for any that come onto it.
    func move(_ ids: [UUID], to state: Note.State) {
        for id in ids {
            guard let note = current(id) else { continue }
            if state == .active || state == .windowed, let controller = controllers[id], controller.note.isArchived {
                controller.archiveNote(nil)  // unarchives it, keeping its window open
                continue
            }
            if state != .windowed, let controller = controllers[id] {
                controllers[id] = nil
                controller.window?.close()
            }
            let moved = note.moved(to: state)
            store.save(moved)
            if state == .windowed { show(moved, makeKey: true) }
        }
    }

    /// Opens notes in windows of their own, bringing them back from the trash if need be.
    /// Archived notes open where they are, staying in the archive until unarchived.
    func restore(_ ids: [UUID]) {
        for id in ids {
            if let note = store.note(id), note.isArchived {
                show(note, makeKey: true)
            } else {
                move([id], to: .windowed)
            }
        }
    }

    func archive(_ ids: [UUID]) { move(ids, to: .archived) }

    func trash(_ ids: [UUID]) { move(ids, to: .trashed) }

    /// Stars or unstars active notes; archived and trashed ones can't be starred.
    func setStarred(_ ids: [UUID], _ starred: Bool) {
        for id in ids {
            if let controller = controllers[id] {
                controller.setStarred(starred)
            } else if var note = store.note(id), note.isActive, note.starred != starred {
                note.starred = starred
                store.save(note)
            }
        }
    }

    func deletePermanently(_ ids: [UUID]) {
        for id in ids {
            if let controller = controllers[id] { closeWithoutSaving(controller) }
            store.delete(id)
        }
    }

    /// Gives notes a new paper color.
    func setColor(_ ids: [UUID], _ color: NoteColor) {
        for id in ids {
            if let controller = controllers[id] {
                controller.setColor(color)
                controller.saveNow()
            } else if var note = store.note(id), note.color != color {
                note.color = color
                store.save(note)
            }
        }
    }

    /// Edits notes' text with `edit`, which returns whether it changed anything: in the note's
    /// window if it has one (so it can be undone there), otherwise in a text view of its own.
    @discardableResult
    func editText(of ids: [UUID], _ edit: (NoteTextView) -> Bool) -> [UUID] {
        var changed: [UUID] = []
        for id in ids {
            if let controller = controllers[id] {
                if edit(controller.textView) {
                    changed.append(id)
                    controller.saveNow()
                }
                continue
            }
            guard var note = store.note(id) else { continue }
            let view = NoteTextView(frame: NSRect(x: 0, y: 0, width: 400, height: 400), fontSize: CGFloat(note.fontSize))
            view.style = NoteStyle(fontSize: CGFloat(note.fontSize), family: note.font)
            view.noteID = id
            view.setContent(NoteDocument.attributedString(note))
            guard edit(view) else { continue }
            note.takeContent(from: view)
            note.modifiedAt = Date()
            store.save(note)
            changed.append(id)
        }
        return changed
    }

    /// Adds the tag `name` to notes that don't have it.
    @discardableResult
    func addTag(_ name: String, to ids: [UUID]) -> [UUID] {
        editText(of: ids) { $0.addTag(name) }
    }

    /// Renames a tag in every note that has it, wherever the note is.
    func renameTag(_ old: String, to new: String) {
        editText(of: notes(tagged: old)) { $0.renameTag(old, to: new) }
        TagColors.rename(old, to: new)
    }

    /// Takes a tag out of every note that has it, wherever the note is.
    func deleteTag(_ name: String) {
        editText(of: notes(tagged: name)) { $0.removeTag(name) }
        TagColors.set(nil, for: name)
    }

    /// Every note that has a tag, wherever the note is.
    private func notes(tagged name: String) -> [UUID] {
        let key = TagParser.key(name)
        return store.notes.values.filter { $0.tags.contains { TagParser.key($0) == key } }.map(\.id)
    }

    func emptyTrash() { deletePermanently(store.trashedNotes.map(\.id)) }

    /// Brings a note to the front, opening it (in the archive, if it's there) if need be, and shows the
    /// heading `heading` names (its anchor, or its Markdown name or text), if it's given.
    /// Used by goby://note/<id> and goby://note/<id>#<heading> links. Notes in the
    /// trash aren't opened.
    @discardableResult
    public func open(_ id: UUID, heading: String? = nil) -> Bool {
        if controllers[id] == nil, let note = store.note(id), !note.isTrashed {
            restore([id])
        }
        guard let controller = controllers[id] else { return false }
        controller.reveal(heading: heading)
        return true
    }

    public func showAllNotes(makeKey: Bool = true) {
        if allNotesController == nil {
            allNotesController = AllNotesWindowController(store: store, notes: self)
        }
        allNotesController?.show(makeKey: makeKey)
    }

    /// A click on the Dock icon: brings All Notes back (out of the Dock too, if it was
    /// minimized) unless it's already on screen.
    public func reopenFromDock() {
        if let window = allNotesController?.window, window.isVisible, !window.isMiniaturized { return }
        showAllNotes()
    }

    /// The All Notes window, if it's been made.
    var allNotes: AllNotesWindowController? { allNotesController }

    public var isAllNotesVisible: Bool { allNotesController?.window?.isVisible ?? false }

    public func saveAll() {
        controllers.values.forEach { $0.saveNow() }
    }

    /// Saves everything and waits until it's written, for quitting: the library writes edits on a thread of its own.
    public func finishSaving() {
        saveAll()
        _ = store.library.ids()  // waits for the library's writer
    }

    // MARK: Welcome

    private func makeWelcomeNote() -> Note {
        let text = """
        Welcome to Goby
        Notes save themselves as you type.
        [x] Open your first note
        [ ] Type -[ to start a checklist
        [ ] Click a circle to check it off
        • Type * and a space for a bullet
        \t• Tab indents, Shift-Tab outdents
        ⌘B is bold, ⌘I is italic, and ⌘+ or ⌘− resizes the text.
        Close a note and it waits in All Notes (⇧⌘A).
        """
        let ns = text as NSString
        var note = Note(text: text)
        note.bold = [Span(ns.range(of: "Welcome to Goby")), Span(ns.range(of: "bold"))]
        note.italic = [Span(ns.range(of: "italic"))]
        // Written with its markers in the text, for reading here.
        note = Note(version1: note)
        let screen = (NSScreen.main ?? NSScreen.screens.first)?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1280, height: 800)
        let size = NSSize(width: 340, height: 330)
        note.frame = NSRect(x: screen.midX - size.width / 2, y: screen.midY - size.height / 2 + 60,
                            width: size.width, height: size.height)
        store.save(note)
        return note
    }
}

// MARK: - Links to notes and headings

extension NotesController: NoteLinkProvider {
    nonisolated(unsafe) private static var resolvingTitles = Set<UUID>()

    /// A note's headings: from its window while it's open, so they're always up to date.
    private func headings(of id: UUID) -> [NoteHeading]? {
        if let controller = controllers[id] { return controller.textView.headings }
        return store.note(id).map(HeadingLinks.headings(of:))
    }

    private func title(of id: UUID) -> String? {
        guard store.note(id)?.isTrashed != true, let title = controllers[id]?.liveTitle ?? store.note(id)?.title else { return nil }
        return title.isEmpty ? "New Note" : title
    }

    func linkTitle(for target: NoteLinkTarget) -> LinkTitle? {
        // A note whose title holds a link to a note whose title links back can't go round forever.
        guard !NotesController.resolvingTitles.contains(target.note) else { return nil }
        NotesController.resolvingTitles.insert(target.note)
        defer { NotesController.resolvingTitles.remove(target.note) }
        guard let note = title(of: target.note) else { return nil }
        guard let fragment = target.fragment else { return LinkTitle(note: note) }
        guard let heading = headings(of: target.note).flatMap({ HeadingLinks.resolve(fragment, in: $0) }) else { return nil }
        return LinkTitle(note: note, heading: heading.text)
    }

    func open(_ target: NoteLinkTarget) -> Bool { open(target.note, heading: target.fragment) }

    func linkableNotes() -> [LinkableNote] {
        let open = store.activeNotes
            .filter { note in
                controllers[note.id].map { !$0.textView.string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
                    ?? !note.isBlank
            }
            .compactMap { note -> LinkableNote? in
                guard let title = title(of: note.id) else { return nil }
                return LinkableNote(id: note.id, title: title, isArchived: false, headings: headings(of: note.id) ?? [])
            }
            .sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
        let archived = store.archivedNotes.filter { !$0.isBlank }.prefix(50).map { note in
            LinkableNote(id: note.id, title: note.title.isEmpty ? "New Note" : note.title, isArchived: true,
                         headings: HeadingLinks.headings(of: note))
        }
        return open + archived
    }

    func makeNote(from content: Note) { newNote(content: content) }

    func anchor(for heading: NoteHeading, inNote id: UUID) -> String? {
        if let controller = controllers[id] { return controller.textView.ensureAnchor(forParagraphAt: heading.location) }
        guard var note = store.note(id) else { return nil }
        if let existing = HeadingLinks.headings(of: note).first(where: { $0.location == heading.location })?.anchor { return existing }
        let anchor = HeadingLinks.newAnchorID()
        note.anchors.append(NoteAnchor(location: heading.location, id: anchor))
        note.anchors.sort { $0.location < $1.location }
        store.save(note)
        return anchor
    }
}

// MARK: - Sync

extension NotesController: SyncSessionDelegate {
    public func flushEdits(to id: UUID) { controllers[id]?.saveNow() }

    /// A note changed on another device: its window shows the change, or opens or closes to follow it.
    public func noteDidArrive(_ note: Note) {
        if let controller = controllers[note.id] {
            // An archived note opened here stays open while it stays archived.
            if note.state == .windowed || (note.isArchived && controller.note.isArchived) {
                controller.receive(note)
            } else {
                closeWithoutSaving(controller)
            }
        } else if note.state == .windowed {
            show(note, makeKey: false)
        }
    }

    /// A note deleted on another device: its window goes too.
    private func closeIfDeleted(_ id: UUID) {
        guard store.note(id) == nil, let controller = controllers[id] else { return }
        closeWithoutSaving(controller)
    }

    private func closeWithoutSaving(_ controller: NoteWindowController) {
        controllers[controller.note.id] = nil
        _ = controller.finalNote()  // cancels a pending autosave, which would write the note back
        controller.window?.close()
    }

    public func syncedSettings() -> String { SyncedSettings.string(SyncedSettings.json()) }

    public func applySyncedSettings(_ json: String) {
        applyingSettings = true
        SyncedSettings.apply(SyncedSettings.parse(json))
        applyingSettings = false
        lastSettings = SyncedSettings.json()
        Settings.shared.reload()
        TagColors.reload()
    }

    /// Settings changed here: the synced ones that did go to the account.
    private func settingsDidChange() {
        guard !applyingSettings else { return }
        let now = SyncedSettings.json()
        let changes = SyncedSettings.changes(from: lastSettings, to: now)
        guard !changes.isEmpty else { return }
        lastSettings = now
        MainActor.assumeIsolated { SyncSession.shared.settingsChanged(SyncedSettings.string(changes)) }
    }

    public func sharedNoteArrives(_ note: Note) -> Note {
        var note = note.moved(to: .active)
        note.color = Settings.shared.defaultColor
        note.fontSize = Settings.shared.defaultFontSize
        return note
    }
}
