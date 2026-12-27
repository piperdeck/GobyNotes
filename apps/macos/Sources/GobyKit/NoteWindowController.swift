import AppKit
import GobySync
import GobyCore

public final class NoteWindowController: NSWindowController, NSWindowDelegate, NSTextViewDelegate, NSTextFieldDelegate {
    static let defaultSize = NSSize(width: 420, height: 375)
    static let minContentSize = NSSize(width: 150, height: 70)

    public internal(set) var note: Note
    public let textView: NoteTextView
    let store: NoteStore
    weak var notes: NotesController?

    var isDirty = false
    /// Where this Mac's cursors are is about to be sent (`reportPresence`).
    var isPresenceScheduled = false
    /// Others' devices in this note, from Goby Server (`showPeers(_:)`).
    var peers: [SyncSession.Peer] = []
    /// A note shared with this person to view only: it can't be edited (spec, "Receiving a shared note").
    var isReadOnly = false { didSet { textView.isEditable = !isReadOnly } }
    let chrome: NoteChromeView
    /// The note's full height, which a collapsed note opens back up to.
    var expandedHeight: CGFloat
    /// Margin between the text and the note's edge, the same on all four sides, with room in
    /// it for collapse chevrons.
    static let margin: CGFloat = 18
    /// Height of the strip along the top edge that brings up the title bar.
    static let hotZoneHeight: CGFloat = 14

