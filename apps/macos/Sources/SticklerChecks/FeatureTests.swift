import AppKit
@testable import SticklerCore
@testable import SticklerKit

extension Editor {
    func load(_ text: String) {
        view.setContent(NoteDocument.attributedString(text: text, bold: [], italic: []))
    }
}

/// Bold, italic and code: text can be bold and italic at once, but code is never either.
@MainActor
struct CodeFormattingTests {
    func boldTurnsInlineCodeBackIntoText() {
        let e = Editor()
        e.load("a `code` b")
        e.select(0, 10)
        e.event { e.view.toggleBold(nil) }
        expect(e.text == "a code b" && e.view.boldSpans == [Span(0, 8)])
        expect(e.view.selectedRange() == NSRange(location: 0, length: 8))
        e.event { e.view.toggleBold(nil) }
        expect(e.view.boldSpans.isEmpty)
        // Just the code selected.
        e.load("a `code` b")
        e.select(3, 4)
        expect(e.view.canStyleSelection)
        e.event { e.view.toggleBold(nil) }
        expect(e.text == "a code b" && e.view.boldSpans == [Span(2, 4)])
        // Code blocks are left alone.
        e.load("```\nx\n```")
        e.select(4, 1)
        expect(!e.view.canStyleSelection)
    }

    func boldWithTheCaretInCodeStepsOutOfIt() {
        let e = Editor()
        e.load("a `code` b")
        // At the end of the code: past its closing backtick.
        e.select(7)
        e.event { e.view.toggleBold(nil) }
        expect(e.caret == 8 && e.text == "a `code` b")
        e.type("X")
        expect(e.text == "a `code`X b" && e.view.boldSpans == [Span(8, 1)])
        // In the middle, past it too; at its start, before it.
        e.load("a `code` b")
        e.select(5)
        e.event { e.view.toggleBold(nil) }
        expect(e.text == "a `code` b" && e.caret == 8)
        e.select(3)
        e.event { e.view.toggleItalic(nil) }
        expect(e.caret == 2 && e.view.typingAttributes[.stItalic] != nil)
    }

    func codeNeverKeepsFormatting() {
        let e = Editor()
        // Bold flags under backticks are dropped, so taking the backticks away leaves plain text.
        e.view.setContent(NoteDocument.attributedString(text: "x `ab` y", bold: [Span(0, 8)], italic: []))
        expect(e.view.boldSpans == [Span(0, 2), Span(6, 2)])
        e.select(2, 1)
        e.backspace()
        e.select(4, 1)
        e.backspace()
        expect(e.text == "x ab y" && e.view.boldSpans == [Span(0, 2), Span(4, 2)])
        // Typing bold into a pair of backticks types plain code.
        let f = Editor()
        f.event { f.view.toggleBold(nil) }
        f.type("`")
        f.type("z")
        expect(f.text == "`z`" && f.view.boldSpans.isEmpty)
    }

    func boldAndItalicCombine() {
        let e = Editor()
        e.load("both")
        e.select(0, 4)
        e.event { e.view.toggleBold(nil) }
        e.event { e.view.toggleItalic(nil) }
        let traits = (e.attribute(.font, at: 1) as! NSFont).fontDescriptor.symbolicTraits
        expect(traits.contains(.bold) && traits.contains(.italic))
    }

    func codeRemovesBoldAndItalic() {
        let e = Editor()
        e.load("make this code")
        e.select(0, 14)
        e.event { e.view.toggleBold(nil) }
        e.select(5, 4)
        e.event { e.view.toggleCode(nil) }
        expect(e.text == "make `this` code")
        expect(e.view.boldSpans == [Span(0, 5), Span(11, 5)])
        expect(e.view.selectedRange() == NSRange(location: 6, length: 4))
        expect(e.view.isSelectionCode)
        let font = e.attribute(.font, at: 7) as! NSFont
        expect(font.isFixedPitch && !font.fontDescriptor.symbolicTraits.contains(.bold))
        // Undo brings the bold back.
        e.undo.undo()
        expect(e.text == "make this code")
        expect(e.view.boldSpans == [Span(0, 14)])
    }

    func codeToggleUnwraps() {
        let e = Editor()
        e.load("x `y` z")
        e.select(3, 1)
        e.event { e.view.toggleCode(nil) }
        expect(e.text == "x y z")
        // A caret inside the span works too.
        e.load("x `yy` z")
        e.select(4, 0)
        e.event { e.view.toggleCode(nil) }
        expect(e.text == "x yy z")
    }

    func codeAbsorbsOverlappingSpans() {
        let e = Editor()
        e.load("a `b` c")
        e.select(0, 7)
        e.event { e.view.toggleCode(nil) }
        expect(e.text == "`a b c`")
    }

    func codeWithCaretInsertsPair() {
        let e = Editor()
        e.load("x ")
        e.select(2)
        e.event { e.view.toggleCode(nil) }
        expect(e.text == "x ``")
        expect(e.caret == 3)
        e.type("`")  // steps over the closer
        expect(e.text == "x ``")
        expect(e.caret == 4)
    }

