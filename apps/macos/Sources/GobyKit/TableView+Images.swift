import AppKit
import GobyCore

/// Images in table cells. A cell holds an image in place of text; the image fills the column's
/// width, so the column's maximum width is what sets its size.
extension TableView {
    // MARK: Pasting

    /// The images on `pboard`, if it holds images rather than text: images copied from a note
    /// (keeping their crop and background), or image files and data from anywhere else, which
    /// are saved in the image store.
    static func tableImages(from pboard: NSPasteboard) -> [TableImage] {
        if pboard.availableType(from: [NoteDocument.noteFragmentType]) != nil {
            guard let fragment = NoteDocument.read(from: pboard, type: NoteDocument.noteFragmentType),
                  NoteTextView.isOnlyImages(fragment) else { return [] }
            return NoteTextView.imageBlocks(in: fragment).map(TableImage.init)
        }
        return ImagePasteboard.images(from: pboard).compactMap { item in
            ImageStore.shared.add(item.data, type: item.type).map { TableImage(file: $0) }
        }
    }

    /// Whether `pboard` holds images to paste (without saving any).
    static func hasImages(_ pboard: NSPasteboard) -> Bool {
        if pboard.availableType(from: [NoteDocument.noteFragmentType]) != nil {
            guard let fragment = NoteDocument.read(from: pboard, type: NoteDocument.noteFragmentType) else { return false }
            return NoteTextView.isOnlyImages(fragment) && !NoteTextView.imageBlocks(in: fragment).isEmpty
        }
        return ImagePasteboard.hasImages(pboard)
    }

    /// Pastes the images on `pboard` into the table, the first in `origin` and any more in the
    /// cells below it (adding rows as needed), each in place of the cell's text. Returns false
    /// when there are no images to paste.
    @discardableResult
    func pasteImages(from pboard: NSPasteboard, at origin: Cell) -> Bool {
        let images = Self.tableImages(from: pboard)
        guard !images.isEmpty else { return false }
        putImages(images, at: origin, actionName: images.count == 1 ? "Paste Image" : "Paste Images")
        return true
    }

    /// Puts `images` in the cells from `origin` down, as one undoable step. One image leaves its
    /// cell being edited; several are left selected.
    func putImages(_ images: [TableImage], at origin: Cell, actionName: String) {
        let end = Cell(row: origin.row + images.count - 1, column: origin.column)
        update(actionName) { content in
            while content.rowCount <= end.row { content.insertRow(at: content.rowCount) }
            while content.columnCount <= end.column { content.insertColumn(at: content.columnCount) }
            for (i, image) in images.enumerated() { content.setImage(image, row: origin.row + i, column: origin.column) }
        }
        if images.count == 1 {
            activate(origin)
        } else {
            selectCells(CellRange(anchor: origin, head: end))
        }
    }

    // MARK: Changing a cell's image

    /// The cell a menu item is for, or the cell being edited.
    private func imageCell(_ sender: Any?) -> Cell? {
        if let item = sender as? NSMenuItem, let cell = item.representedObject as? CellBox { return cell.cell }
        return active
    }

    /// Changes the image in `cell` as one undoable step, keeping the cell being edited.
    func updateImage(at cell: Cell, actionName: String, _ change: (inout TableImage?) -> Void) {
        guard cell.row < content.rowCount, cell.column < content.columnCount else { return }
        let wasActive = active == cell
        update(actionName) { content in
            var image = content.image(row: cell.row, column: cell.column)
            change(&image)
            content.setImage(image, row: cell.row, column: cell.column)
        }
        if wasActive { activate(cell, caret: .keep) }
        needsDisplay = true
    }

    /// Takes the image out of the cell being edited (Delete, or Backspace).
    func removeActiveImage() {
        guard let cell = active, activeImage != nil else { return }
        updateImage(at: cell, actionName: "Delete Image") { $0 = nil }
    }

