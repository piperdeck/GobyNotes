import AppKit
@testable import GobyCore
@testable import GobyKit

/// A drag as a note sees it: from `source`, at `point` (in the destination's coordinates).
final class FakeDrag: NSObject, NSDraggingInfo {
    let pb: NSPasteboard
    let location: NSPoint
    let source: AnyObject?
    let mask: NSDragOperation
    init(_ pb: NSPasteboard, at point: NSPoint, in view: NSView, from source: AnyObject?, mask: NSDragOperation = [.move, .copy]) {
        self.pb = pb
        location = view.convert(point, to: nil)
        self.source = source
        self.mask = mask
    }
    var draggingDestinationWindow: NSWindow? { nil }
    var draggingSourceOperationMask: NSDragOperation { mask }
    var draggingLocation: NSPoint { location }
    var draggedImageLocation: NSPoint { location }
    var draggedImage: NSImage? { nil }
    var draggingPasteboard: NSPasteboard { pb }
    var draggingSource: Any? { source }
    var draggingSequenceNumber: Int { 1 }
    func slideDraggedImage(to screenPoint: NSPoint) {}
    var draggingFormation: NSDraggingFormation = .default
    var animatesToDestination = false
    var numberOfValidItemsForDrop = 1
    func enumerateDraggingItems(options enumOpts: NSDraggingItemEnumerationOptions = [], for view: NSView?,
                                classes classArray: [AnyClass], searchOptions: [NSPasteboard.ReadingOptionKey: Any] = [:],
                                using block: @escaping (NSDraggingItem, Int, UnsafeMutablePointer<ObjCBool>) -> Void) {}
    var springLoadingHighlight: NSSpringLoadingHighlight { .none }
    func resetSpringLoading() {}
}

/// Dragging text, images and mixed selections within and between notes.
@MainActor
struct DragTests {
    static let mark = "\u{FFFC}"

    /// Starts a drag of `range` in `from`, and returns its pasteboard.
    private func drag(_ range: NSRange, in from: Editor) throws -> NSPasteboard {
        let items = from.view.startDrag(of: range)
        _ = try require(items.first)
        let pb = NSPasteboard(name: NSPasteboard.Name("goby-test-\(UUID().uuidString)"))
        pb.clearContents()
        pb.writeObjects(items)
        return pb
    }

    /// A point just after the character at `index`, on its line.
    private func after(_ index: Int, in e: Editor) -> NSPoint {
        let r = e.view.rect(forCharacterAt: index)
        return NSPoint(x: r.maxX + 1, y: r.midY)
    }

    private func drop(_ pb: NSPasteboard, on e: Editor, at point: NSPoint, from source: Editor, copying: Bool = false) -> Bool {
        let info = FakeDrag(pb, at: point, in: e.view, from: source.view, mask: copying ? .copy : [.move, .copy])
        var done = false
        e.event { done = e.view.performDragOperation(info) }
        return done
    }

    private func image(_ e: Editor) -> NoteImage? { e.view.images.first }

