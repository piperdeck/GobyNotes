import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Records whether ⇧⌘H reaches Highlight.
final class HighlightRecorder: NSObject {
    var fired = false
    @objc func toggleHighlight(_ sender: Any?) { fired = true }
}

/// Highlighting: the model, ⇧⌘H, colors, the right-click menu, and Markdown's `==…==`.
@MainActor
struct HighlightTests {
    init() {
        // Checks never touch the real defaults.
        NoteTextView.highlightDefaults = UserDefaults(suiteName: "stickler-checks-\(UUID().uuidString)")!
    }

    private func range(_ e: Editor, _ needle: String) -> NSRange { (e.text as NSString).range(of: needle) }

    private func pasteboard() -> NSPasteboard {
        NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
    }

    func highlightsAreSavedWithTheirColors() throws {
        let note = Note(version1: Note(text: "one two", highlights: [Highlight(0, 3), Highlight(4, 3, .pink)]))
        let data = try JSONEncoder().encode(note)
        let json = try require(String(data: data, encoding: .utf8))
        expect(json.contains(#""highlights":[[0,3,"yellow"],[4,3,"pink"]]"#))
        let decodedBack = try JSONDecoder().decode(Note.self, from: data)
        expect(decodedBack.highlights == note.highlights)
        // No highlights, no key; and a color from a later version is shown as yellow.
        let plain = try JSONEncoder().encode(Note(version1: Note(text: "x")))
        expect(!(String(data: plain, encoding: .utf8) ?? "").contains("highlights"))
        let later = #"{"id":"\#(UUID().uuidString)","text":"abc","highlights":[[0,2],[1,1,"teal"]]}"#
        let decoded = try JSONDecoder().decode(Note.self, from: Data(later.utf8))
        expect(decoded.highlights == [Highlight(0, 2), Highlight(1, 1, .yellow)])
        // Into the editor and back out again, runs of one color merging.
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(Note(version1: Note(text: "one two three", highlights: [Highlight(0, 3, .green), Highlight(3, 1, .green), Highlight(8, 5, .blue)]))))
        expect(e.view.highlightSpans == [Highlight(0, 4, .green), Highlight(8, 5, .blue)])
    }

    func shortcutTogglesTheSelectionsHighlight() {
        let e = Editor()
        e.type("mark these words")
        let these = range(e, "these")
        e.select(these.location, these.length)
        e.event { e.view.toggleHighlight(nil) }
        expect(e.view.highlightSpans == [Highlight(these.location, these.length, .yellow)])
        expect(e.view.isActive(.stHighlight))
        // All highlighted already: it comes off.
        e.event { e.view.toggleHighlight(nil) }
        expect(e.view.highlightSpans.isEmpty)
        e.undo.undo()
        expect(e.view.highlightSpans.count == 1)
        // Inline code turns back into text, highlighted with the rest.
        let f = Editor()
        f.type("a `b` c")
        f.select(0, f.text.utf16.count)
        f.event { f.view.toggleHighlight(nil) }
        expect(f.text == "a b c" && f.view.highlightSpans == [Highlight(0, 5)])
    }

    func typingCarriesOnAndNewLinesStartPlain() {
        let e = Editor()
        e.event { e.view.toggleHighlight(nil) }
        e.type("lit")
        expect(e.view.highlightSpans == [Highlight(0, 3)])
        e.type("\nplain")
        expect(e.view.highlightSpans == [Highlight(0, 3)])
        // Typing straight after a highlight carries it on, like bold.
        e.select(3)
        e.type("!")
        expect(e.view.highlightSpans == [Highlight(0, 4)])
    }

    func caretShowsTheComingHighlight() {
        let e = Editor()
        e.type("plain ")
        expect(e.view.caretShape.highlight == nil)
        e.event { e.view.toggleHighlight(nil) }
        expect(e.view.caretShape.highlight == NoteTextView.highlightColor)
        e.type("lit")
        e.select(9)
        expect(e.view.caretShape.highlight != nil)
        // Not with a selection, and not once a new line starts plain.
        e.select(6, 3)
        expect(e.view.caretShape.highlight == nil)
        e.select(9)
        e.type("\n")
        expect(e.view.caretShape.highlight == nil)
        // The dot hangs from the caret's foot: under its middle, or under where an italic one leans to.
        let rect = NSRect(x: 20, y: 10, width: 1, height: 20)
        let upright = NoteTextView.caretDotRect(in: rect, italic: false)
        expect(abs(upright.midX - rect.midX) < 0.01 && upright.minY < rect.maxY && upright.maxY > rect.maxY)
        let italic = NoteTextView.caretDotRect(in: rect, italic: true)
        let foot = NoteTextView.caretPath(in: rect, bold: false, italic: true).bounds.minX + 0.5
        expect(abs(italic.midX - foot) < 0.01)
        expect(NoteTextView.caretDotRect(in: rect, italic: false).width == NoteTextView.caretDotDiameter)
    }

    func colorsChangeAndTheLastOneIsRemembered() {
        let e = Editor()
        e.type("one two")
        e.select(0, 3)
        let pink = NSMenuItem(title: "Pink", action: #selector(NoteTextView.setHighlightColor(_:)), keyEquivalent: "")
        pink.representedObject = HighlightColor.pink.rawValue
        e.event { e.view.setHighlightColor(pink) }
        expect(e.view.highlightSpans == [Highlight(0, 3, .pink)])
        expect(NoteTextView.highlightColor == .pink)
        // ⇧⌘H now uses pink.
        e.select(4, 3)
        e.event { e.view.toggleHighlight(nil) }
        expect(e.view.highlightSpans == [Highlight(0, 3, .pink), Highlight(4, 3, .pink)])
        // With just a caret in a highlight, a color recolors all of it, and Remove takes it off.
        e.select(5)
        let blue = NSMenuItem(title: "Blue", action: #selector(NoteTextView.setHighlightColor(_:)), keyEquivalent: "")
        blue.representedObject = HighlightColor.blue.rawValue
        expect(e.view.validateMenuItem(blue))
        e.event { e.view.setHighlightColor(blue) }
        expect(e.view.highlightSpans == [Highlight(0, 3, .pink), Highlight(4, 3, .blue)])
        _ = e.view.validateMenuItem(blue)
        expect(blue.state == .on)
        let remove = NSMenuItem(title: "Remove Highlight", action: #selector(NoteTextView.removeHighlight(_:)), keyEquivalent: "")
        expect(e.view.validateMenuItem(remove))
        e.event { e.view.removeHighlight(remove) }
        expect(e.view.highlightSpans == [Highlight(0, 3, .pink)])
    }

    func rightClickRecolorsOrRemovesTheWholeHighlight() throws {
        let e = Editor()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 320, height: 400), styleMask: [.titled], backing: .buffered, defer: true)
        window.contentView = e.view
        defer { window.close() }
        e.type("plain and highlighted words")
        let lit = range(e, "highlighted words")
        e.select(lit.location, lit.length)
        e.event { e.view.toggleHighlight(nil) }
        e.select(0)
        e.view.layoutManager?.ensureLayout(for: e.view.textContainer!)

        func menu(at index: Int) -> NSMenu {
            let rect = e.view.rect(forCharacterAt: index)
            let point = e.view.convert(NSPoint(x: rect.midX, y: rect.midY), to: nil)
            let event = NSEvent.mouseEvent(with: .rightMouseDown, location: point, modifierFlags: [], timestamp: 0,
                                           windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
            return e.view.contextHighlightColorMenu(for: event)
        }
        func choice(_ item: NSMenuItem?) -> HighlightChoice? { item?.representedObject as? HighlightChoice }
        // Over plain text with nothing selected: the colors apply to what's typed next, as in the Format menu.
        let plain = menu(at: 1)
        expect(plain.items.allSatisfy { choice($0) == nil })
        let remove = try require(plain.item(withPlainTitle: "Remove Highlight"))
        expect(!e.view.validateMenuItem(remove))
        // Over the middle of the highlight, without selecting it: recolor or remove all of it.
        let over = menu(at: lit.location + 5)
        expect(over.items.map(\.plainTitle) == ["Yellow", "Green", "Blue", "Pink", "Purple", "", "Remove Highlight"])
        expect(choice(over.item(withPlainTitle: "Remove Highlight"))?.ranges == [lit])
        let green = try require(over.item(withPlainTitle: "Green"))
        _ = e.view.validateMenuItem(green)
        expect(green.state == .off)
        let yellow = try require(over.item(withPlainTitle: "Yellow"))
        _ = e.view.validateMenuItem(yellow)
        expect(yellow.state == .on)
        e.event { e.view.setHighlightColor(green) }
        expect(e.view.highlightSpans == [Highlight(lit.location, lit.length, .green)])
        e.event { e.view.removeHighlight(menu(at: lit.location + 1).item(withPlainTitle: "Remove Highlight")) }
        expect(e.view.highlightSpans.isEmpty)
        // Over a selection: highlight it in a color.
        e.select(0, 5)
        let onSelection = menu(at: 2)
        expect(choice(onSelection.item(withPlainTitle: "Purple"))?.ranges == [NSRange(location: 0, length: 5)])
        expect(choice(onSelection.item(withPlainTitle: "Remove Highlight")) == nil)
        e.event { e.view.setHighlightColor(onSelection.item(withPlainTitle: "Purple")) }
        expect(e.view.highlightSpans == [Highlight(0, 5, .purple)])
    }

    func markdownWritesDoubleEquals() {
        let text = "a big deal\n• bold and lit"
        let ns = text as NSString
        let note = Note(version1: Note(text: text, bold: [Span(ns.range(of: "bold and"))],
                        highlights: [Highlight(ns.range(of: "big").location, 3), Highlight(ns.range(of: "and lit").location, 7, .pink)]))
        // A mark never opens on a space, so `==` hugs the words it highlights.
        expect(NoteDocument.markdown(for: note) == "a ==big== deal\n- **bold ==and==** ==lit==\n")
    }

    func copyingGivesOtherAppsHighlights() throws {
        let e = Editor()
        e.type("say hello there")
        let hello = range(e, "hello")
        e.select(hello.location, hello.length)
        e.event { e.view.toggleHighlight(nil) }
        e.select(0, e.text.utf16.count)
        let pb = pasteboard()
        defer { pb.releaseGlobally() }
        pb.declareTypes([.rtf, .string], owner: nil)
        expect(e.view.writeSelection(to: pb, type: .string))
        expect(e.view.writeSelection(to: pb, type: .rtf))
        expect(pb.string(forType: .string) == "say ==hello== there")
        let rtf = try require(NSAttributedString(rtf: try require(pb.data(forType: .rtf)), documentAttributes: nil))
        expect(rtf.string == "say hello there")
        expect(rtf.attribute(.backgroundColor, at: hello.location, effectiveRange: nil) != nil)
        expect(rtf.attribute(.backgroundColor, at: 0, effectiveRange: nil) == nil)
        // Within Stickler, highlights and their colors come along exactly.
        let fragment = try require(NoteDocument.fragmentData(for: e.view.textStorage!.attributedSubstring(from: NSRange(location: 0, length: e.text.utf16.count))))
        let back = try JSONDecoder().decode(Note.self, from: fragment)
        expect(back.highlights == [Highlight(hello.location, hello.length)])
    }

    func pastingDoubleEqualsHighlights() {
        let pb = pasteboard()
        defer { pb.releaseGlobally() }
        pb.declareTypes([.string], owner: nil)
        pb.setString("say ==hi there== and `==code==` but a == b == c, x===y===z", forType: .string)
        let e = Editor()
        e.event { _ = e.view.readSelection(from: pb, type: .string) }
        expect(e.text == "say hi there and `==code==` but a == b == c, x===y===z")
        expect(e.view.highlightSpans == [Highlight(range(e, "hi there").location, 8)])
        // Into code it stays as it is.
        let f = Editor()
        f.type("`code`")
        f.select(3)
        f.event { _ = f.view.readSelection(from: pb, type: .string) }
        expect(f.text.contains("==hi there=="))
        expect(f.view.highlightSpans.isEmpty)
    }

    func shortcutAndMenusAreThere() throws {
        let menu = MainMenu.build()
        let recorder = HighlightRecorder()
        func retarget(_ menu: NSMenu) {
            for item in menu.items {
                if item.action == #selector(NoteTextView.toggleHighlight(_:)) { item.target = recorder }
                if let submenu = item.submenu { retarget(submenu) }
            }
        }
        retarget(menu)
        let cg = try require(CGEvent(keyboardEventSource: nil, virtualKey: 4, keyDown: true))  // H
        cg.flags = [.maskCommand, .maskShift]
        _ = menu.performKeyEquivalent(with: try require(NSEvent(cgEvent: cg)))
        expect(recorder.fired)
        // Nothing else claims ⇧⌘H.
        func all(_ menu: NSMenu) -> [NSMenuItem] { menu.items + menu.items.compactMap(\.submenu).flatMap(all) }
        let claims = all(menu).filter { $0.keyEquivalent.lowercased() == "h" && $0.keyEquivalentModifierMask == [.command, .shift] }
        expect(claims.count == 1)
        let format = try require(menu.items.first { $0.submenu?.title == "Format" }?.submenu)
        let colors = try require(format.items.first { $0.title == "Highlight Color" }?.submenu)
        expect(colors.items.map(\.plainTitle) == ["Yellow", "Green", "Blue", "Pink", "Purple", "", "Remove Highlight"])
    }

    func titleBarHasAHighlighter() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-highlight-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let notes = NotesController(store: NoteStore(directory: directory))
        notes.store.load()
        let controller = notes.newNote()
        defer { controller.window?.close() }
        controller.textView.insertText("Hello", replacementRange: NSRange(location: NSNotFound, length: 0))
        controller.textView.setSelectedRange(NSRange(location: 0, length: 5))
        let bar = controller.chrome.bar
        bar.button(.highlight).performClick(nil)
        expect(controller.textView.highlightSpans == [Highlight(0, 5)])
        expect(controller.textView.isActive(.stHighlight))
        // Hidden in a narrow note, it's in the ⋯ menu, with its colors.
        let titles = controller.moreMenu(hidden: [.highlight]).items.map(\.title)
        expect(titles.prefix(2) == ["Highlight", "Highlight Color"])
        // Saved with the note.
        controller.saveNote(nil)
        let fresh = NoteStore(directory: directory)
        fresh.load()
        expect(fresh.note(controller.note.id)?.highlights == [Highlight(0, 5)])
    }
}

@MainActor
let highlightChecks: [(String, () throws -> Void)] = [
    ("HighlightTests.highlightsAreSavedWithTheirColors", { try HighlightTests().highlightsAreSavedWithTheirColors() }),
    ("HighlightTests.shortcutTogglesTheSelectionsHighlight", { HighlightTests().shortcutTogglesTheSelectionsHighlight() }),
    ("HighlightTests.typingCarriesOnAndNewLinesStartPlain", { HighlightTests().typingCarriesOnAndNewLinesStartPlain() }),
    ("HighlightTests.caretShowsTheComingHighlight", { HighlightTests().caretShowsTheComingHighlight() }),
    ("HighlightTests.colorsChangeAndTheLastOneIsRemembered", { HighlightTests().colorsChangeAndTheLastOneIsRemembered() }),
    ("HighlightTests.rightClickRecolorsOrRemovesTheWholeHighlight", { try HighlightTests().rightClickRecolorsOrRemovesTheWholeHighlight() }),
    ("HighlightTests.markdownWritesDoubleEquals", { HighlightTests().markdownWritesDoubleEquals() }),
    ("HighlightTests.copyingGivesOtherAppsHighlights", { try HighlightTests().copyingGivesOtherAppsHighlights() }),
    ("HighlightTests.pastingDoubleEqualsHighlights", { HighlightTests().pastingDoubleEqualsHighlights() }),
    ("HighlightTests.shortcutAndMenusAreThere", { try HighlightTests().shortcutAndMenusAreThere() }),
    ("HighlightTests.titleBarHasAHighlighter", { try HighlightTests().titleBarHasAHighlighter() }),
]