    /// A code block is a text style, not code formatting: Code isn't on in one, and does nothing there.
    func codeIsOffAndDisabledInAFencedBlock() {
        let e = Editor()
        e.load("before\n```\nlet x\n```")
        e.select(13)
        expect(!e.view.isSelectionCode && !e.view.canStyleSelection)
        let item = NSMenuItem(title: "Code", action: #selector(NoteTextView.toggleCode(_:)), keyEquivalent: "")
        expect(!e.view.validateMenuItem(item))
        e.event { e.view.toggleCode(nil) }
        expect(e.text == "before\n```\nlet x\n```")
    }

    func typingInCodeIsNeverBold() {
        let e = Editor()
        e.load("`ab`")
        e.select(2)
        var attrs = e.view.typingAttributes
        attrs[.stBold] = true
        attrs[.stInlineCode] = true
        e.view.typingAttributes = attrs
        expect(e.view.typingAttributes[.stBold] == nil)
    }
}

/// Line styles kept beside the text (specs/features/formatting.md, "Markdown characters").
@MainActor
struct LineStyleTests {
    func typedMarkdownCharactersAreThrownAway() {
        for (typed, style) in [("- ", NoteTextView.TextStyle.bullet), ("* ", .bullet), ("-[", .checklist), ("> ", .quote), ("### ", .h3)] {
            let e = Editor()
            e.type(typed)
            expect(e.view.string == "" && e.view.currentTextStyle == style)
            e.type("x")
            expect(e.view.string == "x" && e.view.currentTextStyle == style)
        }
    }

    func literalMarkdownCharactersStayTextWhenSaved() throws {
        let e = Editor()
        e.type("# ")
        e.undo.undo()
        e.select(2)
        e.type("not a heading\n1. one")
        let note = try NoteStore.decoder.decode(Note.self, from: NoteStore.encoder.encode(e.view.savedContent))
        expect(note.text == "# not a heading\none")
        expect(note.styles.map(\.style) == ["numbered"] && note.styles.first?.line == 1)
        let f = Editor()
        f.view.setContent(NoteDocument.attributedString(note))
        expect(f.view.string == "# not a heading\none" && f.numlistLabels == ["1."])
        f.select(0)
        expect(f.view.currentTextStyle == .body)
    }

    func undoAfterATriggerPutsTheCharactersBackAsText() {
        let e = Editor()
        e.type("- ")
        e.undo.undo()
        expect(e.view.string == "- " && e.view.currentTextStyle == .body)
        e.select(2)
        e.type("x")
        expect(e.view.string == "- x" && e.view.currentTextStyle == .body)
    }

    func anEmptyLastItemKeepsItsMarker() {
        let e = Editor()
        e.type("* a\n")
        expect(e.view.string == "a\n" && e.text == "• a\n• ")
        expect(e.view.v1Content.text == "• a\n• ")
        // Its text comes after its marker.
        e.type("b")
        expect(e.view.string == "a\nb" && e.text == "• a\n• b")
    }

    /// Backspace at the start of a line joins it to the line above, which keeps its style, even when it's empty.
    func backspaceKeepsTheStyleOfTheLineAbove() {
        for (text, caret, joined) in [("• a\n• \nb", 7, "• a\n• b"), ("## \nb", 4, "## b"), ("> a\n[x] b", 4, "> ab")] {
            let e = Editor()
            e.load(text)
            e.select(caret)
            e.event { e.backspace() }
            // ("[x] b" lost its box first, as Backspace at an item's start does, so it's joined as body text.)
            if text.hasPrefix("> ") { e.event { e.backspace() } }
            expect(e.text == joined)
            e.undo.undo()
            if text.hasPrefix("> ") { e.undo.undo() }
            expect(e.text == text)
        }
    }

    func findDoesntSeeMarkers() {
        let e = Editor()
        e.load("• one\n[x] two\n> three\n## four\n")
        e.type("1. five")
        expect(e.view.string == "one\ntwo\nthree\nfour\nfive")
        // Find needs the window and scroll view its bar goes in.
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 320, height: 400), styleMask: [.titled], backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        let scroll = NSScrollView(frame: e.view.frame)
        scroll.documentView = e.view
        window.contentView = scroll
        // Each search string is set as Use Selection for Find sets it, from a selection in a scratch text view; the
        // user's own search string, on the find pasteboard, is put back after.
        let pb = NSPasteboard(name: .find)
        let saved = pb.string(forType: .string)
        defer { pb.clearContents(); if let saved { pb.setString(saved, forType: .string) } }
        let scratch = NSTextView()
        scratch.usesFindBar = true
        func act(_ view: NSTextView, _ action: NSTextFinder.Action) {
            let item = NSMenuItem()
            item.tag = action.rawValue
            view.performTextFinderAction(item)
        }
        func findNext(_ text: String) -> NSRange {
            scratch.string = text
            scratch.setSelectedRange(NSRange(location: 0, length: (text as NSString).length))
            act(scratch, .setSearchString)
            e.select(0)
            e.event { act(e.view, .nextMatch) }
            return e.view.selectedRange()
        }
        expect(findNext("two") == NSRange(location: 4, length: 3))
        expect(findNext("five") == NSRange(location: 19, length: 4))
        // Markers and heading marks aren't in the text, so they're never found.
        for marks in ["•", "[x]", "> ", "##", "1."] { expect(findNext(marks).length == 0) }
    }
}