    init(note: Note, store: NoteStore) {
        self.note = note
        self.store = store
        let frame = note.frame ?? NSRect(origin: .zero, size: Self.defaultSize)
        expandedHeight = frame.height

        let window = NoteWindow(contentRect: frame, styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                              backing: .buffered, defer: true)
        window.setFrame(frame, display: false)
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        window.isRestorable = false
        window.tabbingMode = .disallowed
        window.collectionBehavior = [.fullScreenAuxiliary]
        window.contentMinSize = Self.minContentSize
        window.animationBehavior = .documentWindow
        // Always see-through, so a pinned note can fade its paper without the window switching
        // to non-opaque at the start of the fade, which redraws it and makes it flicker.
        window.isOpaque = false

        // The text runs under the (hidden) title bar, so the margin can be even all round.
        let contentSize = window.contentRect(forFrameRect: window.frame).size
        chrome = NoteChromeView(frame: NSRect(origin: .zero, size: contentSize))
        chrome.barHeight = max(window.frame.height - window.contentLayoutRect.height, 22)
        chrome.hotZoneHeight = Self.hotZoneHeight

        let scroll = NSScrollView(frame: chrome.bounds)
        scroll.autoresizingMask = [.width, .height]
        scroll.automaticallyAdjustsContentInsets = false
        scroll.contentInsets = NSEdgeInsetsZero
        scroll.contentView.automaticallyAdjustsContentInsets = false
        scroll.contentView.contentInsets = NSEdgeInsetsZero
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.verticalScrollElasticity = .automatic

        textView = NoteTextView(frame: NSRect(origin: .zero, size: scroll.contentSize), fontSize: CGFloat(note.fontSize))
        textView.style = NoteStyle(fontSize: CGFloat(note.fontSize), family: note.font)
        textView.textContainerInset = NSSize(width: Self.margin, height: Self.margin - 3)
        scroll.documentView = textView
        chrome.install(scroll: scroll)
        window.contentView = chrome
        window.initialFirstResponder = textView

        super.init(window: window)
        window.delegate = self
        textView.delegate = self
        chrome.bar.controller = self
        chrome.titleField.delegate = self
        chrome.titleField.onDoubleClick = { [weak self] in self?.beginEditingTitle() }
        textView.noteID = note.id
        textView.autoChecklistWidgets = Settings.shared.autoChecklistWidgets
        // Saved with an old Done section, the note is the library's now, which has made it a widget (unless it can't be edited).
        if note.checklist.contains(where: { $0.kind == .done }), let json = store.library.note(id: note.id.uuidString), let kept = try? NoteStore.decoder.decode(Note.self, from: Data(json.utf8)) {
            self.note.takeContent(of: kept)
        }
        if let editor = try? store.library.open(id: note.id.uuidString, settings: NoteTextView.blankSettings) {
            textView.bind(to: editor)
        }
        textView.setContent(NoteDocument.attributedString(self.note))
        textView.onFoldChange = { [weak self] in self?.scheduleSave() }
        textView.onPlaceChange = { [weak self] in self?.reportPresence() }
        textView.onAnchorChange = { [weak self] in self?.scheduleSave() }
        textView.onTypingAttributesChange = { [weak self] in self?.chrome.bar.refreshFormatting() }
        let id = note.id
        textView.otherNotesTags = { [weak store] in store?.tagLists(excluding: id) ?? [] }
        textView.onChipChange = { [weak self] in
            guard let self else { return }
            self.note.modifiedAt = Date()
            self.updateTitle()
            self.scheduleSave()
        }

        configureTitlebar()
        applyColor()
        applyTitle()
        applyLevel()
        refreshBar()
        applySettings()
        chrome.onPointerInsideChange = { [weak self] inside in
            self?.pointerInsideChanged(inside)
        }
        window.onInteraction = { [weak self] in self?.peekInteraction() }
        window.onDragStart = { [weak self] in self?.userDragBegan() }
        window.shutsWhenDragged = { [weak self] in self?.isCollapsed == true && self?.isPeeking == true }
        window.onDragEnd = { [weak self] moved in self?.userDragEnded(moved: moved) }
        if note.collapsedToBar { applyCollapsed(animated: false) }
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(settingsDidChange(_:)), name: Settings.didChange, object: nil)
        for name in [Notification.Name.NSUndoManagerDidCloseUndoGroup, .NSUndoManagerDidUndoChange,
                     .NSUndoManagerDidRedoChange] {
            center.addObserver(self, selector: #selector(undoHistoryChanged(_:)), name: name, object: nil)
        }
        center.addObserver(self, selector: #selector(appActivationChanged(_:)),
                           name: NSApplication.didBecomeActiveNotification, object: nil)
        center.addObserver(self, selector: #selector(appActivationChanged(_:)),
                           name: NSApplication.didResignActiveNotification, object: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    // MARK: Chrome

    private var closeButton: NSButton? { window?.standardWindowButton(.closeButton) }

    /// The title bar, close button included, stays hidden until the pointer reaches the top
    /// edge of the note, and hides again once it leaves the bar.
    private func configureTitlebar() {
        guard let window else { return }
        window.standardWindowButton(.miniaturizeButton)?.isHidden = true
        window.standardWindowButton(.zoomButton)?.isHidden = true
        closeButton?.alphaValue = 0
        chrome.onHoverChange = { [weak self] visible in self?.setTitleBarVisible(visible) }
    }

    public var isTitleBarVisible: Bool { chrome.isBarVisible }

    func setTitleBarVisible(_ visible: Bool, animated: Bool = true) {
        // With auto-hide off the bar always shows.
        let visible = visible || !Settings.shared.autoHideTitleBars
        chrome.setBarVisible(visible, animated: animated)
        updateCoveredTop()
        guard let closeButton else { return }
        if animated {
            NSAnimationContext.runAnimationGroup { context in
                context.duration = visible ? 0.12 : 0.25
                closeButton.animator().alphaValue = visible ? 1 : 0
            }
        } else {
            closeButton.alphaValue = visible ? 1 : 0
        }
    }

    /// Shows a menu under a bar button, keeping the bar up while the menu is open.
    func popUp(_ menu: NSMenu, from button: NSView) {
        chrome.holdsBar = true
        let y = button.isFlipped ? button.bounds.maxY + 4 : -4
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: y), in: button)
        chrome.holdsBar = false
        if let window {
            let p = chrome.convert(window.convertPoint(fromScreen: NSEvent.mouseLocation), from: nil)
            if !chrome.barFrame.contains(p) { setTitleBarVisible(false) }
        }
        refreshBar()
    }

    func refreshBar() {
        chrome.bar.refresh(pinned: isPinned, collapsed: isCollapsed, color: note.color, archived: note.isArchived)
        chrome.setPinBadgeVisible(isPinned)
        chrome.setCollapseBadgeVisible(isCollapsed)
    }

    /// The note's title as its text stands: its own title, or its first line.
    var liveTitle: String {
        let custom = note.customTitle.trimmingCharacters(in: .whitespacesAndNewlines)
        guard custom.isEmpty else { return custom }
        return Self.title(of: textView)
    }

