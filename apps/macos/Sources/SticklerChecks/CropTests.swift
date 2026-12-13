import AppKit
import UniformTypeIdentifiers
@testable import SticklerCore
@testable import SticklerKit

/// Cropping images: the crop's arithmetic, crop mode, and how a crop is saved and copied.
@MainActor
struct CropTests {
    /// A note with one 100×50 image (shown 100 wide), selected.
    private func editorWithImage(_ given: Data? = nil) throws -> (Editor, ImageAttachment) {
        let e = Editor()
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.declareTypes([.png], owner: nil)
        pb.setData(given ?? ImageTests.png(width: 100, height: 50), forType: .png)
        e.event { _ = e.view.pasteImages(from: pb) }
        let attachment = try require(e.view.textStorage?.attribute(.attachment, at: 0, effectiveRange: nil) as? ImageAttachment)
        return (e, attachment)
    }

    private func shownRect(_ e: Editor) throws -> NSRect {
        let a = try require(e.view.textStorage?.attribute(.attachment, at: 0, effectiveRange: nil) as? ImageAttachment)
        e.view.layoutManager?.ensureLayout(for: e.view.textContainer!)
        return a.block.imageRect(inCell: e.view.rect(forCharacterAt: 0))
    }

    func geometry() {
        // The whole image is placed so the part shown stays where it is.
        let shown = NSRect(x: 20, y: 10, width: 50, height: 40)
        let crop = NSRect(x: 0.5, y: 0.2, width: 0.5, height: 0.8)
        let full = ImageCrop.fullRect(shown: shown, crop: crop)
        expect(full == NSRect(x: -30, y: 0, width: 100, height: 50))
        expect(ImageCrop.rect(of: crop, in: full) == shown)
        expect(ImageCrop.fullRect(shown: shown, crop: nil) == shown)

        let whole = ImageCrop.whole
        let box = NSRect(x: 0, y: 0, width: 200, height: 100)
        // Dragging the left edge in by 50 points takes a quarter off.
        let left = ImageCrop.dragged(whole, edge: ImageEdge(horizontal: -1, vertical: 0), by: NSPoint(x: 50, y: 30), in: box)
        expect(left == NSRect(x: 0.25, y: 0, width: 0.75, height: 1))
        // A corner moves both edges; dragging outward stops at the image's edge.
        let corner = ImageCrop.dragged(left, edge: ImageEdge(horizontal: -1, vertical: 1), by: NSPoint(x: -500, y: -50), in: box)
        expect(corner == NSRect(x: 0, y: 0, width: 1, height: 0.5))
        // An edge can't pass the opposite one: the crop stays at least `minSize` points.
        let squeezed = ImageCrop.dragged(whole, edge: ImageEdge(horizontal: 1, vertical: 0), by: NSPoint(x: -1000, y: 0), in: box)
        expect(abs(squeezed.width * box.width - ImageCrop.minSize) < 0.001 && squeezed.minX == 0)
        // Moving the crop keeps it inside the image.
        let half = NSRect(x: 0.25, y: 0.25, width: 0.5, height: 0.5)
        expect(ImageCrop.panned(half, by: NSPoint(x: 20, y: 0), in: box) == NSRect(x: 0.35, y: 0.25, width: 0.5, height: 0.5))
        expect(ImageCrop.panned(half, by: NSPoint(x: -900, y: 900), in: box) == NSRect(x: 0, y: 0.5, width: 0.5, height: 0.5))
        // A crop of the whole image is no crop.
        expect(ImageBlock.normalized(whole) == nil)
        let clipped = ImageBlock.normalized(NSRect(x: -0.25, y: 0, width: 0.75, height: 1.5))
        expect(clipped == NSRect(x: 0, y: 0, width: 0.5, height: 1))
    }

