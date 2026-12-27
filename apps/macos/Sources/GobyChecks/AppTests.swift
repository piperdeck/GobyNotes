import AppKit
@testable import GobyCore
@testable import GobyKit

/// Records which menu action a keyboard shortcut reaches.
final class ShortcutRecorder: NSObject {
    var fired: [String] = []
    @objc func makeTextBigger(_ sender: Any?) { fired.append("bigger") }
    @objc func makeTextSmaller(_ sender: Any?) { fired.append("smaller") }
    @objc func makeTextStandardSize(_ sender: Any?) { fired.append("standard") }
    @objc func toggleBold(_ sender: Any?) { fired.append("bold") }
    @objc func toggleItalic(_ sender: Any?) { fired.append("italic") }
    @objc func toggleStrikethrough(_ sender: Any?) { fired.append("strikethrough") }
    @objc func indentLines(_ sender: Any?) { fired.append("indent") }
    @objc func outdentLines(_ sender: Any?) { fired.append("outdent") }
    @objc func toggleChecklist(_ sender: Any?) { fired.append("checklist") }
    @objc func toggleBulletList(_ sender: Any?) { fired.append("bullets") }
    @objc func toggleChecked(_ sender: Any?) { fired.append("checked") }
    @objc func newNote(_ sender: Any?) { fired.append("new") }
    @objc func showAllNotes(_ sender: Any?) { fired.append("allNotes") }
    @objc func archiveNote(_ sender: Any?) { fired.append("archiveNote") }
    @objc func toggleStarred(_ sender: Any?) { fired.append("star") }
    @objc func toggleCode(_ sender: Any?) { fired.append("code") }
    @objc func setHeading(_ sender: Any?) { fired.append("heading\((sender as? NSMenuItem)?.tag ?? -1)") }
    @objc func togglePinned(_ sender: Any?) { fired.append("pin") }
    @objc func editTitle(_ sender: Any?) { fired.append("title") }
    @objc func cycleWindows(_ sender: Any?) { fired.append("cycle") }
    @objc func cycleWindowsBackwards(_ sender: Any?) { fired.append("cycleBack") }
    @objc func saveNote(_ sender: Any?) { fired.append("save") }
    @objc func exportNote(_ sender: Any?) { fired.append("export") }
    @objc func toggleCollapsed(_ sender: Any?) { fired.append("collapse") }
}

@MainActor
struct AppTests {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent("goby-app-\(UUID().uuidString)")

    func makeNotes() -> NotesController {
        NotesController(store: noteStore(directory))
    }

    func cleanUp() { removeLibrary(directory) }

    func type(_ text: String, into view: NoteTextView) {
        for ch in text {
            if ch == "\n" { view.doCommand(by: #selector(NSResponder.insertNewline(_:))); continue }
            view.insertText(String(ch), replacementRange: NSRange(location: NSNotFound, length: 0))
        }
    }

    func wait(_ seconds: TimeInterval) {
        RunLoop.main.run(until: Date().addingTimeInterval(seconds))
    }

    func savedNote(_ id: UUID) -> Note? {
        let fresh = noteStore(directory)
        fresh.load()
        return fresh.note(id)
    }

    func firstLaunchShowsWelcomeNote() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.start()
        expect(notes.store.openNotes.count == 1)
        expect(notes.store.openNotes.first?.title == "Welcome to Goby")
    }

    func typingAutosavesWithoutAnyAction() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        type("* milk\neggs", into: controller.textView)
        // Each edit goes to the note's documents as it's made (rust-core step 7.5), written on the core's own thread.
        let deadline = Date().addingTimeInterval(2)
        while savedNote(controller.note.id)?.version1.text != "• milk\n• eggs", Date() < deadline { wait(0.02) }
        expect(savedNote(controller.note.id)?.version1.text == "• milk\n• eggs")
    }