    /// Puts the image on the pasteboard, as Copy Image does for an image in the note.
    func copyImage(_ image: TableImage) {
        guard let textView, textView.writeImage(imageBlock(for: image), to: NoteTextView.imagePasteboard, clearing: true) else {
            return NSSound.beep()
        }
        Toast.show("Image Copied", in: textView.window)
    }

    // MARK: Menu

    /// Boxes a cell for a menu item's represented object.
    final class CellBox: NSObject {
        let cell: Cell
        init(_ cell: Cell) { self.cell = cell }
    }

    /// The items for an image's cell: cropping it, its background, copying and saving it, and
    /// deleting it. (It has no width or alignment of its own: it fills its column.)
    func addImageItems(to menu: NSMenu, for cell: Cell) {
        guard let image = content.image(row: cell.row, column: cell.column) else { return }
        let box = CellBox(cell)
        func add(_ title: String, _ action: Selector, tag: Int = 0, on: Bool = false, to menu: NSMenu = menu) -> NSMenuItem {
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            item.target = self
            item.tag = tag
            item.state = on ? .on : .off
            item.representedObject = box
            return item
        }
        if imageBlock(for: image).image != nil || image.crop != nil {
            if imageBlock(for: image).image != nil { _ = add("Crop", #selector(cropCellImage(_:))) }
            if image.crop != nil { _ = add("Remove Crop", #selector(removeCellImageCrop(_:))) }
            menu.addItem(.separator())
        }
        let backgrounds = NSMenu()
        backgrounds.autoenablesItems = false
        _ = add("None", #selector(setCellImageBackground(_:)), tag: -1, on: image.background == nil, to: backgrounds)
        backgrounds.addItem(.separator())
        for (i, background) in NoteImage.Background.allCases.enumerated() {
            let item = add(background.displayName, #selector(setCellImageBackground(_:)), tag: i, on: image.background == background,
                           to: backgrounds)
            item.showInTitle(NoteTextView.swatch(background.color))
        }
        menu.addItem(withTitle: "Background", action: nil, keyEquivalent: "").submenu = backgrounds
        menu.addItem(.separator())
        _ = add("Copy Image", #selector(copyCellImage(_:)))
        _ = add("Save Image…", #selector(saveCellImage(_:)))
        _ = add("Delete Image", #selector(deleteCellImage(_:)))
        menu.addItem(.separator())
    }

    @objc func setCellImageBackground(_ sender: Any?) {
        guard let cell = imageCell(sender), let tag = (sender as? NSMenuItem)?.tag else { return }
        let all = NoteImage.Background.allCases
        updateImage(at: cell, actionName: "Image Background") { $0?.background = all.indices.contains(tag) ? all[tag] : nil }
    }

    @objc func cropCellImage(_ sender: Any?) {
        guard let cell = imageCell(sender) else { return }
        textView?.beginCrop(in: self, cell: cell, quick: false)
    }

    @objc func removeCellImageCrop(_ sender: Any?) {
        guard let cell = imageCell(sender) else { return }
        updateImage(at: cell, actionName: "Remove Crop") { $0?.crop = nil }
    }

    @objc func copyCellImage(_ sender: Any?) {
        guard let cell = imageCell(sender), let image = content.image(row: cell.row, column: cell.column) else { return }
        copyImage(image)
    }

    @objc func saveCellImage(_ sender: Any?) {
        guard let cell = imageCell(sender), let image = content.image(row: cell.row, column: cell.column) else { return }
        textView?.saveImage(of: imageBlock(for: image))
    }

    @objc func deleteCellImage(_ sender: Any?) {
        guard let cell = imageCell(sender) else { return }
        updateImage(at: cell, actionName: "Delete Image") { $0 = nil }
    }
}

// MARK: - Cropping

extension TableView {
    /// Where the image in `cell` is drawn, in the table's coordinates, if the cell holds one.
    func imageRect(of cell: Cell) -> NSRect? {
        guard cell.row < content.rowCount, cell.column < content.columnCount,
              let image = content.image(row: cell.row, column: cell.column) else { return nil }
        return layout.imageRect(image, inCell: rect(of: cell)).offsetBy(dx: 0, dy: contentShift(of: cell))
    }

    /// The edge of a cell's image that `point` is on, from inside or outside the image (as
    /// for an image in the note), if there's one there that can be cropped.
    func imageEdge(at point: NSPoint) -> (cell: Cell, edge: ImageEdge)? {
        for element in elements().reversed() where element.row >= 0 && element.column >= 0 {
            let cell = Cell(row: element.row, column: element.column)
            guard let image = content.image(row: cell.row, column: cell.column), imageBlock(for: image).image != nil,
                  let rect = imageRect(of: cell), let edge = ImageEdge.at(point, of: rect),
                  element.clip.insetBy(dx: -ImageEdge.tolerance, dy: -ImageEdge.tolerance).contains(point) else { continue }
            return (cell, edge)
        }
        return nil
    }

    /// ⌘-dragging an edge of a cell's image crops it, and ⌘-double-clicking it shows the whole
    /// image again, as for an image in the note. Returns whether the click was taken.
    func handleImageCropClick(_ event: NSEvent, at point: NSPoint) -> Bool {
        guard event.modifierFlags.contains(.command), let textView, textView.isEditable else { return false }
        if event.clickCount == 2 {
            guard case .cell(let cell)? = hit(at: point), let image = content.image(row: cell.row, column: cell.column)
            else { return false }
            if active != cell { activate(cell) }
            if image.crop != nil { updateImage(at: cell, actionName: "Remove Crop") { $0?.crop = nil } }
            return true
        }
        guard event.clickCount == 1, let (cell, edge) = imageEdge(at: point) else { return false }
        if active != cell { activate(cell) }
        textView.quickCrop(in: self, cell: cell, edge: edge, from: event)
        return true
    }
}

extension NoteTextView {
    /// Starts cropping the image in a table's `cell`: the whole image shows, faded around the
    /// part that's kept, over a faded note. The image stays where it is while it's cropped.
    @discardableResult
    func beginCrop(in table: TableView, cell: TableView.Cell, quick: Bool) -> ImageCropSession? {
        guard isEditable, table.textView === self,
              let image = table.content.image(row: cell.row, column: cell.column),
              table.imageBlock(for: image).image != nil, let shown = table.imageRect(of: cell) else { return nil }
        endCrop(commit: true)
        let overlay = ImageCropOverlay(textView: self, isQuick: quick)
        let session = ImageCropSession(table: table, cell: cell, image: image, isQuick: quick, overlay: overlay)
        session.fixedFull = ImageCrop.fullRect(shown: convert(shown, from: table), crop: session.start)
        session.onChange = { [weak session] in session?.overlay.refresh() }
        cropSession = session
        table.croppingCell = cell
        overlay.frame = bounds
        overlay.autoresizingMask = [.width, .height]
        addSubview(overlay)
        // Menu commands skip the note's text while cropping, so nothing edits it underneath.
        overlay.nextResponder = window
        overlay.refresh()
        if !quick {
            window?.makeFirstResponder(overlay)
            if let frames = cropFrames() { scrollToVisible(frames.crop.union(overlay.doneButton.frame).insetBy(dx: -8, dy: -8)) }
        }
        return session
    }

    /// Leaves crop mode for an image in a table, applying the crop as one undoable change (or
    /// not, with `commit` false). The image then fills its column again, cropped.
    func endTableCrop(_ session: ImageCropSession, commit: Bool) {
        cropSession = nil
        session.onChange = nil
        let overlayHadKeyboard = window?.firstResponder === session.overlay
        session.overlay.removeFromSuperview()
        guard let table = session.table, let cell = session.cell else {
            if overlayHadKeyboard { window?.makeFirstResponder(self) }
            return
        }
        table.croppingCell = nil
        let crop = ImageBlock.normalized(session.crop)
        let current = table.content.image(row: cell.row, column: cell.column)
        if commit, current != nil, crop != current?.crop?.rect {
            table.updateImage(at: cell, actionName: "Crop Image") { $0?.crop = crop.map(NoteImage.Crop.init) }
        }
        // The cell goes back to being edited, as it was before cropping took the keyboard.
        if overlayHadKeyboard || table.active == cell { table.activate(cell, caret: .keep) }
    }

    /// ⌘-dragging an edge of an image in a table crops it just while the mouse is down.
    func quickCrop(in table: TableView, cell: TableView.Cell, edge: ImageEdge, from event: NSEvent) {
        guard beginCrop(in: table, cell: cell, quick: true) != nil else { return }
        trackCropDrag(edge: edge, from: event)
        endCrop(commit: true)
    }
}

// MARK: - Copying and dragging several images out

extension TableView: NSDraggingSource {
    /// The images in `cells`, row by row, when they hold nothing else (empty cells aside).
    static func imagesOnly(in cells: TableContent) -> [TableImage]? {
        for row in 0..<cells.rowCount {
            for column in 0..<cells.columnCount where cells.image(row: row, column: column) == nil {
                if !cells.cells[row][column].isEmpty { return nil }
            }
        }
        let images = cells.allImages
        return images.isEmpty ? nil : images
    }

    /// `images` as a note's text holds them, one to a line, for the note's own format and for
    /// other apps.
    static func imageFragment(_ images: [TableImage]) -> NSAttributedString {
        let out = NSMutableAttributedString()
        for (n, image) in images.enumerated() {
            if n > 0 { out.append(NSAttributedString(string: "\n")) }
            out.append(ImageAttachment.string(for: image.block))
        }
        return out
    }

    /// What copying or dragging `images` gives: each image as an item of its own (and as a file),
    /// the first also holding them all for notes and rich text apps, just as images copied or
    /// dragged together out of a note's text. With `cells`, tables get them back as those cells.
    func imageItems(_ images: [TableImage], cells: TableContent?) -> [NSPasteboardItem] {
        let items = NoteTextView.dragItems(for: Self.imageFragment(images), fontSize: font.pointSize)
        if let cells, let first = items.first, let data = try? JSONEncoder().encode(cells) {
            first.setData(data, forType: TableClip.type)
        }
        return items
    }

    /// When `cells` hold only images, puts the images on `pboard` in place of the cells' text,
    /// keeping the cells for tables.
    func writeImageItems(of cells: TableContent, to pboard: NSPasteboard) {
        guard let images = Self.imagesOnly(in: cells) else { return }
        let items = imageItems(images, cells: cells)
        guard !items.isEmpty else { return }
        pboard.clearContents()
        pboard.writeObjects(items)
    }

    /// Follows a press on the selected cells, holding images: dragging carries the images out
    /// (copying them; they stay in the table). Returns false for a click that didn't drag.
    func trackImageDrag(of cells: TableContent, from event: NSEvent) -> Bool {
        guard let window, let selection = cellSelection, let images = Self.imagesOnly(in: cells) else { return false }
        let origin = event.locationInWindow
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]), next.type == .leftMouseDragged {
            guard hypot(next.locationInWindow.x - origin.x, next.locationInWindow.y - origin.y) > 3 else { continue }
            let items = imageItems(images, cells: cells)
            // Each image's picture is dragged from where it is in the table.
            var rects: [NSRect] = []
            for row in selection.rows where row < content.rowCount {
                for column in selection.columns where column < content.columnCount {
                    if let rect = imageRect(of: Cell(row: row, column: column)) { rects.append(rect) }
                }
            }
            var dragging: [NSDraggingItem] = []
            for (n, item) in items.enumerated() {
                let drag = NSDraggingItem(pasteboardWriter: item)
                let rect = n < rects.count ? rects[n] : rects.last ?? NSRect(origin: convert(event.locationInWindow, from: nil), size: .zero)
                let picture = n < images.count ? imageBlock(for: images[n]).shownImage : nil
                drag.setDraggingFrame(rect, contents: picture)
                dragging.append(drag)
            }
            guard !dragging.isEmpty else { return false }
            beginDraggingSession(with: dragging, event: event, source: self)
            return true
        }
        return false
    }

    func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
        .copy
    }
}