    func croppingInCropMode() throws {
        let (e, attachment) = try editorWithImage()
        let file = attachment.block.file
        let session = try require(e.view.beginCrop(attachment, at: 0, quick: false))
        expect(attachment.block.isBeingCropped)
        expect(e.view.subviews.contains { $0 === session.overlay })
        // While cropping, the whole image is laid over the note where it already is.
        let frames = try require(e.view.cropFrames())
        let before = try shownRect(e)
        expect(frames.full == frames.crop && frames.full == before)
        // Keep the right half. The note lays it out as it'll be, so its left edge stays put
        // and the whole image moves left around it.
        session.crop = NSRect(x: 0.5, y: 0, width: 0.5, height: 1)
        let during = try require(e.view.cropFrames())
        expect(during.crop.minX == frames.crop.minX && during.crop.width == 50)
        expect(during.full.width == frames.full.width && abs(during.full.midX - frames.full.minX) < 0.01)
        // Taking off the top keeps the top edge where it was too.
        session.crop = NSRect(x: 0.5, y: 0.5, width: 0.5, height: 0.5)
        let lower = try require(e.view.cropFrames())
        expect(lower.crop.minY == frames.crop.minY && lower.crop.height == 25)
        expect(abs(lower.full.minY - (frames.crop.minY - 25)) < 0.01)
        session.crop = NSRect(x: 0.5, y: 0, width: 0.5, height: 1)
        e.event { e.view.endCrop(commit: true) }
        expect(e.view.cropSession == nil && !e.view.subviews.contains { $0 === session.overlay })
        let image = try require(e.view.images.first)
        expect(image.crop == NoteImage.Crop(x: 0.5, y: 0, width: 0.5, height: 1))
        // The original is kept, and the image keeps its scale: half as wide.
        expect(image.file == file && ImageStore.shared.data(for: file) != nil)
        expect(image.maxWidth == 50)
        let shown = try shownRect(e)
        expect(shown.width == 50 && shown.height == 50)
        expect(e.view.selectedRange() == NSRange(location: 0, length: 1))
        expect(e.undo.undoActionName == "Crop Image")

        // Cropping again starts from the crop there is, with the whole image around it.
        let again = try require(e.view.beginCrop(try require(e.view.textStorage?.attribute(.attachment, at: 0, effectiveRange: nil) as? ImageAttachment),
                                                 at: 0, quick: false))
        let around = try require(e.view.cropFrames())
        expect(around.full.width == 100 && around.full.maxX == around.crop.maxX)
        again.crop = ImageCrop.whole
        // Escape (or Undo) leaves it as it was.
        e.view.endCrop(commit: false)
        expect(e.view.images.first?.crop == image.crop)
        expect(!again.block.isBeingCropped && e.view.cropSession == nil)

        e.undo.undo()
        expect(e.view.images.first?.crop == nil && e.view.images.first?.maxWidth == 100)
    }

    func removingAndSavingCrops() throws {
        let (e, attachment) = try editorWithImage()
        e.view.beginCrop(attachment, at: 0, quick: true)
        e.view.cropSession?.crop = NSRect(x: 0, y: 0, width: 0.25, height: 0.5)
        e.event { e.view.endCrop(commit: true) }
        let cropped = try require(e.view.images.first)
        expect(cropped.maxWidth == 25)
        // It saves with the note, and loads back the same.
        let note = Note(version1: Note(text: e.text, images: [cropped]))
        let decoded = try JSONDecoder().decode(Note.self, from: try JSONEncoder().encode(note))
        expect(decoded.images == [cropped])
        let f = Editor()
        f.view.setContent(NoteDocument.attributedString(decoded))
        expect(f.view.images == [cropped])
        // A crop that makes no sense is dropped when loading.
        let json = #"{"location":0,"file":"f.png","crop":{"x":2,"y":0,"width":1,"height":1}}"#
        let odd = try JSONDecoder().decode(NoteImage.self, from: Data(json.utf8))
        expect(odd.crop == nil)
        // Notes without crops are written as before.
        let plain = String(decoding: try JSONEncoder().encode(NoteImage(location: 0, file: "f.png")), as: UTF8.self)
        expect(!plain.contains("crop"))

        // Remove Crop shows the whole image at the same scale.
        e.select(0, 1)
        e.event { e.view.removeImageCrop(nil) }
        expect(e.view.images.first?.crop == nil && e.view.images.first?.maxWidth == 100)
        e.undo.undo()
        expect(e.view.images.first == cropped)
    }