    func quitSavesImmediately() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        type("unsaved thought", into: controller.textView)
        controller.textView.setSelectedRange(NSRange(location: 0, length: 7))
        controller.textView.toggleBold(nil)
        notes.finishSaving()  // what quitting does
        let saved = savedNote(controller.note.id)
        expect(saved?.text == "unsaved thought")
        expect(saved?.bold == [Span(0, 7)])
    }

    /// Closing a note keeps it active, out of a window; opening it again gives it one.
    func closingKeepsNoteActiveAndRestoringReopens() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let id = controller.note.id
        type("-[call sam", into: controller.textView)
        let window = controller.window!
        expect(controller.windowShouldClose(window))
        window.close()
        expect(notes.store.openNotes.isEmpty)
        expect(notes.store.activeNotes.map(\.id) == [id])
        expect(notes.store.archivedNotes.isEmpty)
        expect(savedNote(id)?.state == .active)
        expect(savedNote(id)?.version1.text == "[ ] call sam")
        expect(!notes.hasOpenNotes)

        notes.restore([id])
        expect(notes.hasOpenNotes)
        expect(savedNote(id)?.state == .windowed)

        notes.deletePermanently([id])
        expect(savedNote(id) == nil)
        expect(!notes.hasOpenNotes)
    }

    /// Archiving or trashing a note closes its window and unstars it; it can come back from either.
    func notesMoveBetweenStates() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let id = controller.note.id
        type("pending words", into: controller.textView)
        notes.setStarred([id], true)
        expect(savedNote(id)?.starred == true)
        expect(savedNote(id)?.version1.text == "pending words")
        controller.archiveNote(nil)
        expect(!notes.hasOpenNotes)
        expect(savedNote(id)?.state == .archived)
        expect(savedNote(id)?.starred == false)
        notes.setStarred([id], true)
        expect(savedNote(id)?.starred == false)  // only active notes can be starred

        notes.trash([id])
        expect(savedNote(id)?.state == .trashed)
        expect(savedNote(id)?.archivedAt == nil)
        expect(notes.store.trashedNotes.map(\.id) == [id])
        // A link can't open a note in the trash.
        expect(!notes.open(id))
        notes.move([id], to: .archived)
        expect(savedNote(id)?.state == .archived)
        notes.move([id], to: .active)
        expect(savedNote(id)?.state == .active)
        expect(!notes.hasOpenNotes)

        // The ⋯ menu's Move to Trash, from a window.
        notes.restore([id])
        expect(notes.hasOpenNotes)
        notes.trash([id])
        expect(!notes.hasOpenNotes)
        expect(savedNote(id)?.state == .trashed)
    }

    /// An archived note opens from the archive without leaving it, its archive button lit;
    /// the button unarchives it, and again archives and closes it. Closing it keeps it archived.
    func archivedNotesOpenWithoutUnarchiving() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let note = Note(version1: Note(text: "kept away", archivedAt: Date()))
        notes.store.save(note)
        func window() -> NoteWindowController? {
            NSApp.windows.lazy.filter(\.isVisible).compactMap { $0.windowController as? NoteWindowController }.first { $0.note.id == note.id }
        }
        notes.restore([note.id])
        guard let controller = window() else { return expect(false) }
        expect(savedNote(note.id)?.state == .archived)
        expect(controller.chrome.bar.archiveButton.isActive)
        type("!", into: controller.textView)
        controller.saveNow()
        expect(savedNote(note.id)?.state == .archived)
        expect(savedNote(note.id)?.text.contains("!") == true)
        notes.setStarred([note.id], true)
        expect(savedNote(note.id)?.starred == false)  // archived notes can't be starred

        controller.archiveNote(nil)
        expect(savedNote(note.id)?.state == .windowed)
        expect(!controller.chrome.bar.archiveButton.isActive)
        expect(window() != nil)
        controller.archiveNote(nil)
        expect(savedNote(note.id)?.state == .archived)
        expect(window() == nil)

        notes.restore([note.id])
        guard let again = window(), let w = again.window else { return expect(false) }
        expect(again.windowShouldClose(w))
        w.close()
        expect(savedNote(note.id)?.state == .archived)
        expect(!notes.hasOpenNotes)

        // Unarchived from All Notes while open, it stays open.
        notes.restore([note.id])
        notes.move([note.id], to: .active)
        expect(window() != nil)
        expect(savedNote(note.id)?.state == .windowed)
        notes.deletePermanently([note.id])
    }

    /// Break Out to New Note: each cursor's selection goes into a new note, a line each, and a
    /// link to it takes the primary cursor's place.
    func breakOutMakesANoteAndLinksToIt() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let view = controller.textView
        type("keep one two three", into: view)
        view.setSelectedRange(NSRange(location: 5, length: 3))
        view.addCursor(TextCursor(NSRange(location: 13, length: 5)), to: view.cursorsWithPrimary())
        expect(view.validateMenuItem(NSMenuItem(title: "", action: #selector(NoteTextView.breakOutToNewNote(_:)), keyEquivalent: "")))
        view.breakOutToNewNote(nil)
        controller.saveNow()
        guard let made = notes.store.notes.values.first(where: { $0.id != controller.note.id }) else { return expect(false) }
        expect(made.text == "one\nthree")
        expect(savedNote(made.id)?.state == .windowed)
        let source = savedNote(controller.note.id)
        expect(source?.text == "keep  two \u{FFFC}")
        expect(source?.links.map(\.url) == [NoteLinkTarget(note: made.id).url])
        expect(source?.links.first?.location == 10)
        notes.deletePermanently([made.id, controller.note.id])
    }

    /// Notes in the trash are deleted for good after 30 days.
    func trashEmptiesItselfAfterThirtyDays() {
        defer { cleanUp() }
        let store = noteStore(directory)
        store.load()
        let day: TimeInterval = 86_400
        let old = Note(version1: Note(text: "old", trashedAt: Date().addingTimeInterval(-31 * day)))
        let recent = Note(version1: Note(text: "recent", trashedAt: Date().addingTimeInterval(-29 * day)))
        store.save(old)
        store.save(recent)
        expect(store.purgeTrash() == [old.id])
        expect(savedNote(old.id) == nil)
        expect(savedNote(recent.id)?.isTrashed == true)
    }

    /// Notes saved before there were states keep the one they had: open, or archived.
    func oldNotesKeepTheirState() throws {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let open = try decoder.decode(Note.self, from: Data(#"{"id":"\#(UUID().uuidString)","text":"a","bold":[],"italic":[]}"#.utf8))
        expect(open.state == .windowed)
        let archived = try decoder.decode(Note.self, from: Data(
            #"{"id":"\#(UUID().uuidString)","text":"a","bold":[],"italic":[],"archivedAt":"2026-01-01T00:00:00Z"}"#.utf8))
        expect(archived.state == .archived)
        // And each state survives a save.
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        for state in [Note.State.windowed, .active, .archived, .trashed] {
            var note = Note(version1: Note(text: "x")).moved(to: state)
            if state == .active { note.starred = true }
            let back = try decoder.decode(Note.self, from: encoder.encode(note))
            expect(back.state == state)
            expect(back.starred == (state == .active))
        }
    }

    func closingBlankNoteDiscardsIt() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        type("* ", into: controller.textView)
        _ = controller.windowShouldClose(controller.window!)
        controller.window?.close()
        expect(notes.store.notes.isEmpty)
    }

    /// A note open here and deleted on another device: its window goes, and closing it doesn't write the note back.
    func aNoteDeletedElsewhereStaysDeleted() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        type("gone", into: controller.textView)
        controller.saveNow()
        let id = controller.note.id
        notes.store.library.delete(id: id.uuidString)
        notes.store.files.changed(id: id.uuidString, note: nil)
        wait(0.1)
        expect(!notes.hasOpenNotes)
        expect(controller.window?.isVisible == false)
        wait(0.5)  // longer than a pending save waits
        expect(notes.store.note(id) == nil)
        expect(savedNote(id) == nil)
    }

    /// A card drawn before an image's file came through sync is drawn again once it has.
    func gridCardsShowImagesThatArriveLater() throws {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let file = "\(UUID().uuidString).png"
        let note = Note(text: "\u{FFFC}", images: [NoteImage(location: 0, file: file)])
        notes.store.save(note)
        notes.showAllNotes()
        let light = NSAppearance(named: .aqua)!
        let before = try require(NotePreviewRenderer.shared.image(of: note, appearance: light))
        expect(NotePreviewRenderer.shared.image(of: note, appearance: light) === before)
        try FileManager.default.createDirectory(at: ImageStore.shared.directory, withIntermediateDirectories: true)
        try ImageTests.png(width: 40, height: 30).write(to: ImageStore.shared.url(for: file))
        NotificationCenter.default.post(name: .noteImageDidArrive, object: file)
        expect(NotePreviewRenderer.shared.image(of: note, appearance: light) !== before)
        notes.allNotes?.close()
    }

    func fontSizeIsPerNoteAndPersists() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let a = notes.newNote()
        type("hello", into: a.textView)
        a.makeTextBigger(nil)
        a.makeTextBigger(nil)
        expect(a.textView.style.fontSize == 16)
        let font = a.textView.textStorage!.attribute(.font, at: 0, effectiveRange: nil) as! NSFont
        expect(font.pointSize == 16)
        a.makeTextSmaller(nil)
        expect(a.textView.style.fontSize == 15)
        // Text typed after resizing uses the new size.
        type("!", into: a.textView)
        let typed = a.textView.textStorage!.attribute(.font, at: 5, effectiveRange: nil) as! NSFont
        expect(typed.pointSize == 15)
        notes.saveAll()
        expect(savedNote(a.note.id)?.fontSize == 15)
        a.makeTextStandardSize(nil)
        expect(a.textView.style.fontSize == 14)
    }

    func notesReopenWhereTheyWere() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        type("remember me", into: controller.textView)
        controller.textView.setSelectedRange(NSRange(location: 0, length: 8))
        controller.textView.toggleItalic(nil)
        let screen = NSScreen.main!.visibleFrame
        let frame = NSRect(x: screen.minX + 60, y: screen.minY + 80, width: 320, height: 210)
        controller.window?.setFrame(frame, display: false)
        controller.togglePinned(nil)
        notes.saveAll()

        let relaunched = makeNotes()
        relaunched.start()
        let saved = relaunched.store.openNotes
        expect(saved.count == 1)
        expect(saved.first?.frame == frame)
        expect(saved.first?.pinned == true)
        expect(saved.first?.italic == [Span(0, 8)])
        expect(saved.first?.text == "remember me")
    }

    func shortcutsReachTheRightActions() {
        let menu = MainMenu.build()
        let recorder = ShortcutRecorder()
        func retarget(_ menu: NSMenu) {
            for item in menu.items {
                if let action = item.action, recorder.responds(to: action) { item.target = recorder }
                if let submenu = item.submenu { retarget(submenu) }
            }
        }
        retarget(menu)

        // Events are built from virtual key codes, so the system fills in the characters
        // exactly as it would for a physical key press on the current layout.
        func press(_ keyCode: CGKeyCode, _ flags: CGEventFlags) -> String? {
            recorder.fired = []
            guard let cg = CGEvent(keyboardEventSource: nil, virtualKey: keyCode, keyDown: true) else { return nil }
            cg.flags = flags
            guard let event = NSEvent(cgEvent: cg) else { return nil }
            _ = menu.performKeyEquivalent(with: event)
            return recorder.fired.first
        }

        expect(press(24, .maskCommand) == "bigger")                          // ⌘=
        expect(press(24, [.maskCommand, .maskShift]) == "bigger")            // ⌘+
        expect(press(69, [.maskCommand, .maskNumericPad]) == "bigger")       // keypad +
        expect(press(27, .maskCommand) == "smaller")                         // ⌘-
        expect(press(78, [.maskCommand, .maskNumericPad]) == "smaller")      // keypad -
        expect(press(29, .maskCommand) == "standard")                        // ⌘0
        expect(press(11, .maskCommand) == "bold")                            // ⌘B
        expect(press(34, .maskCommand) == "italic")                          // ⌘I
        expect(press(7, [.maskCommand, .maskShift]) == "strikethrough")      // ⇧⌘X
        expect(press(30, .maskCommand) == "indent")                          // ⌘]
        expect(press(33, .maskCommand) == "outdent")                         // ⌘[
        expect(press(37, [.maskCommand, .maskShift]) == "checklist")         // ⇧⌘L
        expect(press(32, [.maskCommand, .maskShift]) == "checked")           // ⇧⌘U
        expect(press(26, [.maskCommand, .maskShift]) == "bullets")           // ⇧⌘7
        expect(press(45, .maskCommand) == "new")                             // ⌘N
        expect(press(0, [.maskCommand, .maskShift]) == "allNotes")           // ⇧⌘A
        expect(press(0, [.maskCommand, .maskControl]) == "archiveNote")      // ⌃⌘A
        expect(press(1, [.maskCommand, .maskControl]) == "star")             // ⌃⌘S
        expect(press(8, [.maskCommand, .maskAlternate]) == "code")           // ⌥⌘C
        expect(press(18, [.maskCommand, .maskAlternate]) == "heading1")      // ⌥⌘1
        expect(press(19, [.maskCommand, .maskAlternate]) == "heading2")      // ⌥⌘2
        expect(press(20, [.maskCommand, .maskAlternate]) == "heading3")      // ⌥⌘3
        expect(press(21, [.maskCommand, .maskAlternate]) == "heading4")      // ⌥⌘4
        expect(press(23, [.maskCommand, .maskAlternate]) == "heading5")      // ⌥⌘5
        expect(press(22, [.maskCommand, .maskAlternate]) == "heading6")      // ⌥⌘6
        expect(press(29, [.maskCommand, .maskAlternate]) == "heading0")      // ⌥⌘0
        expect(press(35, [.maskCommand, .maskAlternate]) == "pin")           // ⌥⌘P
        expect(press(17, [.maskCommand, .maskAlternate]) == "title")         // ⌥⌘T
        expect(press(50, .maskCommand) == "cycle")                           // ⌘`
        expect(press(50, [.maskCommand, .maskShift]) == "cycleBack")         // ⇧⌘`
        expect(press(1, .maskCommand) == "save")                             // ⌘S
        expect(press(14, .maskCommand) == "export")                          // ⌘E
        expect(press(8, [.maskCommand, .maskControl]) == "collapse")         // ⌃⌘C
        expect(press(11, [.maskCommand, .maskShift]) == nil)                 // ⇧⌘B is unbound
    }

    /// ⌘` follows how recently windows were used, not the order they opened in, and keeps
    /// going round rather than bouncing between two.
    func windowCycleVisitsEveryWindowInTurn() {
        let a = NSObject(), b = NSObject(), c = NSObject(), d = NSObject()
        let windows = [a, b, c, d]
        // Used most recently: c, then a, then d; b never.
        var recent: [NSObject] = [c, a, d]
        expect(WindowCycle.ordered(windows, byRecency: recent) == [c, a, d, b])
        // From c, ⌘` goes to a, the one used before it, and c goes to the back of the line.
        var visited: [NSObject] = []
        var current = c
        for _ in 0..<4 {
            let line = WindowCycle.ordered(windows, byRecency: recent)
            let next = WindowCycle.target(from: current, in: line)!
            recent = WindowCycle.rotated(line, leaving: current)
            recent.removeAll { $0 === next }
            recent.insert(next, at: 0)
            visited.append(next)
            current = next
        }
        expect(visited == [a, d, b, c])
        // ⇧⌘` goes to the least recently used.
        expect(WindowCycle.target(from: c, in: [c, a, d, b], reversed: true) === b)
        expect(WindowCycle.target(from: nil, in: [c, a]) === c)
        expect(WindowCycle.target(from: a, in: [a]) == nil)
    }

    /// Closing the note in use hands focus to the note used before it, even when a pinned note
    /// floats in front.
    func closingANoteFocusesTheOneUsedBefore() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let pinned = notes.newNote()
        pinned.togglePinned(nil)
        let older = notes.newNote()
        let newest = notes.newNote()
        for controller in [pinned, older, newest] { WindowCycle.used(controller.window!) }
        expect(WindowCycle.candidates.prefix(3).map { $0 } == [newest.window!, older.window!, pinned.window!])
        // The pinned note floats, so it's frontmost, but it isn't next in line.
        expect(WindowCycle.target(from: newest.window, in: WindowCycle.candidates) === older.window)
        pinned.togglePinned(nil)
    }

    /// A pinned note always floats, so leaving Goby doesn't change its level; windows used since coming back to Goby
    /// float too, to stack with pinned notes.
    func pinnedNotesAlwaysFloatAndSoDoesTheWindowInUse() {
        expect(WindowLevels.level(pinned: true, inUse: false) == .floating)
        expect(WindowLevels.level(pinned: true, inUse: true) == .floating)
        expect(WindowLevels.level(pinned: false, inUse: false) == .normal)
        expect(WindowLevels.level(pinned: false, inUse: true) == .floating)
    }

    func themeSettingSetsTheAppsAppearance() {
        let defaults = UserDefaults(suiteName: "goby-test-\(UUID().uuidString)")!
        let settings = Settings(defaults: defaults)
        defer { NSApp.appearance = nil }
        expect(settings.theme == .system)
        settings.theme = .dark
        expect(NSApp.appearance?.name == .darkAqua)
        settings.theme = .light
        expect(NSApp.appearance?.name == .aqua)
        settings.theme = .system
        expect(NSApp.appearance == nil)
        expect(Settings(defaults: defaults).theme == .system)
    }

    func settingsWindowOpensFullyOnScreen() {
        let controller = SettingsWindowController.shared
        controller.show()
        wait(0.5)
        defer { controller.window?.orderOut(nil) }
        guard let window = controller.window, let visible = window.screen?.visibleFrame else { return expect(false) }
        expect(window.frame.height > 200)
        expect(visible.contains(window.frame))
        expect(window.styleMask.contains(.resizable))
        // Switching eases the window to the new tab's size, keeping its top edge, rather than
        // snapping to it; but a taller tab doesn't make the window grow, and scrolls instead.
        let general = window.frame
        for tab in ["Export", "Appearance", "Widgets"] {
            let before = window.frame
            controller.show(tab: tab)
            expect(window.frame == before)
            wait(0.5)
            expect(window.frame.maxY == general.maxY)
            expect(window.frame.height <= general.height && window.frame.height > 150)
            expect(visible.contains(window.frame))
        }
        let widgets = window.frame
        controller.show(tab: "General")
        wait(0.5)
        expect(window.frame == general)
        // Made shorter by hand, it stays that short; a short tab still shrinks it to fit.
        var shorter = general
        shorter.size.height -= 60
        shorter.origin.y += 60
        window.setFrame(shorter, display: false)
        NotificationCenter.default.post(name: NSWindow.didEndLiveResizeNotification, object: window)
        controller.show(tab: "Widgets")
        wait(0.5)
        expect(window.frame.height == min(shorter.height, widgets.height))
        expect(window.contentMaxSize.height >= window.contentRect(forFrameRect: window.frame).height)
        controller.show(tab: "General")
        wait(0.5)
        expect(window.frame.height == shorter.height)
        // Put back for the next check.
        window.setFrame(general, display: false)
        NotificationCenter.default.post(name: NSWindow.didEndLiveResizeNotification, object: window)
    }

    func clickingCircleTogglesCheckbox() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let view = controller.textView
        type("-[task one\nsecond", into: view)
        view.layoutManager!.ensureLayout(for: view.textContainer!)

        func click(_ point: NSPoint, _ flags: NSEvent.ModifierFlags = []) {
            let inWindow = view.convert(point, to: nil)
            let event = NSEvent.mouseEvent(with: .leftMouseDown, location: inWindow, modifierFlags: flags,
                                           timestamp: ProcessInfo.processInfo.systemUptime,
                                           windowNumber: controller.window!.windowNumber, context: nil,
                                           eventNumber: 0, clickCount: 1, pressure: 1)!
            view.mouseDown(with: event)
        }
        let box = view.markerBox(at: 0)!
        let center = NSPoint(x: box.midX + view.textContainerOrigin.x, y: box.midY + view.textContainerOrigin.y)
        let caret = view.selectedRange()
        click(center)
        expect(view.markedText == "[x] task one\n[ ] second")
        expect(view.selectedRange() == caret)  // toggling doesn't move the caret
        click(center)
        expect(view.markedText == "[ ] task one\n[ ] second")
        // Text to the right of the circle is not a checkbox hit.
        expect(view.checkboxParagraph(at: NSPoint(x: center.x + 60, y: center.y)) == nil)
        // So ⌥ leaves the pointer a hand over the circle, and the crosshair over the text.
        expect(view.isOverClickable(center) && !view.isOverClickable(NSPoint(x: center.x + 60, y: center.y)))
        // The second row's circle is its own target.
        let second = view.markerBox(at: 13)!
        expect(second.minY > box.maxY)
        click(NSPoint(x: second.midX + view.textContainerOrigin.x, y: second.midY + view.textContainerOrigin.y))
        expect(view.markedText == "[ ] task one\n[x] second")
        // Option-click carries the new state down to nested items.
        view.setSelectedRange(NSRange(location: view.v2(13), length: 0))
        view.indentLines(nil)
        view.layoutManager!.ensureLayout(for: view.textContainer!)
        expect(view.markedText == "[ ] task one\n\t[x] second")
        click(center, .option)
        expect(view.markedText == "[x] task one\n\t[x] second")
        click(center, .option)
        expect(view.markedText == "[ ] task one\n\t[ ] second")
    }

    func undoStepsThroughRealEventGroups() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let view = controller.textView
        let undo = controller.window!.undoManager!
        expect(undo.groupsByEvent)
        for ch in "* a" {
            type(String(ch), into: view)
            wait(0.02)  // let the event's undo group close, as it does between key presses
        }
        expect(view.markedText == "• a")
        undo.undo()
        wait(0.02)
        expect(view.markedText == "• ")
        undo.undo()
        wait(0.02)
        expect(view.markedText == "* ")  // the shortcut conversion is its own undo step
        undo.undo()
        wait(0.02)
        expect(view.markedText == "")
        undo.redo()
        undo.redo()
        wait(0.02)
        expect(view.markedText == "• ")
    }

    func emojiAndOtherScriptsKeepTheirFonts() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let view = controller.textView
        type("* ok 😀 你好", into: view)
        controller.makeTextBigger(nil)
        let storage = view.textStorage!
        storage.ensureAttributesAreFixed(in: NSRange(location: 0, length: storage.length))
        let emojiIndex = (view.string as NSString).range(of: "😀").location
        let emojiFont = storage.attribute(.font, at: emojiIndex, effectiveRange: nil) as! NSFont
        expect(emojiFont.fontName.contains("Emoji"))
        expect(emojiFont.pointSize == 15)
    }

    func pointerOutsideNoteIsLeftAlone() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let window = controller.window!
        let view = controller.textView
        type("-[task", into: view)
        view.layoutManager!.ensureLayout(for: view.textContainer!)
        expect(!window.acceptsMouseMovedEvents)
        func move(_ p: NSPoint) {
            view.mouseMoved(with: NSEvent.mouseEvent(with: .mouseMoved, location: p, modifierFlags: [],
                                                     timestamp: 0, windowNumber: window.windowNumber, context: nil,
                                                     eventNumber: 0, clickCount: 0, pressure: 0)!)
        }
        let box = view.markerBox(at: 0)!
        let center = view.convert(NSPoint(x: box.midX + view.textContainerOrigin.x, y: box.midY + view.textContainerOrigin.y), to: nil)
        NSCursor.arrow.set()
        move(center)
        expect(NSCursor.current == NSCursor.pointingHand)
        move(NSPoint(x: -150, y: center.y))   // straight out of the window
        expect(NSCursor.current == NSCursor.arrow)
        move(NSPoint(x: -150, y: 40))
        expect(NSCursor.current == NSCursor.arrow)
    }

    func titleBarShowsOnlyWhenPointerIsAtTheTop() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let window = controller.window!
        let view = controller.textView
        type("First line of the note", into: view)
        let frameView = window.contentView!.superview!
        // Just below the top edge, over the first line of text.
        let top = NSPoint(x: window.frame.width / 2, y: window.frame.height - NoteWindowController.margin - 4)
        func hit() -> NSView? { frameView.hitTest(frameView.convert(top, from: nil)) }
        expect(!controller.isTitleBarVisible)
        expect(hit()?.isDescendant(of: view) == true)
        // NSTextView doesn't let a click move the window, so the frame passes it to the text.
        expect(view.mouseDownCanMoveWindow == false)
        expect(window.standardWindowButton(.closeButton)?.alphaValue == 0)

        controller.setTitleBarVisible(true, animated: false)
        // The bar's free space, left of the buttons, drags the note.
        let bar = controller.chrome.bar
        let free = bar.convert(NSPoint(x: bar.dragRegion.midX, y: bar.bounds.midY), to: nil)
        expect(frameView.hitTest(frameView.convert(free, from: nil)) is NoteTitleBar)
        expect(window.standardWindowButton(.closeButton)?.alphaValue == 1)
        // The text's I-beam must stop where the bar begins.
        expect(view.coveredTopHeight > 0)

        controller.setTitleBarVisible(false, animated: false)
        expect(hit()?.isDescendant(of: view) == true)
        // With the bar down, only the hot zone along the top edge keeps the arrow.
        expect(view.coveredTopHeight == controller.chrome.hotZone.height)

        // The text area reaches the top of the window, under where the title bar was, and
        // nothing pushes the first line down from its margin.
        window.layoutIfNeeded()
        let scroll = view.enclosingScrollView!
        expect(scroll.frame == window.contentView!.bounds)
        expect(window.contentView!.bounds.height == window.frame.height)
        expect(scroll.contentView.bounds.origin == .zero)
        let firstLine = view.convert(NSPoint(x: view.textContainerOrigin.x, y: view.textContainerOrigin.y), to: nil)
        expect(firstLine.x == NoteWindowController.margin)
        expect(window.frame.height - firstLine.y == view.textContainerInset.height)
    }

    func allNotesSearchFiltersNotes() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        notes.store.save(Note(version1: Note(text: "Wifi password\nlakehouse-2024", archivedAt: Date())))
        notes.store.save(Note(version1: Note(text: "Book list\n• Piranesi", archivedAt: Date().addingTimeInterval(-60))))
        notes.store.save(Note(version1: Note(text: "still open")))
        let all = AllNotesWindowController(store: notes.store, notes: notes)
        expect(all.collectionView.numberOfItems(inSection: 0) == 1)
        all.setSection(.archive)
        expect(all.collectionView.numberOfItems(inSection: 0) == 2)
        let field = NSSearchField()
        field.stringValue = "PIRANESI book"
        all.searchChanged(field)
        expect(all.collectionView.numberOfItems(inSection: 0) == 1)
        field.stringValue = "nothing matches this"
        all.searchChanged(field)
        expect(all.collectionView.numberOfItems(inSection: 0) == 0)
        // Active Notes, Archive and Trash all fit, with nothing to scroll.
        all.window?.layoutIfNeeded()
        let sections = all.sectionTable.enclosingScrollView!
        expect(sections.contentView.bounds.height >= all.sectionTable.rect(ofRow: 2).maxY + all.sectionTable.rect(ofRow: 0).minY - 0.5)
        expect(sections.contentView.bounds.origin.y == 0)
        // The settings cog sits in the sidebar's bottom left corner.
        let cog = all.settingsButton
        let corner = cog.convert(cog.bounds, to: nil)
        expect(cog.window === all.window && corner.minX < 30 && corner.minY < 30)
        expect(cog.action == #selector(AllNotesWindowController.showSettings(_:)))
        all.window?.close()
    }

    /// Starred notes come first, then the rest by the chosen date; notes with no date stamp
    /// go last when sorting by stamps.
    func allNotesSortsStarredFirst() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let now = Date()
        let a = Note(version1: Note(text: "a", createdAt: now.addingTimeInterval(-300), modifiedAt: now.addingTimeInterval(-10), isOpen: false))
        let b = Note(version1: Note(text: "b", createdAt: now.addingTimeInterval(-100), modifiedAt: now.addingTimeInterval(-20), isOpen: false))
        let c = Note(version1: Note(text: "c \u{FFFC}", stamps: [NoteStamp(location: 2, kind: .today, date: now.addingTimeInterval(-86_400 * 3))],
                     createdAt: now.addingTimeInterval(-200), modifiedAt: now.addingTimeInterval(-30), isOpen: false, starred: true))
        [a, b, c].forEach { notes.store.save($0) }
        let all = AllNotesWindowController(store: notes.store, notes: notes)
        all.setSort(.modified)
        expect(all.results.map(\.text) == ["c \u{FFFC}", "a", "b"])
        all.setSort(.created)
        expect(all.results.map(\.text) == ["c \u{FFFC}", "b", "a"])
        notes.setStarred([c.id], false)
        all.reload()
        all.setSort(.stamped)
        expect(all.results.map(\.text) == ["c \u{FFFC}", "a", "b"])
        all.setSort(.created)
        expect(all.results.map(\.text) == ["b", "c \u{FFFC}", "a"])
        all.setSort(.modified)
        all.window?.close()
    }

    /// The sidebar's tags are those of active and archived notes. Picking one shows its own view
    /// (active notes, then archived ones, under headings) without moving it in the list, and
    /// dragging one sorts them by hand.
    func allNotesFiltersByTag() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let now = Date()
        notes.store.save(Note(taggedVersion1: Note(text: "one #Garden #work", modifiedAt: now, isOpen: false)))
        notes.store.save(Note(taggedVersion1: Note(text: "two #garden", modifiedAt: now.addingTimeInterval(-10), isOpen: false)))
        notes.store.save(Note(taggedVersion1: Note(text: "three #apples", modifiedAt: now.addingTimeInterval(-20), isOpen: false)))
        notes.store.save(Note(taggedVersion1: Note(text: "old #travel #garden", modifiedAt: now.addingTimeInterval(-30), archivedAt: now)))
        notes.store.save(Note(taggedVersion1: Note(text: "gone #trashed", trashedAt: now)))
        let all = AllNotesWindowController(store: notes.store, notes: notes)
        let keep = (all.tagSort, UserDefaults.standard.stringArray(forKey: "AllNotesTagOrder"))
        defer {
            all.setTagSort(keep.0)
            UserDefaults.standard.set(keep.1, forKey: "AllNotesTagOrder")
            all.window?.close()
        }
        all.setTagSort(.count)
        expect(all.tags.map(\.name) == ["Garden", "apples", "travel", "work"])
        expect(all.tags.first?.count == 3)
        all.setTagSort(.alphabetical)
        expect(all.tags.map(\.name) == ["apples", "Garden", "travel", "work"])
        all.setTagSort(.recent)
        expect(all.tags.map(\.name) == ["Garden", "work", "apples", "travel"])
        all.setTagSort(.alphabetical)
        all.selectTag("work")
        expect(all.tags.map(\.name) == ["apples", "Garden", "travel", "work"])
        expect(all.tagTable.selectedRow == 3)
        expect(all.sectionTable.selectedRow == -1)
        expect(all.results.map(\.textWithTags) == ["one #Garden #work"])
        all.selectTag("garden")
        expect(all.results.map(\.textWithTags) == ["one #Garden #work", "two #garden", "old #travel #garden"])
        expect(all.groups.compactMap(\.title) == ["Active Notes", "Archive"])
        expect(all.collectionView.numberOfSections == 2)
        all.selectTag(nil)
        expect(all.results.count == 3)
        expect(all.groups.allSatisfy { $0.title == nil })
        all.moveTag("work", toRow: 0)
        expect(all.tagSort == .manual)
        expect(all.tags.map(\.name) == ["work", "apples", "Garden", "travel"])
        // Choosing a section leaves the tag's view.
        all.selectTag("travel")
        expect(all.groups.compactMap(\.title) == ["Archive"])
        all.setSection(.archive)
        expect(all.selectedTag == nil)
        expect(all.results.map(\.textWithTags) == ["old #travel #garden"])
        expect(all.sectionTable.selectedRow == 1)
    }

    /// In the grid, starred notes are a run of their own, with a small gap after them.
    func allNotesGridSetsStarredNotesApart() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        notes.store.save(Note(version1: Note(text: "starred", isOpen: false, starred: true)))
        notes.store.save(Note(version1: Note(text: "plain", isOpen: false)))
        let all = AllNotesWindowController(store: notes.store, notes: notes)
        let keep = all.layoutMode
        defer { all.setLayout(keep); all.window?.close() }
        all.setLayout(.list)
        all.setLayout(.grid)
        expect(all.groups.map(\.range) == [0..<1, 1..<2])
        expect(all.groups.map(\.followsOn) == [false, true])
        all.select([notes.store.notes.values.first { !$0.starred }!.id])
        expect(all.selectedIDs.count == 1 && all.collectionView.selectionIndexPaths == [IndexPath(item: 0, section: 1)])
        all.setLayout(.list)
        expect(all.groups.map(\.range) == [0..<2])
        expect(all.selectedIDs.count == 1)
    }

    /// Dropping notes on a section of the sidebar moves them there.
    func droppingNotesOnSidebarMovesThem() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let note = Note(version1: Note(text: "drag me", isOpen: false))
        notes.store.save(note)
        let all = AllNotesWindowController(store: notes.store, notes: notes)
        all.move([note.id], to: .trash)
        expect(notes.store.note(note.id)?.isTrashed == true)
        all.reload()
        expect(all.results.isEmpty)
        all.setSection(.trash)
        expect(all.results.map(\.id) == [note.id])
        all.select([note.id])
        all.moveToArchive(nil)
        expect(notes.store.note(note.id)?.isArchived == true)
        all.window?.close()
    }

    /// Scrolling the list works hover out again, so a note the pointer has left doesn't stay lit.
    func scrollingClearsStaleHover() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        for i in 0..<40 { notes.store.save(Note(version1: Note(text: "note \(i)", isOpen: false))) }
        let all = AllNotesWindowController(store: notes.store, notes: notes)
        let keep = all.layoutMode
        defer { all.setLayout(keep); all.window?.close() }
        all.setLayout(.list)
        all.window?.orderFront(nil)
        all.window?.layoutIfNeeded()
        all.collectionView.layoutSubtreeIfNeeded()
        let row = try! require(all.collectionView.visibleItems().first?.view as? ListRowView)
        // Clicks on a row's text are the note's, not the text's.
        expect(!row.snippetLabel.isSelectable && !row.titleLabel.isSelectable)
        let textPoint = row.convert(NSPoint(x: row.snippetLabel.frame.midX, y: row.snippetLabel.frame.midY), to: row.superview)
        expect(row.hitTest(textPoint) === row)
        let buttonPoint = row.convert(NSPoint(x: row.buttons.frame.midX, y: row.buttons.frame.midY), to: row.superview)
        expect(row.hitTest(buttonPoint).map { $0 is NSButton || $0 === row } ?? false)
        row.mouseEntered(with: NSEvent())
        expect(row.isHovered)
        // The pointer isn't over it any more (this window isn't even the key one).
        let clip = all.collectionView.enclosingScrollView!.contentView
        clip.scroll(to: NSPoint(x: 0, y: 30))
        expect(!row.isHovered)
        // The same in the grid.
        all.setLayout(.grid)
        clip.scroll(to: .zero)
        all.collectionView.layoutSubtreeIfNeeded()
        let card = try! require(all.collectionView.visibleItems().first as? NoteGridItem)
        (card.view as? HoverView)?.mouseEntered(with: NSEvent())
        expect(card.isHovered)
        clip.scroll(to: NSPoint(x: 0, y: 30))
        expect(!card.isHovered)
    }

    /// Clicking the Dock icon brings All Notes back when it's been closed, even with notes open.
    func dockIconBringsBackAllNotes() {
        defer { cleanUp() }
        let notes = makeNotes()
        notes.store.load()
        let keep = AllNotesWindowController.wasOpen
        defer { AllNotesWindowController.wasOpen = keep }
        let note = notes.newNote()
        notes.showAllNotes(makeKey: false)
        notes.allNotes?.window?.close()
        expect(!notes.isAllNotesVisible && notes.hasOpenNotes)
        notes.reopenFromDock()
        expect(notes.isAllNotesVisible)
        notes.allNotes?.window?.close()
        note.window?.close()
    }

    /// Grid cards draw the top of the note.
    func gridCardsRenderTheNote() {
        let note = Note(version1: Note(text: "# Shopping\n• eggs\n• flour", color: .mint))
        let image = NotePreviewRenderer.shared.image(of: note, appearance: NSAppearance(named: .aqua)!)
        expect(image != nil)
        expect(abs((image?.size.width ?? 0) - NotePreviewRenderer.renderWidth) < 1)
        // List titles leave out tags, which have a line of their own.
        expect(NoteListItem.withoutTags("Groceries #home and more") == "Groceries and more")
        expect(NoteListItem.withoutTags("#home") == "#home")
        // A title is one set by hand, or a heading on the first line (after any line of tags).
        expect(Note(version1: Note(text: "#a#b\n# Plans\nmore")).explicitTitle == "Plans")
        expect(Note(version1: Note(text: "just text\nmore")).explicitTitle == nil)
        expect(Note(version1: Note(text: "x", customTitle: "Mine")).explicitTitle == "Mine")
        expect(Note(version1: Note(text: "just text\nmore")).previewText == "just text  more")
        // Grid cards fill their rows.
        let size = NoteGridItem.size(forWidth: 700)
        expect(size.width >= NoteGridItem.cardSize.width && 3 * size.width + 2 * 16 + 40 <= 700)
    }
}

