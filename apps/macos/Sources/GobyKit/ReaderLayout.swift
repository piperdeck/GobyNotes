import AppKit

/// Reader Layout (features/reader-layout.md): in a note wider than the line length, lines keep
/// to a column that long in the middle of the note. An image wider than the column gets a line
/// of its own width, centred in the note; tables are placed by `positionTables`.
final class ReaderTextContainer: NSTextContainer {
    /// The longest a line gets; nil: lines fill the note.
    var lineLength: CGFloat? {
        didSet { if lineLength != oldValue { layoutManager?.textContainerChangedGeometry(self) } }
    }

    /// The room either side of the column, inside the container.
    var columnInset: CGFloat {
        guard let lineLength else { return 0 }
        return max(0, ((size.width - 2 * lineFragmentPadding - lineLength) / 2).rounded(.down))
    }

    override var isSimpleRectangularTextContainer: Bool { lineLength == nil }

    override func lineFragmentRect(forProposedRect proposedRect: NSRect, at characterIndex: Int,
                                   writingDirection baseWritingDirection: NSWritingDirection,
                                   remaining remainingRect: UnsafeMutablePointer<NSRect>?) -> NSRect {
        let line = super.lineFragmentRect(forProposedRect: proposedRect, at: characterIndex,
                                          writingDirection: baseWritingDirection, remaining: remainingRect)
        let inset = columnInset
        guard inset > 0, !line.isEmpty else { return line }
        let column = line.insetBy(dx: inset, dy: 0)
        guard let storage = layoutManager?.textStorage, characterIndex < storage.length,
              let image = storage.attribute(.attachment, at: characterIndex, effectiveRange: nil) as? ImageAttachment
        else { return column }
        // The room the image's cell loses to its paragraph's indents (as `ImageCell` works it out).
        var head: CGFloat = 0, tail: CGFloat = 0
        if let paragraph = storage.attribute(.paragraphStyle, at: characterIndex, effectiveRange: nil) as? NSParagraphStyle {
            head = max(paragraph.headIndent, paragraph.firstLineHeadIndent)
            tail = max(0, -paragraph.tailIndent)
        }
        let block = image.block
        // Filling the width fills the column.
        guard let wanted = block.cropPreview.map(\.width) ?? block.maxWidth else { return column }
        let cell = min(wanted, ImageBlock.contentWidth(inCellWidth: line.width - head - tail)).rounded() + 2 * ImageBlock.padX
        guard cell > column.width - head - tail else { return column }
        // Wider than the column: centred in the note, whatever its alignment.
        let width = cell + head + tail
        let x = min(max(line.minX, (line.midX - cell / 2 - head).rounded()), line.maxX - width)
        return NSRect(x: x, y: line.minY, width: width, height: line.height)
    }
}

/// The note's headings in its left margin, once Reader Layout leaves room for them. It sits at
/// the top of the note, as tall as its headings, and scrolls when they don't all fit.
final class ReaderContentsView: NSScrollView {
    weak var textView: NoteTextView?
    private let list = ContentsList()
    private var shown: [NoteHeading] = []
    /// The row of the heading the middle of the note is under.
    private(set) var current: Int?
    /// Set from the note's ⋯ menu.
    var isHiddenByNote = false

    static let minWidth: CGFloat = 120
    static let maxWidth: CGFloat = 240
    /// Room between the list and the note's edge, and between it and the text.
    static let gap: CGFloat = 16
    static let rowHeight: CGFloat = 22
    static let levelIndent: CGFloat = 12