    func copyingCroppedImages() throws {
        let (e, _) = try editorWithImage()
        e.event { e.view.insertText("Some text under the image to see", replacementRange: NSRange(location: 1, length: 0)); e.view.updateImage(at: 0, actionName: "Crop") { $0.crop = NSRect(x: 0.5, y: 0, width: 0.5, height: 0.5) } }
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        let saved = NoteTextView.imagePasteboard
        NoteTextView.imagePasteboard = pb
        defer { NoteTextView.imagePasteboard = saved }
        e.select(0, 1)
        e.event { e.view.copyImage(nil) }
        // Other apps get just the part that's shown.
        let rep = try require(pb.data(forType: .png).flatMap(NSBitmapImageRep.init(data:)))
        expect(rep.pixelsWide == 50 && rep.pixelsHigh == 25)
        // Another note gets the whole image with its crop.
        e.select(0, 1)
        expect(e.view.writeSelection(to: pb, types: e.view.writablePasteboardTypes))
        let g = Editor()
        g.event { _ = g.view.readSelection(from: pb, type: NoteDocument.noteFragmentType) }
        expect(g.view.images.first?.crop == NoteImage.Crop(x: 0.5, y: 0, width: 0.5, height: 0.5))
        // Vectors are cropped too.
        let svg = try require(ImageStore.shared.add(ImageTests.svg, type: .svg))
        let block = ImageBlock(file: svg, crop: NSRect(x: 0, y: 0, width: 0.5, height: 1))
        expect(block.naturalSize == NSSize(width: 60, height: 60))
        expect(block.croppedPNG.flatMap(NSBitmapImageRep.init(data:))?.size == NSSize(width: 60, height: 60))
    }

    func cropMenu() throws {
        let (e, attachment) = try editorWithImage()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 320, height: 400), styleMask: [.titled], backing: .buffered, defer: true)
        window.contentView = e.view
        defer { window.contentView = nil }
        let point = e.view.convert(try shownRect(e).center, to: nil)
        let event = try require(NSEvent.mouseEvent(with: .rightMouseDown, location: point, modifierFlags: [], timestamp: 0,
                                                   windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1))
        let titles = (e.view.imageMenu(for: event)?.items ?? []).map(\.title)
        expect(titles.contains("Crop") && !titles.contains("Remove Crop"))
        // Crop mode takes the keyboard; Return is Done.
        e.view.cropImage(e.view.imageMenu(for: event)?.items.first { $0.title == "Crop" })
        let session = try require(e.view.cropSession)
        expect(window.firstResponder === session.overlay)
        expect(attachment.block.isBeingCropped)
        session.crop = NSRect(x: 0, y: 0, width: 0.5, height: 1)
        e.event { session.overlay.done(nil) }
        expect(window.firstResponder === e.view)
        expect(e.view.images.first?.crop != nil)
        let after = (e.view.imageMenu(for: event)?.items ?? []).map(\.title)
        expect(after.contains("Remove Crop"))
    }

    /// Drags with real mouse events: ⌘-dragging the right edge crops; a plain drag resizes; in
    /// crop mode, dragging inside the crop moves it and clicking outside it is done.
    func draggingCrops() throws {
        let (e, _) = try editorWithImage()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 320, height: 400), styleMask: [.titled], backing: .buffered, defer: false)
        window.contentView = e.view
        defer { window.contentView = nil }
        func mouse(_ type: NSEvent.EventType, _ p: NSPoint, _ flags: NSEvent.ModifierFlags = [], clicks: Int = 1) -> NSEvent? {
            NSEvent.mouseEvent(with: type, location: e.view.convert(p, to: nil), modifierFlags: flags, timestamp: 0,
                               windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: clicks, pressure: 1)
        }
        func drag(from start: NSPoint, to end: NSPoint, _ flags: NSEvent.ModifierFlags = [], in view: NSView? = nil) throws {
            for event in [mouse(.leftMouseDragged, end, flags), mouse(.leftMouseUp, end, flags)] {
                NSApp.postEvent(try require(event), atStart: false)
            }
            let down = try require(mouse(.leftMouseDown, start, flags))
            e.event { (view ?? e.view).mouseDown(with: down) }
        }
        var rect = try shownRect(e)
        try drag(from: NSPoint(x: rect.maxX, y: rect.midY), to: NSPoint(x: rect.maxX - 40, y: rect.midY), .command)
        expect(e.view.cropSession == nil)
        expect(e.view.images.first?.crop == NoteImage.Crop(x: 0, y: 0, width: 0.6, height: 1))
        expect(e.view.images.first?.maxWidth == 60)

        // Crop mode: drag the image left under the crop, then click outside to finish.
        let attachment = try require(e.view.textStorage?.attribute(.attachment, at: 0, effectiveRange: nil) as? ImageAttachment)
        let session = try require(e.view.beginCrop(attachment, at: 0, quick: false))
        let crop = try require(e.view.cropFrames()).crop
        try drag(from: NSPoint(x: crop.midX, y: crop.midY), to: NSPoint(x: crop.midX - 100, y: crop.midY), in: session.overlay)
        expect(e.view.cropSession === session)
        expect(abs(session.crop.minX - 0.4) < 0.001)
        let away = try require(mouse(.leftMouseDown, NSPoint(x: 300, y: 380)))
        e.event { session.overlay.mouseDown(with: away) }
        expect(e.view.cropSession == nil)
        let moved = try require(e.view.images.first?.crop)
        expect(abs(moved.x - 0.4) < 0.001 && moved.width == 0.6)

        // ⌘-double-clicking takes the crop off, and Undo puts it back; in crop mode, it shows the
        // whole image without leaving.
        rect = try shownRect(e)
        let twice = try require(mouse(.leftMouseDown, rect.center, .command, clicks: 2))
        e.event { e.view.mouseDown(with: twice) }
        expect(e.view.images.first?.crop == nil && e.view.images.first?.maxWidth == 100)
        e.undo.undo()
        expect(e.view.images.first?.crop == moved)
        let again = try require(e.view.beginCrop(try require(e.view.textStorage?.attribute(.attachment, at: 0, effectiveRange: nil) as? ImageAttachment),
                                                 at: 0, quick: false))
        let inside = try require(mouse(.leftMouseDown, try require(e.view.cropFrames()).crop.center, .command, clicks: 2))
        e.event { again.overlay.mouseDown(with: inside) }
        expect(e.view.cropSession === again && again.crop == ImageCrop.whole)
        e.view.endCrop(commit: false)
        expect(e.view.images.first?.crop == moved)

        // Without ⌘, the edge still resizes.
        rect = try shownRect(e)
        try drag(from: NSPoint(x: rect.maxX, y: rect.midY), to: NSPoint(x: rect.maxX + 20, y: rect.midY))
        expect(e.view.images.first?.maxWidth == 80 && e.view.images.first?.crop == moved)
    }
}

