import AppKit
@testable import GobyCore
@testable import GobyKit

/// Checks for the restructuring audit: content taken from the editor in one pass, and saved
/// locations that agree with the saved text.
@MainActor
struct AuditTests {
    /// A highlight after a tag is saved where it is in the saved text, where the tag is `#name`.
    func highlightsAfterTagsKeepTheirPlace() throws {
        let e = Editor()
        e.type("#garden hello")
        e.type(" ")
        let ns = e.view.string as NSString
        e.view.setSelectedRange(ns.range(of: "hello"))
        e.event { e.view.toggleHighlight(nil) }
        var note = Note()
        note.takeContent(from: e.view)
        let saved = note.text as NSString
        let highlight = try require(note.highlights.first)
        expect(saved.substring(with: highlight.range) == "hello")
    }

    /// Paragraphs come one after the other, from the one a range starts in, with their line breaks.
    func paragraphsWalkInOrder() {
        let ns = "a\nbb\nc" as NSString
        expect(Array(ns.paragraphs()) == [NSRange(location: 0, length: 2), NSRange(location: 2, length: 3), NSRange(location: 5, length: 1)])
        expect(Array(ns.paragraphs(in: NSRange(location: 3, length: 1))) == [NSRange(location: 2, length: 3)])
        expect(Array(ns.paragraphs(in: NSRange(location: 1, length: 2))) == [NSRange(location: 0, length: 2), NSRange(location: 2, length: 3)])
        // A range running past the end stops at the end.
        expect(Array(ns.paragraphs(in: NSRange(location: 5, length: 9))) == [NSRange(location: 5, length: 1)])
        expect(Array(("" as NSString).paragraphs()).isEmpty)
    }

    /// Note ▸ Star works in a note's own window, reading Unstar once it's starred.
    func starWorksInANoteWindow() {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("goby-star-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let notes = NotesController(store: NoteStore(directory: directory))
        notes.store.load()
        let controller = notes.newNote()
        defer { controller.window?.close() }
        let item = NSMenuItem(title: "Star", action: #selector(NoteWindowController.toggleStarred(_:)), keyEquivalent: "")
        expect(controller.validateMenuItem(item) && item.title == "Star")
        controller.toggleStarred(item)
        expect(notes.store.note(controller.note.id)?.starred == true)
        expect(controller.validateMenuItem(item) && item.title == "Unstar")
    }
}

@MainActor
let auditChecks: [(String, () throws -> Void)] = [
    ("Audit: highlights after tags keep their place", { try AuditTests().highlightsAfterTagsKeepTheirPlace() }),
    ("Audit: paragraphs walk in order", { AuditTests().paragraphsWalkInOrder() }),
    ("Audit: Star works in a note window", { AuditTests().starWorksInANoteWindow() }),
]