    init() {
        super.init(frame: .zero)
        drawsBackground = false
        borderType = .noBorder
        hasVerticalScroller = true
        autohidesScrollers = true
        scrollerStyle = .overlay
        automaticallyAdjustsContentInsets = false
        contentInsets = NSEdgeInsetsZero
        documentView = list
        isHidden = true
        setAccessibilityLabel("Contents")
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// Shows, hides, fills and places the list for the note as it is now.
    @objc func update() {
        guard let textView, textView.host == nil, let scroll = textView.enclosingScrollView,
              let container = textView.textContainer as? ReaderTextContainer else { isHidden = true; return }
        if superview !== scroll {
            scroll.addSubview(self)
            NotificationCenter.default.addObserver(self, selector: #selector(update), name: NSView.frameDidChangeNotification, object: scroll)
            scroll.contentView.postsBoundsChangedNotifications = true
            NotificationCenter.default.addObserver(self, selector: #selector(updateCurrent), name: NSView.boundsDidChangeNotification, object: scroll.contentView)
        }
        let margin = textView.textContainerInset.width + container.columnInset
        let width = min(Self.maxWidth, margin - 2 * Self.gap)
        let headings = width >= Self.minWidth && !isHiddenByNote ? textView.headings : []
        isHidden = headings.isEmpty
        guard !headings.isEmpty else { return }
        if headings != shown {
            shown = headings
            current = nil
            rebuild()
        }
        let top = textView.textContainerInset.height
        let height = max(0, min(CGFloat(shown.count) * Self.rowHeight, scroll.bounds.height - top - Self.gap))
        let y = scroll.isFlipped ? top : scroll.bounds.height - top - height
        // Rows start `textPad` before their text, so the current one's mark reaches past it.
        let frame = NSRect(x: Self.gap - ContentsRow.textPad, y: y, width: width + ContentsRow.textPad, height: height)
        if self.frame != frame { self.frame = frame }
        list.frame = NSRect(x: 0, y: 0, width: frame.width, height: CGFloat(shown.count) * Self.rowHeight)
        for (i, row) in list.subviews.enumerated() {
            let indent = min(CGFloat(shown[i].level - 1) * Self.levelIndent, width / 3)
            row.frame = NSRect(x: indent, y: CGFloat(i) * Self.rowHeight, width: frame.width - indent, height: Self.rowHeight)
        }
        updateCurrent()
    }

    /// Marks the heading the middle of the note is under: the last one whose line starts above it.
    @objc func updateCurrent() {
        guard !isHidden, let textView else { return }
        let middle = textView.visibleRect.midY
        var found: Int?
        for (i, heading) in shown.enumerated() where !textView.noteLayoutManager.isFolded(heading.location) {
            guard heading.location < textView.ns.length, textView.rect(forCharacterAt: heading.location).minY <= middle else { break }
            found = i
        }
        guard found != current else { return }
        current = found
        for case let row as ContentsRow in list.subviews { row.isCurrent = row.tag == found }
        if let found, list.subviews.indices.contains(found) { list.subviews[found].scrollToVisible(list.subviews[found].bounds) }
    }

    /// Whether `point`, in the text view's coordinates, is over one of the headings.
    func isOverRow(_ point: NSPoint) -> Bool {
        guard !isHidden, let textView, superview != nil else { return false }
        let here = convert(point, from: textView)
        guard bounds.contains(here) else { return false }
        let inList = list.convert(point, from: textView)
        return list.subviews.contains { $0.frame.contains(inList) }
    }

    private func rebuild() {
        list.subviews.forEach { $0.removeFromSuperview() }
        for (i, heading) in shown.enumerated() {
            let font = NSFont.systemFont(ofSize: 12, weight: heading.level == 1 ? .semibold : .regular)
            let title = heading.text.isEmpty ? " " : heading.text
            let row = ContentsRow(title: title, target: self, action: #selector(choose(_:)))
            row.isBordered = false
            row.alignment = .left
            row.lineBreakMode = .byTruncatingTail
            row.attributedTitle = NSAttributedString(string: title, attributes: [.font: font, .foregroundColor: NSColor.secondaryLabelColor])
            row.toolTip = heading.text
            row.tag = i
            list.addSubview(row)
        }
    }

    @objc private func choose(_ sender: NSButton) {
        guard let textView, shown.indices.contains(sender.tag) else { return }
        textView.window?.makeFirstResponder(textView)
        textView.revealHeading(at: shown[sender.tag].location)
    }

    override func scrollWheel(with event: NSEvent) {
        // While the list fits, scrolling over it scrolls the note.
        if list.frame.height <= bounds.height { superview?.scrollWheel(with: event) } else { super.scrollWheel(with: event) }
    }

    private final class ContentsList: NSView {
        override var isFlipped: Bool { true }
    }

    /// A heading in the list: a hand pointer over it, and faintly marked when it's current.
    private final class ContentsRow: NSButton {
        /// Room before the title, inside the row.
        static let textPad: CGFloat = 8

        override class var cellClass: AnyClass? { get { ContentsCell.self } set {} }

        final class ContentsCell: NSButtonCell {
            override func titleRect(forBounds rect: NSRect) -> NSRect {
                var r = super.titleRect(forBounds: rect)
                r.origin.x = rect.minX + ContentsRow.textPad
                r.size.width = max(0, rect.width - ContentsRow.textPad - 4)
                return r
            }
            override func drawTitle(_ title: NSAttributedString, withFrame frame: NSRect, in controlView: NSView) -> NSRect {
                super.drawTitle(title, withFrame: titleRect(forBounds: controlView.bounds), in: controlView)
            }
        }

        var isCurrent = false {
            didSet { if isCurrent != oldValue { needsDisplay = true } }
        }

        override func resetCursorRects() { addCursorRect(bounds, cursor: .pointingHand) }

        override func draw(_ dirtyRect: NSRect) {
            if isCurrent {
                // As the `:toc` chip marks its current heading.
                NSColor.labelColor.withAlphaComponent(0.08).setFill()
                NSBezierPath(roundedRect: bounds.insetBy(dx: 0, dy: 1.5), xRadius: 5, yRadius: 5).fill()
            }
            super.draw(dirtyRect)
        }
    }
}

extension NoteTextView {
    /// Whether this note hides its headings in the margin (its ⋯ menu).
    var readerContentsHidden: Bool {
        get { readerContents.isHiddenByNote }
        set {
            guard newValue != readerContents.isHiddenByNote else { return }
            readerContents.isHiddenByNote = newValue
            readerContents.update()
        }
    }

    /// The line length lines keep to (Settings ▸ Appearance ▸ Reader Layout); nil: they fill the note.
    var readerLineLength: CGFloat? {
        get { (textContainer as? ReaderTextContainer)?.lineLength }
        set {
            guard let container = textContainer as? ReaderTextContainer, container.lineLength != newValue else { return }
            container.lineLength = newValue
            setNeedsTablePositioning()
            stickyHeadingView.refreshSoon()
            readerContents.update()
        }
    }

    /// The room either side of the column of text, inside the text container.
    var readerColumnInset: CGFloat { (textContainer as? ReaderTextContainer)?.columnInset ?? 0 }
}