extension CropTests {
    /// An image that fills the width keeps filling it while it's cropped, growing as it narrows.
    func fillWidthCrops() throws {
        let (e, _) = try editorWithImage(ImageTests.png(width: 1000, height: 500))
        e.event { e.view.updateImage(at: 0, actionName: "Fill") { $0.maxWidth = nil } }
        let attachment = try require(e.view.textStorage?.attribute(.attachment, at: 0, effectiveRange: nil) as? ImageAttachment)
        let session = try require(e.view.beginCrop(attachment, at: 0, quick: false))
        let before = try require(e.view.cropFrames())
        session.crop = NSRect(x: 0, y: 0, width: 0.5, height: 1)
        let during = try require(e.view.cropFrames())
        // Its edges stay where they were, and it's twice as tall.
        expect(during.crop.minX == before.crop.minX && during.crop.maxX == before.crop.maxX)
        expect(during.crop.height == 2 * before.crop.height && during.full.width == 2 * before.full.width)
        e.event { e.view.endCrop(commit: true) }
        expect(e.view.images.first?.maxWidth == nil)
        let after = try shownRect(e)
        expect(after == during.crop)
    }
}

private extension NSRect {
    var center: NSPoint { NSPoint(x: midX, y: midY) }
}

@MainActor
let cropChecks: [(String, () throws -> Void)] = [
    ("CropTests.fillWidthCrops", { try CropTests().fillWidthCrops() }),
    ("CropTests.geometry", { CropTests().geometry() }),
    ("CropTests.croppingInCropMode", { try CropTests().croppingInCropMode() }),
    ("CropTests.removingAndSavingCrops", { try CropTests().removingAndSavingCrops() }),
    ("CropTests.copyingCroppedImages", { try CropTests().copyingCroppedImages() }),
    ("CropTests.cropMenu", { try CropTests().cropMenu() }),
    ("CropTests.draggingCrops", { try CropTests().draggingCrops() }),
]