@MainActor
struct HeadingTests {
    func headingLevelsApplyAndToggle() {
        let e = Editor()
        e.load("Hello\nworld")
        e.select(2)
        e.event { e.view.applyHeading(level: 1) }
        expect(e.text == "# Hello\nworld")
        expect(e.caret == 4)
        let font = e.attribute(.font, at: 3) as! NSFont
        expect(font.pointSize == 21 && font.fontDescriptor.symbolicTraits.contains(.bold))
        // The marks aren't in the text: the style is kept beside it.
        expect(e.view.string == "Hello\nworld")
        expect(e.view.currentHeadingLevel == 1)
        e.event { e.view.applyHeading(level: 2) }
        expect(e.text == "## Hello\nworld")
        e.event { e.view.applyHeading(level: 2) }   // same level again: back to body text
        expect(e.text == "Hello\nworld")
        let body = e.attribute(.font, at: 1) as! NSFont
        expect(body.pointSize == 14)
    }

    func headingsHaveNoMarksInTheirText() {
        let e = Editor()
        e.load("## Title\nbody")
        expect(e.view.string == "Title\nbody")
        let layout = e.view.layoutManager!
        layout.ensureLayout(for: e.view.textContainer!)
        // The text starts where body text does.
        let title = layout.location(forGlyphAt: layout.glyphIndexForCharacter(at: 0)).x
        let body = layout.location(forGlyphAt: layout.glyphIndexForCharacter(at: 6)).x
        expect(abs(title - body) < 0.5)
    }

    func typingHashesStillMakesAHeading() {
        let e = Editor()
        e.type("## Title")
        expect(e.text == "## Title")
        expect(e.view.currentHeadingLevel == 2)
        expect(e.view.string == "Title")
        // At the start of a heading's text, typed marks set its level.
        // Typed in front of a line's text, they make it a heading (not a tag).
        let body = Editor()
        body.load("Title")
        body.select(0)
        body.type("## ")
        expect(body.text == "## Title")
        expect(body.caret == 3)
        e.select(3)
        e.type("# ")
        expect(e.text == "# Title")
        expect(e.caret == 2)
        e.type("### ")
        expect(e.text == "### Title")
        expect(e.caret == 4)
        // Six levels; a seventh "#" is just text.
        let six = Editor()
        six.type("###### Six")
        expect(six.view.currentHeadingLevel == 6 && six.view.currentTextStyle == .h6)
        let seven = Editor()
        seven.type("####### Seven")
        expect(seven.view.currentHeadingLevel == 0 && seven.text == "####### Seven")
    }

