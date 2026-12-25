import AppKit
import GobyCore
import GobySync

public final class NoteWindowController: NSWindowController, NSWindowDelegate, NSTextViewDelegate, NSTextFieldDelegate {
    static let defaultSize = NSSize(width: 420, height: 375)
    static let minContentSize = NSSize(width: 150, height: 70)

    public private(set) var note: Note
    public let textView: NoteTextView
    private let store: NoteStore
    weak var notes: NotesController?

    private var isDirty = false
    /// Where this Mac's cursors are is about to be sent (`reportPresence`).
    var isPresenceScheduled = false
    /// Others' devices in this note, from Goby Server (`showPeers(_:)`).
    var peers: [SyncSession.Peer] = []
    /// A note shared with this person to view only: it can't be edited (spec, "Receiving a shared note").
    var isReadOnly = false { didSet { textView.isEditable = !isReadOnly } }
    let chrome: NoteChromeView
    /// The note's full height, which a collapsed note opens back up to.
    private var expandedHeight: CGFloat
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
        let hasDone = { (note: Note) in note.checklist.contains { $0.kind == .done } }
        if hasDone(note), let json = store.library.note(id: note.id.uuidString), let kept = try? NoteStore.decoder.decode(Note.self, from: Data(json.utf8)) {
            self.note.takeContent(of: kept)
        }
        textView.hasOldDoneSections = hasDone(self.note)
        var openSettings = NoteTextView.blankSettings
        openSettings.smartChecklists = textView.hasOldDoneSections
        if let editor = try? store.library.open(id: note.id.uuidString, settings: openSettings) {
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
    private func syncNote() {
        note.takeContent(from: textView)
        note.fontSize = Double(textView.style.fontSize)
        note.font = textView.style.family
        note.frame = expandedFrame ?? note.frame
    }

    private func scheduleSave() {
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

    /// A collapsed note shows only a slim strip with its title, until the pointer rests on
    /// it ("peeking"), when it opens up to its full size for as long as the pointer stays.
    public var isCollapsed: Bool { note.collapsedToBar }
    /// Whether a collapsed note is open, for the pointer or the keyboard.
    public private(set) var isPeeking = false
    /// Set once the note is clicked or typed in while open, so it stays open until it loses
    /// focus rather than shutting as soon as the pointer leaves.
    private var peekHeld = false
    /// Set when the note is collapsed with the pointer over it, so it doesn't open straight
    /// back up; cleared when the pointer leaves.
    private var peekSuppressed = false
    private var isAnimatingFrame = false
    private var frameAnimation = 0
    /// Whether the note is down to its strip (or on its way there).
    public var isShowingStrip: Bool { isCollapsed && !isPeeking }

    /// How long the pointer rests on a collapsed note before it opens, so passing over one
    /// on the way elsewhere doesn't, and how long it stays open once the pointer has left.
    static let peekOpenDelay: TimeInterval = 0.15
    static let peekCloseDelay: TimeInterval = 0.35

    /// The strip's height: the title bar's.
    var collapsedHeight: CGFloat { chrome.barHeight }

    /// Where the strip's top edge was before the note opened upwards (being too near the
    /// bottom of the screen to open downwards), so it shuts back down to the same place.
    /// Forgotten once the note is dragged somewhere else.
    private(set) var stripTop: CGFloat?

    /// The window's frame at full size, keeping its top edge where it is. A collapsed note
    /// that opened upwards is saved where its strip sits, so it comes back there.
    private var expandedFrame: NSRect? {
        guard let frame = window?.frame else { return nil }
        if isCollapsed, let stripTop {
            return NSRect(x: frame.minX, y: stripTop - expandedHeight, width: frame.width, height: expandedHeight)
        }
        guard isShowingStrip || isAnimatingFrame else { return frame }
        return NSRect(x: frame.minX, y: frame.maxY - expandedHeight, width: frame.width, height: expandedHeight)
    }

    /// Collapses the note to its strip, or brings it back to full size for good.
    @objc public func toggleCollapsed(_ sender: Any?) {
        setCollapsed(!isCollapsed, animated: window?.isVisible ?? false)
    }

    public func setCollapsed(_ collapsed: Bool, animated: Bool = true) {
        guard collapsed != isCollapsed else { return }
        if chrome.titleField.isEditing { commitTitleEdit() }
        note.collapsedToBar = collapsed
        peekHeld = false
        cancelPendingPeek()
        if collapsed {
            // Collapsed with the pointer on it, the note stays shut until the pointer leaves.
            peekSuppressed = chrome.isPointerInside
            isPeeking = false
            applyCollapsed(animated: animated)
        } else {
            peekSuppressed = false
            let wasPeeking = isPeeking
            isPeeking = false
            if !wasPeeking { applyExpanded(animated: animated) }
        }
        refreshBar()
        scheduleSave()
    }

    /// Opens a collapsed note up to full size (`peeking`), or shuts it back to its strip.
    func setPeeking(_ peeking: Bool, animated: Bool = true) {
        cancelPendingPeek()
        guard isCollapsed, peeking != isPeeking else { return }
        isPeeking = peeking
        peekHeld = false
        let animated = animated && window?.isVisible == true
        if peeking { applyExpanded(animated: animated) } else { applyCollapsed(animated: animated) }
    }

    private func cancelPendingPeek() {
        NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(openIfPointerRests), object: nil)
        NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(shutIfLeft), object: nil)
    }

