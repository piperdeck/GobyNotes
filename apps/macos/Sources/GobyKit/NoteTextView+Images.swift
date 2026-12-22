import AppKit
import UniformTypeIdentifiers
import GobyCore

/// Images in the editor, and dragging text and images within a note, between notes and in from
/// other apps.
extension NoteTextView {
    // MARK: Images

    /// An image file sync has just written: images here that were waiting for it show it.
    @objc func imageArrived(_ notification: Notification) {
        guard let file = notification.object as? String else { return }
        ImageStore.shared.arrived(file)
        var changed = false
        for (location, attachment) in ownedStorage.attachments(ImageAttachment.self) where attachment.block.file == file && attachment.block.size == nil {
            attachment.block.load()
            noteLayoutManager.invalidateLayout(forCharacterRange: NSRange(location: location, length: 1), actualCharacterRange: nil)
            changed = true
        }
        // Tables make their images' blocks as they lay out.
        for (_, attachment) in tableAttachments where attachment.block.content.images.joined().contains(where: { $0?.file == file }) {
            tableDidChange(attachment.block, notify: false)
        }
        if changed {
            positionTables()
            updateImageAnimation()
            needsDisplay = true
        }
    }

    /// Where pasting and Copy Image read and write images. Checks swap in a private pasteboard.
    nonisolated(unsafe) static var imagePasteboard: NSPasteboard = .general

    typealias WidthPickerPresenter = (NoteTextView, CGFloat, ClosedRange<Int>, NSRect, @escaping (CGFloat?) -> Void) -> Void

    /// Shows the maximum-width picker. Checks swap it out so no popover appears.
    nonisolated(unsafe) static var presentWidthPicker: WidthPickerPresenter = { view, width, range, rect, finish in
        view.widthPopover = ImageWidthPicker.show(width: width, range: range, relativeTo: rect, of: view, onFinish: finish)
    }

    typealias TableSizePickerPresenter = (NSView, String, CGFloat, ClosedRange<Int>, NSRect, @escaping (CGFloat?) -> Void) -> Void

    /// Shows the picker for a table column's maximum width or a row's maximum height. Checks
    /// swap it out so no popover appears.
    nonisolated(unsafe) static var presentTableSizePicker: TableSizePickerPresenter = { view, title, value, range, rect, finish in
        ImageWidthPicker.show(width: value, range: range, title: title, relativeTo: rect, of: view, onFinish: finish)
    }

    struct ImageHit {
        var index: Int
        var attachment: ImageAttachment
        /// The image, in view coordinates.
        var rect: NSRect
        /// The line the image sits on.
        var cell: NSRect
        /// The edge under the pointer, when it's on one.
        var edge: ImageEdge?
    }

    /// The image (or the edge of one) under `point`, in view coordinates.
    func image(at point: NSPoint) -> ImageHit? {
        guard let hit = attachment(ImageAttachment.self, at: point) else { return nil }
        let rect = hit.attachment.block.imageRect(inCell: hit.rect)
        let edge = ImageEdge.at(point, of: rect)
        guard edge != nil || rect.contains(point) else { return nil }
        return ImageHit(index: hit.index, attachment: hit.attachment, rect: rect, cell: hit.rect, edge: edge)
    }

    /// The image that is the whole selection, if one is.
    var selectedImage: (Int, ImageAttachment)? {
        let sel = selectedRange()
        guard selectedRanges.count == 1, sel.length == 1,
              let attachment = ownedStorage.attribute(.attachment, at: sel.location, effectiveRange: nil) as? ImageAttachment
        else { return nil }
        return (sel.location, attachment)
    }

    func location(of attachment: ImageAttachment) -> Int? { ownedStorage.location(of: attachment) }

    /// A click on an image selects it, a double-click makes it fill the note's width, and
    /// dragging an edge or corner sets its maximum width.
    func handleImageMouseDown(_ event: NSEvent, at point: NSPoint) -> Bool {
        guard isEditable, let hit = image(at: point) else { return false }
        window?.makeFirstResponder(self)
        // ⌘-double-clicking takes the crop off.
        if event.modifierFlags.contains(.command), event.clickCount == 2 {
            setSelectedRange(NSRange(location: hit.index, length: 1))
            resetCrop(hit.attachment, at: hit.index)
            return true
        }
        // ⌘-dragging an edge crops instead of resizing.
        if event.modifierFlags.contains(.command), let edge = hit.edge, event.clickCount == 1, hit.attachment.block.image != nil {
            quickCrop(hit, edge: edge, from: event)
            return true
        }
        if event.modifierFlags.contains(.shift) {
            extendSelection(toImageAt: hit.index)
            return true
        }
        if let edge = hit.edge, event.clickCount == 1 {
            trackResize(hit, edge: edge, from: event)
            return true
        }
        // Pressing an image that's part of a larger selection drags the whole selection.
        let sel = selectedRange()
        if event.clickCount == 1, sel.length > 1, NSLocationInRange(hit.index, sel) { return false }
        setSelectedRange(NSRange(location: hit.index, length: 1))
        if event.clickCount == 2 {
            let width = fillWidth
            updateImage(at: hit.index, actionName: "Fill Width") { $0.maxWidth = width }
        } else {
            trackMove(hit, from: event)
        }
        return true
    }

