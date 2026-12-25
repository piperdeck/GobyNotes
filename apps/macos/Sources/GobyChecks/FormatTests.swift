import AppKit
@testable import GobyCore
@testable import GobyKit

/// Strikethrough, and the right-click menu's Format submenu.
@MainActor
struct FormatTests {
    func strikethroughTogglesAndTurnsCodeOff() {
        let e = Editor()
        e.load("a `code` b")
        e.select(0, 10)
        e.event { e.view.toggleStrikethrough(nil) }
        expect(e.text == "a code b" && e.view.strikethroughSpans == [Span(0, 8)])
        expect(e.attribute(.strikethroughStyle, at: 0) as? Int == NSUnderlineStyle.single.rawValue)
        expect(e.attribute(.strikethroughStyle, at: 4) as? Int == NSUnderlineStyle.single.rawValue)
        expect(e.view.isActive(.stStrikethrough))
        e.event { e.view.toggleStrikethrough(nil) }
        expect(e.view.strikethroughSpans.isEmpty)
        expect(e.attribute(.strikethroughStyle, at: 0) == nil)
        e.undo.undo()
        expect(e.view.strikethroughSpans == [Span(0, 8)])
    }

    func strikethroughLeavesMarkersAndHeadingMarksAlone() {
        let e = Editor()
        e.load("• item\n# Title")
        e.select(0, e.text.utf16.count)
        e.event { e.view.toggleStrikethrough(nil) }
        expect(e.attribute(.strikethroughStyle, at: 3) != nil)   // "item"
        expect(e.attribute(.strikethroughStyle, at: 10) != nil)  // "Title"
    }

    func strikethroughTypesAndStopsAtNewline() {
        let e = Editor()
        e.type("a")
        e.event { e.view.toggleStrikethrough(nil) }
        e.type("bc")
        expect(e.view.strikethroughSpans == [Span(1, 2)])
        expect(e.attribute(.strikethroughStyle, at: 1) != nil)
        e.returnKey()
        e.type("d")
        expect(e.view.strikethroughSpans == [Span(1, 2)])
        // Code turns it off.
        e.select(1, 2)
        e.event { e.view.toggleCode(nil) }
        expect(e.text == "a`bc`\nd")
        expect(e.view.strikethroughSpans.isEmpty)
    }

    func caretShowsTheComingStrikethrough() {
        let e = Editor()
        e.type("a")
        expect(!e.view.caretShape.strikethrough)
        e.event { e.view.toggleStrikethrough(nil) }
        expect(e.view.caretShape.strikethrough && e.view.caretShape.isShaped)
        e.returnKey()
        expect(!e.view.caretShape.strikethrough)
        // A ~ across the caret's middle, thicker when bold, and level when italic, since it
        // doesn't depend on the lean at all.
        let rect = NSRect(x: 20, y: 10, width: 1, height: 20)
        let plain = NoteTextView.caretSquigglePath(in: rect, bold: false)
        let bold = NoteTextView.caretSquigglePath(in: rect, bold: true)
        expect(abs(plain.bounds.midX - rect.midX) < 0.01 && abs(plain.bounds.midY - rect.midY) < 0.01)
        expect(plain.bounds.width > rect.width * 4 && plain.bounds.height < rect.height / 4)
        expect(bold.lineWidth > plain.lineWidth)
        // A ~: up first, then down (y grows downwards).
        var points = [NSPoint](repeating: .zero, count: 1)
        plain.element(at: plain.elementCount / 4, associatedPoints: &points)
        expect(points[0].y < rect.midY)
        plain.element(at: plain.elementCount * 3 / 4, associatedPoints: &points)
        expect(points[0].y > rect.midY)
    }