    private func pointerInsideChanged(_ inside: Bool) {
        guard isCollapsed else { return }
        cancelPendingPeek()
        if inside {
            guard !peekSuppressed, !isPeeking else { return }
            perform(#selector(openIfPointerRests), with: nil, afterDelay: Self.peekOpenDelay, inModes: [.common])
        } else {
            peekSuppressed = false
            if isPeeking { perform(#selector(shutIfLeft), with: nil, afterDelay: Self.peekCloseDelay, inModes: [.common]) }
        }
    }

    /// Whether the note is being dragged by its title bar (or strip) right now.
    private(set) var isBeingDragged = false

    /// A collapsed note doesn't open while it's dragged about (a pause on the way would
    /// otherwise open it, and the rest of the drag would move the open note).
    func userDragBegan() {
        isBeingDragged = true
        cancelPendingPeek()
        // Open, it shuts to its strip where its title bar is now, under the pointer.
        if isCollapsed, isPeeking {
            stripTop = nil
            setPeeking(false, animated: false)
        }
    }

    /// Put down somewhere new, a note's title bar is where it now sits: a strip stays there,
    /// shut, until the pointer leaves it and comes back.
    func userDragEnded(moved: Bool) {
        isBeingDragged = false
        guard moved else { return }
        stripTop = nil
        if isShowingStrip { peekSuppressed = chrome.isPointerInside }
    }

    @objc private func openIfPointerRests() {
        guard chrome.isPointerInside, !peekSuppressed, !isBeingDragged else { return }
        setPeeking(true)
    }

    @objc private func shutIfLeft() { updatePeekEnd() }

    /// Shuts an open collapsed note once nothing is keeping it open: the pointer has left,
    /// no bar menu or title edit is under way, and it isn't the note being worked in.
    private func updatePeekEnd() {
        guard isPeeking, !chrome.isPointerInside, !chrome.holdsBar, !chrome.titleField.isEditing else { return }
        if peekHeld, NSApp.isActive, window?.isKeyWindow == true { return }
        setPeeking(false)
    }

    /// Brings the note forward for a link to it, opening it up if it's collapsed, and shows
    /// the heading the link names, if any. False when there's no such heading.
    @discardableResult
    func reveal(heading fragment: String?) -> Bool {
        if isCollapsed, !isPeeking {
            setPeeking(true, animated: false)
            peekHeld = true
        }
        if !NSApp.isActive { NSApp.activate() }
        window?.makeKeyAndOrderFront(nil)
        window?.makeFirstResponder(textView)
        guard let fragment else { return true }
        return textView.revealHeading(fragment)
    }

    /// A click or key press in an open collapsed note keeps it open while it has focus.
    private func peekInteraction() {
        if isPeeking { peekHeld = true }
    }

    /// Shrinks the window to its strip, hiding the text.
    private func applyCollapsed(animated: Bool) {
        guard let window else { return }
        let height = collapsedHeight
        let full = window.frame
        if !isAnimatingFrame { expandedHeight = full.height }
        window.contentMinSize = NSSize(width: Self.minContentSize.width, height: height)
        // A note that opened upwards shuts back down to where its strip was: first its top
        // edge comes down to there, then its bottom edge comes up to the strip. Otherwise only
        // the bottom edge moves.
        let top = min(stripTop ?? full.maxY, full.maxY)
        stripTop = nil
        var steps: [NSRect] = []
        if top < full.maxY {
            let stepHeight = max(top - full.minY, height)
            steps.append(NSRect(x: full.minX, y: top - stepHeight, width: full.width, height: stepHeight))
        }
        steps.append(NSRect(x: full.minX, y: top - height, width: full.width, height: height))
        // Typing has nowhere to go while the text is hidden.
        if window.firstResponder === textView { window.makeFirstResponder(nil) }
        animateFrames(steps, animated: animated) { [weak self] in
            guard let self, self.isShowingStrip else { return }
            self.window?.contentMaxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: height)
            self.chrome.isShowingStrip = true
        }
    }

    /// Brings the window back to its full height: its bottom edge goes down, as far as the
    /// bottom of the screen; then, if that isn't room enough, its top edge goes up the rest of
    /// the way (no higher than the top of the screen), and the strip's place is remembered so
    /// it shuts back down to it.
    private func applyExpanded(animated: Bool) {
        guard let window else { return }
        let start = window.frame
        let top = start.maxY
        window.contentMaxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        chrome.isShowingStrip = false
        var steps = [NSRect(x: start.minX, y: top - expandedHeight, width: start.width, height: expandedHeight)]
        if let visible = (window.screen ?? NSScreen.main)?.visibleFrame, top - expandedHeight < visible.minY {
            let bottom = min(max(visible.minY, top - expandedHeight), start.minY)
            let raised = min(visible.minY, max(visible.maxY - expandedHeight, top - expandedHeight))
            if raised > top - expandedHeight {
                if stripTop == nil { stripTop = top }
                steps = [NSRect(x: start.minX, y: bottom, width: start.width, height: top - bottom),
                         NSRect(x: start.minX, y: raised, width: start.width, height: expandedHeight)]
            }
        }
        if window.firstResponder === window { window.makeFirstResponder(textView) }
        animateFrames(steps, animated: animated) { [weak self] in
            guard let self, !self.isShowingStrip else { return }
            self.window?.contentMinSize = Self.minContentSize
        }
    }

    /// Moves the window through `steps` in turn, each edge on its own, taking time in
    /// proportion to how far each step goes.
    private func animateFrames(_ steps: [NSRect], animated: Bool, completion: @escaping () -> Void) {
        guard let window, let target = steps.last else { return }
        isAnimatingFrame = true
        frameAnimation += 1
        let id = frameAnimation
        let done = { [weak self] in
            // A newer animation (opening again before shutting finished) takes over.
            guard let self, id == self.frameAnimation else { return }
            self.isAnimatingFrame = false
            completion()
            // The window moved under the pointer, which doesn't always send entered or exited.
            self.chrome.refreshPointerInside()
            self.scheduleSave()
        }
        guard animated else {
            window.setFrame(target, display: true)
            done()
            return
        }
        var previous = window.frame
        let moves = steps.compactMap { step -> (NSRect, CGFloat)? in
            defer { previous = step }
            let distance = abs(step.minY - previous.minY) + abs(step.maxY - previous.maxY)
            return distance > 0.5 ? (step, distance) : nil
        }
        let total = max(moves.reduce(0) { $0 + $1.1 }, 1)
        let duration: TimeInterval = moves.count > 1 ? 0.24 : 0.16
        func run(_ index: Int) {
            guard id == frameAnimation else { return }
            guard index < moves.count else { return done() }
            let (step, distance) = moves[index]
            NSAnimationContext.runAnimationGroup({ context in
                context.duration = duration * Double(distance / total)
                context.timingFunction = CAMediaTimingFunction(name: moves.count == 1 ? .easeInEaseOut
                                                               : index == 0 ? .easeIn : .easeOut)
                window.animator().setFrame(step, display: true)
            }, completionHandler: { MainActor.assumeIsolated { run(index + 1) } })
        }
        run(0)
    }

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

    private func commitTitleEdit() {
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

/// The note's content view: the scrolling text, an optional title strip above it, and the
/// title bar laid over the top edge.
final class NoteChromeView: NSView {
    /// Height of the strip along the top edge that brings up the title bar.
    var hotZoneHeight: CGFloat = 14
    var barHeight: CGFloat = 28 { didSet { bar.frame = barFrame; needsLayout = true } }
    var onHoverChange: ((Bool) -> Void)?
    /// While true (a bar menu is open), leaving the bar doesn't hide it.
    var holdsBar = false
    private(set) var isBarVisible = false
    /// With title bars set not to auto-hide, room is kept for the bar above the text.
    var barAlwaysShown = false
    /// A collapsed note at rest: only the strip along the top shows, with the note's title
    /// in it, and the text is hidden.
    var isShowingStrip = false {
        didSet {
            guard isShowingStrip != oldValue else { return }
            scroll?.isHidden = isShowingStrip
            refreshTitleVisibility()
            refreshBadges(animated: true)
        }
    }
    var onPointerInsideChange: ((Bool) -> Void)?
    private(set) var isPointerInside = false
    let bar = NoteTitleBar()
    let titleField = NoteTitleField()
    /// The note's title as worked out from its text, shown in a collapsed note's strip when
    /// it has no title of its own.
    let stripLabel = NSTextField(labelWithString: "")
    /// While the bar is hidden, a faint copy of a button stays where it is when it's on: the
    /// pin on a pinned note, the chevron on a collapsed one, and the formatting that applies at
    /// the caret. One badge per button, all made and drawn the same way.
    private var badges: [ObjectIdentifier: BadgeView] = [:]
    private var hasTitle = false
    private var scroll: NSScrollView?
    private var areas: [NSTrackingArea] = []
    /// Height reserved above the text for the note's title, 0 when it has none.
    private(set) var titleStripHeight: CGFloat = 0
    private var pinned = false
    private var collapsed = false

    var palette = NotePalette.of(.yellow) {
        didSet {
            bar.palette = palette
            islands.forEach { $0.color = palette.titleBar }
        }
    }
    /// On an open note without a title, its text runs right up under the bar, so the badges sit
    /// on little islands of the bar's color: one for each run of them side by side.
    private var islands: [BadgeIsland] = []

    /// The strip that brings up the bar: the top edge, or the whole title strip when the note
    /// has a title, since there's no editable text there to keep clickable.
    var hotZone: NSRect {
        let height = max(hotZoneHeight, titleStripHeight)
        return NSRect(x: 0, y: bounds.maxY - height, width: bounds.width, height: height)
    }
    var barFrame: NSRect { NSRect(x: 0, y: bounds.maxY - barHeight, width: bounds.width, height: barHeight) }

    func install(scroll: NSScrollView) {
        self.scroll = scroll
        addSubview(scroll)

        bar.frame = barFrame
        bar.autoresizingMask = [.width, .minYMargin]
        bar.alphaValue = 0
        bar.isHidden = true
        addSubview(bar)

        titleField.autoresizingMask = [.minYMargin]
        addSubview(titleField)

        stripLabel.font = titleField.font
        stripLabel.textColor = .secondaryLabelColor
        stripLabel.lineBreakMode = .byTruncatingTail
        stripLabel.isHidden = true
        addSubview(stripLabel)

        for button in badgeButtons {
            let badge = BadgeView()
            badge.isHidden = true
            badges[ObjectIdentifier(button)] = badge
            addSubview(badge)
        }
        needsLayout = true
    }

    /// The bar buttons that leave a badge behind while they're on.
    private var badgeButtons: [BarButton] {
        [bar.pinButton, bar.collapseButton, bar.archiveButton] + NoteTitleBar.Item.formatting.map(bar.button)
    }

    private func badge(for button: BarButton) -> BadgeView? { badges[ObjectIdentifier(button)] }

    /// Whether `button`'s badge belongs in the note while the bar is hidden.
    private func wantsBadge(_ button: BarButton) -> Bool {
        if button === bar.pinButton { return pinned }
        if button === bar.collapseButton { return collapsed }
        return button.isActive && !button.isHidden
    }

    /// Whether the badges need islands under them: the note is open and has no title, so its
    /// text is where they sit.
    private var badgesNeedIslands: Bool { !hasTitle && !isShowingStrip }

    /// The islands for the badges showing: each run of neighbouring buttons gets one, as tall
    /// as the buttons, so there's a little room between it and the note's top edge.
    private func islandFrames(for buttons: [BarButton]) -> [NSRect] {
        let spots = buttons.map { convert($0.frame, from: bar) }.sorted { $0.minX < $1.minX }
        var runs: [NSRect] = []
        for spot in spots {
            if let last = runs.last, spot.minX - last.maxX <= NoteTitleBar.spacing + 5 {
                runs[runs.count - 1] = last.union(spot)
            } else {
                runs.append(spot)
            }
        }
        return runs
    }

    override func layout() {
        super.layout()
        bar.frame = barFrame
        bar.layoutSubtreeIfNeeded()
        if let scroll {
            let frame = NSRect(x: 0, y: 0, width: bounds.width, height: bounds.height - titleStripHeight)
            if scroll.frame != frame { scroll.frame = frame }
        }
        layoutTitle()
        layoutToast()
        // Narrowing the note can move a formatting button into the ⋯ menu.
        refreshBadges()
    }

    /// Each badge sits exactly over its button, with the button's image in the same place.
    private func placeBadge(_ badge: BadgeView, for button: BarButton) {
        badge.frame = convert(button.frame, from: bar)
    }

    /// The title starts beside the close button. With the bar up it keeps to the bar's free
    /// space; at rest it may run on to the pin.
    private func layoutTitle() {
        let drag = convert(bar.dragRegion, from: bar)
        let pin = convert(bar.pinButton.frame, from: bar)
        let end = isBarVisible || titleField.isEditing ? drag.maxX - 4 : pin.minX - 4
        let fieldHeight = ceil(titleField.intrinsicContentSize.height)
        titleField.frame = NSRect(x: drag.minX, y: (bounds.maxY - barHeight / 2 - fieldHeight / 2).rounded(),
                                  width: max(0, end - drag.minX), height: fieldHeight)
        stripLabel.frame = titleField.frame
    }

    /// The title shows when the note has one; a collapsed note at rest shows the title from
    /// its text otherwise.
    private func refreshTitleVisibility() {
        titleField.isHidden = !hasTitle
        stripLabel.isHidden = hasTitle || !isShowingStrip
    }

    /// Re-reads whether the pointer is over the note, for when the window changed size under
    /// it without sending entered or exited events.
    func refreshPointerInside() {
        guard let window else { return }
        let inside = bounds.contains(convert(window.mouseLocationOutsideOfEventStream, from: nil))
        guard inside != isPointerInside else { return }
        isPointerInside = inside
        onPointerInsideChange?(inside)
    }

    /// Reserves room above the text for the title, or gives it back.
    func updateTitleStrip(hasTitle: Bool) {
        self.hasTitle = hasTitle
        refreshTitleVisibility()
        refreshBadges()
        let strip: CGFloat = hasTitle || barAlwaysShown ? barHeight - 8 : 0
        guard strip != titleStripHeight else { return }
        titleStripHeight = strip
        needsLayout = true
        layoutSubtreeIfNeeded()
        updateTrackingAreas()
        window?.invalidateCursorRects(for: self)
    }

    func setPinBadgeVisible(_ visible: Bool) {
        pinned = visible
        refreshBadges()
    }

    func setCollapseBadgeVisible(_ visible: Bool) {
        collapsed = visible
        refreshBadges()
    }

    /// The badges show while the bar, which has the real buttons, is hidden.
    /// They crossfade with the bar's buttons, faint copy in as the button goes out and back,
    /// rather than one vanishing before the other appears, which flashed.
    func refreshBadges(animated: Bool = false) {
        // Badges and islands sit over their buttons, which a picker's new text (Body → Checklist) resizes.
        bar.layoutSubtreeIfNeeded()
        refreshIslands(animated: animated)
        for button in badgeButtons {
            guard let badge = badge(for: button) else { continue }
            let show = wantsBadge(button)
            if show {
                // The button's own symbol, as the button draws it (a filled pin, a right chevron).
                if badge.image !== button.image { badge.image = button.image }
                // The pickers' badges are their text.
                badge.text = button.imagePosition == .noImage ? button.title : nil
                badge.fill = button.isActive ? button.activeFill : nil
                placeBadge(badge, for: button)
            }
            let alpha: CGFloat = isBarVisible ? 0 : 1
            if show && badge.isHidden {
                // Coming in from nothing: start from clear.
                badge.alphaValue = animated ? 0 : alpha
                badge.isHidden = false
            } else if !show {
                badge.isHidden = true
                continue
            }
            if animated { badge.animator().alphaValue = alpha } else { badge.alphaValue = alpha }
        }
    }

    static let badgeAlpha: CGFloat = 0.45

    private func refreshIslands(animated: Bool) {
        let frames = badgesNeedIslands ? islandFrames(for: badgeButtons.filter(wantsBadge)) : []
        while islands.count < frames.count {
            let island = BadgeIsland()
            island.color = palette.titleBar
            island.isHidden = true
            // Under every badge.
            if let lowest = subviews.first(where: { view in badges.values.contains { $0 === view } }) {
                addSubview(island, positioned: .below, relativeTo: lowest)
            } else {
                addSubview(island)
            }
            islands.append(island)
        }
        let alpha: CGFloat = isBarVisible ? 0 : 1
        for (i, island) in islands.enumerated() {
            guard i < frames.count else { island.isHidden = true; continue }
            island.frame = frames[i]
            if island.isHidden {
                island.alphaValue = animated ? 0 : alpha
                island.isHidden = false
            }
            if animated { island.animator().alphaValue = alpha } else { island.alphaValue = alpha }
        }
    }

    /// How many badge islands are showing, for checks.
    var visibleIslandFrames: [NSRect] { islands.filter { !$0.isHidden && $0.alphaValue > 0 }.map(\.frame) }

    /// Whether `button`'s faint badge is showing (or fading in).
    func isBadgeShowing(for button: BarButton) -> Bool {
        wantsBadge(button) && !isBarVisible && badge(for: button)?.isHidden == false
    }

    /// Whether the faint chevron is showing (or fading in).
    var isCollapseBadgeShowing: Bool { isBadgeShowing(for: bar.collapseButton) }

    func setBarVisible(_ visible: Bool, animated: Bool) {
        guard visible != isBarVisible else { return }
        isBarVisible = visible
        layoutTitle()
        if visible {
            bar.isHidden = false
            bar.refreshFormatting()
        }
        let finish = { [weak self] in
            guard let self, !self.isBarVisible else { return }
            self.bar.isHidden = true
        }
        guard animated else {
            bar.alphaValue = visible ? 1 : 0
            refreshBadges()
            finish()
            return
        }
        NSAnimationContext.runAnimationGroup({ context in
            context.duration = visible ? 0.12 : 0.25
            bar.animator().alphaValue = visible ? 1 : 0
            refreshBadges(animated: true)
        }, completionHandler: finish)
    }

    // MARK: Toast

    private(set) var toast: ToastView?

    /// Shows `message` in a small rounded label near the bottom of the note for a moment.
    func showToast(_ message: String) {
        toast?.removeFromSuperview()
        let toast = ToastView(message: message)
        self.toast = toast
        addSubview(toast)
        layoutToast()
        toast.alphaValue = 0
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0.15
            toast.animator().alphaValue = 1
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.8) { [weak self, weak toast] in
            guard let toast else { return }
            NSAnimationContext.runAnimationGroup({ context in
                context.duration = 0.4
                toast.animator().alphaValue = 0
            }, completionHandler: {
                toast.removeFromSuperview()
                if self?.toast === toast { self?.toast = nil }
            })
        }
    }

    private func layoutToast() {
        guard let toast else { return }
        let size = toast.fittingSize(maxWidth: bounds.width - 24)
        toast.frame = NSRect(x: ((bounds.width - size.width) / 2).rounded(), y: 16,
                             width: size.width, height: size.height)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        areas.forEach(removeTrackingArea)
        areas = [("hot", hotZone), ("bar", barFrame), ("all", bounds)].map { name, rect in
            let area = NSTrackingArea(rect: rect, options: [.mouseEnteredAndExited, .activeAlways],
                                      owner: self, userInfo: ["zone": name])
            addTrackingArea(area)
            return area
        }
    }

    /// An arrow over the hot zone, so the pointer doesn't pick up the text's I-beam there
    /// before the bar has come up. (Left alone while the title is being edited.)
    override func resetCursorRects() {
        guard !titleField.isEditing else { return }
        addCursorRect(hotZone, cursor: .arrow)
    }

    /// Whether the pointer is over the hot zone right now, for when no entered event was sent.
    var isPointerInHotZone: Bool {
        guard let window else { return false }
        return hotZone.contains(convert(window.mouseLocationOutsideOfEventStream, from: nil))
    }

    override func mouseEntered(with event: NSEvent) {
        if event.trackingArea?.userInfo?["zone"] as? String == "all" {
            isPointerInside = true
            onPointerInsideChange?(true)
            return
        }
        if event.trackingArea?.userInfo?["zone"] as? String == "hot" {
            NSCursor.arrow.set()
            onHoverChange?(true)
        }
    }

    /// Where the pointer is now, in this view's coordinates.
    private var pointerLocation: NSPoint? {
        window.map { convert($0.mouseLocationOutsideOfEventStream, from: nil) }
    }

    override func mouseExited(with event: NSEvent) {
        // When the window grows or shrinks under the pointer (a collapsed note opening), the
        // tracking areas lag behind its new size for a moment and send an exit for a pointer
        // that never left. Going by where the pointer really is keeps the bar from flashing.
        if let p = pointerLocation, Self.mouseExitIsStale(zone: event.trackingArea?.userInfo?["zone"] as? String,
                                                          pointer: p, bounds: bounds, barFrame: barFrame) {
            return
        }
        if event.trackingArea?.userInfo?["zone"] as? String == "all" {
            isPointerInside = false
            onPointerInsideChange?(false)
            return
        }
        if event.trackingArea?.userInfo?["zone"] as? String == "bar", !holdsBar { onHoverChange?(false) }
    }

    /// An exit from a zone the pointer is in fact still inside.
    static func mouseExitIsStale(zone: String?, pointer: NSPoint, bounds: NSRect, barFrame: NSRect) -> Bool {
        switch zone {
        case "all": return bounds.contains(pointer)
        case "bar": return barFrame.contains(pointer)
        default: return false
        }
    }
}

/// A short message in a dark rounded label, shown over the note for a moment.
final class ToastView: NSView {
    let label: NSTextField
    private static let pad = NSSize(width: 12, height: 6)

    init(message: String) {
        label = NSTextField(wrappingLabelWithString: message)
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 9
        layer?.backgroundColor = NSColor.black.withAlphaComponent(0.72).cgColor
        label.font = .systemFont(ofSize: 12, weight: .medium)
        label.textColor = .white
        label.alignment = .center
        label.isSelectable = false
        addSubview(label)
        setAccessibilityRole(.staticText)
        setAccessibilityLabel(message)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func fittingSize(maxWidth: CGFloat) -> NSSize {
        let room = max(40, maxWidth - 2 * Self.pad.width)
        label.preferredMaxLayoutWidth = room
        let fit = label.cell?.cellSize(forBounds: NSRect(x: 0, y: 0, width: room, height: .greatestFiniteMagnitude)) ?? .zero
        let size = NSSize(width: ceil(min(fit.width, room)), height: ceil(fit.height))
        label.frame = NSRect(x: Self.pad.width, y: Self.pad.height, width: size.width, height: size.height)
        return NSSize(width: size.width + 2 * Self.pad.width, height: size.height + 2 * Self.pad.height)
    }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

/// The hover bar: the close button's strip on the left, free space to drag the note by,
/// formatting and note buttons, a ⋯ menu for whatever doesn't fit, and the pin at the far right.
final class NoteTitleBar: NSView {
    enum Item: CaseIterable {
        case undo, bold, italic, strikethrough, code, highlight, textStyle, font, color

        /// The ones that are on while they apply at the caret, and leave a badge while the bar is hidden.
        static let formatting: [Item] = [.bold, .italic, .strikethrough, .code, .highlight, .textStyle]
        /// Left to right, as shown.
        static let visualOrder: [Item] = [.undo, .bold, .italic, .strikethrough, .code, .highlight, .textStyle, .font, .color]
        /// Most important first: the last ones move into the ⋯ menu first as the note narrows.
        static let priority: [Item] = [.color, .undo, .bold, .italic, .strikethrough, .code, .highlight, .textStyle, .font]

        var title: String {
            switch self {
            case .undo: return "Undo"
            case .bold: return "Bold"
            case .italic: return "Italic"
            case .strikethrough: return "Strikethrough"
            case .code: return "Code"
            case .highlight: return "Highlight"
            case .textStyle: return "Text Style"
            case .font: return "Font"
            case .color: return "Color"
            }
        }

        /// The text style and font pickers have none: they show what's chosen, as text.
        var symbol: String? {
            switch self {
            case .undo: return "arrow.uturn.backward"
            case .bold: return "bold"
            case .italic: return "italic"
            case .strikethrough: return "strikethrough"
            case .code: return "chevron.left.forwardslash.chevron.right"
            case .highlight: return "highlighter"
            case .textStyle, .font: return nil
            case .color: return "circle"
            }
        }

        var action: Selector? {
            switch self {
            case .bold: return #selector(NoteTextView.toggleBold(_:))
            case .italic: return #selector(NoteTextView.toggleItalic(_:))
            case .strikethrough: return #selector(NoteTextView.toggleStrikethrough(_:))
            case .code: return #selector(NoteTextView.toggleCode(_:))
            case .highlight: return #selector(NoteTextView.toggleHighlight(_:))
            default: return nil
            }
        }
    }

    /// Where the collapse button sits, just right of the close button.
    static let collapseButtonX: CGFloat = 24
    /// Empty bar that is always left free for dragging the note.
    static let minimumDragWidth: CGFloat = 48
    static let buttonSize = NSSize(width: 22, height: 20)
    static let spacing: CGFloat = 2

    weak var controller: NoteWindowController?
    var palette = NotePalette.of(.yellow) { didSet { needsDisplay = true } }
    private var buttons: [Item: BarButton] = [:]
    let moreButton = BarButton(symbol: "ellipsis", label: "More")
    let pinButton = BarButton(symbol: "pin", label: "Pin")
    /// Archives the note: just left of the ⋯ menu, and never moved into it.
    let archiveButton = BarButton(symbol: "archivebox", label: "Archive")
    /// Collapses the note, or opens it for good: right of the close button, before the title,
    /// and never moved into the ⋯ menu.
    let collapseButton = BarButton(symbol: "chevron.down", label: "Collapse Note")
    private(set) var hiddenItems: [Item] = []
    /// The free part of the bar, in the bar's coordinates.
    private(set) var dragRegion = NSRect.zero

    override init(frame: NSRect) {
        super.init(frame: frame)
        for item in Item.allCases {
            let button = BarButton(symbol: item.symbol ?? "", label: item.title)
            button.target = self
            button.action = #selector(itemClicked(_:))
            if item == .textStyle || item == .font { button.setText(item.title) }
            buttons[item] = button
            addSubview(button)
        }
        // Right-clicking (or Control-clicking) the highlighter picks its color.
        let highlighter = buttons[.highlight]!
        highlighter.toolTip = "Highlight (right-click for colors)"
        highlighter.onRightClick = { [weak self, weak highlighter] in
            guard let self, let highlighter, let controller = self.controller else { return }
            controller.popUp(controller.highlightColorMenu(), from: highlighter)
            self.refreshFormatting()
        }
        moreButton.target = self
        moreButton.action = #selector(moreClicked(_:))
        pinButton.target = self
        pinButton.action = #selector(pinClicked(_:))
        collapseButton.target = self
        collapseButton.action = #selector(collapseClicked(_:))
        archiveButton.target = self
        archiveButton.action = #selector(archiveClicked(_:))
        archiveButton.toolTip = "Archive, out of sight in All Notes (⌃⌘A)"
        addSubview(archiveButton)
        addSubview(moreButton)
        addSubview(pinButton)
        addSubview(collapseButton)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override var mouseDownCanMoveWindow: Bool { true }

    func button(_ item: Item) -> BarButton { buttons[item]! }
    var visibleItems: [Item] { Item.visualOrder.filter { !hiddenItems.contains($0) } }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        layoutButtons()
    }

    override func layout() {
        super.layout()
        layoutButtons()
    }

    /// Fits as many buttons as the width allows, by priority, keeping the drag space free.
    private func layoutButtons() {
        let size = Self.buttonSize
        let y = ((bounds.height - size.height) / 2).rounded()
        let step = size.width + Self.spacing
        pinButton.frame = NSRect(x: bounds.maxX - 6 - size.width, y: y, width: size.width, height: size.height)
        moreButton.frame = pinButton.frame.offsetBy(dx: -step, dy: 0)
        collapseButton.frame = NSRect(x: Self.collapseButtonX, y: y, width: size.width, height: size.height)
        let dragStart = collapseButton.frame.maxX + Self.spacing
        var room = moreButton.frame.minX - Self.spacing - 4 - dragStart - Self.minimumDragWidth
        // By priority while they fit; the archive button goes after the color button, and before the rest
        // (it's in the ⋯ menu too).
        var shown: Set<Item> = []
        archiveButton.isHidden = true
        for item in Item.priority {
            let width = buttons[item]!.preferredWidth + Self.spacing
            guard width <= room else { break }
            shown.insert(item)
            room -= width
            if item == .color, step <= room {
                archiveButton.isHidden = false
                room -= step
            }
        }
        hiddenItems = Item.visualOrder.filter { !shown.contains($0) }
        archiveButton.frame = moreButton.frame.offsetBy(dx: -step, dy: 0)
        var x = (archiveButton.isHidden ? moreButton.frame.minX : archiveButton.frame.minX) - Self.spacing - 4
        for item in Item.visualOrder.reversed() {
            let button = buttons[item]!
            button.isHidden = !shown.contains(item)
            guard shown.contains(item) else { continue }
            x -= button.preferredWidth
            button.frame = NSRect(x: x, y: y, width: button.preferredWidth, height: size.height)
            x -= Self.spacing
        }
        let lastFixed = archiveButton.isHidden ? moreButton : archiveButton
        let freeEnd = (visibleItems.first.map { buttons[$0]!.frame.minX } ?? lastFixed.frame.minX) - Self.spacing
        dragRegion = NSRect(x: dragStart, y: 0, width: max(0, freeEnd - dragStart), height: bounds.height)
    }

    func refresh(pinned: Bool, collapsed: Bool, color: NoteColor, archived: Bool) {
        // Lit while the note is in the archive (opened from it), like formatting that's on.
        archiveButton.isActive = archived
        archiveButton.toolTip = archived ? "Unarchive, back to Active Notes (⌃⌘A)" : "Archive, out of sight in All Notes (⌃⌘A)"
        pinButton.setSymbol(pinned ? "pin.fill" : "pin")
        pinButton.isActive = pinned
        pinButton.toolTip = pinned ? "Unpin, to stop floating over other apps (⌥⌘P)" : "Pin, to float over other apps (⌥⌘P)"
        // Down while the note stays open; right while it's collapsed (opening only while the
        // pointer is on it or it's being worked in).
        collapseButton.toolTip = collapsed ? "Expand, to keep the note open (⌃⌘C)" : "Collapse, down to the title bar (⌃⌘C)"
        collapseButton.setSymbol(collapsed ? "chevron.right" : "chevron.down")
        collapseButton.setAccessibilityLabel(collapsed ? "Expand Note" : "Collapse Note")
        button(.color).image = NotePalette.swatch(color, diameter: 13)
        shownFormatting = nil
        refreshFormatting()
    }

    /// What the buttons show about the text and the selection.
    private struct Formatting: Equatable {
        var undo: String?
        var active: [Bool]
        var highlight: HighlightColor?
        var style: NoteTextView.TextStyle
        var font: NoteFont
        var canStyle: Bool
    }
    private var shownFormatting: Formatting?

    /// Bold, italic, code and highlight light up when they apply to the selection; undo is available
    /// when there's something to undo.
    func refreshFormatting() {
        // Kept up to date while the bar is hidden too, for the badges of what's on.
        guard let controller else { return }
        let textView = controller.textView.focused
        let items: [Item] = [.bold, .italic, .strikethrough, .highlight, .code]
        let now = Formatting(undo: controller.canUndo ? controller.undoTitle : nil,
                             active: [.stBold, .stItalic, .stStrikethrough, .stHighlight].map(textView.isActive) + [textView.isSelectionCode],
                             highlight: textView.activeHighlightColor, style: textView.currentTextStyle, font: textView.style.family,
                             canStyle: textView.canStyleSelection)
        // Several things ask for this on every keystroke, and laying the bar and its badges out again is slow.
        guard now != shownFormatting else { return }
        shownFormatting = now
        let undo = button(.undo)
        undo.isEnabled = now.undo != nil
        undo.toolTip = now.undo ?? "Undo"
        for (item, active) in zip(items, now.active) {
            button(item).isActive = active
            button(item).isEnabled = now.canStyle
        }
        // The highlighter, while on, sits on the color it's highlighting in.
        button(.highlight).activeFill = now.highlight?.fill
        // The pickers show what's chosen; the text style's is on unless it's body text, the font's never is.
        button(.textStyle).isActive = now.style != .body
        button(.textStyle).setText(now.style.shortName)
        button(.font).setText(now.font.shortName)
        (superview as? NoteChromeView)?.refreshBadges()
    }

    @objc private func itemClicked(_ sender: BarButton) {
        guard let controller, let item = buttons.first(where: { $0.value === sender })?.key else { return }
        switch item {
        case .undo:
            controller.undoInNote(sender)
        case .bold, .italic, .strikethrough, .code, .highlight:
            if let action = item.action { NSApp.sendAction(action, to: controller.textView.focused, from: sender) }
            refreshFormatting()
        case .textStyle: controller.popUp(controller.textStyleMenu(), from: sender)
        case .font: controller.popUp(controller.fontMenu(), from: sender)
        case .color: controller.popUp(controller.colorMenu(), from: sender)
        }
    }

    @objc private func moreClicked(_ sender: BarButton) {
        guard let controller else { return }
        controller.popUp(controller.moreMenu(hidden: hiddenItems), from: sender)
    }

    @objc private func collapseClicked(_ sender: BarButton) {
        // Clicked in a note that isn't the one in use (say, a pinned note floating over
        // another app), it becomes the one in use, as a click anywhere else in it would.
        if let window, !(NSApp.isActive && window.isKeyWindow) {
            NSApp.activate()
            window.makeKeyAndOrderFront(nil)
        }
        controller?.toggleCollapsed(sender)
    }

    @objc private func archiveClicked(_ sender: BarButton) {
        controller?.archiveNote(sender)
    }

    @objc private func pinClicked(_ sender: BarButton) {
        controller?.togglePinned(sender)
    }

    override func resetCursorRects() {
        addCursorRect(bounds, cursor: .arrow)
    }

    override func draw(_ dirtyRect: NSRect) {
        palette.titleBar.setFill()
        bounds.fill()
    }

    override func mouseDown(with event: NSEvent) {
        window?.performDrag(with: event)
    }
}

/// A badge: a faint copy of a bar button's image where the button is, left while the bar is
/// hidden. On a color (the highlighter's), the image is drawn stronger, to stand out from it.
final class BadgeView: NSView {
    var image: NSImage? { didSet { needsDisplay = true } }
    var text: String? { didSet { if text != oldValue { needsDisplay = true } } }
    var fill: NSColor? { didSet { if fill != oldValue { needsDisplay = true } } }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        if let fill {
            fill.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 5, yRadius: 5).fill()
        }
        let tint = fill == nil ? NSColor.secondaryLabelColor.withAlphaComponent(NoteChromeView.badgeAlpha)
            : NSColor.labelColor.withAlphaComponent(0.85)
        if let text {
            let label = NSAttributedString(string: text, attributes: [.font: NSFont.systemFont(ofSize: 11, weight: .medium),
                                                                      .foregroundColor: tint])
            let size = label.size()
            return label.draw(at: NSPoint(x: (bounds.midX - size.width / 2).rounded(), y: (bounds.midY - size.height / 2).rounded()))
        }
        guard let image else { return }
        let size = image.size
        let rect = NSRect(x: (bounds.midX - size.width / 2).rounded(), y: (bounds.midY - size.height / 2).rounded(),
                          width: size.width, height: size.height)
        let tinted = NSImage(size: size, flipped: false) { r in
            image.draw(in: r)
            tint.set()
            r.fill(using: .sourceAtop)
            return true
        }
        tinted.draw(in: rect)
    }
}

/// The rounded patch of title bar color under a run of badges on a note without a title.
final class BadgeIsland: NSView {
    var color: NSColor = .clear { didSet { needsDisplay = true } }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        color.setFill()
        let radius = bounds.height / 2
        NSBezierPath(roundedRect: bounds, xRadius: radius, yRadius: radius).fill()
    }
}

/// A small borderless symbol button for the title bar.
final class BarButton: NSButton {
    /// While on, the button sits on this color instead of the usual faint grey (the
    /// highlighter, on its highlight's color).
    var activeFill: NSColor? {
        didSet { if activeFill != oldValue { needsDisplay = true } }
    }

    var isActive = false {
        didSet {
            guard isActive != oldValue else { return }
            contentTintColor = isActive ? .labelColor : .secondaryLabelColor
            needsDisplay = true
        }
    }

    init(symbol: String, label: String) {
        super.init(frame: NSRect(origin: .zero, size: NoteTitleBar.buttonSize))
        isBordered = false
        imagePosition = .imageOnly
        refusesFirstResponder = true
        contentTintColor = .secondaryLabelColor
        toolTip = label
        setAccessibilityLabel(label)
        setSymbol(symbol)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// The SF Symbol the button shows.
    private(set) var symbolName = ""

    /// What a right-click (or Control-click) does, if anything.
    var onRightClick: (() -> Void)?

    override func rightMouseDown(with event: NSEvent) {
        guard let onRightClick, isEnabled else { return super.rightMouseDown(with: event) }
        onRightClick()
    }

    /// Shows `text` instead of the symbol (the text style and font pickers), widening to fit it.
    func setText(_ text: String) {
        guard text != title else { return }
        title = text
        image = nil
        font = .systemFont(ofSize: 11, weight: .medium)
        imagePosition = .noImage
        superview?.needsLayout = true
    }

    var preferredWidth: CGFloat {
        guard imagePosition == .noImage, let font else { return NoteTitleBar.buttonSize.width }
        return ceil((title as NSString).size(withAttributes: [.font: font]).width) + 12
    }

    func setSymbol(_ symbol: String) {
        symbolName = symbol
        image = NSImage(systemSymbolName: symbol, accessibilityDescription: toolTip)?
            .withSymbolConfiguration(.init(pointSize: 12, weight: .medium))
    }

    /// Whether the pointer is over the button. Like a toolbar button, it then gets a faint
    /// rounded background, a little stronger when the button is also on.
    private(set) var isHovered = false {
        didSet { if isHovered != oldValue { needsDisplay = true } }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.filter { $0.owner === self }.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                                       owner: self, userInfo: nil))
        refreshHover()
    }

    override func mouseEntered(with event: NSEvent) { isHovered = isEnabled }
    override func mouseExited(with event: NSEvent) { isHovered = false }

    override func mouseDown(with event: NSEvent) {
        if event.modifierFlags.contains(.control), let onRightClick, isEnabled { return onRightClick() }
        super.mouseDown(with: event)
        // A click can open a menu or move the button, so the pointer may have left meanwhile.
        refreshHover()
    }

    override func viewDidHide() {
        super.viewDidHide()
        isHovered = false
    }

    override var isEnabled: Bool {
        didSet { if !isEnabled { isHovered = false } }
    }

    /// Re-reads the pointer position, for when it may have moved without an exit event.
    func refreshHover() {
        guard let window, !isHiddenOrHasHiddenAncestor, isEnabled else { isHovered = false; return }
        let point = convert(window.mouseLocationOutsideOfEventStream, from: nil)
        isHovered = bounds.contains(point)
    }

    override func draw(_ dirtyRect: NSRect) {
        if isActive, let activeFill {
            activeFill.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 5, yRadius: 5).fill()
            if isHighlighted || isHovered {
                NSColor.labelColor.withAlphaComponent(isHighlighted ? 0.12 : 0.06).setFill()
                NSBezierPath(roundedRect: bounds, xRadius: 5, yRadius: 5).fill()
            }
            return super.draw(dirtyRect)
        }
        let alpha: CGFloat = isHighlighted ? 0.16 : isActive && isHovered ? 0.13 : isActive ? 0.09 : isHovered ? 0.07 : 0
        if alpha > 0 {
            NSColor.labelColor.withAlphaComponent(alpha).setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 5, yRadius: 5).fill()
        }
        super.draw(dirtyRect)
    }
}