    /// Shift-clicking an image extends the selection to take in all of it. (NSTextView's own
    /// shift-click goes to the nearer side of the image, which often leaves it out.)
    private func extendSelection(toImageAt index: Int) {
        let sel = selectedRange()
        guard sel.location != NSNotFound else { return setSelectedRange(NSRange(location: index, length: 1)) }
        if index >= sel.location {
            setSelectedRange(NSRange(location: sel.location, length: index + 1 - sel.location))
        } else {
            setSelectedRange(NSRange(location: index, length: NSMaxRange(sel) - index))
        }
    }

    // MARK: Moving images

    /// Where a dragged image would go: the start of a paragraph (or the end of the text), and
    /// the height of the gap above it, in view coordinates, for the indicator line.
    struct DropSlot: Equatable {
        var index: Int
        var y: CGFloat
    }

    /// The gap between paragraphs nearest `point` (in view coordinates).
    func dropSlot(at point: NSPoint) -> DropSlot? {
        guard let container = textContainer else { return nil }
        let layout = noteLayoutManager
        layout.ensureLayout(for: container)
        let origin = textContainerOrigin
        var slots: [DropSlot] = []
        var previousBottom: CGFloat?
        for para in ns.paragraphs() {
            let first = layout.glyphIndexForCharacter(at: para.location)
            let last = layout.glyphIndexForCharacter(at: NSMaxRange(para) - 1)
            let top = layout.lineFragmentRect(forGlyphAt: first, effectiveRange: nil).minY
            let bottom = layout.lineFragmentUsedRect(forGlyphAt: last, effectiveRange: nil).maxY
            slots.append(DropSlot(index: para.location, y: ((previousBottom ?? top) + top) / 2 + origin.y))
            previousBottom = bottom
        }
        if ns.length == 0 {
            slots.append(DropSlot(index: 0, y: origin.y))
        } else if ns.character(at: ns.length - 1) == 0x0A {
            // The empty line after a final line break.
            let extra = layout.extraLineFragmentRect
            let top = extra.isEmpty ? (previousBottom ?? 0) : extra.minY
            slots.append(DropSlot(index: ns.length, y: ((previousBottom ?? top) + top) / 2 + origin.y))
        } else {
            slots.append(DropSlot(index: ns.length, y: (previousBottom ?? 0) + origin.y + 2))
        }
        return slots.min { abs($0.y - point.y) < abs($1.y - point.y) }
    }

    /// Inline code, tags and highlights get their backgrounds here, where they aren't clipped to the text
    /// container; see `NoteLayoutManager.drawSpanBackgrounds`.
    public override func drawBackground(in rect: NSRect) {
        super.drawBackground(in: rect)
        noteLayoutManager.drawSpanBackgrounds(in: rect, origin: textContainerOrigin)
    }