    func caretStaysOutOfHeadingMarks() {
        let e = Editor()
        e.load("ab\n## Title")
        e.select(3)
        expect(e.caret == 6)
        e.select(4)
        expect(e.caret == 6)
        e.press(#selector(NSResponder.moveLeft(_:)))
        expect(e.caret == 2)
        e.press(#selector(NSResponder.moveRight(_:)))
        expect(e.caret == 6)
    }

    func backspaceAtHeadingStartMakesBodyText() {
        let e = Editor()
        e.load("ab\n## Title")
        e.select(6)
        e.backspace()
        expect(e.text == "ab\nTitle")
        expect(e.caret == 3)
        e.backspace()
        expect(e.text == "abTitle")
    }

    func forwardDeleteJoinsAHeadingWithoutMarks() {
        let e = Editor()
        e.load("ab\n# Title")
        e.select(2)
        e.press(#selector(NSResponder.deleteForward(_:)))
        expect(e.text == "abTitle")
    }

    func copiedHeadingKeepsItsMarks() {
        let e = Editor()
        e.load("ab\n## Title\nbody")
        // From the start of the heading's text to its end: the marks go too.
        e.select(6, 5)
        expect(NoteDocument.markedUp(e.view.selectedFragment).string == "## Title")
        e.select(6, 10)
        expect(NoteDocument.markedUp(e.view.selectedFragment).string == "## Title\nbody")
        // Part of the heading's text is just text.
        e.select(6, 3)
        expect(NoteDocument.markedUp(e.view.selectedFragment).string == "Tit")
        // Pasted back as Markdown, it's a heading again.
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        e.select(6, 5)
        pb.clearContents()
        _ = e.view.writeSelection(to: pb, types: [.string])
        expect(pb.string(forType: .string) == "## Title")
        let f = Editor()
        f.load("x\n")
        f.select(2)
        f.event { _ = f.view.readSelection(from: pb, type: .string) }
        expect(f.text == "x\n## Title")
        expect(f.view.string == "x\nTitle")
    }

    func undoAfterTypedMarksKeepsThemAsText() {
        let e = Editor()
        e.type("# ")
        expect(e.view.string == "" && e.view.currentHeadingLevel == 1)
        e.undo.undo()
        // The marks are back as text, and the line is body text.
        expect(e.view.string == "# " && e.view.currentHeadingLevel == 0)
        e.select(2)
        e.type("Literal")
        expect(e.view.string == "# Literal" && e.view.currentHeadingLevel == 0)
    }

    func plainCopyLeavesHeadingMarksOut() {
        let e = Editor()
        e.load("## Title\nbody")
        e.select(0, e.text.utf16.count)
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        e.view.plainCopy(to: pb)
        expect(pb.string(forType: .string) == "Title\nbody")
    }

    func anEmptyLastHeadingKeepsItsStyle() {
        let e = Editor()
        e.load("Top\n")
        e.select(4)
        e.type("## ")
        expect(e.view.string == "Top\n" && e.view.currentHeadingLevel == 2)
        expect(e.text == "Top\n## ")
        e.type("Next")
        expect(e.text == "Top\n## Next")
        // Emptied again, it's still a heading.
        for _ in 0..<4 { e.backspace() }
        expect(e.view.currentHeadingLevel == 2)
        e.backspace()
        expect(e.view.currentHeadingLevel == 0 && e.text == "Top\n")
    }

    func headingReplacesListMarker() {
        let e = Editor()
        e.load("• item")
        e.select(4)
        e.event { e.view.applyHeading(level: 3) }
        expect(e.text == "### item")
        e.event { e.view.applyHeading(level: 0) }
        expect(e.text == "item")
    }

    func typedHashMakesHeading() {
        let e = Editor()
        e.type("## Plan")
        let font = e.attribute(.font, at: 4) as! NSFont
        expect(font.pointSize == 18)
        expect(e.view.currentHeadingLevel == 2)
    }

    func hashInCodeBlockIsNotHeading() {
        let e = Editor()
        e.load("```\n# comment\n```")
        let font = e.attribute(.font, at: 6) as! NSFont
        expect(font.isFixedPitch && font.pointSize < 14)
        e.select(6)
        expect(e.view.currentHeadingLevel == 0)
    }

    func titleIgnoresHeadingMarks() {
        expect(Note(version1: Note(text: "# Groceries\nmilk")).title == "Groceries")
        expect(Note(version1: Note(text: "#hashtag")).title == "#hashtag")
        let titled = Note(version1: Note(text: "milk\neggs", customTitle: "Shopping"))
        expect(titled.title == "Shopping")
        expect(titled.previewText == "milk  eggs")
    }
}

@MainActor
struct StyleTests {
    func fontFamiliesDiffer() {
        let sans = NoteStyle(fontSize: 14)
        let serif = NoteStyle(fontSize: 14, family: .serif)
        let mono = NoteStyle(fontSize: 14, family: .mono)
        expect(serif.regular.fontName != sans.regular.fontName)
        expect(mono.regular.isFixedPitch)
        expect(!sans.regular.isFixedPitch)
        expect(serif.bold.fontDescriptor.symbolicTraits.contains(.bold))
        expect(mono.italic.fontDescriptor.symbolicTraits.contains(.italic))
    }

    func legacyFloatingDecodesAsPinned() throws {
        let json = #"{"id":"5A1F1D7E-2E58-4D7B-9E3B-6C1C8C3A9B10","text":"hi","floating":true}"#
        let note = try JSONDecoder().decode(Note.self, from: Data(json.utf8))
        expect(note.pinned)
        expect(note.color == .yellow && note.font == .sans && note.customTitle.isEmpty)
        let encoder = JSONEncoder()
        let roundTrip = try JSONDecoder().decode(Note.self, from: encoder.encode(
            Note(version1: Note(text: "x", pinned: true, color: .sage, font: .serif, customTitle: "T"))))
        expect(roundTrip.pinned && roundTrip.color == .sage && roundTrip.font == .serif)
        expect(roundTrip.customTitle == "T")
    }
}

@MainActor
struct NoteChromeTests {
    let app = AppTests()

    func toolbarAlwaysLeavesRoomToDrag() {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let window = controller.window!
        controller.setTitleBarVisible(true, animated: false)
        let bar = controller.chrome.bar
        var hiddenCounts: [Int] = []
        for width in stride(from: 150, through: 600, by: 10) {
            window.setContentSize(NSSize(width: CGFloat(width), height: 250))
            window.contentView?.layoutSubtreeIfNeeded()
            expect(bar.dragRegion.width >= NoteTitleBar.minimumDragWidth)
            expect(!bar.collapseButton.isHidden && bar.collapseButton.frame.maxX <= bar.dragRegion.minX)
            expect(bar.pinButton.frame.maxX <= bar.bounds.maxX && bar.pinButton.frame.maxX > bar.bounds.maxX - 10)
            let visible = bar.visibleItems.map { bar.button($0).frame }
            let fixed = bar.archiveButton.isHidden ? bar.moreButton : bar.archiveButton
            expect(visible.allSatisfy { $0.minX >= bar.dragRegion.maxX && $0.maxX <= fixed.frame.minX })
            if !bar.archiveButton.isHidden { expect(bar.archiveButton.frame.maxX <= bar.moreButton.frame.minX) }
            hiddenCounts.append(bar.hiddenItems.count)
        }
        expect(hiddenCounts.first == NoteTitleBar.Item.allCases.count)
        expect(hiddenCounts.last == 0)
        expect(hiddenCounts == hiddenCounts.sorted(by: >))
        // The color button is the last to go. (The collapse chevron sits by the close button
        // and never goes.)
        window.setContentSize(NSSize(width: 180, height: 250))
        window.contentView?.layoutSubtreeIfNeeded()
        expect(bar.visibleItems == [.color])
        expect(bar.archiveButton.isHidden)
        // Then the archive button, before the rest.
        window.setContentSize(NSSize(width: 204, height: 250))
        window.contentView?.layoutSubtreeIfNeeded()
        expect(bar.visibleItems == [.color] && !bar.archiveButton.isHidden)
        // Whatever is hidden shows up in the ⋯ menu.
        let more = controller.moreMenu(hidden: bar.hiddenItems)
        expect(more.items.contains { $0.title == "Bold" })
        expect(more.items.contains { $0.title == "Set Title…" })
        expect(!more.items.contains { $0.title == "Color" })
    }

    func undoButtonUndoesTheLatestChange() {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        controller.setTitleBarVisible(true, animated: false)
        let undo = controller.chrome.bar.button(.undo)
        let manager = try! require(controller.window?.undoManager)
        manager.groupsByEvent = false
        expect(!undo.isEnabled)
        manager.beginUndoGrouping()
        controller.textView.insertText("typed", replacementRange: NSRange(location: NSNotFound, length: 0))
        manager.endUndoGrouping()
        expect(undo.isEnabled)
        expect(undo.toolTip == "Undo Typing")
        undo.performClick(nil)
        expect(controller.textView.string == "")
        expect(!undo.isEnabled)
    }

    func commandWClosesWithBarHidden() {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        controller.textView.insertText("keep me", replacementRange: NSRange(location: 0, length: 0))
        let window = controller.window!
        expect(!controller.isTitleBarVisible)
        let close = NSMenuItem(title: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        expect(window.validateMenuItem(close))
        window.performClose(nil)
        expect(!window.isVisible)
        expect(!notes.hasOpenNotes)
        expect(notes.store.note(controller.note.id)?.state == .active)
    }

    func pinningFloatsAndLeavesABadge() {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let chrome = controller.chrome
        expect(!chrome.isBadgeShowing(for: chrome.bar.pinButton))
        controller.togglePinned(nil)
        expect(controller.window?.level == .floating)
        let badge = chrome.subviews.compactMap { $0 as? BadgeView }.first { !$0.isHidden && $0.image === chrome.bar.pinButton.image }
        expect(badge != nil && chrome.isBadgeShowing(for: chrome.bar.pinButton))
        controller.setTitleBarVisible(true, animated: false)
        expect(!chrome.isBadgeShowing(for: chrome.bar.pinButton))  // the bar's own pin button takes over
        expect(controller.chrome.bar.pinButton.isActive)
        controller.setTitleBarVisible(false, animated: false)
        expect(chrome.isBadgeShowing(for: chrome.bar.pinButton) && (badge?.alphaValue ?? 0) > 0)
        controller.togglePinned(nil)
        expect(badge?.isHidden == true && controller.window?.level == .normal)
    }

    func colorFontAndTitlePersist() {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        app.type("milk", into: controller.textView)
        controller.setColor(.mint)
        expect(controller.window?.backgroundColor == NotePalette.of(.mint).paper)
        controller.setFont(.serif)
        expect(controller.textView.style.family == .serif)
        let scroll = controller.textView.enclosingScrollView!
        let fullHeight = controller.chrome.bounds.height
        expect(scroll.frame.height == fullHeight)
        controller.setTitle("  Groceries ")
        expect(controller.chrome.titleField.stringValue == "Groceries")
        expect(!controller.chrome.titleField.isHidden)
        expect(controller.chrome.titleField.frame.width >= NoteTitleBar.minimumDragWidth - 4)
        expect(scroll.frame.height < fullHeight)  // the title gets its own strip above the text
        expect(controller.window?.title == "Groceries")
        notes.saveAll()

        let saved = app.savedNote(controller.note.id)
        expect(saved?.color == .mint)
        expect(saved?.font == .serif)
        expect(saved?.customTitle == "Groceries")
        expect(saved?.title == "Groceries")

        let reopened = NoteWindowController(note: saved!, store: notes.store)
        expect(reopened.textView.style.family == .serif)
        expect(reopened.window?.backgroundColor == NotePalette.of(.mint).paper)
        expect(reopened.chrome.titleField.stringValue == "Groceries")
        controller.setTitle("")
        expect(controller.chrome.titleField.isHidden)
        expect(scroll.frame.height == fullHeight)
    }

    /// The live title is read from the top of the note, going further down past lines of tags.
    func liveTitleLooksPastTagsAtTheTop() {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let tags = String(repeating: "#todo #later\n", count: 300)
        let controller = NoteWindowController(note: Note(version1: Note(text: tags + "## Real title\nbody")), store: notes.store)
        expect(controller.liveTitle == "Real title")
        let onlyTags = NoteWindowController(note: Note(version1: Note(text: tags)), store: notes.store)
        expect(onlyTags.liveTitle == Note(version1: Note(text: tags)).title)
    }

    /// A link opens an archived note where it is, in the archive.
    func openingByIDOpensArchivedNote() {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        app.type("keep me", into: controller.textView)
        let id = controller.note.id
        notes.archive([id])
        expect(!notes.hasOpenNotes)
        expect(notes.store.note(id)?.isArchived == true)
        notes.open(id)
        expect(notes.store.note(id)?.isArchived == true)
        expect(notes.hasOpenNotes)
    }

    /// With a title, the whole title strip brings up the bar; without one, only the top edge.
    func titledNoteHotZoneCoversTitle() {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let chrome = controller.chrome
        expect(chrome.hotZone.height == chrome.hotZoneHeight)
        controller.setTitle("Groceries")
        expect(chrome.titleStripHeight > chrome.hotZoneHeight)
        expect(chrome.hotZone.height == chrome.titleStripHeight)
        // The text starts below the title, so none of it sits in the hot zone.
        expect(controller.textView.coveredTopHeight == 0)
        controller.setTitle("")
        expect(chrome.hotZone.height == chrome.hotZoneHeight)
    }
}

/// The Settings window's options, applied to new and open notes.
@MainActor
struct SettingsTests {
    let app = AppTests()
    let settings = Settings.shared

    /// Puts every setting back to its default.
    func reset() {
        settings.sansFamily = nil
        settings.serifFamily = nil
        settings.monoFamily = nil
        settings.codeFamily = nil
        settings.defaultFontSize = Note.defaultFontSize
        settings.defaultColor = .yellow
        settings.defaultFont = .sans
        settings.autoHideTitleBars = true
        settings.autoPairs = true
        settings.allowSpellcheck = true
        settings.smartChecklists = false
        settings.autoPairsOff = []
        settings.codeLineNumbers = true
        settings.defaultNoteSize = NoteWindowController.defaultSize
    }

    func newNotesUseDefaults() {
        defer { reset(); app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        settings.defaultFontSize = 18
        settings.defaultColor = .mint
        settings.defaultFont = .serif
        let controller = notes.newNote()
        expect(controller.note.color == .mint)
        expect(controller.textView.style.family == .serif)
        expect(controller.textView.style.fontSize == 18)
        // ⌘0 goes back to the default size, not the built-in one.
        controller.makeTextBigger(nil)
        controller.makeTextStandardSize(nil)
        expect(controller.textView.style.fontSize == 18)
        controller.window?.close()
    }

    func fontFamiliesFollowSettings() {
        defer { reset() }
        settings.sansFamily = "Helvetica Neue"
        settings.codeFamily = "Menlo"
        let style = NoteStyle(fontSize: 14, family: .sans)
        expect(style.regular.familyName == "Helvetica Neue")
        expect(style.bold.fontDescriptor.symbolicTraits.contains(.bold))
        expect(style.italic.fontDescriptor.symbolicTraits.contains(.italic))
        expect(style.monoFont(bold: false, italic: false).familyName == "Menlo")
        // Serif is untouched, and a family that isn't installed falls back to the system face.
        expect(NoteStyle(fontSize: 14, family: .serif).regular.familyName != "Helvetica Neue")
        settings.sansFamily = "No Such Family 123"
        expect(NoteStyle(fontSize: 14, family: .sans).regular.familyName == NSFont.systemFont(ofSize: 14).familyName)
    }

    func openNotesRestyleWhenFontsChange() {
        defer { reset(); app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        settings.sansFamily = "Helvetica Neue"
        controller.applySettings()
        expect(controller.textView.style.regular.familyName == "Helvetica Neue")
        expect((controller.textView.typingAttributes[.font] as? NSFont)?.familyName == "Helvetica Neue")
        controller.window?.close()
    }

    func titleBarCanStayUp() {
        defer { reset(); app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        expect(!controller.isTitleBarVisible)
        settings.autoHideTitleBars = false
        controller.applySettings()
        expect(controller.isTitleBarVisible)
        expect(controller.chrome.titleStripHeight > 0)
        controller.setTitleBarVisible(false, animated: false)
        expect(controller.isTitleBarVisible)
        settings.autoHideTitleBars = true
        controller.applySettings()
        expect(controller.chrome.titleStripHeight == 0)
        controller.window?.close()
    }

    func editingTogglesApply() {
        defer { reset(); app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        expect(controller.textView.autoPairsEnabled && controller.textView.isContinuousSpellCheckingEnabled)
        settings.autoPairs = false
        settings.allowSpellcheck = false
        controller.applySettings()
        expect(!controller.textView.autoPairsEnabled)
        expect(!controller.textView.isContinuousSpellCheckingEnabled)
        controller.window?.close()
    }

    func newNotesUseDefaultSize() {
        defer { reset(); app.cleanUp() }
        expect(settings.defaultNoteSize == NoteWindowController.defaultSize)
        let notes = app.makeNotes()
        notes.store.load()
        settings.defaultNoteWidth = 310
        settings.defaultNoteHeight = 480
        let controller = notes.newNote()
        expect(controller.window?.frame.size == NSSize(width: 310, height: 480))
        expect(notes.store.notes[controller.note.id]?.frame?.size == NSSize(width: 310, height: 480))
        // Sizes are whole points, no smaller than a note can be, and never larger than the screen.
        settings.defaultNoteSize = NSSize(width: 10, height: 99_999)
        expect(settings.defaultNoteWidth == Settings.noteWidthRange.lowerBound)
        expect(settings.defaultNoteHeight == Settings.noteHeightRange.upperBound)
        settings.defaultNoteWidth = 250.6
        expect(settings.defaultNoteWidth == 251)
        settings.defaultNoteWidth = .nan
        expect(settings.defaultNoteWidth == Double(NoteWindowController.defaultSize.width))
        let tall = notes.newNote()
        if let window = tall.window, let visible = window.screen?.visibleFrame {
            expect(window.frame.height <= visible.height)
            expect(visible.contains(window.frame))
        }
        tall.window?.close()
        controller.window?.close()
    }

    func sizingNoteSetsDefaultSize() {
        defer { reset(); NoteSizeWindowController.shared.window?.orderOut(nil) }
        settings.defaultNoteSize = NSSize(width: 300, height: 260)
        let sizer = NoteSizeWindowController.shared
        sizer.show()
        guard let window = sizer.window else { return expect(false) }
        expect(window.isVisible)
        expect(window.contentRect(forFrameRect: window.frame).size == NSSize(width: 300, height: 260))
        // Resizing it sets the size, in whole points.
        window.setContentSize(NSSize(width: 511.8, height: 333))
        expect(settings.defaultNoteSize == NSSize(width: 512, height: 333))
        // A size typed into Settings resizes it, keeping its top edge.
        let top = window.frame.maxY
        settings.defaultNoteHeight = 400
        let t0 = Date()
        while window.contentRect(forFrameRect: window.frame).height != 400, Date().timeIntervalSince(t0) < 2 { app.wait(0.02) }
        expect(window.contentRect(forFrameRect: window.frame).size == NSSize(width: 512, height: 400))
        expect(window.frame.maxY == top)
        expect(settings.defaultNoteSize == NSSize(width: 512, height: 400))
        // It can't be made smaller than a note can.
        window.setContentSize(NSSize(width: 20, height: 20))
        expect(settings.defaultNoteWidth >= Settings.noteWidthRange.lowerBound)
        expect(settings.defaultNoteHeight >= Settings.noteHeightRange.lowerBound)
        // Done puts it away.
        sizer.done(nil)
        expect(!window.isVisible)
    }
}

/// Where ⌘N puts a new note.
@MainActor
struct PlacementTests {
    let app = AppTests()
    let screen = NSRect(x: 0, y: 0, width: 1440, height: 900)
    let size = NSSize(width: 280, height: 250)

    func emptyScreenUsesPreferredSpot() {
        let spot = NotesController.freeSpot(for: size, near: NSPoint(x: 300, y: 400), in: screen, avoiding: [])
        expect(spot.origin == NSPoint(x: 300, y: 400))
    }

    func newNoteAvoidsOthers() {
        let others = [NSRect(x: 300, y: 400, width: 280, height: 250), NSRect(x: 592, y: 400, width: 280, height: 250)]
        let spot = NotesController.freeSpot(for: size, near: NSPoint(x: 300, y: 400), in: screen, avoiding: others)
        expect(others.allSatisfy { !$0.intersects(spot) })
        expect(screen.contains(spot))
        // It lands snug beside one of them rather than somewhere far off.
        expect(hypot(spot.minX - 300, spot.minY - 400) < 600)
    }

    func fullScreenStillPlacesOnScreen() {
        var others: [NSRect] = []
        for x in stride(from: 0, to: 1440, by: 280) {
            for y in stride(from: 0, to: 900, by: 250) { others.append(NSRect(x: x, y: y, width: 280, height: 250)) }
        }
        let spot = NotesController.freeSpot(for: size, near: NSPoint(x: 2000, y: 2000), in: screen, avoiding: others)
        expect(screen.contains(spot))
    }

    func commandNDoesNotCoverFrontNote() {
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let first = notes.newNote()
        first.togglePinned(nil)
        let second = notes.newNote()
        expect(!first.window!.frame.intersects(second.window!.frame))
        first.window?.close()
        second.window?.close()
    }
}

/// Indented plain paragraphs that follow another paragraph get one thread line per level.
@MainActor
struct ThreadLineTests {
    func depths() {
        let e = Editor()
        e.load("Top\n\treply\n\t\tdeeper\n\t\t\n\tafter tabs\n\n\tafter blank\n\t• bullet\n\tunder bullet\n\t### head")
        let lm = e.view.layoutManager as! NoteLayoutManager
        let ns = e.view.string as NSString
        let depths = (0..<10).map { i -> Int in
            var loc = 0
            for _ in 0..<i { loc = NSMaxRange(ns.paragraphRange(for: NSRange(location: loc, length: 0))) }
            return lm.threadDepth(ofParagraph: ns.paragraphRange(for: NSRange(location: loc, length: 0)))
        }
        expect(depths == [0, 1, 2, 2, 1, 0, 0, 0, 1, 0])
    }
}

@MainActor
let featureChecks: [(String, () throws -> Void)] = [
    ("ThreadLineTests.depths", { ThreadLineTests().depths() }),
    ("CodeFormattingTests.boldTurnsInlineCodeBackIntoText", { CodeFormattingTests().boldTurnsInlineCodeBackIntoText() }),
    ("CodeFormattingTests.boldWithTheCaretInCodeStepsOutOfIt", { CodeFormattingTests().boldWithTheCaretInCodeStepsOutOfIt() }),
    ("CodeFormattingTests.codeNeverKeepsFormatting", { CodeFormattingTests().codeNeverKeepsFormatting() }),
    ("CodeFormattingTests.boldAndItalicCombine", { CodeFormattingTests().boldAndItalicCombine() }),
    ("CodeFormattingTests.codeRemovesBoldAndItalic", { CodeFormattingTests().codeRemovesBoldAndItalic() }),
    ("CodeFormattingTests.codeToggleUnwraps", { CodeFormattingTests().codeToggleUnwraps() }),
    ("CodeFormattingTests.codeAbsorbsOverlappingSpans", { CodeFormattingTests().codeAbsorbsOverlappingSpans() }),
    ("CodeFormattingTests.codeWithCaretInsertsPair", { CodeFormattingTests().codeWithCaretInsertsPair() }),
    ("CodeFormattingTests.codeIsOffAndDisabledInAFencedBlock", { CodeFormattingTests().codeIsOffAndDisabledInAFencedBlock() }),
    ("CodeFormattingTests.typingInCodeIsNeverBold", { CodeFormattingTests().typingInCodeIsNeverBold() }),
    ("HeadingTests.headingLevelsApplyAndToggle", { HeadingTests().headingLevelsApplyAndToggle() }),
    ("HeadingTests.headingReplacesListMarker", { HeadingTests().headingReplacesListMarker() }),
    ("LineStyleTests.typedMarkdownCharactersAreThrownAway", { LineStyleTests().typedMarkdownCharactersAreThrownAway() }),
    ("LineStyleTests.literalMarkdownCharactersStayTextWhenSaved", { try LineStyleTests().literalMarkdownCharactersStayTextWhenSaved() }),
    ("LineStyleTests.undoAfterATriggerPutsTheCharactersBackAsText", { LineStyleTests().undoAfterATriggerPutsTheCharactersBackAsText() }),
    ("LineStyleTests.anEmptyLastItemKeepsItsMarker", { LineStyleTests().anEmptyLastItemKeepsItsMarker() }),
    ("LineStyleTests.backspaceKeepsTheStyleOfTheLineAbove", { LineStyleTests().backspaceKeepsTheStyleOfTheLineAbove() }),
    ("LineStyleTests.findDoesntSeeMarkers", { LineStyleTests().findDoesntSeeMarkers() }),
    ("HeadingTests.undoAfterTypedMarksKeepsThemAsText", { HeadingTests().undoAfterTypedMarksKeepsThemAsText() }),
    ("HeadingTests.plainCopyLeavesHeadingMarksOut", { HeadingTests().plainCopyLeavesHeadingMarksOut() }),
    ("HeadingTests.anEmptyLastHeadingKeepsItsStyle", { HeadingTests().anEmptyLastHeadingKeepsItsStyle() }),
    ("HeadingTests.headingsHaveNoMarksInTheirText", { HeadingTests().headingsHaveNoMarksInTheirText() }),
    ("HeadingTests.typingHashesStillMakesAHeading", { HeadingTests().typingHashesStillMakesAHeading() }),
    ("HeadingTests.caretStaysOutOfHeadingMarks", { HeadingTests().caretStaysOutOfHeadingMarks() }),
    ("HeadingTests.backspaceAtHeadingStartMakesBodyText", { HeadingTests().backspaceAtHeadingStartMakesBodyText() }),
    ("HeadingTests.forwardDeleteJoinsAHeadingWithoutMarks", { HeadingTests().forwardDeleteJoinsAHeadingWithoutMarks() }),
    ("HeadingTests.copiedHeadingKeepsItsMarks", { HeadingTests().copiedHeadingKeepsItsMarks() }),
    ("HeadingTests.typedHashMakesHeading", { HeadingTests().typedHashMakesHeading() }),
    ("HeadingTests.hashInCodeBlockIsNotHeading", { HeadingTests().hashInCodeBlockIsNotHeading() }),
    ("HeadingTests.titleIgnoresHeadingMarks", { HeadingTests().titleIgnoresHeadingMarks() }),
    ("StyleTests.fontFamiliesDiffer", { StyleTests().fontFamiliesDiffer() }),
    ("StyleTests.legacyFloatingDecodesAsPinned", { try StyleTests().legacyFloatingDecodesAsPinned() }),
    ("NoteChromeTests.toolbarAlwaysLeavesRoomToDrag", { NoteChromeTests().toolbarAlwaysLeavesRoomToDrag() }),
    ("NoteChromeTests.undoButtonUndoesTheLatestChange", { NoteChromeTests().undoButtonUndoesTheLatestChange() }),
    ("NoteChromeTests.commandWClosesWithBarHidden", { NoteChromeTests().commandWClosesWithBarHidden() }),
    ("NoteChromeTests.pinningFloatsAndLeavesABadge", { NoteChromeTests().pinningFloatsAndLeavesABadge() }),
    ("NoteChromeTests.colorFontAndTitlePersist", { NoteChromeTests().colorFontAndTitlePersist() }),
    ("NoteChromeTests.liveTitleLooksPastTagsAtTheTop", { NoteChromeTests().liveTitleLooksPastTagsAtTheTop() }),
    ("NoteChromeTests.openingByIDOpensArchivedNote", { NoteChromeTests().openingByIDOpensArchivedNote() }),
    ("NoteChromeTests.titledNoteHotZoneCoversTitle", { NoteChromeTests().titledNoteHotZoneCoversTitle() }),
    ("SettingsTests.newNotesUseDefaults", { SettingsTests().newNotesUseDefaults() }),
    ("SettingsTests.fontFamiliesFollowSettings", { SettingsTests().fontFamiliesFollowSettings() }),
    ("SettingsTests.openNotesRestyleWhenFontsChange", { SettingsTests().openNotesRestyleWhenFontsChange() }),
    ("SettingsTests.titleBarCanStayUp", { SettingsTests().titleBarCanStayUp() }),
    ("SettingsTests.editingTogglesApply", { SettingsTests().editingTogglesApply() }),
    ("SettingsTests.newNotesUseDefaultSize", { SettingsTests().newNotesUseDefaultSize() }),
    ("SettingsTests.sizingNoteSetsDefaultSize", { SettingsTests().sizingNoteSetsDefaultSize() }),
    ("PlacementTests.emptyScreenUsesPreferredSpot", { PlacementTests().emptyScreenUsesPreferredSpot() }),
    ("PlacementTests.newNoteAvoidsOthers", { PlacementTests().newNoteAvoidsOthers() }),
    ("PlacementTests.fullScreenStillPlacesOnScreen", { PlacementTests().fullScreenStillPlacesOnScreen() }),
    ("PlacementTests.commandNDoesNotCoverFrontNote", { PlacementTests().commandNDoesNotCoverFrontNote() }),
]