    func titleBarHasAStrikethroughButton() {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("goby-strike-\(UUID().uuidString)")
        defer { removeLibrary(directory) }
        let notes = NotesController(store: noteStore(directory))
        notes.store.load()
        let controller = notes.newNote()
        defer { controller.window?.close() }
        let order = NoteTitleBar.Item.visualOrder
        expect(order.firstIndex(of: .strikethrough) == order.firstIndex(of: .italic).map { $0 + 1 })
        controller.textView.insertText("Hello", replacementRange: NSRange(location: NSNotFound, length: 0))
        controller.textView.setSelectedRange(NSRange(location: 0, length: 5))
        let button = controller.chrome.bar.button(.strikethrough)
        button.performClick(nil)
        expect(controller.textView.strikethroughSpans == [Span(0, 5)])
        expect(controller.textView.isActive(.stStrikethrough))
        // Hidden in a narrow note, it's in the ⋯ menu, after Italic.
        let titles = controller.moreMenu(hidden: [.italic, .strikethrough]).items.map(\.title)
        expect(titles.prefix(2) == ["Italic", "Strikethrough"])
    }

    func struckTextIsQuieter() {
        let e = Editor()
        e.load("gone and done")
        e.select(0, 4)
        e.event { e.view.toggleStrikethrough(nil) }
        expect(e.attribute(.foregroundColor, at: 0) as? NSColor == Theme.struckText)
        // Quieter than a quote, though not as faded as a checked item, which stays as it is.
        func alpha(_ color: NSColor) -> CGFloat { color.usingColorSpace(.genericGray)?.alphaComponent ?? 0 }
        expect(alpha(Theme.checkedText) < alpha(Theme.struckText) && alpha(Theme.struckText) < alpha(Theme.quoteText))
        // Back to the usual color once it's no longer struck through.
        e.event { e.view.toggleStrikethrough(nil) }
        expect(e.attribute(.foregroundColor, at: 0) as? NSColor == Theme.text)
        let checked = Editor()
        checked.type("-[done gone")
        checked.event { checked.view.toggleChecked(nil) }
        checked.select(checked.text.utf16.count - 4, 4)
        checked.event { checked.view.toggleStrikethrough(nil) }
        expect(!checked.view.strikethroughSpans.isEmpty)
        expect(checked.attribute(.foregroundColor, at: checked.text.utf16.count - 2) as? NSColor == Theme.checkedText)
    }