    public override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        drawEllipses(in: dirtyRect)
        if selectedRanges.count == 1, selectedRange().length == 0 { extraCaretsView.textViewDrew(dirtyRect) }
        guard let target = dropIndicator, let container = textContainer else { return }
        NSColor.controlAccentColor.set()
        guard case .gap(let slot) = target else {
            if case .caret(_, let rect) = target { rect.fill() }
            return
        }
        let left = textContainerOrigin.x, right = left + container.size.width
        let y = slot.y.rounded()
        NSColor.controlAccentColor.set()
        let dot: CGFloat = 7
        // Drawing is clipped to the text container, so the circle starts inside it.
        let circle = NSBezierPath(ovalIn: NSRect(x: left + 1, y: y - dot / 2, width: dot, height: dot))
        circle.lineWidth = 2
        circle.stroke()
        NSRect(x: left + 1 + dot, y: y - 1, width: right - left - 1 - dot, height: 2).fill()
    }

    // MARK: Dragging text and images

    /// Dragging an image drags just it. A click that doesn't move selects it.
    private func trackMove(_ hit: ImageHit, from event: NSEvent) {
        guard let window else { return }
        let origin = convert(event.locationInWindow, from: nil)
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]), next.type == .leftMouseDragged {
            let p = convert(next.locationInWindow, from: nil)
            guard hypot(p.x - origin.x, p.y - origin.y) > 4 else { continue }
            // The picture under the pointer, scaled down if it's big, held where it was grabbed.
            let size = hit.rect.size
            let scale = min(1, 160 / max(size.width, 1), 160 / max(size.height, 1))
            let frame = NSRect(x: origin.x - (origin.x - hit.rect.minX) * scale, y: origin.y - (origin.y - hit.rect.minY) * scale,
                               width: size.width * scale, height: size.height * scale)
            let picture = hit.attachment.block.shownImage ?? NSImage(size: frame.size)
            beginDrag(of: NSRange(location: hit.index, length: 1), event: event, picture: picture, frame: frame)
            return
        }
    }

    /// Dragging selected text (and any images in it) goes through the same drag as an image.
    public override func dragSelection(with event: NSEvent, offset mouseOffset: NSSize, slideBack: Bool) -> Bool {
        let sel = selectedRange()
        var origin = NSPoint.zero
        guard isEditable, selectedRanges.count == 1, sel.length > 0,
              let picture = dragImageForSelection(with: event, origin: &origin) else {
            return super.dragSelection(with: event, offset: mouseOffset, slideBack: slideBack)
        }
        // The origin is the picture's lower-left corner, and this view is flipped.
        let frame = NSRect(x: origin.x, y: origin.y - picture.size.height, width: picture.size.width, height: picture.size.height)
        beginDrag(of: sel, event: event, picture: picture, frame: frame)
        return true
    }


    private func beginDrag(of range: NSRange, event: NSEvent, picture: NSImage, frame: NSRect) {
        let items = startDrag(of: range)
        guard let first = items.first else { return }
        let dragging = NSDraggingItem(pasteboardWriter: first)
        dragging.setDraggingFrame(frame, contents: picture)
        // Each further image is an item of its own, so other apps get every one; their
        // pictures stack up behind the first.
        let blocks = Self.imageBlocks(in: ownedStorage.attributedSubstring(from: range))
        var others: [NSDraggingItem] = []
        for (n, item) in items.dropFirst().enumerated() {
            let other = NSDraggingItem(pasteboardWriter: item)
            let image = n + 1 < blocks.count ? blocks[n + 1].shownImage : nil
            let offset = CGFloat(min(n + 1, 4)) * 6
            other.setDraggingFrame(frame.offsetBy(dx: offset, dy: -offset), contents: image ?? picture)
            others.append(other)
        }
        beginDraggingSession(with: [dragging] + others, event: event, source: self)
    }

    /// Notes what's being dragged out of `range`, and returns what the drag carries.
    @discardableResult
    func startDrag(of range: NSRange) -> [NSPasteboardItem] {
        let fragment = ownedStorage.attributedSubstring(from: range)
        let items = Self.dragItems(for: fragment, fontSize: style.fontSize)
        guard !items.isEmpty else { return [] }
        dragSource = (range, fragment)
        dragHandled = false
        setImagesFaded(true, in: range)
        return items
    }

    /// What a drag out of a note carries: Goby's own format for notes (text, bold, italic,
    /// highlights, link chips, and images with their settings), and text, rich text or the image files for
    /// other apps. A drag of nothing but images (and the line breaks between them) carries each
    /// image as an item of its own, the first one alongside the note's own format.
    static func dragItems(for shown: NSAttributedString, fontSize: CGFloat) -> [NSPasteboardItem] {
        guard let data = NoteDocument.fragmentData(for: shown) else { return [] }
        // Tags go to other apps as their text.
        let fragment = NoteDocument.expandingTags(shown)
        let item = NSPasteboardItem()
        item.setData(data, forType: NoteDocument.noteFragmentType)
        let text = NoteDocument.forOtherApps(fragment)
        let blocks = imageBlocks(in: fragment)
        let onlyImages = !blocks.isEmpty && isOnlyImages(fragment)
        // Images alone go out as images: the blank lines between them aren't text to paste.
        if !onlyImages, text.length > 0 {
            let plain = NoteDocument.forOtherApps(NoteDocument.markingHighlights(fragment))
            item.setString(NoteDocument.markdownExport(NoteDocument.flatteningChips(plain)).string, forType: .string)
            if let rtf = NoteDocument.rtfData(for: NoteDocument.markdownExport(NoteDocument.linkingChips(text)), fontSize: fontSize) {
                item.setData(rtf, forType: .rtf)
            }
        }
        guard onlyImages else { return [item] }
        // Rich text apps read only the first item, so it also holds every image as RTFD.
        if blocks.count > 1, let rtfd = rtfdData(for: blocks) { item.setData(rtfd, forType: .rtfd) }
        var items = [item]
        let files = imageFiles(for: blocks)
        for (n, block) in blocks.enumerated() {
            let target = n == 0 ? item : NSPasteboardItem()
            for (type, data) in imageRepresentations(block) { target.setData(data, forType: type) }
            // Most apps (the Finder, Mail, Messages) only take several images at once as files.
            if let url = files[n] { target.setString(url.absoluteString, forType: .fileURL) }
            if n > 0 { items.append(target) }
        }
        return items
    }

    /// Where copied and dragged images are written as files for other apps.
    static var imageFilesFolder: URL {
        FileManager.default.temporaryDirectory.appendingPathComponent("Goby Images", isDirectory: true)
    }

    /// Writes each image to a file of its own, in a new folder, for other apps to take. Folders
    /// left from copies made over a day ago are cleared away.
    static func imageFiles(for blocks: [ImageBlock]) -> [URL?] {
        let fm = FileManager.default
        let root = imageFilesFolder
        let old = Date().addingTimeInterval(-24 * 60 * 60)
        for url in (try? fm.contentsOfDirectory(at: root, includingPropertiesForKeys: [.creationDateKey])) ?? [] {
            if let made = try? url.resourceValues(forKeys: [.creationDateKey]).creationDate, made < old {
                try? fm.removeItem(at: url)
            }
        }
        let folder = root.appendingPathComponent(UUID().uuidString, isDirectory: true)
        guard (try? fm.createDirectory(at: folder, withIntermediateDirectories: true)) != nil else {
            return blocks.map { _ in nil }
        }
        return blocks.enumerated().map { n, block in
            guard let (type, data) = imageRepresentations(block).first,
                  let ext = UTType(type.rawValue)?.preferredFilenameExtension else { return nil }
            let url = folder.appendingPathComponent(blocks.count == 1 ? "Image.\(ext)" : "Image \(n + 1).\(ext)")
            return (try? data.write(to: url)) != nil ? url : nil
        }
    }

    /// The images as rich text, one to a line.
    static func rtfdData(for blocks: [ImageBlock]) -> Data? {
        let out = NSMutableAttributedString()
        for (n, block) in blocks.enumerated() {
            guard let (type, data) = imageRepresentations(block).first,
                  let ext = UTType(type.rawValue)?.preferredFilenameExtension else { continue }
            let wrapper = FileWrapper(regularFileWithContents: data)
            wrapper.preferredFilename = "Image \(n + 1).\(ext)"
            if out.length > 0 { out.append(NSAttributedString(string: "\n")) }
            out.append(NSAttributedString(attachment: NSTextAttachment(fileWrapper: wrapper)))
        }
        guard out.length > 0 else { return nil }
        return out.rtfd(from: NSRange(location: 0, length: out.length), documentAttributes: [:])
    }

    /// The images in `s`, in order.
    static func imageBlocks(in s: NSAttributedString) -> [ImageBlock] { s.attachments(ImageAttachment.self).map(\.attachment.block) }

    /// Whether `s` is images and nothing else but whitespace.
    static func isOnlyImages(_ s: NSAttributedString) -> Bool {
        var only = true
        s.enumerateAttribute(.attachment, in: NSRange(location: 0, length: s.length), options: []) { value, range, stop in
            guard !(value is ImageAttachment) else { return }
            let text = (s.string as NSString).substring(with: range)
            if !text.allSatisfy({ $0.isWhitespace }) { only = false; stop.pointee = true }
        }
        return only
    }

    public override func draggingSession(_ session: NSDraggingSession,
                                         sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
        guard dragSource != nil else { return super.draggingSession(session, sourceOperationMaskFor: context) }
        // Other apps only ever get a copy, so nothing is lost to them.
        return context == .withinApplication ? [.move, .copy] : .copy
    }

    /// Images being dragged stay faded while they'd be moved, and not while Option makes a copy.
    public override func draggingSession(_ session: NSDraggingSession, movedTo screenPoint: NSPoint) {
        guard let source = dragSource else { return }
        setImagesFaded(!NSEvent.modifierFlags.contains(.option), in: source.range)
    }

    public override func draggingSession(_ session: NSDraggingSession, endedAt screenPoint: NSPoint,
                                         operation: NSDragOperation) {
        guard dragSource != nil else { return super.draggingSession(session, endedAt: screenPoint, operation: operation) }
        finishDrag(operation: operation)
    }

    /// After a drag out of this note: a move into another note removes the original.
    func finishDrag(operation: NSDragOperation) {
        guard let source = dragSource else { return }
        dragSource = nil
        setImagesFaded(false, in: source.range)
        defer { dragHandled = false }
        guard operation == .move, !dragHandled, NSMaxRange(source.range) <= ns.length,
              ownedStorage.attributedSubstring(from: source.range).string == source.text.string else { return }
        let range = removalRange(for: source.range)
        breakUndoCoalescing()
        guard shouldChangeText(in: range, replacementString: "") else { return }
        ownedStorage.replaceCharacters(in: range, with: "")
        didChangeText()
        undoManager?.setActionName("Move")
        setSelectedRange(NSRange(location: min(range.location, ns.length), length: 0))
        breakUndoCoalescing()
    }

    private func setImagesFaded(_ on: Bool, in range: NSRange) {
        guard NSMaxRange(range) <= ownedStorage.length else { return }
        ownedStorage.enumerateAttribute(.attachment, in: range, options: []) { value, run, _ in
            guard let block = (value as? ImageAttachment)?.block, block.isBeingMoved != on else { return }
            block.isBeingMoved = on
            noteLayoutManager.invalidateDisplay(forCharacterRange: run)
        }
    }

    /// What to take away when `range` is moved somewhere else. Lines of images go whole: a
    /// selection of whole lines takes its line break too (the one before it, on the last line).
    private func removalRange(for range: NSRange) -> NSRange {
        guard ownedStorage.attributedSubstring(from: range).holdsLineObjects else { return range }
        let end = NSMaxRange(range)
        let startsLine = range.location == 0 || ns.character(at: range.location - 1) == 0x0A
        guard startsLine, end == ns.length || ns.character(at: end) == 0x0A || ns.character(at: end - 1) == 0x0A else {
            return range
        }
        if ns.character(at: end - 1) == 0x0A { return range }
        if end < ns.length { return NSRange(location: range.location, length: range.length + 1) }
        return range.location > 0 ? NSRange(location: range.location - 1, length: range.length + 1) : range
    }

    /// Inserts dragged text at `target` and selects it. Text with images in it goes between
    /// paragraphs (`target` is the start of one), as whole lines.
    private func insertDropped(_ fragment: NSMutableAttributedString, at target: Int, actionName: String) {
        let target = min(target, ns.length)
        if fragment.holdsLineObjects {
            let attrs = attributesForInsertion(at: NSRange(location: target, length: 0))
            if !fragment.string.hasSuffix("\n") { fragment.append(NSAttributedString(string: "\n", attributes: attrs)) }
            if target == ns.length, ns.length > 0, ns.character(at: ns.length - 1) != 0x0A {
                fragment.insert(NSAttributedString(string: "\n", attributes: attrs), at: 0)
            }
            let range = NSRange(location: target, length: 0)
            HeadingLinks.removeDuplicateAnchors(in: fragment, existing: ownedStorage)
            guard shouldChangeText(in: range, replacementString: fragment.string) else { return }
            ownedStorage.replaceCharacters(in: range, with: fragment)
            didChangeText()
        } else {
            setSelectedRange(NSRange(location: target, length: 0))
            insertPasted(fragment, isNote: true)
        }
        undoManager?.setActionName(actionName)
        setSelectedRange(NSRange(location: target, length: min(fragment.length, ns.length - target)))
    }

    /// Drops text dragged from a note (this one or another) at `target`. Moving within this
    /// note is done here as one change; a move from another note is finished by that note,
    /// which removes the original.
    func dropFragment(_ fragment: NSMutableAttributedString, from source: NoteTextView?, at target: Int, copying: Bool) {
        breakUndoCoalescing()
        defer { breakUndoCoalescing() }
        guard source === self, !copying, let original = dragSource else {
            insertDropped(fragment, at: target, actionName: copying ? "Copy" : "Move")
            return
        }
        dragHandled = true
        let removal = removalRange(for: original.range)
        // Dropped on itself: nothing changes.
        guard target <= removal.location || target >= NSMaxRange(removal) else { return }
        guard shouldChangeText(in: removal, replacementString: "") else { return }
        ownedStorage.replaceCharacters(in: removal, with: "")
        didChangeText()
        insertDropped(fragment, at: target > removal.location ? target - removal.length : target, actionName: "Move")
    }

    /// Selects the first image at or after `start`.
    private func selectImage(from start: Int) {
        var found = min(start, ns.length)
        while found < ns.length, !(ownedStorage.attribute(.attachment, at: found, effectiveRange: nil) is ImageAttachment) {
            found += 1
        }
        if found < ns.length { setSelectedRange(NSRange(location: found, length: 1)) }
    }

    /// Moves the image at `index` to the paragraph boundary `target`, as one undoable change.
    func moveImage(at index: Int, to target: Int) {
        guard isEditable, index < ns.length,
              let attachment = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? ImageAttachment
        else { return }
        // The image's line goes with it.
        let removal = removalRange(for: NSRange(location: index, length: 1))
        // Dropping it where it already is changes nothing.
        guard target < removal.location || target > NSMaxRange(removal) else {
            setSelectedRange(NSRange(location: index, length: 1))
            return
        }
        let newTarget = target > removal.location ? target - removal.length : target
        breakUndoCoalescing()
        guard shouldChangeText(in: removal, replacementString: "") else { return }
        ownedStorage.replaceCharacters(in: removal, with: "")
        didChangeText()
        setSelectedRange(NSRange(location: min(newTarget, ns.length), length: 0))
        insertImages([attachment.block], actionName: "Move Image")
        // insertImages makes a new attachment for the same image; select it.
        selectImage(from: newTarget)
        breakUndoCoalescing()
    }

    private func trackResize(_ hit: ImageHit, edge: ImageEdge, from event: NSEvent) {
        guard let window else { return }
        let block = hit.attachment.block
        let original = block.maxWidth
        let origin = convert(event.locationInWindow, from: nil)
        // With Reader Layout, an image can be wider than the column, up to the note's width.
        let room = ImageBlock.contentWidth(inCellWidth: readerColumnInset > 0 ? max(hit.cell.width, textContainer?.size.width ?? 0) : hit.cell.width)
        var moved = false
        edge.cursor.set()
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]), next.type == .leftMouseDragged {
            let p = convert(next.locationInWindow, from: nil)
            let delta = NSPoint(x: p.x - origin.x, y: p.y - origin.y)
            guard moved || abs(delta.x) > 1 || abs(delta.y) > 1 else { continue }
            moved = true
            let width = edge.width(from: hit.rect.size, delta: delta, alignment: block.alignment)
            block.maxWidth = min(max(width, ImageBlock.minWidth), room).rounded()
            relayoutImage(at: hit.index)
            autoscroll(with: next)
            displayIfNeeded()
        }
        guard moved else {
            setSelectedRange(NSRange(location: hit.index, length: 1))
            return
        }
        let final = block.maxWidth
        block.maxWidth = original
        updateImage(at: hit.index, actionName: "Resize Image") { $0.maxWidth = final }
    }

    func relayoutImage(at index: Int) {
        let range = NSRange(location: index, length: 1)
        noteLayoutManager.invalidateLayout(forCharacterRange: range, actualCharacterRange: nil)
        if let container = textContainer { noteLayoutManager.ensureLayout(for: container) }
        needsDisplay = true
    }

    /// Changes an image's settings as one undoable step, leaving it selected.
    func updateImage(at index: Int, actionName: String, _ change: (ImageBlock) -> Void) {
        guard isEditable, index < ownedStorage.length,
              let old = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? ImageAttachment else { return }
        let block = old.block.duplicate()
        change(block)
        let range = NSRange(location: index, length: 1)
        defer { setSelectedRange(range) }
        guard block.maxWidth != old.block.maxWidth || block.alignment != old.block.alignment
                || block.background != old.block.background || block.crop != old.block.crop else { return }
        let attrs = Self.withoutDerivedKeys(ownedStorage.attributes(at: index, effectiveRange: nil))
        let replacement = ImageAttachment.string(for: block, attributes: attrs)
        breakUndoCoalescing()
        guard shouldChangeText(in: range, replacementString: replacement.string) else { return }
        ownedStorage.replaceCharacters(in: range, with: replacement)
        didChangeText()
        undoManager?.setActionName(actionName)
        breakUndoCoalescing()
    }

    /// Pastes the images on `pboard`, if it holds images rather than text.
    @discardableResult
    func pasteImages(from pboard: NSPasteboard) -> Bool {
        guard isEditable else { return false }
        let items = ImagePasteboard.images(from: pboard)
        guard !items.isEmpty else { return false }
        insertImageItems(items, actionName: items.count == 1 ? "Paste Image" : "Paste Images")
        return true
    }

    /// Saves the images and inserts them at the caret.
    private func insertImageItems(_ items: [ImagePasteboard.Item], actionName: String, isDrop: Bool = false) {
        let blocks = items.compactMap { item -> ImageBlock? in
            guard let file = ImageStore.shared.add(item.data, type: item.type) else { return nil }
            let block = ImageBlock(file: file)
            // Shown at its own size, or narrower to fit the note (or the column, with Reader Layout).
            block.setStartingWidth(lineLength: readerLineLength)
            return block
        }
        guard !blocks.isEmpty else { return NSSound.beep() }
        insertImages(blocks, actionName: actionName, usingNextLineBreak: isDrop)
    }

    /// Inserts images at the caret, each on a line of its own. A drop at the end of a line (not
    /// on an empty one) uses the line break already there, rather than leaving an empty line
    /// after the images.
    func insertImages(_ blocks: [ImageBlock], actionName: String, usingNextLineBreak: Bool = false) {
        let range = rangeForUserTextChange
        guard range.location != NSNotFound else { return }
        var attrs = attributesForInsertion(at: range)
        attrs[.stBold] = nil
        attrs[.stItalic] = nil
        attrs[.stHighlight] = nil
        attrs[.stStrikethrough] = nil
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: range.location)
        let out = NSMutableAttributedString()
        if range.location > prefix.contentStart { out.append(NSAttributedString(string: "\n", attributes: attrs)) }
        for block in blocks {
            out.append(ImageAttachment.string(for: block, attributes: attrs))
            out.append(NSAttributedString(string: "\n", attributes: attrs))
        }
        let end = NSMaxRange(range)
        if usingNextLineBreak, range.location > prefix.contentStart, end < ns.length, ns.character(at: end) == 0x0A {
            out.deleteCharacters(in: NSRange(location: out.length - 1, length: 1))
        }
        guard shouldChangeText(in: range, replacementString: out.string) else { return }
        ownedStorage.replaceCharacters(in: range, with: out)
        didChangeText()
        undoManager?.setActionName(actionName)
        let caret = range.location + out.length
        setSelectedRange(NSRange(location: out.string.hasSuffix("\n") ? caret : caret + 1, length: 0))
        scrollRangeToVisible(selectedRange())
    }

    // MARK: Dropping images

    public override var acceptableDragTypes: [NSPasteboard.PasteboardType] {
        super.acceptableDragTypes + ImagePasteboard.dragTypes
    }

    public override func dragOperation(for dragInfo: NSDraggingInfo, type: NSPasteboard.PasteboardType) -> NSDragOperation {
        if dropTarget(for: dragInfo) != nil { return dropOperation(dragInfo) }
        return super.dragOperation(for: dragInfo, type: type)
    }

    /// Where a drop would go: a gap between paragraphs (for images), or a caret position (for text).
    enum DropTarget: Equatable {
        case gap(DropSlot)
        case caret(index: Int, rect: NSRect)

        var index: Int {
            switch self {
            case .gap(let slot): return slot.index
            case .caret(let index, _): return index
            }
        }
    }

    /// The text a drag from a note carries, if this drag is one.
    private func draggedFragment(_ info: NSDraggingInfo) -> NSMutableAttributedString? {
        guard info.draggingSource is NoteTextView else { return nil }
        return NoteDocument.read(from: info.draggingPasteboard, type: NoteDocument.noteFragmentType)
    }

    /// Where `info` would drop, if this note takes it: text and images dragged from a note, or
    /// images from another app. Nil for anything else (which NSTextView handles as usual).
    func dropTarget(for info: NSDraggingInfo) -> DropTarget? {
        guard isEditable else { return nil }
        let point = convert(info.draggingLocation, from: nil)
        if let fragment = draggedFragment(info) {
            if fragment.holdsLineObjects { return dropSlot(at: point).map(DropTarget.gap) }
            let index = characterIndexForInsertion(at: point)
            if info.draggingSource as? NoteTextView === self, let original = dragSource,
               index > original.range.location, index < NSMaxRange(original.range) {
                return nil
            }
            return .caret(index: index, rect: caretRect(at: index))
        }
        guard info.draggingSource as? NoteTextView !== self, ImagePasteboard.mayHoldImages(info.draggingPasteboard) else {
            return nil
        }
        return dropSlot(at: point).map(DropTarget.gap)
    }

    /// Where the caret is drawn at `index`, in view coordinates.
    func caretRect(at index: Int) -> NSRect {
        guard let container = textContainer else { return .zero }
        let layout = noteLayoutManager
        let font = style.regular
        if index >= ns.length, layout.extraLineFragmentRect.height > 0 {
            let line = layout.extraLineFragmentRect
            return NSRect(x: line.minX + textContainerOrigin.x, y: line.minY + textContainerOrigin.y, width: 2,
                          height: ceil(font.ascender - font.descender))
        }
        let glyphs = layout.glyphRange(forCharacterRange: NSRange(location: min(index, max(ns.length - 1, 0)), length: ns.length > 0 ? 1 : 0),
                                       actualCharacterRange: nil)
        var rect = layout.boundingRect(forGlyphRange: glyphs, in: container)
        if index >= ns.length { rect.origin.x = rect.maxX }
        rect.size.width = 2
        return rect.offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    /// A drag from a note moves unless Option is held (which leaves only copying allowed).
    private func dropOperation(_ info: NSDraggingInfo) -> NSDragOperation {
        let mask = info.draggingSourceOperationMask
        if info.draggingSource is NoteTextView, mask.contains(.move) { return .move }
        return mask.contains(.copy) ? .copy : .generic
    }

    public override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        guard dropTarget(for: sender) != nil || sender.draggingSource as? NoteTextView === self else {
            return super.draggingEntered(sender)
        }
        return draggingUpdated(sender)
    }

    public override func draggingUpdated(_ sender: NSDraggingInfo) -> NSDragOperation {
        let target = dropTarget(for: sender)
        let ours = target != nil || (sender.draggingSource is NoteTextView && draggedFragment(sender) != nil)
        guard ours else { return super.draggingUpdated(sender) }
        dropIndicator = target
        return target == nil ? [] : dropOperation(sender)
    }

    public override func draggingExited(_ sender: NSDraggingInfo?) {
        dropIndicator = nil
        super.draggingExited(sender)
    }

    public override func prepareForDragOperation(_ sender: NSDraggingInfo) -> Bool {
        dropTarget(for: sender) != nil || super.prepareForDragOperation(sender)
    }

    public override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        guard let target = dropTarget(for: sender) else { return super.performDragOperation(sender) }
        dropIndicator = nil
        if let fragment = draggedFragment(sender) {
            dropFragment(fragment, from: sender.draggingSource as? NoteTextView, at: target.index,
                         copying: dropOperation(sender) != .move)
        } else if !dropImages(from: sender.draggingPasteboard, at: target.index) {
            return false
        }
        // The note dropped into comes forward.
        if let window, !window.isKeyWindow {
            NSApp.activate()
            window.makeKeyAndOrderFront(nil)
        }
        window?.makeFirstResponder(self)
        return true
    }

    public override func concludeDragOperation(_ sender: NSDraggingInfo?) {
        dropIndicator = nil
        super.concludeDragOperation(sender)
    }

    public override func draggingEnded(_ sender: NSDraggingInfo) {
        dropIndicator = nil
        super.draggingEnded(sender)
    }

    /// Drops the images on `pboard` at `index`: image files and data at once, and images other
    /// apps (like Photos) only promise, once they've been written out.
    @discardableResult
    func dropImages(from pboard: NSPasteboard, at index: Int) -> Bool {
        let items = ImagePasteboard.images(from: pboard)
        if !items.isEmpty {
            setSelectedRange(NSRange(location: min(index, ns.length), length: 0))
            insertImageItems(items, actionName: items.count == 1 ? "Drop Image" : "Drop Images", isDrop: true)
            return true
        }
        let receivers = ImagePasteboard.imagePromises(on: pboard)
        guard !receivers.isEmpty else { return false }
        let marker = NSRange(location: min(index, ns.length), length: 0)
        ImagePasteboard.receive(receivers) { [weak self] items in
            guard let self, !items.isEmpty else { return }
            self.setSelectedRange(NSRange(location: min(marker.location, self.ns.length), length: 0))
            self.insertImageItems(items, actionName: items.count == 1 ? "Drop Image" : "Drop Images", isDrop: true)
        }
        return true
    }

    /// The image's file in its own format, plus TIFF when that format is one few apps read. A
    /// cropped image goes as just the part that's shown, as PNG.
    static func imageRepresentations(_ block: ImageBlock) -> [(NSPasteboard.PasteboardType, Data)] {
        if block.crop != nil {
            guard let png = block.croppedPNG else { return [] }
            return [(.png, png)]
        }
        let store = ImageStore.shared
        guard let data = store.data(for: block.file), let type = store.type(of: block.file) else { return [] }
        var out = [(NSPasteboard.PasteboardType(type.identifier), data)]
        let widelyRead: [UTType] = [.png, .jpeg, .tiff, .pdf, .gif]
        if !widelyRead.contains(type), let tiff = block.image?.tiffRepresentation { out.append((.tiff, tiff)) }
        return out
    }

    /// Puts the image on `pboard` (see `imageRepresentations`).
    @discardableResult
    func writeImage(_ block: ImageBlock, to pboard: NSPasteboard, clearing: Bool) -> Bool {
        let representations = Self.imageRepresentations(block)
        guard !representations.isEmpty else { return false }
        let types = representations.map(\.0)
        if clearing { pboard.declareTypes(types, owner: nil) } else { pboard.addTypes(types, owner: nil) }
        for (type, data) in representations { pboard.setData(data, forType: type) }
        return true
    }

    func imageMenu(for event: NSEvent) -> NSMenu? {
        guard isEditable, let hit = image(at: convert(event.locationInWindow, from: nil)) else { return nil }
        window?.makeFirstResponder(self)
        setSelectedRange(NSRange(location: hit.index, length: 1))
        let block = hit.attachment.block
        let menu = NSMenu()
        func add(_ title: String, _ action: Selector, tag: Int = 0, on: Bool = false, to menu: NSMenu = menu) -> NSMenuItem {
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            item.target = self
            item.tag = tag
            item.state = on ? .on : .off
            item.representedObject = hit.attachment
            return item
        }
        _ = add("Maximum Width…", #selector(chooseImageMaxWidth(_:)))
        _ = add("Fill Width", #selector(toggleImageFillsWidth(_:)), on: imageFillsWidth(block))
        menu.addItem(.separator())
        if block.image != nil {
            _ = add("Crop", #selector(cropImage(_:)))
            if block.crop != nil { _ = add("Remove Crop", #selector(removeImageCrop(_:))) }
            menu.addItem(.separator())
        }
        for (i, alignment) in NoteImage.Alignment.allCases.enumerated() {
            _ = add("Align \(alignment.rawValue.capitalized)", #selector(alignImage(_:)), tag: i, on: block.alignment == alignment)
        }
        menu.addItem(.separator())
        let backgrounds = NSMenu()
        _ = add("None", #selector(setImageBackground(_:)), tag: -1, on: block.background == nil, to: backgrounds)
        backgrounds.addItem(.separator())
        for (i, background) in NoteImage.Background.allCases.enumerated() {
            let item = add(background.displayName, #selector(setImageBackground(_:)), tag: i, on: block.background == background,
                           to: backgrounds)
            item.showInTitle(Self.swatch(background.color))
        }
        menu.addItem(withTitle: "Background", action: nil, keyEquivalent: "").submenu = backgrounds
        menu.addItem(.separator())
        _ = add("Copy Image", #selector(copyImage(_:)))
        _ = add("Save Image…", #selector(saveImage(_:)))
        return menu
    }

    static func swatch(_ color: NSColor) -> NSImage {
        NSImage(size: NSSize(width: 14, height: 14), flipped: false) { rect in
            let square = NSBezierPath(rect: rect.insetBy(dx: 1, dy: 1))
            color.setFill()
            square.fill()
            NSColor.tertiaryLabelColor.setStroke()
            square.lineWidth = 1
            square.stroke()
            return true
        }
    }

    func imageIndex(_ sender: Any?) -> (Int, ImageAttachment)? {
        if let attachment = (sender as? NSMenuItem)?.representedObject as? ImageAttachment,
           let index = location(of: attachment) {
            return (index, attachment)
        }
        return selectedImage
    }

    @objc func chooseImageMaxWidth(_ sender: Any?) {
        guard let (index, attachment) = imageIndex(sender) else { return }
        let cell = rect(forCharacterAt: index)
        let shown = attachment.block.imageRect(inCell: cell)
        Self.presentWidthPicker(self, shown.width, Int(ImageBlock.minWidth)...4000, shown) { [weak self] width in
            guard let self else { return }
            self.widthPopover = nil
            guard let width, let index = self.location(of: attachment) else { return }
            self.updateImage(at: index, actionName: "Maximum Width") { $0.maxWidth = width }
        }
    }

    @objc func toggleImageFillsWidth(_ sender: Any?) {
        guard let (index, attachment) = imageIndex(sender) else { return }
        let fills = imageFillsWidth(attachment.block)
        let width = fillWidth
        updateImage(at: index, actionName: "Fill Width") { block in
            block.maxWidth = fills ? (block.image != nil ? block.naturalSize.width.rounded() : 320) : width
        }
    }

    /// What filling the width sets an image's maximum width to: the line length with Reader
    /// Layout on, else nothing, so it follows the note's width.
    var fillWidth: CGFloat? { readerLineLength.map { ImageBlock.contentWidth(inCellWidth: $0) } }

    func imageFillsWidth(_ block: ImageBlock) -> Bool { block.maxWidth == nil || block.maxWidth == fillWidth }

    @objc func alignImage(_ sender: Any?) {
        guard let (index, _) = imageIndex(sender), let tag = (sender as? NSMenuItem)?.tag,
              NoteImage.Alignment.allCases.indices.contains(tag) else { return }
        updateImage(at: index, actionName: "Align Image") { $0.alignment = NoteImage.Alignment.allCases[tag] }
    }

    @objc func setImageBackground(_ sender: Any?) {
        guard let (index, _) = imageIndex(sender), let tag = (sender as? NSMenuItem)?.tag else { return }
        let all = NoteImage.Background.allCases
        updateImage(at: index, actionName: "Image Background") { $0.background = all.indices.contains(tag) ? all[tag] : nil }
    }

    @objc func copyImage(_ sender: Any?) {
        guard let (_, attachment) = imageIndex(sender) else { return }
        guard writeImage(attachment.block, to: Self.imagePasteboard, clearing: true) else { NSSound.beep(); return }
        Toast.show("Image Copied", in: window)
    }

    /// Saves a copy of the image's file, exactly as it was pasted; or, when it's cropped, the
    /// part that's shown, as PNG.
    @objc func saveImage(_ sender: Any?) {
        guard let (_, attachment) = imageIndex(sender) else { return }
        saveImage(of: attachment.block)
    }

    /// Asks where to save a copy of `block`'s image (see `saveImage(_:)`).
    func saveImage(of block: ImageBlock) {
        guard let window else { return }
        let store = ImageStore.shared
        let source = store.url(for: block.file)
        guard FileManager.default.fileExists(atPath: source.path) else { NSSound.beep(); return }
        let cropped = block.crop != nil ? block.croppedPNG : nil
        if block.crop != nil, cropped == nil { NSSound.beep(); return }
        let panel = NSSavePanel()
        if cropped != nil {
            panel.allowedContentTypes = [.png]
            panel.nameFieldStringValue = "Image.png"
        } else {
            if let type = store.type(of: block.file) { panel.allowedContentTypes = [type] }
            panel.nameFieldStringValue = "Image." + source.pathExtension
        }
        panel.beginSheetModal(for: window) { response in
            guard response == .OK, let url = panel.url else { return }
            do {
                if FileManager.default.fileExists(atPath: url.path) { try FileManager.default.removeItem(at: url) }
                if let cropped {
                    try cropped.write(to: url, options: .atomic)
                } else {
                    try FileManager.default.copyItem(at: source, to: url)
                }
            } catch {
                NSAlert(error: error).beginSheetModal(for: window)
            }
        }
    }
}
