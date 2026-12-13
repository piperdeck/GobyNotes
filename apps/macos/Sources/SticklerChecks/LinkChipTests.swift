import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Link chips: pasted web addresses become chips, ⌘K makes one, and the editor changes them.
@MainActor
struct LinkChipTests {
    static let chip = "\u{FFFC}"

    /// Page lookups answer at once, from this table, instead of going to the network.
    static func stubLookups(_ titles: [String: String] = [:]) {
        LinkMetadata.fetch = { url, completion in
            completion(LinkMetadata.Result(title: titles[url.absoluteString], icon: nil))
        }
    }

    private func pasteboard(_ string: String) -> NSPasteboard {
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        pb.declareTypes([.string], owner: nil)
        pb.setString(string, forType: .string)
        return pb
    }

    private func paste(_ string: String, into e: Editor) {
        let pb = pasteboard(string)
        defer { pb.releaseGlobally() }
        e.event { _ = e.view.readSelection(from: pb, type: .string) }
    }

    func pastedAddressBecomesChip() {
        Self.stubLookups(["https://example.com/a": "Example Page"])
        let e = Editor()
        e.type("see ")
        paste("  https://example.com/a\n", into: e)
        expect(e.text == "see " + Self.chip)
        expect(e.view.links == [NoteLink(location: 4, url: "https://example.com/a", title: "Example Page")])
        expect(e.caret == 5)
        // Typing after a chip is plain text, not another chip.
        e.type(" ok")
        expect(e.view.links.count == 1)
        expect(e.text == "see " + Self.chip + " ok")
    }

    func chipIgnoresBoldAndItalic() {
        Self.stubLookups(["https://example.com/a": "Example Page"])
        let e = Editor()
        paste("https://example.com/a", into: e)
        let cell = try! require((e.attribute(.attachment, at: 0) as? NSTextAttachment)?.attachmentCell as? NSTextAttachmentCell)
        let container = try! require(e.view.textContainer)
        let line = NSRect(x: 0, y: 0, width: 300, height: 20)
        let plain = cell.cellFrame(for: container, proposedLineFragment: line, glyphPosition: .zero, characterIndex: 0)
        e.select(0, 1)
        e.event { e.view.toggleBold(nil) }
        e.event { e.view.toggleItalic(nil) }
        expect(e.attribute(.stBold, at: 0) != nil)
        let styled = cell.cellFrame(for: container, proposedLineFragment: line, glyphPosition: .zero, characterIndex: 0)
        expect(styled == plain)
    }

    func addressInCodeOrProseStaysText() {
        Self.stubLookups()
        let e = Editor()
        e.load("`ab`")
        e.select(2)
        paste("https://example.com", into: e)
        expect(e.view.links.isEmpty)
        let f = Editor()
        paste("go to https://example.com now", into: f)
        expect(f.view.links.isEmpty)
        expect(f.text == "go to https://example.com now")
    }

    func markdownLinksBecomeChips() {
        Self.stubLookups()
        let e = Editor()
        paste("read [the docs](https://a.dev/docs) and [b](http://b.dev)", into: e)
        expect(e.text == "read \(Self.chip) and \(Self.chip)")
        expect(e.view.links.map(\.title) == ["the docs", "b"])
        expect(e.view.links.map(\.url) == ["https://a.dev/docs", "http://b.dev"])
    }