/// The note's title, at the top left beside the close button. Dragging it moves the note; double-clicking edits it.
final class NoteTitleField: NSTextField {
    var onDoubleClick: (() -> Void)?

    var isEditing = false {
        didSet {
            isEditable = isEditing
            isSelectable = isEditing
            cell?.isScrollable = isEditing
            superview?.needsLayout = true
            if let superview { window?.invalidateCursorRects(for: superview) }
            placeholderString = isEditing ? "Title" : nil
        }
    }

    init() {
        super.init(frame: .zero)
        isBordered = false
        drawsBackground = false
        isEditable = false
        isSelectable = false
        alignment = .left
        font = .systemFont(ofSize: 12, weight: .semibold)
        textColor = .secondaryLabelColor
        lineBreakMode = .byTruncatingTail
        usesSingleLineMode = true
        cell?.wraps = false
        cell?.truncatesLastVisibleLine = true
        isHidden = true
        focusRingType = .none
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override var mouseDownCanMoveWindow: Bool { !isEditing }

    override func mouseDown(with event: NSEvent) {
        guard !isEditing else { return super.mouseDown(with: event) }
        if event.clickCount == 2 {
            onDoubleClick?()
        } else {
            window?.performDrag(with: event)
        }
    }
}

/// A note's window. Its close button is faded out while the title bar is hidden, and AppKit
/// takes a fully transparent close button to mean the window can't close, which would
/// disable ⌘W. Notes can always be closed.
final class NoteWindow: NSWindow {
    /// Called on each click or key press in the window.
    var onInteraction: (() -> Void)?
    /// Called when a drag by the title bar starts, and when it ends, with whether the note moved.
    var onDragStart: (() -> Void)?
    var onDragEnd: ((Bool) -> Void)?