    func clearFormattingTakesInlineFormattingOff() throws {
        let e = Editor()
        e.load("# all of it\n- plain `code` words")
        let all = NSRange(location: 0, length: e.text.utf16.count)
        e.select(all.location, all.length)
        for toggle in [e.view.toggleBold, e.view.toggleItalic, e.view.toggleStrikethrough, e.view.toggleHighlight] {
            e.event { toggle(nil) }
        }
        expect(!e.view.boldSpans.isEmpty && !e.view.highlightSpans.isEmpty)
        // Bold took the code's backticks away.
        expect(e.text == "# all of it\n- plain code words")
        let item = MainMenu.clearFormattingItem()
        expect(e.view.validateMenuItem(item))
        e.event { e.view.clearFormatting(item) }
        expect(e.view.boldSpans.isEmpty && e.view.italicSpans.isEmpty && e.view.strikethroughSpans.isEmpty)
        expect(e.view.highlightSpans.isEmpty)
        // What's written into the text stays.
        expect(e.text == "# all of it\n- plain code words")
        expect(!e.view.validateMenuItem(item))
        // One step to undo.
        e.view.undoManager?.undo()
        expect(!e.view.boldSpans.isEmpty && !e.view.highlightSpans.isEmpty)
        // With nothing selected, it's for what's typed next.
        e.select(e.text.utf16.count)
        e.event { e.view.toggleBold(nil) }
        expect(e.view.validateMenuItem(item))
        e.event { e.view.clearFormatting(item) }
        expect(e.view.typingAttributes[.stBold] == nil)
        // It's in the Format menu, with ⌘\, and on right-clicking, just after the Format submenu.
        let main = MainMenu.build()
        let format = try require(main.items.first { $0.submenu?.title == "Format" }?.submenu)
        let entry = try require(format.item(withPlainTitle: "Clear Formatting"))
        expect(entry.keyEquivalent == "\\" && entry.keyEquivalentModifierMask == [.command])
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 320, height: 400), styleMask: [.titled], backing: .buffered, defer: true)
        window.contentView = e.view
        defer { window.close() }
        let event = try require(NSEvent.mouseEvent(with: .rightMouseDown, location: NSPoint(x: 20, y: 380), modifierFlags: [],
                                                   timestamp: 0, windowNumber: window.windowNumber, context: nil, eventNumber: 0,
                                                   clickCount: 1, pressure: 1))
        let menu = try require(e.view.menu(for: event))
        expect(menu.items.prefix(2).map(\.title) == ["Format", "Clear Formatting"])
        expect(menu.items[2].isSeparatorItem && menu.items[1].target === e.view)
    }

    func strikethroughIsSavedCopiedAndExported() throws {
        let note = Note(version1: Note(text: "done and dusted", strikethrough: [Span(0, 4)]))
        let decoded = try JSONDecoder().decode(Note.self, from: try JSONEncoder().encode(note))
        expect(decoded.strikethrough == [Span(0, 4)])
        // Notes without any leave the key out, and older notes without it load.
        let plain = try JSONEncoder().encode(Note(version1: Note(text: "x")))
        expect(String(data: plain, encoding: .utf8)?.contains("strikethrough") == false)
        let old = try JSONDecoder().decode(Note.self, from: plain)
        expect(old.strikethrough.isEmpty)

        let s = NoteDocument.attributedString(note)
        let fragment = try require(NoteDocument.fragmentData(for: s))
        let pasted = try JSONDecoder().decode(Note.self, from: fragment)
        expect(pasted.strikethrough == [Span(0, 4)])
        // RTF carries it to other apps, and back again.
        let rtf = try require(NoteDocument.rtfData(for: s, fontSize: 14))
        let back = NoteDocument.sanitized(try require(NSAttributedString(rtf: rtf, documentAttributes: nil)))
        expect(NoteDocument.spans(of: .stStrikethrough, in: back) == [Span(0, 4)])

        expect(NoteDocument.markdown(for: note) == "~~done~~ and dusted\n")
        let mixed = Note(version1: Note(text: "a b c", bold: [Span(0, 5)], strikethrough: [Span(2, 1)]))
        expect(NoteDocument.markdown(for: mixed) == "**a ~~b~~ c**\n")
    }

    func contextMenuHasAFormatSubmenu() throws {
        let e = Editor()
        e.load("plain words")
        e.select(0, 5)
        e.event { e.view.toggleBold(nil) }
        let event = try require(NSEvent.mouseEvent(with: .rightMouseDown, location: NSPoint(x: 20, y: 380), modifierFlags: [],
                                                   timestamp: 0, windowNumber: 0, context: nil, eventNumber: 0,
                                                   clickCount: 1, pressure: 1))
        let menu = try require(e.view.menu(for: event))
        // AppKit's own items stay; its Font submenu gives way to Format, which comes first.
        expect(menu.item(withPlainTitle: "Copy") != nil)
        expect(menu.item(withPlainTitle: "Spelling and Grammar") != nil)
        expect(menu.item(withPlainTitle: "Font") == nil)
        expect(menu.items.first?.title == "Format")
        expect(menu.items.count > 2 && menu.items[1].title == "Clear Formatting" && menu.items[2].isSeparatorItem)
        expect(!zip(menu.items, menu.items.dropFirst()).contains { $0.isSeparatorItem && $1.isSeparatorItem })
        let format = try require(menu.item(withPlainTitle: "Format")?.submenu)
        let titles = format.items.filter { !$0.isSeparatorItem }.map(\.title)
        expect(titles == ["Bold", "Italic", "Strikethrough", "Code", "Highlight", "Highlight Color", "H1", "H2", "H3", "H4", "H5", "H6", "Body",
                          "Bulleted List", "Numbered List", "Checklist", "Make Checklist Widget", "Quote"])
        // Highlight's colors are in Highlight Color, under it, rather than in the menu itself.
        let colors = try require(format.item(withPlainTitle: "Highlight Color")?.submenu)
        expect(colors.items.map(\.plainTitle) == ["Yellow", "Green", "Blue", "Pink", "Purple", "", "Remove Highlight"])
        expect(menu.item(withPlainTitle: "Highlight") == nil && menu.item(withPlainTitle: "Highlight Color") == nil)
        // Every item shows its shortcut, if it has one.
        expect(format.items.allSatisfy { $0.isSeparatorItem || $0.submenu != nil || $0.title.hasSuffix("Checklist Widget") || !$0.keyEquivalent.isEmpty })
        // Validating an item sets its checkmark, as AppKit does when the menu opens.
        func state(_ title: String) -> NSControl.StateValue {
            guard let item = format.item(withPlainTitle: title) else { return .mixed }
            expect(item.target === e.view)
            expect(e.view.validateMenuItem(item))
            return item.state
        }
        func choose(_ title: String) {
            guard let item = format.item(withPlainTitle: title), let action = item.action else { return expect(false) }
            e.event { _ = NSApp.sendAction(action, to: item.target, from: item) }
        }
        expect(state("Bold") == .on)
        expect(state("Italic") == .off)
        expect(state("Body") == .on)
        expect(state("H1") == .off)
        // Choosing an item formats the selection.
        choose("Strikethrough")
        expect(e.view.strikethroughSpans == [Span(0, 5)])
        expect(state("Strikethrough") == .on)
        choose("H1")
        expect(e.text == "# plain words")
        expect(state("H1") == .on)
    }

    func formatMenusShareTheirShortcuts() throws {
        let main = MainMenu.build()
        let format = try require(main.items.first { $0.submenu?.title == "Format" }?.submenu)
        let context = MainMenu.contextFormatMenu(target: NSObject())
        func shortcut(_ item: NSMenuItem) -> String { "\(item.keyEquivalentModifierMask.rawValue) \(item.keyEquivalent)" }
        for item in context.items where !item.isSeparatorItem {
            let twin = format.item(withPlainTitle: item.title)
                ?? format.items.compactMap(\.submenu).compactMap { $0.item(withPlainTitle: item.title) }.first
            expect(twin.map(shortcut) == shortcut(item))
        }
        // No two items in the main menu share a shortcut.
        var seen: [String: String] = [:]
        func walk(_ menu: NSMenu) {
            for item in menu.items {
                if let submenu = item.submenu { walk(submenu) }
                guard !item.keyEquivalent.isEmpty, !item.isHidden, !item.isAlternate else { continue }
                let key = shortcut(item)
                if let other = seen[key], other != item.title { failures.append("\(currentCheck) — \(other) and \(item.title) share \(key)") }
                seen[key] = item.title
            }
        }
        walk(main)
    }
}

