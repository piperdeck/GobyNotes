import AppKit
import UniformTypeIdentifiers
@testable import SticklerCore
@testable import SticklerKit

/// Images in table cells: how they're kept, laid out, pasted, copied and changed.
@MainActor
struct TableImageTests {
    private func file(_ width: Int, _ height: Int, color: NSColor = .systemRed) throws -> String {
        try require(ImageStore.shared.add(ImageTests.png(width: width, height: height, color: color), type: .png))
    }

    /// A private pasteboard standing in for the clipboard while `body` runs.
    private func withClipboard(_ items: [(NSPasteboard.PasteboardType, Data)], _ body: (NSPasteboard) throws -> Void) rethrows {
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.declareTypes(items.map(\.0), owner: nil)
        for (type, data) in items { pb.setData(data, forType: type) }
        let saved = NoteTextView.imagePasteboard
        NoteTextView.imagePasteboard = pb
        defer { NoteTextView.imagePasteboard = saved }
        try body(pb)
    }

    /// A two-frame GIF, red then blue, a tenth of a second each.
    static func animatedGIF() throws -> Data {
        let data = NSMutableData()
        let destination = try require(CGImageDestinationCreateWithData(data, UTType.gif.identifier as CFString, 2, nil))
        for color in [NSColor.systemRed, .systemBlue] {
            let frame = try require(NSBitmapImageRep(data: ImageTests.png(width: 4, height: 4, color: color))?.cgImage)
            let delay = [kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFDelayTime: 0.1]] as CFDictionary
            CGImageDestinationAddImage(destination, frame, delay)
        }
        expect(CGImageDestinationFinalize(destination))
        return data as Data
    }

    /// A GIF in a cell plays, as it does in the note.
    func animatedImagesPlayInCells() throws {
        let gif = try require(ImageStore.shared.add(Self.animatedGIF(), type: .gif))
        let e = Editor()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 320, height: 400), styleMask: [.titled], backing: .buffered, defer: true)
        window.contentView = e.view
        defer { window.close() }
        e.loadWithTable("@table", cells: [["a", "b"]])
        let table = try require(e.table)
        expect(e.view.imageAnimator.timer == nil)
        e.event { table.putImages([TableImage(file: gif)], at: e.cell(0, 1), actionName: "Paste Image") }
        expect(table.animatedImages.map(\.0) == [e.cell(0, 1)])
        expect(e.view.imageAnimator.timer != nil)
        // Drawing it shows the frame that's due.
        let block = table.animatedImages[0].1
        block.frameShown = -1
        let rep = try require(table.bitmapImageRepForCachingDisplay(in: table.bounds))
        table.cacheDisplay(in: table.bounds, to: rep)
        expect(block.frameShown >= 0)
        // Taken out, the clock stops.
        e.undo.undo()
        expect(table.animatedImages.isEmpty && e.view.imageAnimator.timer == nil)
    }

    func imagesStayWithTheirCells() throws {
        let image = TableImage(file: try file(4, 4))
        var t = TableContent(cells: [["a", "b"], ["c", "d"]])
        expect(t.images == [[nil, nil], [nil, nil]])
        t.setImage(image, row: 0, column: 1)
        // An image takes the place of the cell's text.
        expect(t.cells == [["a", ""], ["c", "d"]])
        expect(t.image(row: 0, column: 1) == image && t.allImages == [image])
        t.insertColumn(at: 0)
        t.insertRow(at: 0)
        expect(t.image(row: 1, column: 2) == image)
        t.moveRow(1, to: 2)
        t.moveColumn(2, to: 0)
        expect(t.image(row: 2, column: 0) == image)
        t.removeRow(at: 0)
        t.removeColumn(at: 1)
        expect(t.image(row: 1, column: 0) == image)
        expect(t.cells == [["d", "c"], ["", "a"]])
        // A cell with an image isn't empty, so it isn't pruned.
        var u = TableContent(cells: [["x", ""], ["", ""]])
        u.setImage(image, row: 1, column: 1)
        expect(!u.pruneEmptyEdges())
        u.setImage(nil, row: 1, column: 1)
        expect(u.pruneEmptyEdges() && u.cells == [["x"]] && u.images == [[nil]])
        // Images are left out of Markdown, as they are from the rest of the note.
        expect(t.markdown.hasSuffix("|  | a |"))
    }

    func savesAndLoads() throws {
        let image = TableImage(file: try file(6, 3), background: .dark, crop: NoteImage.Crop(x: 0, y: 0, width: 0.5, height: 1))
        var content = TableContent(cells: [["a", "b"], ["c", ""]])
        content.setImage(image, row: 1, column: 1)
        let note = Note(version1: Note(text: "\u{FFFC}", tables: [NoteTable(location: 0, content: content)]))
        let data = try JSONEncoder().encode(note)
        let decoded = try JSONDecoder().decode(Note.self, from: data)
        expect(decoded.tables == note.tables)
        // Saved sparsely, with the cell's position.
        let json = try require(String(data: try JSONEncoder().encode(note.tables[0]), encoding: .utf8))
        expect(json.contains(#""images":[{"#) && json.contains(#""row":1"#) && json.contains(#""file":"\#(image.file)""#))
        // A table without images saves none, and one saved before images existed loads.
        let plain = try require(String(data: try JSONEncoder().encode(NoteTable(location: 0, content: TableContent())), encoding: .utf8))
        expect(!plain.contains("images"))
        let old = try JSONDecoder().decode(NoteTable.self, from: Data(#"{"location":0,"cells":[["a"]]}"#.utf8))
        expect(old.content.images == [[nil]])
        // Images out of the table's range are dropped.
        let odd = try JSONDecoder().decode(NoteTable.self, from: Data(#"{"location":0,"cells":[["a"]],"images":[{"row":4,"column":0,"file":"x.png"}]}"#.utf8))
        expect(odd.content.allImages.isEmpty)
        // The note's image files include its tables', so they aren't deleted as unused.
        expect(decoded.imageFiles == [image.file])
    }

    func imagesFillTheirColumn() throws {
        let font = NSFont.systemFont(ofSize: 14)
        let m = TableMetrics(font: font)
        let wide = TableImage(file: try file(400, 200))
        let small = TableImage(file: try file(20, 10))
        var content = TableContent(cells: [["hi", "", "x"]])
        content.setImage(wide, row: 0, column: 1)
        content.setImage(small, row: 0, column: 2)
        var layout = TableLayout(content: content, metrics: m)
        // A column with an image is as wide as its maximum, whatever the image's own size, and
        // the image fills it.
        expect(layout.columnWidths[1] == m.defaultMaxColumnWidth)
        expect(layout.columnWidths[2] == m.defaultMaxColumnWidth)
        let size = TableLayout.imageSize(small, columnWidth: layout.columnWidths[2], metrics: m)
        // It fills its cell, inside the grid line along its top and left, with no padding.
        expect(size.width == m.defaultMaxColumnWidth - TableLayout.border)
        expect(size.height == (size.width / 2).rounded())
        expect(layout.rowHeights[0] == size.height + TableLayout.border)
        // Setting the column's maximum sets the image's size.
        content.columnWidths[1] = 100
        content.columnWidths[2] = 100
        layout = TableLayout(content: content, metrics: m)
        expect(layout.columnWidths[1] == 100)
        expect(layout.rowHeights[0] == ((100 - TableLayout.border) / 2).rounded() + TableLayout.border)
        let rect = layout.imageRect(wide, inCell: NSRect(x: 10, y: 20, width: 100, height: 60))
        expect(rect.minX == 11 && rect.minY == 21 && rect.width == 99)
        // A crop changes its shape: the right half of a 2:1 image is square.
        var cropped = small
        cropped.crop = NoteImage.Crop(x: 0.5, y: 0, width: 0.5, height: 1)
        expect(abs(cropped.aspect - 1) < 0.01)
    }

    func pastingPutsTheImageInTheCell() throws {
        let e = Editor()
        e.loadWithTable("x\n@table", cells: [["a", "b"], ["c", "d"]])
        let table = try require(e.table)
        e.event { table.activate(e.cell(0, 1)) }
        let data = ImageTests.png(width: 40, height: 20)
        withClipboard([(.png, data)]) { pb in
            expect(table.editor.validateUserInterfaceItem(menuItem(#selector(NSText.paste(_:)))))
            e.event { table.editor.paste(nil) }
        }
        let image = try require(table.content.image(row: 0, column: 1))
        expect(ImageStore.shared.data(for: image.file) == data)
        expect(e.cells == [["a", ""], ["c", "d"]])
        expect(e.active == e.cell(0, 1) && table.activeImage == image)
        // It's saved with the note, and undo takes it out again.
        expect(e.view.tables.first?.content.image(row: 0, column: 1) == image)
        e.undo.undo()
        expect(e.cells == [["a", "b"], ["c", "d"]] && table.content.allImages.isEmpty)
        e.undo.redo()
        expect(table.content.image(row: 0, column: 1) == image)
    }

    func severalImagesGoDownTheColumn() throws {
        let e = Editor()
        e.loadWithTable("@table", cells: [["a"]])
        let table = try require(e.table)
        let urls = try (0..<3).map { i -> URL in
            let url = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-table-\(UUID().uuidString).png")
            try ImageTests.png(width: 10 + i, height: 10).write(to: url)
            return url
        }
        defer { urls.forEach { try? FileManager.default.removeItem(at: $0) } }
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.clearContents()
        pb.writeObjects(urls as [NSURL])
        e.event { table.activate(e.cell(0, 0)) }
        e.event { _ = table.pasteImages(from: pb, at: e.cell(0, 0)) }
        expect(table.content.rowCount == 3 && table.content.columnCount == 1)
        expect(table.content.allImages.count == 3)
        expect(table.cellSelection == TableView.CellRange(anchor: e.cell(0, 0), head: e.cell(2, 0)))
    }

    func imagesCopiedFromANoteKeepTheirCrop() throws {
        let source = Editor()
        let data = ImageTests.png(width: 30, height: 30)
        withClipboard([(.png, data)]) { _ in source.event { _ = source.view.pasteImages(from: NoteTextView.imagePasteboard) } }
        source.event {
            source.view.updateImage(at: 0, actionName: "Crop") { $0.crop = NSRect(x: 0, y: 0, width: 0.5, height: 0.5); $0.background = .white }
        }
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        source.select(0, 1)
        expect(source.view.writeSelection(to: pb, types: source.view.writablePasteboardTypes))
        expect(TableView.hasImages(pb))
        let e = Editor()
        e.loadWithTable("@table", cells: [["a"]])
        let table = try require(e.table)
        e.event { _ = table.pasteImages(from: pb, at: e.cell(0, 0)) }
        let image = try require(table.content.image(row: 0, column: 0))
        expect(image.file == source.view.images.first?.file)
        expect(image.crop?.rect == NSRect(x: 0, y: 0, width: 0.5, height: 0.5) && image.background == .white)
        // Text copied from a note isn't an image.
        source.select(0, source.text.utf16.count)
        source.event { source.view.insertText("words", replacementRange: source.view.selectedRange()) }
        source.select(0, 5)
        expect(source.view.writeSelection(to: pb, types: source.view.writablePasteboardTypes))
        expect(!TableView.hasImages(pb) && TableView.tableImages(from: pb).isEmpty)
    }

    func typingReplacesTheImageAndDeleteRemovesIt() throws {
        let image = TableImage(file: try file(8, 8))
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"]]) { $0.setImage(image, row: 0, column: 0) }
        let table = try require(e.table)
        e.event { table.activate(e.cell(0, 0)) }
        expect(table.activeImage == image)
        // No caret shows over the image.
        expect(!table.editor.showsCaret)
        e.typeInCell("z")
        expect(e.cells == [["z", "b"]] && table.content.allImages.isEmpty)
        e.undo.undo()
        expect(table.content.image(row: 0, column: 0) == image && e.cells == [["", "b"]])
        // Backspace takes it out, as one undoable step.
        e.event { table.activate(e.cell(0, 0)) }
        e.pressInCell(#selector(NSResponder.deleteBackward(_:)))
        expect(table.content.allImages.isEmpty && e.active == e.cell(0, 0))
        e.undo.undo()
        expect(table.content.image(row: 0, column: 0) == image)
        // Arrows go straight past it, as through an empty cell.
        e.event { table.activate(e.cell(0, 0)) }
        e.keyInCell(Key.right)
        expect(e.active == e.cell(0, 1))
    }

    func copyingAndChangingACellsImage() throws {
        let data = ImageTests.png(width: 12, height: 12)
        let image = TableImage(file: try require(ImageStore.shared.add(data, type: .png)))
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"]]) { $0.setImage(image, row: 0, column: 1) }
        let table = try require(e.table)
        withClipboard([]) { pb in
            // ⌘C in the cell copies the image, as does ⌘C with just its cell selected.
            e.event { table.activate(e.cell(0, 1)) }
            expect(table.editor.validateUserInterfaceItem(menuItem(#selector(NSText.copy(_:)))))
            e.event { table.editor.copy(nil) }
            expect(pb.data(forType: .png) == data)
            pb.clearContents()
            e.event { table.selectCells(TableView.CellRange(anchor: e.cell(0, 1), head: e.cell(0, 1))) }
            e.event { table.copy(nil) }
            expect(pb.data(forType: .png) == data)
            // Deleting selected cells takes their images out.
            e.event { table.clearSelectedCells() }
            expect(table.content.allImages.isEmpty)
            e.undo.undo()
            expect(table.content.image(row: 0, column: 1) == image)
        }
        // Its menu: no width or alignment (it fills its column), but a background, and deleting it.
        e.event { table.activate(e.cell(0, 1)) }
        let menu = NSMenu()
        table.addImageItems(to: menu, for: e.cell(0, 1))
        let titles = menu.items.map(\.title)
        expect(!titles.contains("Maximum Width…") && !titles.contains("Fill Width") && !titles.contains("Align Left"))
        expect(titles.contains("Copy Image") && titles.contains("Save Image…") && titles.contains("Delete Image"))
        expect(!titles.contains("Remove Crop"))
        let dark = try require(menu.item(withPlainTitle: "Background")?.submenu?.item(withPlainTitle: "Dark Gray"))
        e.event { table.setCellImageBackground(dark) }
        expect(table.content.image(row: 0, column: 1)?.background == .dark)
        e.event { table.deleteCellImage(try? require(menu.item(withPlainTitle: "Delete Image"))) }
        expect(table.content.allImages.isEmpty)
        e.undo.undo()
        expect(table.content.image(row: 0, column: 1)?.background == .dark)
        // A cell without an image gets no image items.
        let other = NSMenu()
        table.addImageItems(to: other, for: e.cell(0, 0))
        expect(other.items.isEmpty)
    }

    func croppingACellsImage() throws {
        let image = TableImage(file: try file(40, 20))
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"]]) { $0.setImage(image, row: 0, column: 1) }
        let table = try require(e.table)
        let cell = e.cell(0, 1)
        e.event { table.activate(cell) }
        let menu = NSMenu()
        table.addImageItems(to: menu, for: cell)
        expect(menu.item(withPlainTitle: "Crop") != nil && menu.item(withPlainTitle: "Remove Crop") == nil)
        let shown = e.view.convert(try require(table.imageRect(of: cell)), from: table)
        let aspect = image.aspect
        // Crop mode shows the whole image where it is, and the cell leaves it to the overlay.
        let session = try require(e.view.beginCrop(in: table, cell: cell, quick: false))
        expect(table.croppingCell == cell && session.overlay.superview === e.view)
        expect(e.view.cropFrames()?.crop == shown && e.view.cropFrames()?.full == shown)
        // The image stays put, so the crop moves over it.
        session.crop = NSRect(x: 0.5, y: 0, width: 0.5, height: 1)
        let frames = try require(e.view.cropFrames())
        expect(frames.full == shown && frames.crop.minX == shown.midX && frames.crop.width == shown.width / 2)
        // Escape leaves it as it was.
        e.view.endCrop(commit: false)
        expect(e.view.cropSession == nil && table.croppingCell == nil && table.content.image(row: 0, column: 1)?.crop == nil)
        // Done applies it, as one undoable step; the cropped image fills its column again.
        let again = try require(e.view.beginCrop(in: table, cell: cell, quick: false))
        again.crop = NSRect(x: 0.5, y: 0, width: 0.5, height: 1)
        e.event { e.view.endCrop(commit: true) }
        let cropped = try require(table.content.image(row: 0, column: 1))
        expect(cropped.crop == NoteImage.Crop(x: 0.5, y: 0, width: 0.5, height: 1))
        expect(abs(cropped.aspect - aspect * 2) < 0.01)
        expect(table.imageRect(of: cell)?.width == shown.width)
        expect(table.active == cell)
        let cropMenu = NSMenu()
        table.addImageItems(to: cropMenu, for: cell)
        expect(cropMenu.item(withPlainTitle: "Remove Crop") != nil)
        e.undo.undo()
        expect(table.content.image(row: 0, column: 1)?.crop == nil)
    }

    func severalImagesCopiedOrDraggedOut() throws {
        let red = ImageTests.png(width: 12, height: 12, color: .systemRed)
        let blue = ImageTests.png(width: 12, height: 12, color: .systemBlue)
        let first = TableImage(file: try require(ImageStore.shared.add(red, type: .png)))
        let second = TableImage(file: try require(ImageStore.shared.add(blue, type: .png)))
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", ""], ["b", ""], ["c", "d"]]) {
            $0.setImage(first, row: 0, column: 1)
            $0.setImage(second, row: 1, column: 1)
        }
        let table = try require(e.table)
        e.event { table.selectCells(TableView.CellRange(anchor: e.cell(0, 1), head: e.cell(1, 1))) }
        let cells = try require(table.selectedCells)
        expect(TableView.imagesOnly(in: cells) == [first, second])
        // Copied, other apps get every image, as an item of its own and as a file, and rich
        // text apps get them all as RTFD; there's no stray text.
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        TableClip.write(cells, to: pb, fontSize: 14)
        table.writeImageItems(of: cells, to: pb)
        let items = pb.pasteboardItems ?? []
        expect(items.count == 2)
        expect(items.first?.data(forType: .png) == red && items.last?.data(forType: .png) == blue)
        expect(items.first?.string(forType: .string) == nil)
        let urls = items.compactMap { $0.string(forType: .fileURL).flatMap(URL.init(string:)) }
        expect(urls.map { try? Data(contentsOf: $0) } == [red, blue])
        let rtfd = try require(items.first?.data(forType: .rtfd).flatMap { NSAttributedString(rtfd: $0, documentAttributes: nil) })
        var attachments = 0
        rtfd.enumerateAttribute(.attachment, in: NSRange(location: 0, length: rtfd.length)) { value, _, _ in
            if value != nil { attachments += 1 }
        }
        expect(attachments == 2)
        // A drag carries the same.
        let dragged = table.imageItems([first, second], cells: cells)
        expect(dragged.count == 2 && dragged.last?.data(forType: .png) == blue && dragged.last?.string(forType: .fileURL) != nil)
        // A table gets them back as cells, images and all.
        expect(TableClip.hasCells(pb))
        guard case .cells(let copied)? = TableClip.read(from: pb) else { return expect(false) }
        e.event { table.pasteCells(copied, at: e.cell(0, 0)) }
        expect(table.content.image(row: 0, column: 0) == first && table.content.image(row: 1, column: 0) == second)
        // A note gets the images, each on a line of its own.
        let note = Editor()
        note.event { _ = note.view.readSelection(from: pb, type: NoteDocument.noteFragmentType) }
        expect(note.view.images.map(\.file) == [first.file, second.file])
        // Cells with text among the images go out as text, as text and images from a note do.
        e.event { table.selectCells(TableView.CellRange(anchor: e.cell(1, 1), head: e.cell(2, 1))) }
        let mixed = try require(table.selectedCells)
        expect(TableView.imagesOnly(in: mixed) == nil)
    }

    func cellBeingEditedKeepsItsMenuAndCropCursor() throws {
        let image = TableImage(file: try file(40, 20))
        let e = Editor()
        e.loadWithTable("@table", cells: [["a", "b"]]) { $0.setImage(image, row: 0, column: 1) }
        let table = try require(e.table)
        func rightClick(at point: NSPoint) -> NSEvent {
            NSEvent.mouseEvent(with: .rightMouseDown, location: table.convert(point, to: nil), modifierFlags: [], timestamp: 0,
                               windowNumber: 0, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
        }
        // Right-clicking the image's cell while it's being edited still offers the image's items.
        let imageCell = e.cell(0, 1)
        let rect = try require(table.imageRect(of: imageCell))
        e.event { table.activate(imageCell) }
        let menu = try require(table.editor.menu(for: rightClick(at: NSPoint(x: rect.midX, y: rect.midY))))
        expect(menu.item(withPlainTitle: "Crop") != nil && menu.item(withPlainTitle: "Insert Row Above") != nil)
        // And a text cell's offers its text items, then the row's and column's.
        let textRect = table.rect(of: e.cell(0, 0))
        e.event { table.activate(e.cell(0, 0)) }
        let textMenu = try require(table.editor.menu(for: rightClick(at: NSPoint(x: textRect.midX, y: textRect.midY))))
        expect(textMenu.item(withPlainTitle: "Insert Column Right") != nil && textMenu.item(withPlainTitle: "Delete Table") != nil)
        // The only row can't be deleted, though this menu turns its items on itself.
        expect(textMenu.item(withPlainTitle: "Delete Row")?.action == nil)
        // ⌘ over the image's edge shows the cursor for cropping it; not without ⌘, nor inside it.
        let edge = NSPoint(x: rect.maxX, y: rect.midY)
        expect(table.specialCursor(at: edge, modifiers: .command) != nil)
        expect(table.specialCursor(at: edge, modifiers: []) == nil)
        expect(table.specialCursor(at: NSPoint(x: rect.midX, y: rect.midY), modifiers: .command) == nil)
    }

    func shortContentsStayInSightInTallRows() throws {
        let image = TableImage(file: try file(40, 20))
        let tall = (1...12).map { "line \($0)" }.joined(separator: "\u{2028}")
        var content = TableContent(cells: [[tall, "short", ""], ["a", "b", "c"]])
        content.setImage(image, row: 0, column: 2)
        let text = "Top\n\u{FFFC}\n" + String(repeating: "more\n", count: 80)
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-sticky-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let controller = NoteWindowController(note: Note(version1: Note(text: text, tables: [NoteTable(location: 4, content: content)])),
                                              store: NoteStore(directory: directory))
        defer { controller.window?.close() }
        let view = try require(controller.window?.contentView?.firstDescendant(of: NoteTextView.self))
        view.positionTables()
        let table = try require(view.tableView(at: 4))
        let clip = try require(view.enclosingScrollView?.contentView)
        let short = TableView.Cell(row: 0, column: 1), picture = TableView.Cell(row: 0, column: 2)
        let rowTop = table.rect(of: short).minY
        expect(table.contentShift(of: short) == 0)
        let imageTop = try require(table.imageRect(of: picture)).minY
        // Scrolled partway down the tall row, the short cells' contents come down with it…
        clip.scroll(to: NSPoint(x: 0, y: view.convert(NSPoint(x: 0, y: rowTop + 60), from: table).y))
        view.enclosingScrollView?.reflectScrolledClipView(clip)
        let shift = table.contentShift(of: short)
        expect(shift > 0)
        // The text keeps its padding below the handles stuck along the top.
        let handlesBottom = table.layout.metrics.topPad + table.stickyOffset + table.layout.metrics.handle + table.layout.metrics.handleGap
        expect(table.rect(of: short).minY + shift == handlesBottom)
        expect(table.contentShift(of: TableView.Cell(row: 0, column: 0)) == 0)
        let movedImage = try require(table.imageRect(of: picture))
        expect(movedImage.minY == imageTop + table.contentShift(of: picture))
        expect(table.contentShift(of: picture) > 0)
        // …but never out of their cell.
        clip.scroll(to: NSPoint(x: 0, y: view.convert(NSPoint(x: 0, y: rowTop + 1000), from: table).y))
        view.enclosingScrollView?.reflectScrolledClipView(clip)
        let m = table.layout.metrics
        let cellRect = table.rect(of: short)
        expect(table.contentShift(of: short) <= cellRect.height - 2 * m.padY - table.contentHeight(row: 0, column: 1))
        // Below a bar that never hides, what sticks to the top of the note moves down out from under it.
        clip.scroll(to: NSPoint(x: 0, y: view.convert(NSPoint(x: 0, y: rowTop + 20), from: table).y))
        view.enclosingScrollView?.reflectScrolledClipView(clip)
        view.stickyInset = 0
        let sticky = table.stickyOffset
        view.stickyInset = 28
        expect(table.stickyOffset == sticky + 28)
        view.stickyInset = 0
        expect(table.stickyOffset == sticky)
        // A table below the bar isn't moved by it.
        clip.scroll(to: .zero)
        view.enclosingScrollView?.reflectScrolledClipView(clip)
        let top = view.convert(NSPoint.zero, from: table).y
        view.stickyInset = max(0, top - 10)
        expect(table.stickyOffset == 0)
        view.stickyInset = 0
    }

    func frozenRowsStickBelowStuckHeadings() throws {
        var content = TableContent(cells: (1...40).map { ["row \($0)", "x"] })
        content.frozenRows = 1
        let text = "# Heading\n\u{FFFC}\n" + String(repeating: "more\n", count: 80)
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-sticky-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let controller = NoteWindowController(note: Note(version1: Note(text: text, tables: [NoteTable(location: 10, content: content)])),
                                              store: NoteStore(directory: directory))
        defer { controller.window?.close() }
        let view = try require(controller.window?.contentView?.firstDescendant(of: NoteTextView.self))
        view.stickyHeadingsEnabled = true
        view.stickyInset = 0
        view.positionTables()
        let table = try require(view.tableView(at: view.v2(10)))
        let clip = try require(view.enclosingScrollView?.contentView)
        func scroll(to y: CGFloat) {
            clip.scroll(to: NSPoint(x: 0, y: view.convert(NSPoint(x: 0, y: y), from: table).y))
            view.enclosingScrollView?.reflectScrolledClipView(clip)
            view.stickyHeadingView.refresh()
        }
        scroll(to: table.rect(of: TableView.Cell(row: 10, column: 0)).minY)
        let headings = view.stickyHeadingView.area
        expect(!headings.isNull)
        // The frozen row starts where the stuck heading ends, not under it.
        let frozenTop = view.convert(NSPoint(x: 0, y: table.layout.metrics.topPad + table.stickyOffset), from: table).y
        expect(abs(frozenTop - headings.maxY) <= 1)
        // A bar that never hides pushes the heading, and so the frozen row, down below it.
        view.stickyInset = 28
        expect(abs(view.stickyHeadingView.area.minY - (view.visibleRect.minY + 28)) <= 1)
        let lowered = view.convert(NSPoint(x: 0, y: table.layout.metrics.topPad + table.stickyOffset), from: table).y
        expect(abs(lowered - (frozenTop + 28)) <= 1)
        view.stickyInset = 0
    }

    private func menuItem(_ action: Selector) -> NSMenuItem {
        NSMenuItem(title: "", action: action, keyEquivalent: "")
    }
}

@MainActor
let tableImageChecks: [(String, () throws -> Void)] = [
    ("TableImageTests.imagesStayWithTheirCells", { try TableImageTests().imagesStayWithTheirCells() }),
    ("TableImageTests.animatedImagesPlayInCells", { try TableImageTests().animatedImagesPlayInCells() }),
    ("TableImageTests.savesAndLoads", { try TableImageTests().savesAndLoads() }),
    ("TableImageTests.imagesFillTheirColumn", { try TableImageTests().imagesFillTheirColumn() }),
    ("TableImageTests.pastingPutsTheImageInTheCell", { try TableImageTests().pastingPutsTheImageInTheCell() }),
    ("TableImageTests.severalImagesGoDownTheColumn", { try TableImageTests().severalImagesGoDownTheColumn() }),
    ("TableImageTests.imagesCopiedFromANoteKeepTheirCrop", { try TableImageTests().imagesCopiedFromANoteKeepTheirCrop() }),
    ("TableImageTests.typingReplacesTheImageAndDeleteRemovesIt", { try TableImageTests().typingReplacesTheImageAndDeleteRemovesIt() }),
    ("TableImageTests.copyingAndChangingACellsImage", { try TableImageTests().copyingAndChangingACellsImage() }),
    ("TableImageTests.croppingACellsImage", { try TableImageTests().croppingACellsImage() }),
    ("TableImageTests.severalImagesCopiedOrDraggedOut", { try TableImageTests().severalImagesCopiedOrDraggedOut() }),
    ("TableImageTests.cellBeingEditedKeepsItsMenuAndCropCursor", { try TableImageTests().cellBeingEditedKeepsItsMenuAndCropCursor() }),
    ("TableImageTests.frozenRowsStickBelowStuckHeadings", { try TableImageTests().frozenRowsStickBelowStuckHeadings() }),
    ("TableImageTests.shortContentsStayInSightInTallRows", { try TableImageTests().shortContentsStayInSightInTallRows() }),
]