    /// Whether a drag should first shut the note down to its strip (a collapsed note that's open).
    var shutsWhenDragged: (() -> Bool)?

    override func performDrag(with event: NSEvent) {
        let start = frame.origin
        guard shutsWhenDragged?() == true else {
            onDragStart?()
            super.performDrag(with: event)
            onDragEnd?(frame.origin != start)
            return
        }
        // An open collapsed note shuts to its strip as soon as it starts to move, and stays
        // shut while it's dragged. The window follows the pointer itself here, since it
        // changes size as the drag starts.
        let down = NSEvent.mouseLocation
        var shut = false
        var anchor = (mouse: down, origin: start)
        while let next = nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            let mouse = NSEvent.mouseLocation
            if next.type == .leftMouseUp { break }
            if !shut {
                guard hypot(mouse.x - down.x, mouse.y - down.y) >= 3 else { continue }
                shut = true
                onDragStart?()
                // The strip keeps the top edge, which is where the pointer is.
                anchor = (down, frame.origin)
            }
            setFrameOrigin(NSPoint(x: anchor.origin.x + mouse.x - anchor.mouse.x, y: anchor.origin.y + mouse.y - anchor.mouse.y))
        }
        onDragEnd?(shut && frame.origin != start)
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .leftMouseDown || event.type == .rightMouseDown || event.type == .keyDown { onInteraction?() }
        super.sendEvent(event)
        // Checklists an edit left out of order are put in order while the event's undo group
        // is still open, so undo takes back both at once.
        (firstResponder as? NoteTextView)?.settleNativeEdits()
    }

