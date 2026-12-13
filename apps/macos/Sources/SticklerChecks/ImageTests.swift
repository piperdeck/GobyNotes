import AppKit
import UniformTypeIdentifiers
@testable import SticklerCore
@testable import SticklerKit

/// Images: pasting them, how they're laid out, changing them, and copying, saving and loading them.
@MainActor
struct ImageTests {
    static let mark = "\u{FFFC}"

    static func png(width: Int, height: Int, color: NSColor = .systemRed) -> Data {
        let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8,
                                   samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                                   bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        color.setFill()
        NSRect(x: 0, y: 0, width: width, height: height).fill()
        NSGraphicsContext.restoreGraphicsState()
        return rep.representation(using: .png, properties: [:])!
    }

    static let svg = Data(#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60"><rect width="120" height="60" fill="blue"/></svg>"#.utf8)

    private func pasteboard(_ items: [(NSPasteboard.PasteboardType, Data)], string: String? = nil) -> NSPasteboard {
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        pb.declareTypes(items.map(\.0) + (string != nil ? [.string] : []), owner: nil)
        for (type, data) in items { pb.setData(data, forType: type) }
        if let string { pb.setString(string, forType: .string) }
        return pb
    }

    private func paste(_ data: Data, type: UTType = .png, into e: Editor) {
        let pb = pasteboard([(NSPasteboard.PasteboardType(type.identifier), data)])
        defer { pb.releaseGlobally() }
        e.event { _ = e.view.pasteImages(from: pb) }
    }

    private func attachment(_ e: Editor, at index: Int) -> ImageAttachment? {
        e.attribute(.attachment, at: index) as? ImageAttachment
    }

    /// The image's rect inside the editor, laid out.
    private func shownRect(_ e: Editor, at index: Int) throws -> NSRect {
        let a = try require(attachment(e, at: index))
        e.view.layoutManager?.ensureLayout(for: e.view.textContainer!)
        return a.block.imageRect(inCell: e.view.rect(forCharacterAt: index))
    }

    /// A big image shown small is drawn on screen from a copy decoded about as small, with the
    /// same size in points (so crops still apply); printing and PDFs get the image itself.
    func smallImagesDrawFromScaledCopies() throws {
        let file = try require(ImageStore.shared.add(Self.png(width: 3000, height: 2000), type: .png))
        let block = ImageBlock(file: file)
        let full = try require(block.image)
        func drawable(in rect: NSRect, scale: CGFloat, toScreen: Bool) -> NSImage? {
            var result: NSImage?
            if toScreen {
                let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(400 * scale), pixelsHigh: Int(400 * scale),
                                           bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                           colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
                rep.size = NSSize(width: 400, height: 400)
                NSGraphicsContext.saveGraphicsState()
                NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
                result = block.drawable(in: rect)
                NSGraphicsContext.restoreGraphicsState()
            } else {
                let data = NSMutableData()
                var box = CGRect(x: 0, y: 0, width: 400, height: 400)
                let pdf = CGContext(consumer: CGDataConsumer(data: data)!, mediaBox: &box, nil)!
                pdf.beginPDFPage(nil)
                NSGraphicsContext.saveGraphicsState()
                NSGraphicsContext.current = NSGraphicsContext(cgContext: pdf, flipped: false)
                result = block.drawable(in: rect)
                NSGraphicsContext.restoreGraphicsState()
                pdf.endPDFPage()
            }
            return result
        }
        let pixels = { (image: NSImage?) in image?.representations.first?.cgImage(forProposedRect: nil, context: nil, hints: nil)?.width ?? 0 }
        // 300 points wide on a Retina screen needs 600 pixels: rounded up to a step of 256.
        let small = drawable(in: NSRect(x: 0, y: 0, width: 300, height: 200), scale: 2, toScreen: true)
        expect(small !== full && pixels(small) == 768 && small?.size == full.size)
        // Cropped to a third of its width, it needs three times as many pixels (1,800, rounded up).
        block.crop = NSRect(x: 0, y: 0, width: 1.0 / 3, height: 1)
        expect(pixels(drawable(in: NSRect(x: 0, y: 0, width: 300, height: 600), scale: 2, toScreen: true)) == 2048)
        block.crop = nil
        // Nearly full size, and in a PDF: the image itself.
        expect(drawable(in: NSRect(x: 0, y: 0, width: 1200, height: 800), scale: 2, toScreen: true) === full)
        expect(drawable(in: NSRect(x: 0, y: 0, width: 300, height: 200), scale: 1, toScreen: false) === full)
    }

    /// A block keeps only the image's size: the image (its whole file, and its pixels once drawn)
    /// stays in the store's limited cache, so open notes don't hold every image they show.
    func blocksDontKeepTheirImage() throws {
        let file = try require(ImageStore.shared.add(Self.png(width: 300, height: 100), type: .png))
        let block = ImageBlock(file: file)
        expect(block.size == NSSize(width: 300, height: 100) && block.image != nil)
        expect(!Mirror(reflecting: block).children.contains { "\(type(of: $0.value))".contains("NSImage") })
    }

    /// Copies made in the background: nil until ready, each made once however many ask, and
    /// everyone waiting told when it is.
    func scaledCopiesAreMadeInTheBackground() throws {
        let file = try require(ImageStore.shared.add(Self.png(width: 2000, height: 1000, color: .systemBlue), type: .png))
        var told = 0
        expect(ImageStore.shared.scaled(file, maxPixels: 512) { told += 1 } == nil)
        expect(ImageStore.shared.scaled(file, maxPixels: 512) { told += 1 } == nil)
        let deadline = Date().addingTimeInterval(5)
        while told < 2, Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) }
        expect(told == 2)
        let copy = ImageStore.shared.scaled(file, maxPixels: 512) { told += 1 }
        expect(copy?.size == NSSize(width: 2000, height: 1000))
        expect(copy?.representations.first?.cgImage(forProposedRect: nil, context: nil, hints: nil)?.width == 512)
    }

    func pastedImageGetsItsOwnLine() throws {
        let e = Editor()
        e.type("before")
        let data = Self.png(width: 40, height: 20)
        paste(data, into: e)
        expect(e.text == "before\n\(Self.mark)\n")
        expect(e.caret == e.text.utf16.count)
        let image = try require(e.view.images.first)
        expect(e.view.images.count == 1 && image.location == 7)
        // Shown at its own size, and saved exactly as pasted.
        expect(image.maxWidth == 40)
        expect(ImageStore.shared.data(for: image.file) == data)
        expect(image.file.hasSuffix(".png"))
        // Pasting the same image again reuses its file.
        paste(data, into: e)
        expect(Set(e.view.images.map(\.file)).count == 1)
        e.undo.undo()
        expect(e.view.images.count == 1)
        e.undo.undo()
        expect(e.text == "before")
    }

    func pastingAtStartOfLineAddsNoBlankLine() {
        let e = Editor()
        e.type("a\nb")
        e.select(2)
        paste(Self.png(width: 10, height: 10), into: e)
        expect(e.text == "a\n\(Self.mark)\nb")
        expect(e.caret == 4)
    }

    func textOnClipboardWinsOverImage() {
        let png = Self.png(width: 10, height: 10)
        let withText = pasteboard([(.png, png)], string: "some words")
        let withAddress = pasteboard([(.png, png)], string: "https://example.com/cat.png")
        let fragment = pasteboard([(.png, png), (NoteDocument.noteFragmentType, Data("{}".utf8))])
        defer { [withText, withAddress, fragment].forEach { $0.releaseGlobally() } }
        expect(ImagePasteboard.images(from: withText).isEmpty)
        // Browsers put an image's address beside it.
        expect(ImagePasteboard.images(from: withAddress).count == 1)
        expect(ImagePasteboard.images(from: fragment).isEmpty)
        // Vectors are preferred over bitmaps of the same picture.
        let both = pasteboard([(.tiff, NSImage(data: png)!.tiffRepresentation!), (.pdf, NSView(frame: NSRect(x: 0, y: 0, width: 20, height: 10)).dataWithPDF(inside: NSRect(x: 0, y: 0, width: 20, height: 10)))])
        defer { both.releaseGlobally() }
        expect(ImagePasteboard.images(from: both).first?.type == .pdf)
    }

    func imageFilesFromFinder() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-img-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let a = dir.appendingPathComponent("a.svg"), b = dir.appendingPathComponent("b.png"), t = dir.appendingPathComponent("t.txt")
        try Self.svg.write(to: a)
        try Self.png(width: 8, height: 8).write(to: b)
        try Data("hi".utf8).write(to: t)
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.clearContents()
        pb.writeObjects([a as NSURL, b as NSURL])
        let e = Editor()
        e.event { expect(e.view.pasteImages(from: pb)) }
        expect(e.text == "\(Self.mark)\n\(Self.mark)\n")
        expect(e.view.images.map { ($0.file as NSString).pathExtension } == ["svg", "png"])
        // SVG is drawn as a vector at its own size.
        expect(e.view.images.first?.maxWidth == 120)
        // A file that isn't an image is left to the usual paste.
        pb.clearContents()
        pb.writeObjects([t as NSURL])
        expect(ImagePasteboard.images(from: pb).isEmpty)
    }

    func droppingImages() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-img-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let png = dir.appendingPathComponent("photo.png"), txt = dir.appendingPathComponent("notes.txt")
        try Self.png(width: 12, height: 6).write(to: png)
        try Data("hi".utf8).write(to: txt)
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.clearContents()
        pb.writeObjects([png as NSURL])
        // The Finder also puts the file's name on the pasteboard as text; the image still wins.
        pb.addTypes([.string], owner: nil)
        pb.setString("photo.png", forType: .string)
        expect(ImagePasteboard.mayHoldImages(pb))
        expect(NoteTextView(frame: .zero).readablePasteboardTypes.contains(.fileURL))

        let e = Editor()
        e.type("one\ntwo")
        e.select(7)
        // Dropped mid-text, at the drop point rather than the caret.
        e.event { expect(e.view.dropImages(from: pb, at: 2)) }
        expect(e.text == "on\n\(Self.mark)\ne\ntwo")
        expect(e.undo.undoActionName == "Drop Image")
        // At the end of a line, the line break that's there is used.
        e.event { expect(e.view.dropImages(from: pb, at: 7)) }
        expect(e.text == "on\n\(Self.mark)\ne\n\(Self.mark)\ntwo")
        expect(e.caret == 9)
        // NSTextView's own drop puts the caret at the drop point and reads the pasteboard.
        let f = Editor()
        f.type("a\n")
        f.event { expect(f.view.readSelection(from: pb, type: .fileURL)) }
        expect(f.text == "a\n\(Self.mark)\n")

        // Files that aren't all images aren't taken as images.
        pb.clearContents()
        pb.writeObjects([png as NSURL, txt as NSURL])
        expect(!ImagePasteboard.mayHoldImages(pb))
        expect(!e.view.dropImages(from: pb, at: 0))
        // Nor is text that happens to come with an image.
        pb.clearContents()
        pb.declareTypes([.png, .string], owner: nil)
        pb.setData(Self.png(width: 4, height: 4), forType: .png)
        pb.setString("a caption", forType: .string)
        expect(!ImagePasteboard.mayHoldImages(pb))
    }

    func movingImages() throws {
        let m = Self.mark
        let e = Editor()
        e.type("a\nb\n")
        paste(Self.png(width: 20, height: 10), into: e)
        e.type("c")
        expect(e.text == "a\nb\n\(m)\nc")
        // Up, to the top: its line goes with it.
        e.event { e.view.moveImage(at: 4, to: 0) }
        expect(e.text == "\(m)\na\nb\nc")
        expect(e.view.selectedRange() == NSRange(location: 0, length: 1))
        expect(e.undo.undoActionName == "Move Image")
        // Down, to the end of text that doesn't end in a line break.
        e.event { e.view.moveImage(at: 0, to: e.text.utf16.count) }
        expect(e.text == "a\nb\nc\n\(m)\n")
        // Between two lines.
        e.event { e.view.moveImage(at: 6, to: 2) }
        expect(e.text == "a\n\(m)\nb\nc\n")
        // Dropped where it already is: nothing changes.
        e.view.moveImage(at: 2, to: 4)
        e.view.moveImage(at: 2, to: 2)
        expect(e.text == "a\n\(m)\nb\nc\n")
        // Each move is one undo.
        e.undo.undo()
        expect(e.text == "a\nb\nc\n\(m)\n")
        e.undo.undo()
        expect(e.text == "\(m)\na\nb\nc")
        e.undo.undo()
        expect(e.text == "a\nb\n\(m)\nc")
        expect(e.view.images.count == 1)
        // An image on the last line, with no line break after it, moves without leaving one behind.
        let f = Editor()
        f.type("x\ny")
        f.view.setContent(NoteDocument.attributedString(text: "x\ny\n\(m)", bold: [], italic: [],
                                                        images: [NoteImage(location: 4, file: e.view.images[0].file)]))
        f.event { f.view.moveImage(at: 4, to: 0) }
        expect(f.text == "\(m)\nx\ny")
    }

    func dropSlotsAreBetweenParagraphs() throws {
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(text: "first\nsecond line\nthird", bold: [], italic: []))
        let line2 = e.view.rect(forCharacterAt: 6), line3 = e.view.rect(forCharacterAt: 18)
        let top = try require(e.view.dropSlot(at: NSPoint(x: 40, y: 0)))
        expect(top.index == 0)
        // Just above the middle of the second line is the gap above it.
        let mid = try require(e.view.dropSlot(at: NSPoint(x: 40, y: line2.minY + 2)))
        expect(mid.index == 6)
        expect(mid.y < line2.minY + 1 && mid.y > e.view.rect(forCharacterAt: 0).midY)
        expect(e.view.dropSlot(at: NSPoint(x: 40, y: line3.minY + 2))?.index == 18)
        let end = try require(e.view.dropSlot(at: NSPoint(x: 40, y: line3.maxY + 40)))
        expect(end.index == e.text.utf16.count && end.y > line3.midY)
        // An empty note has one place to drop.
        let f = Editor()
        expect(f.view.dropSlot(at: NSPoint(x: 10, y: 50))?.index == 0)
    }

    func layoutFillsOrCapsWidth() throws {
        let e = Editor()  // 320 wide, with 14 points of inset each side.
        paste(Self.png(width: 100, height: 50), into: e)
        var rect = try shownRect(e, at: 0)
        expect(rect.width == 100 && rect.height == 50)
        expect(rect.minX == e.view.textContainerOrigin.x + ImageBlock.padX)
        // Text after the image never shares its line.
        let line = e.view.rect(forCharacterAt: 0)
        expect(line.width >= e.view.textContainer!.size.width - 1)

        e.event { e.view.updateImage(at: 0, actionName: "Fill Width") { $0.maxWidth = nil } }
        rect = try shownRect(e, at: 0)
        let room = e.view.textContainer!.size.width - 2 * ImageBlock.padX
        expect(rect.width == room.rounded() && rect.height == (room / 2).rounded())
        // A maximum wider than the note shrinks to fit, keeping the image's shape.
        e.event { e.view.updateImage(at: 0, actionName: "Resize") { $0.maxWidth = 2000 } }
        rect = try shownRect(e, at: 0)
        expect(rect.width == room.rounded() && abs(rect.height - rect.width / 2) <= 1)

        e.event { e.view.updateImage(at: 0, actionName: "Resize") { $0.maxWidth = 60 } }
        e.event { e.view.updateImage(at: 0, actionName: "Align") { $0.alignment = .center } }
        let cell = e.view.rect(forCharacterAt: 0)
        rect = try shownRect(e, at: 0)
        expect(abs(rect.midX - cell.midX) <= 1)
        e.event { e.view.updateImage(at: 0, actionName: "Align") { $0.alignment = .right } }
        rect = try shownRect(e, at: 0)
        expect(rect.maxX == cell.maxX - ImageBlock.padX)
    }

    func changesAreUndoable() throws {
        let e = Editor()
        paste(Self.png(width: 100, height: 50), into: e)
        e.event { e.view.updateImage(at: 0, actionName: "Fill Width") { $0.maxWidth = nil } }
        e.event { e.view.updateImage(at: 0, actionName: "Align Image") { $0.alignment = .center } }
        e.event { e.view.updateImage(at: 0, actionName: "Image Background") { $0.background = .white } }
        expect(e.view.images.first == NoteImage(location: 0, file: e.view.images[0].file, maxWidth: nil,
                                                alignment: .center, background: .white))
        expect(e.view.selectedRange() == NSRange(location: 0, length: 1))
        e.undo.undo()
        expect(e.view.images.first?.background == nil)
        e.undo.undo()
        expect(e.view.images.first?.alignment == .left)
        e.undo.undo()
        expect(e.view.images.first?.maxWidth == 100)
        expect(e.text == "\(Self.mark)\n")
    }

    func typingOverTheWidthPickersNumber() throws {
        var applied: CGFloat?? = .none
        let picker = ImageWidthPicker(width: 120, range: 24...4000) { applied = .some($0) }
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 300, height: 80), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentViewController = picker
        picker.viewDidAppear()
        let editor = try require(window.firstResponder as? NSTextView)
        expect(editor.string == "120")
        // The first digit typed over the number is below the minimum, but it's typed all the same.
        editor.selectAll(nil)
        editor.insertText("5", replacementRange: editor.selectedRange())
        editor.insertText("0", replacementRange: editor.selectedRange())
        expect(editor.string == "50")
        // Return applies it, kept within range.
        editor.selectAll(nil)
        editor.insertText("9", replacementRange: editor.selectedRange())
        editor.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        expect(applied == .some(24))
        window.close()
    }

    func widthPickerSetsMaximum() throws {
        let saved = NoteTextView.presentWidthPicker
        defer { NoteTextView.presentWidthPicker = saved }
        var shown: (CGFloat, (CGFloat?) -> Void)?
        NoteTextView.presentWidthPicker = { _, width, _, _, finish in shown = (width, finish) }
        let e = Editor()
        paste(Self.png(width: 100, height: 50), into: e)
        e.view.chooseImageMaxWidth(nil)
        expect(shown == nil)  // Nothing selected.
        e.select(0, 1)
        e.view.chooseImageMaxWidth(nil)
        let (width, finish) = try require(shown)
        expect(width == 100)
        finish(nil)
        expect(e.view.images.first?.maxWidth == 100)
        e.view.chooseImageMaxWidth(nil)
        e.event { try? require(shown).1(72) }
        expect(e.view.images.first?.maxWidth == 72)
    }

    func dragMathFollowsPointer() {
        let start = NSSize(width: 100, height: 50)
        let right = ImageEdge(horizontal: 1, vertical: 0)
        expect(right.width(from: start, delta: NSPoint(x: 30, y: 0), alignment: .left) == 130)
        expect(right.width(from: start, delta: NSPoint(x: 30, y: 0), alignment: .center) == 160)
        let left = ImageEdge(horizontal: -1, vertical: 0)
        expect(left.width(from: start, delta: NSPoint(x: -20, y: 0), alignment: .right) == 120)
        // Dragging the bottom edge keeps the shape: 10 points taller is 20 wider.
        let bottom = ImageEdge(horizontal: 0, vertical: 1)
        expect(bottom.width(from: start, delta: NSPoint(x: 0, y: 10), alignment: .left) == 120)
        let rect = NSRect(x: 10, y: 10, width: 100, height: 50)
        expect(ImageEdge.at(NSPoint(x: 110, y: 60), of: rect) == ImageEdge(horizontal: 1, vertical: 1))
        expect(ImageEdge.at(NSPoint(x: 60, y: 30), of: rect) == nil)
        expect(ImageEdge.at(NSPoint(x: 8, y: 30), of: rect) == ImageEdge(horizontal: -1, vertical: 0))
    }

    func copyingImages() throws {
        let e = Editor()
        e.type("x")
        let data = Self.png(width: 30, height: 30)
        paste(data, into: e)
        e.type("y")
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        // Copy Image puts the original file on the clipboard.
        let saved = NoteTextView.imagePasteboard
        NoteTextView.imagePasteboard = pb
        defer { NoteTextView.imagePasteboard = saved }
        e.select(2, 1)
        e.event { e.view.copyImage(nil) }
        expect(pb.data(forType: .png) == data)
        // An SVG also gets a bitmap, for apps that can't read SVG.
        let f = Editor()
        paste(Self.svg, type: .svg, into: f)
        f.select(0, 1)
        f.event { f.view.copyImage(nil) }
        expect(pb.data(forType: NSPasteboard.PasteboardType(UTType.svg.identifier)) == Self.svg)
        expect(pb.data(forType: .tiff) != nil)

        // Copying text with an image: other apps get the text, another note gets the image too.
        e.select(0, e.text.utf16.count)
        expect(e.view.writeSelection(to: pb, types: e.view.writablePasteboardTypes))
        expect(pb.string(forType: .string) == "x\ny")
        let g = Editor()
        g.event { _ = g.view.readSelection(from: pb, type: NoteDocument.noteFragmentType) }
        expect(g.text == e.text)
        expect(g.view.images.map(\.file) == e.view.images.map(\.file))
        // A lone image copied with ⌘C is also the image itself.
        e.select(2, 1)
        expect(e.view.writeSelection(to: pb, types: e.view.writablePasteboardTypes))
        expect(pb.data(forType: .png) == data)
    }

    func shiftClickExtendsSelectionToImage() throws {
        let e = Editor()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 320, height: 400), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        window.contentView = e.view
        e.type("top")
        paste(Self.png(width: 40, height: 20, color: .systemBlue), into: e)
        paste(Self.png(width: 40, height: 20, color: .systemGreen), into: e)
        e.type("end")
        // "top\n￼\n￼\nend": the images are at 4 and 6.
        expect(attachment(e, at: 4) != nil && attachment(e, at: 6) != nil)
        func shiftClick(_ index: Int, x: (NSRect) -> CGFloat) throws {
            let rect = try shownRect(e, at: index)
            let p = NSPoint(x: x(rect), y: rect.midY)
            let event = NSEvent.mouseEvent(with: .leftMouseDown, location: e.view.convert(p, to: nil), modifierFlags: .shift,
                                           timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                                           context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
            e.view.mouseDown(with: event)
        }
        // Whichever part of the second image is clicked, both images end up selected.
        for x: (NSRect) -> CGFloat in [{ $0.minX + 3 }, { $0.midX }, { $0.maxX - 3 }] {
            e.select(4, 1)
            try shiftClick(6, x: x)
            expect(e.view.selectedRange() == NSRange(location: 4, length: 3))
        }
        // Upward too, keeping the end of the selection.
        e.select(6, 1)
        try shiftClick(4, x: { $0.minX + 3 })
        expect(e.view.selectedRange() == NSRange(location: 4, length: 3))
        // From a caret in the text.
        e.select(1)
        try shiftClick(4, x: { $0.maxX - 3 })
        expect(e.view.selectedRange() == NSRange(location: 1, length: 4))
    }

    /// A two-frame animated GIF: red for 0.2s, then blue for 0.3s.
    static func animatedGIF() -> Data {
        let data = NSMutableData()
        let dest = CGImageDestinationCreateWithData(data, UTType.gif.identifier as CFString, 2, nil)!
        CGImageDestinationSetProperties(dest, [kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFLoopCount: 0]] as CFDictionary)
        for (color, delay) in [(NSColor.systemRed, 0.2), (NSColor.systemBlue, 0.3)] {
            let image = NSBitmapImageRep(data: png(width: 20, height: 10, color: color))!.cgImage!
            CGImageDestinationAddImage(dest, image, [kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFDelayTime: delay]] as CFDictionary)
        }
        CGImageDestinationFinalize(dest)
        return data as Data
    }

    /// A pasted animated GIF is kept as a GIF, even beside a still copy of it, and plays.
    func animatedGIFsPlay() throws {
        let gif = Self.animatedGIF()
        let e = Editor()
        // Browsers put a still bitmap beside the original.
        let pb = pasteboard([(.png, Self.png(width: 20, height: 10)), (NSPasteboard.PasteboardType(UTType.gif.identifier), gif)])
        defer { pb.releaseGlobally() }
        e.event { _ = e.view.pasteImages(from: pb) }
        let block = try require(attachment(e, at: 0)?.block)
        expect(ImageStore.shared.type(of: block.file) == .gif)
        expect(ImageStore.shared.data(for: block.file) == gif)
        let animation = try require(block.animation)
        expect(animation.frameCount == 2 && abs(animation.duration - 0.5) < 0.001)
        expect(animation.frameIndex(at: 0.1) == 0 && animation.frameIndex(at: 0.3) == 1 && animation.frameIndex(at: 0.6) == 0)
        expect(animation.frame(1, size: block.image?.size)?.size == block.image?.size)
        // A still image has no frames to play.
        paste(Self.png(width: 20, height: 10), into: e)
        expect(e.view.animatedImages.count == 1)
        // The note's clock runs only while it holds an animated image in a window.
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 300, height: 300), styleMask: [.titled], backing: .buffered, defer: false)
        window.contentView = e.view
        e.view.updateImageAnimation()
        expect(e.view.imageAnimator.timer != nil)
        e.select(0, 1)
        e.press(#selector(NSResponder.deleteBackward(_:)))
        expect(e.view.animatedImages.isEmpty && e.view.imageAnimator.timer == nil)
        window.contentView = nil
    }

    func copyingSeveralImages() throws {
        let e = Editor()
        let red = Self.png(width: 30, height: 30), blue = Self.png(width: 20, height: 20, color: .systemBlue)
        paste(red, into: e)
        paste(blue, into: e)
        // "￼\n￼\n"
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        e.select(0, 3)
        expect(e.view.writeSelection(to: pb, types: e.view.writablePasteboardTypes))
        // Other apps get every image.
        let items = pb.pasteboardItems ?? []
        expect(items.count == 2)
        expect(items.first?.data(forType: .png) == red && items.last?.data(forType: .png) == blue)
        // Rich text apps, which read only the first item, get them all as RTFD, and no text.
        let rtfd = try require(items.first?.data(forType: .rtfd).flatMap { NSAttributedString(rtfd: $0, documentAttributes: nil) })
        var attachments = 0
        rtfd.enumerateAttribute(.attachment, in: NSRange(location: 0, length: rtfd.length)) { value, _, _ in
            if value != nil { attachments += 1 }
        }
        expect(attachments == 2)
        expect(items.first?.string(forType: .string) == nil)
        // And as files, which is how most apps take several images at once.
        let urls = items.compactMap { $0.string(forType: .fileURL).flatMap(URL.init(string:)) }
        expect(urls.count == 2)
        expect(urls.map { try? Data(contentsOf: $0) } == [red, blue])
        expect(urls.allSatisfy { $0.pathExtension == "png" })
        // A selection with blank space around the images, or images picked one by one, too.
        for ranges in [[NSRange(location: 0, length: 4)], [NSRange(location: 0, length: 1), NSRange(location: 2, length: 1)]] {
            e.view.selectedRanges = ranges.map { NSValue(range: $0) }
            expect(e.view.writeSelection(to: pb, types: e.view.writablePasteboardTypes))
            let items = pb.pasteboardItems ?? []
            expect(items.count == 2 && items.first?.string(forType: .string) == nil)
            expect(items.first?.data(forType: .png) == red && items.last?.data(forType: .png) == blue)
        }
        e.select(0, 3)
        expect(e.view.writeSelection(to: pb, types: e.view.writablePasteboardTypes))
        // Another note puts each image on a line of its own, even when the caret is mid-line.
        let g = Editor()
        g.type("abcdef")
        g.select(3)
        g.event { _ = g.view.readSelection(from: pb, type: NoteDocument.noteFragmentType) }
        expect(g.text == "abc\n\(Self.mark)\n\(Self.mark)\ndef")
        expect(g.view.images.map(\.file) == e.view.images.map(\.file))
        // At the start of a line, no blank line is left before them.
        let h = Editor()
        h.type("abc")
        h.select(0)
        h.event { _ = h.view.readSelection(from: pb, type: NoteDocument.noteFragmentType) }
        expect(h.text == "\(Self.mark)\n\(Self.mark)\nabc")
    }

    func imagesSaveAndLoad() throws {
        let file = try require(ImageStore.shared.add(Self.png(width: 10, height: 10), type: .png))
        let image = NoteImage(location: 6, file: file, maxWidth: 120, alignment: .right, background: .dark)
        let note = Note(version1: Note(text: "Title\n\(Self.mark)\nmore", images: [image]))
        let decoded = try JSONDecoder().decode(Note.self, from: try JSONEncoder().encode(note))
        expect(decoded.images == [image])
        expect(decoded.title == "Title" && decoded.previewText == "Title  more")
        expect(!decoded.matches(["\u{FFFC}"]))
        // A note holding only an image isn't empty.
        expect(!Note(version1: Note(text: Self.mark, images: [NoteImage(location: 0, file: file)])).isBlank)
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(decoded))
        expect(e.view.images == [image])
        // Settings this version doesn't know load as defaults.
        let json = #"{"location":0,"file":"f.png","alignment":"diagonal","background":"plaid"}"#
        let odd = try JSONDecoder().decode(NoteImage.self, from: Data(json.utf8))
        expect(odd.alignment == .left && odd.background == nil && odd.maxWidth == nil)
    }

    func unusedImagesAreRemoved() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-img-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = ImageStore(directory: dir)
        let kept = try require(store.add(Self.png(width: 4, height: 4), type: .png))
        let dropped = try require(store.add(Self.png(width: 5, height: 5), type: .png))
        store.removeUnused(keeping: [kept])
        expect(store.data(for: kept) != nil)
        expect(store.data(for: dropped) == nil)
    }
}

