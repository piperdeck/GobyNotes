import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Collapsing a whole note down to the strip along its top edge.
@MainActor
struct CollapseTests {
    let app = AppTests()

    func collapsingKeepsTheTopEdgeAndIsRemembered() throws {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        app.type("Groceries\nmilk", into: controller.textView)
        let window = try require(controller.window)
        let full = window.frame
        controller.setCollapsed(true, animated: false)
        expect(controller.isCollapsed && controller.isShowingStrip)
        expect(window.frame.height == controller.collapsedHeight)
        expect(window.frame.maxY == full.maxY && window.frame.minX == full.minX)
        expect(controller.chrome.isShowingStrip)
        expect(controller.chrome.subviews.contains { $0 is NSScrollView && $0.isHidden })
        // The strip shows the title worked out from the text.
        expect(!controller.chrome.stripLabel.isHidden && controller.chrome.stripLabel.stringValue == "Groceries")
        expect(window.firstResponder !== controller.textView)
        controller.saveNow()
        let saved = try require(app.savedNote(controller.note.id))
        expect(saved.collapsedToBar)
        expect(saved.frame?.height == full.height && saved.frame?.maxY == full.maxY)

        // Opened again, it comes back collapsed, and expands to its full size.
        window.close()
        let reopened = NoteWindowController(note: saved, store: notes.store)
        let again = try require(reopened.window)
        expect(reopened.isShowingStrip && again.frame.height == reopened.collapsedHeight)
        reopened.setCollapsed(false, animated: false)
        expect(!reopened.isCollapsed && again.frame == full)
        expect(!reopened.chrome.isShowingStrip && reopened.chrome.stripLabel.isHidden)
        again.close()
    }

    func peekingOpensAndShuts() throws {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let window = try require(controller.window)
        let full = window.frame
        controller.setCollapsed(true, animated: false)
        controller.setPeeking(true, animated: false)
        expect(controller.isPeeking && !controller.isShowingStrip && window.frame == full)
        expect(!controller.chrome.isShowingStrip)
        // Resized while open, it opens to the new size next time.
        window.setFrame(NSRect(x: full.minX, y: full.maxY - 300, width: full.width, height: 300), display: false)
        controller.setPeeking(false, animated: false)
        expect(window.frame.height == controller.collapsedHeight && window.frame.maxY == full.maxY)
        controller.setPeeking(true, animated: false)
        expect(window.frame.height == 300)
        // Expanding for good from an open note leaves it as it is.
        controller.setCollapsed(false, animated: false)
        expect(!controller.isCollapsed && !controller.isPeeking && window.frame.height == 300)
        // An expanded note doesn't peek.
        controller.setPeeking(true, animated: false)
        expect(!controller.isPeeking)
        window.close()
    }

    func opensUpwardsNearTheBottomOfTheScreen() throws {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let window = try require(controller.window)
        let visible = try require((window.screen ?? NSScreen.main)?.visibleFrame)
        let height = window.frame.height
        // A strip resting just above the bottom of the screen.
        window.setFrame(NSRect(x: visible.minX + 40, y: visible.minY + 40, width: 300, height: height), display: false)
        controller.setCollapsed(true, animated: false)
        let strip = window.frame
        expect(strip.maxY == visible.minY + 40 + height)
        window.setFrame(NSRect(x: strip.minX, y: visible.minY + 10, width: strip.width, height: strip.height), display: false)
        let low = window.frame
        controller.setPeeking(true, animated: false)
        // It opens upwards, just far enough to fit, at its full height.
        expect(window.frame.height == height && window.frame.minY == visible.minY)
        expect(window.frame.maxY > low.maxY)
        // Saved, it's where its strip is.
        controller.saveNow()
        expect(app.savedNote(controller.note.id)?.frame?.maxY == low.maxY)
        // And shuts back down to where the strip was.
        controller.setPeeking(false, animated: false)
        expect(window.frame == low)

        // Moved by hand while open, it shuts to where its title bar now is.
        controller.setPeeking(true, animated: false)
        window.setFrame(window.frame.offsetBy(dx: 0, dy: 20), display: false)
        controller.userDragEnded(moved: true)
        let top = window.frame.maxY
        controller.setPeeking(false, animated: false)
        expect(window.frame.maxY == top && window.frame.height == controller.collapsedHeight)

        // Dragged while open, it shuts at once to a strip where its title bar is, and stays
        // shut until the drag is over and the pointer has left it.
        window.setFrame(low, display: false)
        controller.setPeeking(true, animated: false)
        let openTop = window.frame.maxY
        expect((window as? NoteWindow)?.shutsWhenDragged?() == true)
        controller.userDragBegan()
        expect(controller.isShowingStrip && window.frame.maxY == openTop && controller.stripTop == nil)
        expect(controller.isBeingDragged)
        controller.userDragEnded(moved: true)
        expect(!controller.isBeingDragged && controller.isShowingStrip)

        // Kept open after opening upwards, it still collapses back down.
        window.setFrame(low, display: false)
        controller.setPeeking(true, animated: false)
        controller.setCollapsed(false, animated: false)
        expect(window.frame.minY == visible.minY)
        controller.setCollapsed(true, animated: false)
        expect(window.frame == low)
        window.close()
    }