    /// The title a text gives itself: read from growing slices of its top rather than from all of it on every
    /// keystroke, stopping at a checklist widget to ask its list, which reads less than the widget does.
    private static func title(of view: NoteTextView) -> String {
        let storage = view.ownedStorage
        let ns = storage.string as NSString
        var start = 0, size = 200
        while start < ns.length {
            var end = min(ns.length, start + size)
            if end < ns.length { end = NSMaxRange(ns.lineRange(for: NSRange(location: end, length: 0))) }
            let slice = NSRange(location: start, length: end - start)
            var list: (Int, WidgetBlock)?
            storage.enumerateAttribute(.attachment, in: slice) { value, range, stop in
                guard let block = (value as? WidgetAttachment)?.block, block.kind == .checklist else { return }
                list = (range.location, block)
                stop.pointee = true
            }
            let top = storage.attributedSubstring(from: NSRange(location: start, length: (list?.0 ?? end) - start))
            if top.length > 0, let line = NoteDocument.content(of: top).displayLines.first { return line }
            if let (at, block) = list {
                // (An item that's done isn't in the list's view, so the first being one means reading the widget.)
                let view = view.checklistViews[ObjectIdentifier(block)].flatMap { $0.startsDone ? nil : $0.list }
                let title = view.map(title) ?? block.items?.title ?? ""
                if !title.isEmpty { return title }
                end = at + 1
            }
            start = end
            size *= 4
        }
        // A note of nothing but tags is titled by them.
        return ns.length > 0 ? NoteDocument.content(of: storage).title : ""
    }

    private func updateTitle() {
        let live = signpost("Title") { liveTitle }
        let title = live.isEmpty ? "New Note" : String(live.prefix(80))
        // Set only when it changes: setting it, even to the same, costs every keystroke.
        guard window?.title != title || chrome.stripLabel.stringValue != title else { return }
        window?.title = title
        chrome.stripLabel.stringValue = title
    }

    // MARK: Saving

    /// Copies the live editor and window state into the note.
    func syncNote() {
        note.takeContent(from: textView)
        note.fontSize = Double(textView.style.fontSize)
        note.font = textView.style.family
        note.frame = expandedFrame ?? note.frame
    }

    func scheduleSave() {
        isDirty = true
        NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(saveNow), object: nil)
        // With someone else in the note, changes go up about every 100 ms, so they see them as they're typed.
        perform(#selector(saveNow), with: nil, afterDelay: peers.isEmpty ? 0.4 : 0.1, inModes: [.common])
    }