@MainActor
let imageChecks: [(String, () throws -> Void)] = [
    ("ImageTests.smallImagesDrawFromScaledCopies", { try ImageTests().smallImagesDrawFromScaledCopies() }),
    ("ImageTests.blocksDontKeepTheirImage", { try ImageTests().blocksDontKeepTheirImage() }),
    ("ImageTests.scaledCopiesAreMadeInTheBackground", { try ImageTests().scaledCopiesAreMadeInTheBackground() }),
    ("ImageTests.pastedImageGetsItsOwnLine", { try ImageTests().pastedImageGetsItsOwnLine() }),
    ("ImageTests.pastingAtStartOfLineAddsNoBlankLine", { ImageTests().pastingAtStartOfLineAddsNoBlankLine() }),
    ("ImageTests.textOnClipboardWinsOverImage", { ImageTests().textOnClipboardWinsOverImage() }),
    ("ImageTests.imageFilesFromFinder", { try ImageTests().imageFilesFromFinder() }),
    ("ImageTests.droppingImages", { try ImageTests().droppingImages() }),
    ("ImageTests.movingImages", { try ImageTests().movingImages() }),
    ("ImageTests.dropSlotsAreBetweenParagraphs", { try ImageTests().dropSlotsAreBetweenParagraphs() }),
    ("ImageTests.layoutFillsOrCapsWidth", { try ImageTests().layoutFillsOrCapsWidth() }),
    ("ImageTests.changesAreUndoable", { try ImageTests().changesAreUndoable() }),
    ("ImageTests.typingOverTheWidthPickersNumber", { try ImageTests().typingOverTheWidthPickersNumber() }),
    ("ImageTests.widthPickerSetsMaximum", { try ImageTests().widthPickerSetsMaximum() }),
    ("ImageTests.dragMathFollowsPointer", { ImageTests().dragMathFollowsPointer() }),
    ("ImageTests.copyingImages", { try ImageTests().copyingImages() }),
    ("ImageTests.shiftClickExtendsSelectionToImage", { try ImageTests().shiftClickExtendsSelectionToImage() }),
    ("ImageTests.animatedGIFsPlay", { try ImageTests().animatedGIFsPlay() }),
    ("ImageTests.copyingSeveralImages", { try ImageTests().copyingSeveralImages() }),
    ("ImageTests.imagesSaveAndLoad", { try ImageTests().imagesSaveAndLoad() }),
    ("ImageTests.unusedImagesAreRemoved", { try ImageTests().unusedImagesAreRemoved() }),
]