    override func performClose(_ sender: Any?) {
        if let delegate, delegate.windowShouldClose?(self) == false { return }
        close()
    }

    override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if item.action == #selector(performClose(_:)) { return true }
        return super.validateMenuItem(item)
    }
}

extension Note {
    /// Takes the text and everything in it (formatting, links, images, widgets, tables…) from
    /// a text view showing the note.
    mutating func takeContent(from textView: NoteTextView) { takeContent(of: textView.savedContent) }

    mutating func takeContent(of content: Note) {
        text = content.text
        bold = content.bold
        italic = content.italic
        strikethrough = content.strikethrough
        highlights = content.highlights
        links = content.links
        images = content.images
        widgets = content.widgets
        tables = content.tables
        stamps = content.stamps
        tagObjects = content.tagObjects
        collapsed = content.collapsed
        styles = content.styles
        // The editor keeps anchors and checklist marks as attributes, without keys it doesn't
        // know, so those come from the ones saved before: by id, and Done headers in order.
        let anchorExtras = Dictionary(anchors.map { ($0.id, $0.extras) }, uniquingKeysWith: { a, _ in a })
        anchors = content.anchors.map { var a = $0; a.extras = anchorExtras[a.id] ?? a.extras; return a }
        let markExtras = Dictionary(checklist.compactMap { m in m.id.map { ("\(m.kind)/\($0)", m.extras) } }, uniquingKeysWith: { a, _ in a })
        var doneExtras = checklist.filter { $0.kind == .done }.map(\.extras)[...]
        checklist = content.checklist.map { mark in
            var mark = mark
            if mark.kind == .done { mark.extras = doneExtras.popFirst() ?? mark.extras }
            else if let id = mark.id { mark.extras = markExtras["\(mark.kind)/\(id)"] ?? mark.extras }
            return mark
        }
    }
}