@MainActor
let appChecks: [(String, () throws -> Void)] = [
    ("AppTests.firstLaunchShowsWelcomeNote", { AppTests().firstLaunchShowsWelcomeNote() }),
    ("AppTests.typingAutosavesWithoutAnyAction", { AppTests().typingAutosavesWithoutAnyAction() }),
    ("AppTests.quitSavesImmediately", { AppTests().quitSavesImmediately() }),
    ("AppTests.closingKeepsNoteActiveAndRestoringReopens", { AppTests().closingKeepsNoteActiveAndRestoringReopens() }),
    ("AppTests.notesMoveBetweenStates", { AppTests().notesMoveBetweenStates() }),
    ("AppTests.trashEmptiesItselfAfterThirtyDays", { AppTests().trashEmptiesItselfAfterThirtyDays() }),
    ("AppTests.oldNotesKeepTheirState", { try AppTests().oldNotesKeepTheirState() }),
    ("AppTests.closingBlankNoteDiscardsIt", { AppTests().closingBlankNoteDiscardsIt() }),
    ("AppTests.aNoteDeletedElsewhereStaysDeleted", { AppTests().aNoteDeletedElsewhereStaysDeleted() }),
    ("AppTests.gridCardsShowImagesThatArriveLater", { try AppTests().gridCardsShowImagesThatArriveLater() }),
    ("AppTests.fontSizeIsPerNoteAndPersists", { AppTests().fontSizeIsPerNoteAndPersists() }),
    ("AppTests.notesReopenWhereTheyWere", { AppTests().notesReopenWhereTheyWere() }),
    ("AppTests.shortcutsReachTheRightActions", { AppTests().shortcutsReachTheRightActions() }),
    ("AppTests.windowCycleVisitsEveryWindowInTurn", { AppTests().windowCycleVisitsEveryWindowInTurn() }),
    ("AppTests.closingANoteFocusesTheOneUsedBefore", { AppTests().closingANoteFocusesTheOneUsedBefore() }),
    ("AppTests.pinnedNotesAlwaysFloatAndSoDoesTheWindowInUse", { AppTests().pinnedNotesAlwaysFloatAndSoDoesTheWindowInUse() }),
    ("AppTests.themeSettingSetsTheAppsAppearance", { AppTests().themeSettingSetsTheAppsAppearance() }),
    ("AppTests.settingsWindowOpensFullyOnScreen", { AppTests().settingsWindowOpensFullyOnScreen() }),
    ("AppTests.clickingCircleTogglesCheckbox", { AppTests().clickingCircleTogglesCheckbox() }),
    ("AppTests.undoStepsThroughRealEventGroups", { AppTests().undoStepsThroughRealEventGroups() }),
    ("AppTests.emojiAndOtherScriptsKeepTheirFonts", { AppTests().emojiAndOtherScriptsKeepTheirFonts() }),
    ("AppTests.pointerOutsideNoteIsLeftAlone", { AppTests().pointerOutsideNoteIsLeftAlone() }),
    ("AppTests.titleBarShowsOnlyWhenPointerIsAtTheTop", { AppTests().titleBarShowsOnlyWhenPointerIsAtTheTop() }),
    ("AppTests.allNotesSearchFiltersNotes", { AppTests().allNotesSearchFiltersNotes() }),
    ("AppTests.allNotesSortsStarredFirst", { AppTests().allNotesSortsStarredFirst() }),
    ("AppTests.allNotesFiltersByTag", { AppTests().allNotesFiltersByTag() }),
    ("AppTests.allNotesGridSetsStarredNotesApart", { AppTests().allNotesGridSetsStarredNotesApart() }),
    ("AppTests.archivedNotesOpenWithoutUnarchiving", { AppTests().archivedNotesOpenWithoutUnarchiving() }),
    ("AppTests.breakOutMakesANoteAndLinksToIt", { AppTests().breakOutMakesANoteAndLinksToIt() }),
    ("AppTests.droppingNotesOnSidebarMovesThem", { AppTests().droppingNotesOnSidebarMovesThem() }),
    ("AppTests.scrollingClearsStaleHover", { AppTests().scrollingClearsStaleHover() }),
    ("AppTests.dockIconBringsBackAllNotes", { AppTests().dockIconBringsBackAllNotes() }),
    ("AppTests.gridCardsRenderTheNote", { AppTests().gridCardsRenderTheNote() }),
]