    func titleBarButtonAndMenuToggle() throws {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let window = try require(controller.window)
        controller.setTitleBarVisible(true, animated: false)
        let bar = controller.chrome.bar
        let button = bar.collapseButton
        expect(!button.isHidden && button.symbolName == "chevron.down")
        // Right of the close button, before the title.
        let close = try require(window.standardWindowButton(.closeButton))
        let buttonInWindow = button.convert(button.bounds, to: nil)
        expect(buttonInWindow.minX >= close.convert(close.bounds, to: nil).maxX)
        expect(buttonInWindow.maxX <= controller.chrome.titleField.convert(controller.chrome.titleField.bounds, to: nil).minX)
        let item = NSMenuItem(title: "", action: #selector(NoteWindowController.toggleCollapsed(_:)), keyEquivalent: "")
        expect(controller.validateMenuItem(item) && item.title == "Collapse Note")
        button.performClick(nil)
        expect(controller.isCollapsed && button.symbolName == "chevron.right")
        expect(controller.validateMenuItem(item) && item.title == "Expand Note")
        // Even open for a peek, a collapsed note's chevron points right.
        controller.setPeeking(true, animated: false)
        expect(button.symbolName == "chevron.right")
        controller.setCollapsed(false, animated: false)
        expect(button.symbolName == "chevron.down")
        // However narrow the note, the button stays put rather than moving into the ⋯ menu.
        window.setContentSize(NSSize(width: 150, height: 250))
        window.contentView?.layoutSubtreeIfNeeded()
        expect(!button.isHidden)
        window.close()
    }

    /// Like the pin, a collapsed note keeps a faint chevron where the collapse button is while
    /// the bar is hidden.
    func collapsedNoteKeepsAChevronBadge() throws {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let window = try require(controller.window)
        let chrome = controller.chrome
        controller.setTitleBarVisible(false, animated: false)
        expect(!chrome.isCollapseBadgeShowing)
        controller.setCollapsed(true, animated: false)
        expect(chrome.isCollapseBadgeShowing)
        // With the bar up, the real button takes its place.
        controller.setTitleBarVisible(true, animated: false)
        expect(!chrome.isCollapseBadgeShowing)
        controller.setTitleBarVisible(false, animated: false)
        expect(chrome.isCollapseBadgeShowing)
        // Down to its strip it sits on the strip; open for a peek without a title, the text
        // is right under it, so it sits on an island of the bar's color.
        expect(chrome.visibleIslandFrames.isEmpty)
        controller.setPeeking(true, animated: false)
        expect(chrome.isCollapseBadgeShowing && chrome.visibleIslandFrames.count == 1)
        chrome.layoutSubtreeIfNeeded()
        let island = chrome.visibleIslandFrames[0]
        expect(island.maxY < chrome.bounds.maxY && island.maxY >= chrome.bounds.maxY - 8)
        controller.setPeeking(false, animated: false)
        expect(chrome.isCollapseBadgeShowing && chrome.visibleIslandFrames.isEmpty)
        // With a title, it stays while open for a peek too, with no island.
        controller.setTitle("Trip")
        controller.setPeeking(true, animated: false)
        expect(chrome.isCollapseBadgeShowing && chrome.visibleIslandFrames.isEmpty)
        controller.setCollapsed(false, animated: false)
        expect(!chrome.isCollapseBadgeShowing)
        window.close()
    }

    /// Formatting that's on at the caret leaves a badge too, made the same way as the pin's
    /// and the chevron's: the button's own symbol.
    func activeFormattingKeepsABadge() throws {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let window = try require(controller.window)
        window.setContentSize(NSSize(width: 520, height: 300))
        window.contentView?.layoutSubtreeIfNeeded()
        let chrome = controller.chrome
        let bar = chrome.bar
        let bold = bar.button(.bold), italic = bar.button(.italic)
        controller.setTitle("Plans")
        app.type("plain ", into: controller.textView)
        controller.setTitleBarVisible(false, animated: false)
        expect(!chrome.isBadgeShowing(for: bold))
        // ⌘B with nothing selected: what's typed next will be bold.
        controller.textView.toggleBold(nil)
        expect(bold.isActive && chrome.isBadgeShowing(for: bold) && !chrome.isBadgeShowing(for: italic))
        app.type("strong", into: controller.textView)
        expect(chrome.isBadgeShowing(for: bold))
        controller.textView.setSelectedRange(NSRange(location: 1, length: 0))
        expect(!chrome.isBadgeShowing(for: bold))
        controller.textView.setSelectedRange(NSRange(location: 8, length: 0))
        expect(chrome.isBadgeShowing(for: bold))
        // The real button takes its place while the bar is up.
        controller.setTitleBarVisible(true, animated: false)
        expect(!chrome.isBadgeShowing(for: bold))
        controller.setTitleBarVisible(false, animated: false)
        // Pinned too: every badge is its button's own image, in the same faint tint.
        controller.togglePinned(nil)
        expect(chrome.isBadgeShowing(for: bar.pinButton))
        let badges = chrome.subviews.compactMap { $0 as? BadgeView }.filter { !$0.isHidden }
        expect(badges.count == 2)
        expect(Set(badges.map(\.alphaValue)).count == 1 && badges.allSatisfy { $0.fill == nil })
        expect(badges.contains { $0.image === bold.image } && badges.contains { $0.image === bar.pinButton.image })
        // Each badge sits right over its button.
        expect(badges.allSatisfy { badge in [bold, bar.pinButton].contains { chrome.convert($0.frame, from: bar) == badge.frame } })
        // Without a title they sit on islands: one for the bold badge, another for the pin.
        expect(chrome.visibleIslandFrames.isEmpty)
        controller.setTitle("")
        expect(chrome.isBadgeShowing(for: bold) && chrome.isBadgeShowing(for: bar.pinButton))
        expect(chrome.visibleIslandFrames.count == 2)
        // Bold and italic side by side share one.
        controller.textView.toggleItalic(nil)
        expect(chrome.isBadgeShowing(for: italic) && chrome.visibleIslandFrames.count == 2)
        // The bar up, the islands go with the badges.
        controller.setTitleBarVisible(true, animated: false)
        expect(chrome.visibleIslandFrames.isEmpty)
        window.close()
    }

    /// The highlighter, while on, sits on its highlight's color, in the bar and as a badge.
    func highlighterShowsItsColor() throws {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let window = try require(controller.window)
        window.setContentSize(NSSize(width: 520, height: 300))
        window.contentView?.layoutSubtreeIfNeeded()
        let chrome = controller.chrome, button = chrome.bar.button(.highlight)
        let saved = NoteTextView.highlightColor
        defer { NoteTextView.highlightColor = saved }
        NoteTextView.highlightColor = .green
        controller.setTitleBarVisible(true, animated: false)
        expect(button.activeFill == nil)
        controller.textView.toggleHighlight(nil)
        expect(button.isActive && button.activeFill == HighlightColor.green.fill)
        app.type("lit", into: controller.textView)
        // A selection of pink highlighting shows pink.
        controller.textView.setSelectedRange(NSRange(location: 0, length: 3))
        let pink = NSMenuItem(title: "", action: nil, keyEquivalent: "")
        pink.representedObject = "pink"
        controller.textView.setHighlightColor(pink)
        expect(button.activeFill == HighlightColor.pink.fill)
        // Hidden, its badge (on an island, with no title) sits on the same color.
        controller.setTitleBarVisible(false, animated: false)
        expect(chrome.isBadgeShowing(for: button))
        let badge = try require(chrome.subviews.compactMap { $0 as? BadgeView }.first { !$0.isHidden && $0.image === button.image })
        expect(badge.fill == HighlightColor.pink.fill && chrome.visibleIslandFrames.count == 1)
        // Off again, no color.
        controller.textView.setSelectedRange(NSRange(location: 3, length: 0))
        controller.textView.toggleHighlight(nil)
        expect(button.activeFill == nil && !chrome.isBadgeShowing(for: button))
        window.close()
    }

    /// A collapsed note opening under a pointer at its top edge grows downward, and its
    /// tracking areas briefly lag, sending exits for a pointer still over the bar. Those are
    /// ignored, so the bar doesn't flash off and on.
    func staleExitsDontHideTheBar() {
        let bounds = NSRect(x: 0, y: 0, width: 240, height: 300)
        let bar = NSRect(x: 0, y: 270, width: 240, height: 30)
        let atTop = NSPoint(x: 100, y: 290)
        expect(NoteChromeView.mouseExitIsStale(zone: "bar", pointer: atTop, bounds: bounds, barFrame: bar))
        expect(NoteChromeView.mouseExitIsStale(zone: "all", pointer: atTop, bounds: bounds, barFrame: bar))
        // Really gone: below the bar, or off the note.
        expect(!NoteChromeView.mouseExitIsStale(zone: "bar", pointer: NSPoint(x: 100, y: 200), bounds: bounds, barFrame: bar))
        expect(!NoteChromeView.mouseExitIsStale(zone: "all", pointer: NSPoint(x: 100, y: 310), bounds: bounds, barFrame: bar))
    }

    func collapsedStateRoundTrips() throws {
        let note = Note(version1: Note(text: "x", collapsedToBar: true))
        let decoded = try JSONDecoder().decode(Note.self, from: JSONEncoder().encode(note))
        expect(decoded.collapsedToBar)
        let plain = try JSONEncoder().encode(Note(version1: Note(text: "x")))
        expect(!(String(data: plain, encoding: .utf8) ?? "").contains("collapsedToBar"))
        let decodedPlain = try JSONDecoder().decode(Note.self, from: plain)
        expect(!decodedPlain.collapsedToBar)
    }
}

@MainActor
let collapseChecks: [(String, () throws -> Void)] = [
    ("CollapseTests.collapsingKeepsTheTopEdgeAndIsRemembered", { try CollapseTests().collapsingKeepsTheTopEdgeAndIsRemembered() }),
    ("CollapseTests.peekingOpensAndShuts", { try CollapseTests().peekingOpensAndShuts() }),
    ("CollapseTests.opensUpwardsNearTheBottomOfTheScreen", { try CollapseTests().opensUpwardsNearTheBottomOfTheScreen() }),
    ("CollapseTests.titleBarButtonAndMenuToggle", { try CollapseTests().titleBarButtonAndMenuToggle() }),
    ("CollapseTests.collapsedNoteKeepsAChevronBadge", { try CollapseTests().collapsedNoteKeepsAChevronBadge() }),
    ("CollapseTests.activeFormattingKeepsABadge", { try CollapseTests().activeFormattingKeepsABadge() }),
    ("CollapseTests.highlighterShowsItsColor", { try CollapseTests().highlighterShowsItsColor() }),
    ("CollapseTests.staleExitsDontHideTheBar", { CollapseTests().staleExitsDontHideTheBar() }),
    ("CollapseTests.collapsedStateRoundTrips", { try CollapseTests().collapsedStateRoundTrips() }),
]