    func chipsSaveAndLoad() throws {
        let icon = NSImage(size: NSSize(width: 200, height: 100), flipped: false) { r in
            NSColor.red.setFill(); r.fill(); return true
        }
        let link = NoteLink(location: 3, url: "https://x.dev", title: "X Docs", icon: LinkChip.pngData(icon))
        let note = Note(version1: Note(text: "## \(Self.chip) notes\nmore", links: [link]))
        let decoded = try JSONDecoder().decode(Note.self, from: try JSONEncoder().encode(note))
        expect(decoded.version1.links == [link])
        // Stored icons are small.
        let stored = try require(NSImage(data: try require(link.icon)))
        expect(stored.representations.first.map { $0.pixelsWide <= 64 && $0.pixelsHigh <= 32 } ?? false)
        expect(decoded.title == "X Docs notes")
        expect(decoded.matches(["x.dev"]) && decoded.matches(["docs", "more"]) && !decoded.matches(["nope"]))

        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(decoded))
        expect(e.view.links == [link])
        // A note saved before chips existed loads with none.
        let old = try JSONDecoder().decode(Note.self, from: Data(#"{"id":"\#(UUID())","text":"hi"}"#.utf8))
        expect(old.links.isEmpty)
    }

    func copyingChips() throws {
        Self.stubLookups()
        let e = Editor()
        paste("a [Site](https://site.dev) b", into: e)
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.declareTypes(e.view.writablePasteboardTypes, owner: nil)
        e.select(0, 5)
        for type in e.view.writablePasteboardTypes { expect(e.view.writeSelection(to: pb, type: type)) }
        // Other apps get Markdown, or a link in rich text.
        expect(pb.string(forType: .string) == "a [Site](https://site.dev) b")
        let rich = try require(NoteDocument.read(from: pb, type: .rtf))
        expect(rich.string == "a Site b")
        // Another note gets the chip itself, as a separate copy.
        let f = Editor()
        f.event { _ = f.view.readSelection(from: pb, type: NoteDocument.noteFragmentType) }
        expect(f.text == e.text)
        expect(f.view.links == e.view.links)
        let original = try require(e.attribute(.attachment, at: 2) as? LinkChipAttachment)
        let copy = try require(f.attribute(.attachment, at: 2) as? LinkChipAttachment)
        expect(original.chip !== copy.chip)
        // A chip copied on its own is just its address.
        e.select(2, 1)
        expect(e.view.writeSelection(to: pb, type: .string))
        expect(pb.string(forType: .string) == "https://site.dev")
    }

    /// Runs `body` with the chip editor replaced; returns what it was asked to show.
    private func withEditor(_ body: (_ shown: () -> (LinkChip, Bool, (LinkChipEditor.Result?) -> Void)?) throws -> Void) rethrows {
        let saved = NoteTextView.presentChipEditor
        defer { NoteTextView.presentChipEditor = saved }
        var shown: (LinkChip, Bool, (LinkChipEditor.Result?) -> Void)?
        NoteTextView.presentChipEditor = { _, chip, isNew, _, finish in shown = (chip, isNew, finish) }
        try body { shown }
    }

    private func withClipboard(_ string: String, _ body: () throws -> Void) rethrows {
        let saved = NoteTextView.linkPasteboard
        let pb = pasteboard(string)
        NoteTextView.linkPasteboard = pb
        defer { NoteTextView.linkPasteboard = saved; pb.releaseGlobally() }
        try body()
    }

    func commandKUsesClipboardAddress() throws {
        Self.stubLookups(["https://found.dev": "Found It"])
        try withClipboard("https://found.dev") {
            try withEditor { shown in
                let e = Editor()
                e.type("x ")
                e.event { e.view.insertLink(nil) }
                let (chip, isNew, finish) = try require(shown())
                expect(isNew && chip.url == "https://found.dev")
                expect(e.text == "x " + Self.chip)
                // Filling in a new chip registers no undo of its own.
                finish(LinkChipEditor.Result(url: "https://found.dev", title: "", icon: nil, iconEdited: false))
                expect(e.view.links.first?.title == "Found It")
                // One undo takes the whole chip away.
                e.undo.undo()
                expect(e.text == "x ")
            }
        }
    }

    func commandKCancelledLeavesNothing() throws {
        Self.stubLookups()
        try withClipboard("not a link") {
            try withEditor { shown in
                let e = Editor()
                e.type("abc")
                e.event { e.view.insertLink(nil) }
                let (chip, _, finish) = try require(shown())
                expect(chip.url.isEmpty)
                e.event { finish(nil) }
                expect(e.text == "abc")
                expect(e.view.links.isEmpty)
                // An empty address also drops the new chip.
                e.event { e.view.insertLink(nil) }
                let (_, _, finish2) = try require(shown())
                e.event { finish2(LinkChipEditor.Result(url: "", title: "t", icon: nil, iconEdited: false)) }
                expect(e.text == "abc")
            }
        }
    }

    func commandKUsesSelectionAsTitle() throws {
        Self.stubLookups(["https://typed.dev": "Ignored"])
        try withClipboard("") {
            try withEditor { shown in
                let e = Editor()
                e.type("read this now")
                e.select(5, 4)
                e.event { e.view.toggleBold(nil) }
                e.event { e.view.insertLink(nil) }
                let (chip, _, finish) = try require(shown())
                expect(chip.title == "this")
                e.event { finish(LinkChipEditor.Result(url: LinkChip.normalized("typed.dev"), title: "this", icon: nil,
                                                       iconEdited: false)) }
                expect(e.text == "read \(Self.chip) now")
                expect(e.view.links == [NoteLink(location: 5, url: "https://typed.dev", title: "this")])
                // The chip keeps the bold of the text it replaced.
                expect(e.view.boldSpans == [Span(5, 1)])
            }
        }
    }

    func editingExistingChipIsUndoable() throws {
        Self.stubLookups(["https://new.dev": "New Page"])
        try withEditor { shown in
            let e = Editor()
            paste("[Old](https://old.dev)", into: e)
            let attachment = try require(e.attribute(.attachment, at: 0) as? LinkChipAttachment)
            e.view.editChip(attachment, at: 0, isNew: false)
            let (_, isNew, finish) = try require(shown())
            expect(!isNew)
            // A new address with the old title untouched looks the title up again.
            e.event { finish(LinkChipEditor.Result(url: "https://new.dev", title: "Old", icon: nil, iconEdited: false)) }
            expect(e.view.links.first?.url == "https://new.dev")
            expect(e.view.links.first?.title == "New Page")
            e.undo.undo()
            expect(e.view.links.first?.url == "https://old.dev" && e.view.links.first?.title == "Old")
            // Clearing the address removes the chip.
            e.view.editChip(try require(e.attribute(.attachment, at: 0) as? LinkChipAttachment), at: 0, isNew: false)
            e.event { try! require(shown()).2(LinkChipEditor.Result(url: "", title: "Old", icon: nil, iconEdited: false)) }
            expect(e.text.isEmpty)
        }
    }

    func editingChipFocusesItsNote() throws {
        Self.stubLookups()
        try withEditor { shown in
            let windows = (0..<2).map { _ in
                NSWindow(contentRect: NSRect(x: 0, y: 0, width: 300, height: 200), styleMask: [.titled], backing: .buffered, defer: false)
            }
            defer { windows.forEach { $0.orderOut(nil) } }
            let (front, back) = (Editor(), Editor())
            windows[0].contentView = front.view
            windows[1].contentView = back.view
            paste("https://example.com", into: back)
            windows[1].orderFront(nil)
            windows[0].makeKeyAndOrderFront(nil)
            windows[0].makeFirstResponder(front.view)
            let attachment = try require(back.attribute(.attachment, at: 0) as? LinkChipAttachment)
            back.view.editChip(attachment, at: 0, isNew: false)
            expect(shown() != nil)
            expect(windows[1].firstResponder === back.view)
            expect(windows[1].orderedIndex < windows[0].orderedIndex)
        }
    }

    func chipSizesFollowText() throws {
        Self.stubLookups()
        let e = Editor()
        paste("https://example.com", into: e)
        let small = e.view.rect(forCharacterAt: 0)
        e.view.style = NoteStyle(fontSize: 28)
        let large = e.view.rect(forCharacterAt: 0)
        expect(small.width > 40 && large.width > small.width * 1.5)
        expect(large.height > small.height)
        // The pointer finds the chip where it's drawn.
        expect(e.view.chip(at: NSPoint(x: large.midX, y: large.midY))?.0 == 0)
    }
}

@MainActor
let linkChecks: [(String, () throws -> Void)] = [
    ("LinkChipTests.pastedAddressBecomesChip", { LinkChipTests().pastedAddressBecomesChip() }),
    ("LinkChipTests.chipIgnoresBoldAndItalic", { LinkChipTests().chipIgnoresBoldAndItalic() }),
    ("LinkChipTests.addressInCodeOrProseStaysText", { LinkChipTests().addressInCodeOrProseStaysText() }),
    ("LinkChipTests.markdownLinksBecomeChips", { LinkChipTests().markdownLinksBecomeChips() }),
    ("LinkChipTests.chipsSaveAndLoad", { try LinkChipTests().chipsSaveAndLoad() }),
    ("LinkChipTests.copyingChips", { try LinkChipTests().copyingChips() }),
    ("LinkChipTests.commandKUsesClipboardAddress", { try LinkChipTests().commandKUsesClipboardAddress() }),
    ("LinkChipTests.commandKCancelledLeavesNothing", { try LinkChipTests().commandKCancelledLeavesNothing() }),
    ("LinkChipTests.commandKUsesSelectionAsTitle", { try LinkChipTests().commandKUsesSelectionAsTitle() }),
    ("LinkChipTests.editingExistingChipIsUndoable", { try LinkChipTests().editingExistingChipIsUndoable() }),
    ("LinkChipTests.editingChipFocusesItsNote", { try LinkChipTests().editingChipFocusesItsNote() }),
    ("LinkChipTests.chipSizesFollowText", { try LinkChipTests().chipSizesFollowText() }),
]