    func textMovesBetweenNotes() throws {
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(text: "one two three", bold: [Span(4, 3)], italic: []))
        let f = Editor()
        f.type("abc")
        let pb = try drag(NSRange(location: 4, length: 4), in: e)
        defer { pb.releaseGlobally() }
        // Other apps get plain text.
        expect(pb.string(forType: .string) == "two ")
        expect(drop(pb, on: f, at: after(2, in: f), from: e))
        expect(f.text == "abctwo ")
        expect(f.view.boldSpans == [Span(3, 3)])
        expect(f.view.selectedRange() == NSRange(location: 3, length: 4))
        expect(f.undo.undoActionName == "Move")
        // The note it came from removes it once the drop is done.
        e.event { e.view.finishDrag(operation: .move) }
        expect(e.text == "one three")
        e.undo.undo()
        expect(e.text == "one two three")
    }

    func optionCopiesInstead() throws {
        let e = Editor()
        e.type("keep me")
        let f = Editor()
        let pb = try drag(NSRange(location: 0, length: 4), in: e)
        defer { pb.releaseGlobally() }
        expect(drop(pb, on: f, at: NSPoint(x: 20, y: 10), from: e, copying: true))
        expect(f.text == "keep")
        expect(f.undo.undoActionName == "Copy")
        e.event { e.view.finishDrag(operation: .copy) }
        expect(e.text == "keep me")
    }

    func imageKeepsItsSettingsInAnotherNote() throws {
        let file = try require(ImageStore.shared.add(ImageTests.png(width: 40, height: 20), type: .png))
        let settings = NoteImage(location: 2, file: file, maxWidth: 30, alignment: .center, background: .dark)
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(text: "a\n\(Self.mark)\nb", bold: [], italic: [], images: [settings]))
        let f = Editor()
        f.type("x\ny")
        let pb = try drag(NSRange(location: 2, length: 1), in: e)
        defer { pb.releaseGlobally() }
        // Other apps get the image file itself.
        expect(pb.data(forType: .png) == ImageStore.shared.data(for: file))
        // Images go between paragraphs: here, above the first line.
        expect(drop(pb, on: f, at: NSPoint(x: 30, y: 2), from: e))
        expect(f.text == "\(Self.mark)\nx\ny")
        var moved = settings
        moved.location = 0
        expect(image(f) == moved)
        expect(f.view.selectedRange() == NSRange(location: 0, length: 2))
        // Moved: its line goes from the note it came from.
        e.event { e.view.finishDrag(operation: .move) }
        expect(e.text == "a\nb" && e.view.images.isEmpty)
    }

    func severalImagesGoToOtherAppsOneByOne() throws {
        let one = try require(ImageStore.shared.add(ImageTests.png(width: 40, height: 20), type: .png))
        let two = try require(ImageStore.shared.add(ImageTests.png(width: 20, height: 40), type: .png))
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(text: "a\n\(Self.mark)\n\(Self.mark)\nb", bold: [], italic: [],
                                                        images: [NoteImage(location: 2, file: one), NoteImage(location: 4, file: two)]))
        let items = e.view.startDrag(of: NSRange(location: 2, length: 3))
        e.view.finishDrag(operation: .copy)
        expect(items.count == 2)
        expect(items.first?.data(forType: NoteDocument.noteFragmentType) != nil)
        expect(items.map { $0.data(forType: .png) } == [ImageStore.shared.data(for: one), ImageStore.shared.data(for: two)])
        // With text among them, other apps get the text, and the images stay together.
        let mixed = e.view.startDrag(of: NSRange(location: 0, length: 5))
        e.view.finishDrag(operation: .copy)
        expect(mixed.count == 1 && mixed.first?.data(forType: .png) == nil)
    }

    func mixedSelectionMovesWithinNote() throws {
        let file = try require(ImageStore.shared.add(ImageTests.png(width: 40, height: 20), type: .png))
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(text: "a\n\(Self.mark)\nb\nc", bold: [Span(0, 1)], italic: [],
                                                        images: [NoteImage(location: 2, file: file, maxWidth: 25)]))
        // "a" and the image, as whole lines.
        let pb = try drag(NSRange(location: 0, length: 4), in: e)
        defer { pb.releaseGlobally() }
        let end = e.view.rect(forCharacterAt: 6)
        expect(drop(pb, on: e, at: NSPoint(x: 20, y: end.maxY + 30), from: e))
        expect(e.text == "b\nc\na\n\(Self.mark)\n")
        expect(e.view.boldSpans == [Span(4, 1)])
        expect(image(e)?.maxWidth == 25 && image(e)?.location == 6)
        // The move was done by the drop; finishing the drag doesn't remove anything more.
        e.view.finishDrag(operation: .move)
        expect(e.text == "b\nc\na\n\(Self.mark)\n")
        e.undo.undo()
        expect(e.text == "a\n\(Self.mark)\nb\nc")
    }

    func textMovesWithinNote() throws {
        let e = Editor()
        e.type("hello world")
        let pb = try drag(NSRange(location: 0, length: 6), in: e)
        defer { pb.releaseGlobally() }
        // Dropping onto itself does nothing.
        let inside = FakeDrag(pb, at: after(2, in: e), in: e.view, from: e.view)
        expect(e.view.dropTarget(for: inside) == nil)
        expect(drop(pb, on: e, at: after(10, in: e), from: e))
        expect(e.text == "worldhello ")
        e.event { e.view.finishDrag(operation: .move) }
        expect(e.text == "worldhello ")
    }
}

@MainActor
let dragChecks: [(String, () throws -> Void)] = [
    ("DragTests.textMovesBetweenNotes", { try DragTests().textMovesBetweenNotes() }),
    ("DragTests.optionCopiesInstead", { try DragTests().optionCopiesInstead() }),
    ("DragTests.imageKeepsItsSettingsInAnotherNote", { try DragTests().imageKeepsItsSettingsInAnotherNote() }),
    ("DragTests.severalImagesGoToOtherAppsOneByOne", { try DragTests().severalImagesGoToOtherAppsOneByOne() }),
    ("DragTests.mixedSelectionMovesWithinNote", { try DragTests().mixedSelectionMovesWithinNote() }),
    ("DragTests.textMovesWithinNote", { try DragTests().textMovesWithinNote() }),
]