    /// Writes the note to disk if anything changed. Safe to call at any time.
    @objc public func saveNow() {
        NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(saveNow), object: nil)
        guard isDirty else { return }
        signpost("Save") {
            syncNote()
            if store.save(note) { isDirty = false }
        }
        // Cursors are sent against the saved text, which now holds the typing; not once the window has closed
        // (a save still waiting then would put this Mac back in the note).
        if window?.isVisible == true { reportPresence() }
    }

    /// The note changed on another device (or someone else's): shows it as it now is, with the change put
    /// in where it happened, so the caret, selection and Undo stay (`NoteTextView.applyChange(from:)`).
    /// Call `saveNow()` first, so no edit here is lost.
    func receive(_ incoming: Note) {
        guard incoming != note else { return }
        var incoming = incoming
        incoming.frame = note.frame
        note = incoming
        isDirty = false
        if textView.style.fontSize != CGFloat(note.fontSize) || textView.style.family != note.font {
            textView.style = NoteStyle(fontSize: CGFloat(note.fontSize), family: note.font)
        }
        let content = NoteDocument.attributedString(note)
        textView.applyChange(from: content)
        if textView.isBound {
            // The library's editor caught up from the documents themselves, exactly; `incoming` was read when the
            // library sent it, and may be behind what's been typed since, so the text is what the view shows.
            note.takeContent(from: textView)
        } else {
            var shown = note
            shown.takeContent(from: textView)
            shown.collapsed = note.collapsed
            if shown != note {
                // Formatting changed outside the edit, or folds: everything is replaced, keeping the selection.
                let selection = textView.selectedRange(), length = content.length
                textView.setContent(content)
                textView.setSelectedRange(NSRange(location: min(selection.location, length),
                                                  length: min(NSMaxRange(selection), length) - min(selection.location, length)))
            }
        }
        applyColor()
        applyTitle()
        updateTitle()
        refreshBar()
        applySettings()
        showPeers(peers)
        reportPresence()
    }

    /// Share…: who the note is shared with, through Goby Server.
    @objc func shareNote(_ sender: Any?) {
        let id = note.id, title = currentNote().title
        MainActor.assumeIsolated { SharePanel.show(note: id, title: title) }
    }

    /// ⌘S: there's nothing to do but say so (and write any pending edits straight away).
    @objc public func saveNote(_ sender: Any?) {
        saveNow()
        chrome.showToast("Goby saves your notes automatically!")
    }

    /// The note as it stands, with any pending edits folded in.
    func currentNote() -> Note {
        syncNote()
        return note
    }

    // MARK: Export and Finder

    /// ⌘E: saves the note as a Markdown, PDF or HTML file.
    @objc public func exportNote(_ sender: Any?) {
        if chrome.titleField.isEditing { commitTitleEdit() }
        NoteExport.exportOne(currentNote(), from: window)
    }

    /// Shows the note's own file in the Finder, writing it first if it hasn't been yet.
    @objc public func showInFinder(_ sender: Any?) {
        syncNote()
        if store.save(note) { isDirty = false }
        let url = store.fileURL(for: note.id)
        guard FileManager.default.fileExists(atPath: url.path) else { return NSSound.beep() }
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    /// Final state for archiving, with any pending edits folded in.
    func finalNote() -> Note {
        NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(saveNow), object: nil)
        if chrome.titleField.isEditing { commitTitleEdit() }
        syncNote()
        isDirty = false
        return note
    }

    public func textDidChange(_ notification: Notification) {
        // A change from elsewhere was made, and saved, where it was made: stamping and saving it here too sent a change
        // back to that device for every one it sent.
        if !textView.isReceiving {
            note.modifiedAt = Date()
            scheduleSave()
        }
        updateTitle()
        // Formatting can change without the selection moving (a highlight recolored, say).
        chrome.bar.refreshFormatting()
        showPeers(peers)
    }

    public func textViewDidChangeSelection(_ notification: Notification) {
        chrome.bar.refreshFormatting()
        reportPresence()
    }

    public func windowWillClose(_ notification: Notification) {
        leaveNote()
    }

    // MARK: Window delegate

    /// Closing a note keeps it active, listed in All Notes.
    public func windowShouldClose(_ sender: NSWindow) -> Bool {
        notes?.close(self)
        return true
    }

    public func windowDidMove(_ notification: Notification) { scheduleSave() }

    public func windowDidResize(_ notification: Notification) {
        // The height a collapsed note opens to is whatever it was last given while open.
        if let window, !isAnimatingFrame, !isCollapsed || isPeeking { expandedHeight = window.frame.height }
        scheduleSave()
    }

    public func windowDidResignKey(_ notification: Notification) {
        // Clicking outside the note puts away the tags on offer. (Choosing one makes the note key again straight away.)
        DispatchQueue.main.async { [weak self] in
            guard let self, self.window?.isKeyWindow == false, self.textView.tagCompletion != nil,
                  !(NSApp.keyWindow?.className.contains("Popover") ?? false) else { return }
            self.textView.hideCompletionMenu()
        }
        saveNow()
        peekSuppressed = false
        updatePeekEnd()
    }

    public func windowDidBecomeKey(_ notification: Notification) {
        // Reached from the keyboard (⌘`), a collapsed note opens up, since the pointer may be
        // nowhere near it.
        if isCollapsed, !isPeeking, NSApp.currentEvent?.type == .keyDown {
            setPeeking(true)
            peekHeld = true
        }
        // A note that opens with the pointer at its top edge never gets a mouse-entered event.
        if let window {
            let p = chrome.convert(window.convertPoint(fromScreen: NSEvent.mouseLocation), from: nil)
            if chrome.hotZone.contains(p) { setTitleBarVisible(true) }
        }
    }

    // MARK: Text size and font

    @objc public func makeTextBigger(_ sender: Any?) {
        setFontSize(NoteStyle.nextSize(after: textView.style.fontSize))
    }

    @objc public func makeTextSmaller(_ sender: Any?) {
        setFontSize(NoteStyle.previousSize(before: textView.style.fontSize))
    }

    @objc public func makeTextStandardSize(_ sender: Any?) {
        setFontSize(CGFloat(Settings.shared.defaultFontSize))
    }

    private func setFontSize(_ size: CGFloat) {
        guard size != textView.style.fontSize else { NSSound.beep(); return }
        textView.style = NoteStyle(fontSize: size, family: textView.style.family)
        textView.scrollRangeToVisible(textView.selectedRange())
        scheduleSave()
    }

    /// Menu action; the item's represented object is a `NoteFont` raw value.
    @objc public func setNoteFont(_ sender: Any?) {
        guard let raw = (sender as? NSMenuItem)?.representedObject as? String, let font = NoteFont(rawValue: raw) else { return }
        setFont(font)
    }

    public func setFont(_ font: NoteFont) {
        guard font != textView.style.family else { return }
        textView.style = NoteStyle(fontSize: textView.style.fontSize, family: font)
        note.font = font
        chrome.bar.refreshFormatting()
        scheduleSave()
    }

    // MARK: Pinning

    public var isPinned: Bool { note.pinned }

    /// Pinned notes float above other apps' windows; see `WindowLevels`.
    func applyLevel() { WindowLevels.apply(to: window) }

    /// Pinned notes float above every other app's windows.
    @objc public func togglePinned(_ sender: Any?) {
        guard window != nil else { return }
        note.pinned.toggle()
        applyLevel()
        refreshBar()
        scheduleSave()
    }

    // MARK: Collapsing

    /// Whether a collapsed note is open, for the pointer or the keyboard.
    public internal(set) var isPeeking = false
    /// Set once the note is clicked or typed in while open, so it stays open until it loses
    /// focus rather than shutting as soon as the pointer leaves.
    var peekHeld = false
    /// Set when the note is collapsed with the pointer over it, so it doesn't open straight
    /// back up; cleared when the pointer leaves.
    var peekSuppressed = false
    var isAnimatingFrame = false
    var frameAnimation = 0
    /// Where the strip's top edge was before the note opened upwards (being too near the
    /// bottom of the screen to open downwards), so it shuts back down to the same place.
    /// Forgotten once the note is dragged somewhere else.
    var stripTop: CGFloat?
    /// Whether the note is being dragged by its title bar (or strip) right now.
    var isBeingDragged = false

    // MARK: Settings

    /// The font families (and whether code is numbered) the style was built with, so a
    /// settings change only restyles when they change.
    private var fontSignature: [String?] = []

    private static var currentFontSignature: [String?] {
        let settings = Settings.shared
        return [settings.sansFamily, settings.serifFamily, settings.monoFamily, settings.codeFamily,
                settings.codeLineNumbers ? "numbered" : nil]
    }

    @objc private func settingsDidChange(_ notification: Notification) { applySettings() }

    /// Brings the note in line with the app's settings.
    func applySettings() {
        let settings = Settings.shared
        if fontSignature != Self.currentFontSignature {
            let firstTime = fontSignature.isEmpty
            fontSignature = Self.currentFontSignature
            if !firstTime { textView.style = NoteStyle(fontSize: textView.style.fontSize, family: textView.style.family) }
        }
        textView.autoPairsEnabled = settings.autoPairs
        textView.stickyHeadingsEnabled = settings.stickyHeadings
        textView.readerLineLength = settings.readerLineLengthIfOn
        textView.readerContentsHidden = !settings.readerContents || settings.contentsHidden(for: note.id)
        textView.autoPairOpeners = settings.autoPairOpeners
        textView.autoChecklistWidgets = settings.autoChecklistWidgets
        // Numbered lists left as they come take their look from Settings.
        textView.refreshNumlists()
        textView.isContinuousSpellCheckingEnabled = settings.allowSpellcheck
        textView.isAutomaticSpellingCorrectionEnabled = settings.allowSpellcheck
            && NSSpellChecker.isAutomaticSpellingCorrectionEnabled
        chrome.barAlwaysShown = !settings.autoHideTitleBars
        chrome.updateTitleStrip(hasTitle: !note.customTitle.isEmpty || chrome.titleField.isEditing)
        setTitleBarVisible(chrome.isPointerInHotZone, animated: false)
    }

    @objc private func appActivationChanged(_ notification: Notification) {
        updatePeekEnd()
    }

    // MARK: Paper

    private func applyPaper() {
        window?.backgroundColor = NotePalette.of(note.color).paper
    }

    // MARK: Color

    /// Menu action; the item's represented object is a `NoteColor` raw value.
    @objc public func setNoteColor(_ sender: Any?) {
        guard let raw = (sender as? NSMenuItem)?.representedObject as? String, let color = NoteColor(rawValue: raw) else { return }
        setColor(color)
    }

    public func setColor(_ color: NoteColor) {
        guard color != note.color else { return }
        note.color = color
        applyColor()
        refreshBar()
        scheduleSave()
    }

    private func applyColor() {
        let palette = NotePalette.of(note.color)
        applyPaper()
        chrome.palette = palette
        textView.palette = palette
    }

    // MARK: Title

    @objc public func editTitle(_ sender: Any?) { beginEditingTitle() }

    // MARK: Undo

    /// The note's undo history: its text's (and its tables' cells'), which is the window's too.
    private var noteUndoManager: UndoManager? { textView.undoManager }
    public func windowWillReturnUndoManager(_ window: NSWindow) -> UndoManager? { noteUndoManager }
    var canUndo: Bool { noteUndoManager?.canUndo ?? false }
    var undoTitle: String { noteUndoManager?.undoMenuItemTitle ?? "Undo" }

    /// The undo button: undoes the latest change in this note, like ⌘Z.
    @objc public func undoInNote(_ sender: Any?) {
        guard let manager = noteUndoManager, manager.canUndo else { return NSSound.beep() }
        // A cell being edited ends its typing first, so its change is part of the history.
        if let editor = window?.firstResponder as? NSTextView { editor.breakUndoCoalescing() }
        manager.undo()
        chrome.bar.refreshFormatting()
    }

    @objc private func undoHistoryChanged(_ notification: Notification) {
        guard let manager = notification.object as? UndoManager, manager === noteUndoManager else { return }
        chrome.bar.refreshFormatting()
    }

    public func setTitle(_ title: String) {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed != note.customTitle else { return }
        note.customTitle = trimmed
        note.modifiedAt = Date()
        applyTitle()
        scheduleSave()
    }

    private var titleBeforeEditing = ""

    func beginEditingTitle() {
        guard let window, !chrome.titleField.isEditing, !isReadOnly else { return }
        titleBeforeEditing = note.customTitle
        chrome.titleField.isEditing = true
        chrome.updateTitleStrip(hasTitle: true)
        window.makeFirstResponder(chrome.titleField)
        chrome.titleField.currentEditor()?.selectAll(nil)
    }

    func commitTitleEdit() {
        guard chrome.titleField.isEditing else { return }
        chrome.titleField.isEditing = false
        setTitle(chrome.titleField.stringValue)
        applyTitle()
        if window?.firstResponder == chrome.titleField.currentEditor() || window?.firstResponder == chrome.titleField {
            window?.makeFirstResponder(textView)
        }
    }

    private func applyTitle() {
        chrome.titleField.stringValue = note.customTitle
        chrome.updateTitleStrip(hasTitle: !note.customTitle.isEmpty || chrome.titleField.isEditing)
        updateCoveredTop()
        updateTitle()
    }

    /// The part of the text's top edge that shows an arrow, not an I-beam: whatever the bar
    /// covers while it's up, and the hot zone while it's down, so a pointer coming in from
    /// above never flashes the I-beam on its way to bringing up the bar.
    private func updateCoveredTop() {
        let covered = isTitleBarVisible ? chrome.barHeight : chrome.hotZone.height
        textView.coveredTopHeight = max(0, covered - chrome.titleStripHeight)
        textView.stickyInset = isTitleBarVisible && !Settings.shared.autoHideTitleBars
            ? max(0, chrome.barHeight - chrome.titleStripHeight) : 0
    }

    public func controlTextDidEndEditing(_ obj: Notification) {
        commitTitleEdit()
        window?.makeFirstResponder(textView)
    }

    public func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if selector == #selector(NSResponder.cancelOperation(_:)) {
            chrome.titleField.stringValue = titleBeforeEditing
            window?.makeFirstResponder(self.textView)
            return true
        }
        return false
    }

}