@MainActor
let formatChecks: [(String, () throws -> Void)] = [
    ("FormatTests.strikethroughTogglesAndTurnsCodeOff", { FormatTests().strikethroughTogglesAndTurnsCodeOff() }),
    ("FormatTests.strikethroughLeavesMarkersAndHeadingMarksAlone", { FormatTests().strikethroughLeavesMarkersAndHeadingMarksAlone() }),
    ("FormatTests.strikethroughTypesAndStopsAtNewline", { FormatTests().strikethroughTypesAndStopsAtNewline() }),
    ("FormatTests.caretShowsTheComingStrikethrough", { FormatTests().caretShowsTheComingStrikethrough() }),
    ("FormatTests.titleBarHasAStrikethroughButton", { FormatTests().titleBarHasAStrikethroughButton() }),
    ("FormatTests.struckTextIsQuieter", { FormatTests().struckTextIsQuieter() }),
    ("FormatTests.clearFormattingTakesInlineFormattingOff", { try FormatTests().clearFormattingTakesInlineFormattingOff() }),
    ("FormatTests.strikethroughIsSavedCopiedAndExported", { try FormatTests().strikethroughIsSavedCopiedAndExported() }),
    ("FormatTests.contextMenuHasAFormatSubmenu", { try FormatTests().contextMenuHasAFormatSubmenu() }),
    ("FormatTests.formatMenusShareTheirShortcuts", { try FormatTests().formatMenusShareTheirShortcuts() }),
]
