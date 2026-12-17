import AppKit
import SticklerCore
import SticklerRust

/// A table in a note, laid over the attachment character that holds its place in the text.
/// It spans the note's full width, so a table wider than the note runs on under the note's
/// edge and scrolls sideways. A slim row of grab handles above the columns and a column of
/// them beside the rows are always in view, as are any frozen rows and columns.
final class TableView: NSView {
    struct Cell: Equatable {
        var row: Int
        var column: Int
    }

    enum Direction { case up, down, left, right }

    /// A rectangle of cells, from the one it started at (the anchor) to the one it reaches (the head).
    struct CellRange: Equatable {
        var anchor: Cell
        var head: Cell
        var rows: ClosedRange<Int> { min(anchor.row, head.row)...max(anchor.row, head.row) }
        var columns: ClosedRange<Int> { min(anchor.column, head.column)...max(anchor.column, head.column) }
        var topLeft: Cell { Cell(row: rows.lowerBound, column: columns.lowerBound) }
        func contains(_ cell: Cell) -> Bool { rows.contains(cell.row) && columns.contains(cell.column) }
    }

    /// How a move between cells was asked for, which decides what happens at the table's edge.
    enum Via { case tab, returnKey, arrow }

    weak var textView: NoteTextView?
    let block: TableBlock
    /// The cell being edited.
    private(set) var active: Cell?
    /// The cell whose image is being cropped, which the crop overlay draws in its place.
    var croppingCell: Cell? {
        didSet { if croppingCell != oldValue { needsDisplay = true } }
    }
    /// Where a run of Tab and Return began: the cell entered any other way. Return goes down
    /// to the next row in its column, as in a spreadsheet, and it's faintly marked meanwhile.
    private(set) var startCell: Cell?
    /// Several cells selected at once, highlighted. No cell is edited meanwhile, and the table
    /// itself takes the keys.
    private(set) var cellSelection: CellRange?
    let editor = TableCellEditor()
    let editorClip = TableClipView()

    /// The cursors added with ⌘-click besides the editor's own selection, which is the
    /// primary cursor. See TableView+MultiCursor.
    var extraCellCursors: [CellCursor] = []
    /// Where the primary cursor's selection started, once there are several cursors.
    var primaryCellAnchor: Int?
    /// The core's editor for the cells with cursors in them, kept while they're the same ones and nothing else changes
    /// the table.
    var cellsEditor: (cells: [Cell], editor: CellCursorsEditor)?
    /// Set while what's done in the cells changes the table.
    var isEditingCells = false
    /// The extra cursors' carets, over the cells and the editor.
    let extraCaretsView = ExtraCaretsView()
    var hasEditorHighlights = false
    var extraHighlightsEmphasized = false

    /// Where the table starts across the view, before scrolling sideways: the start of its line.
    var contentX: CGFloat = 0 {
        didSet {
            guard contentX != oldValue else { return }
            setScrollX(scrollX)
            needsDisplay = true
            layoutEditor()
        }
    }

    /// How far the table has been scrolled sideways.
    private(set) var scrollX: CGFloat = 0

    var fonts = CellFonts(.systemFont(ofSize: NSFont.systemFontSize)) {
        didSet {
            guard fonts != oldValue else { return }
            editor.fonts = fonts
            contentDidChange()
        }
    }

    var font: NSFont { fonts.regular }

    /// Whether the table is the note's whole selection, selected as one thing.
    var isSelectedAsObject = false {
        didSet { if isSelectedAsObject != oldValue { needsDisplay = true } }
    }

    /// Whether the cell being edited has changed since it was entered: undo takes back the cell's edit as a whole.
    var sessionRegistered = false

    private var hovered: TableHit?
    /// The chip (or date stamp) the pointer is over, in a cell that isn't being edited.
    private var hoveredChip: (cell: Cell, index: Int)?
    /// Where the stamp whose menu is open was drawn, for the date picker it can open.
    var lastStampMenuRect = NSRect.zero
    /// The guide shown while a column or row's maximum size is dragged: where it would be.
    private var resizeGuide: (column: Int?, row: Int?, size: CGFloat)?
    /// Where a dragged row or column would go: before the column or row at this index.
    private var dropIndicator: (isColumn: Bool, index: Int)?

    init(block: TableBlock, textView: NoteTextView) {
        self.block = block
        self.textView = textView
        super.init(frame: .zero)
        autoresizingMask = [.width]
        editor.table = self
        editorClip.isHidden = true
        editorClip.addSubview(editor)
        addSubview(editorClip)
        extraCaretsView.host = self
        extraCaretsView.autoresizingMask = [.width, .height]
        addSubview(extraCaretsView)
        // A table pasted from Markdown has chips whose pages haven't been looked up.
        if block.needsLookUp {
            block.needsLookUp = false
            lookUpMissing(in: content.allLinks)
        }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override var isFlipped: Bool { true }

    var content: TableContent { block.content }
    var layout: TableLayout { block.layout(fonts: fonts) }

    // MARK: Geometry

    /// The left edge of the first column, before scrolling.
    var gridLeft: CGFloat { contentX + layout.gridOrigin.x }
    var gridTop: CGFloat { layout.gridOrigin.y }

    /// The right edge the table scrolls in to: the note's text margin.
    private var viewRight: CGFloat { bounds.maxX - (textView?.textContainerInset.width ?? 14) }

    var maxScrollX: CGFloat { max(0, gridLeft + layout.gridSize.width + 1 - viewRight) }

    func setScrollX(_ x: CGFloat) {
        let clamped = min(max(0, x), maxScrollX).rounded()
        guard clamped != scrollX else { return }
        scrollX = clamped
        needsDisplay = true
        layoutEditor()
    }

    /// How far the frozen rows and the column handles have moved down to stay at the top of
    /// the note while the rest of the table scrolls under them.
    var stickyOffset: CGFloat {
        let l = layout
        guard let top = visibleTop else { return 0 }
        let limit = l.gridSize.height - l.rowY[content.frozenRows]
        return min(max(0, top - l.metrics.topPad), max(0, limit)).rounded()
    }

    /// The top of the part of the table that can be seen: the top of the note's visible text,
    /// below a title bar that never hides and below any headings stuck to the top. (A bar
    /// showing for a moment covers what's stuck instead of moving it.) Nil when none of the table shows.
    private var visibleTop: CGFloat? {
        let visible = visibleRect
        guard !visible.isEmpty else { return nil }
        guard let textView else { return visible.minY }
        var top = textView.visibleRect.minY + textView.stickyInset
        let headings = textView.stickyHeadingView.area
        if !headings.isNull { top = max(top, headings.maxY) }
        return max(visible.minY, convert(NSPoint(x: 0, y: top), from: textView).y)
    }

    /// Where the cells that scroll can first be seen: below the visible top, and below the
    /// frozen rows and the handles stuck there.
    private func scrollingTop(sticky: CGFloat) -> CGFloat? {
        visibleTop.map { max($0, frozenBottom(sticky)) }
    }

    /// How far down a cell's contents, `height` tall, move within it so they stay in sight while
    /// the top of a taller row scrolls out of view: as far as the room their neighbors make
    /// for them in the row allows.
    /// Text keeps the cell's padding above and below it; an image fills its cell, below the
    /// grid line along its top.
    func contentShift(_ element: Element, height: CGFloat, isImage: Bool = false, sticky: CGFloat? = nil) -> CGFloat {
        guard element.row >= 0, element.column >= 0, !isRowFrozen(element.row) else { return 0 }
        let padY = layout.metrics.padY
        let room = element.rect.height - (isImage ? TableLayout.border : 2 * padY) - height
        guard room > 0, let top = scrollingTop(sticky: sticky ?? stickyOffset) else { return 0 }
        // They keep their space above them, from wherever the cell's top would be.
        return min(max(0, top - element.rect.minY), room).rounded()
    }

    /// How tall a cell's contents are: its image, or its text.
    func contentHeight(row: Int, column: Int) -> CGFloat {
        let l = layout
        if let image = content.image(row: row, column: column) {
            return TableLayout.imageSize(image, columnWidth: l.columnWidths[column], metrics: l.metrics).height
        }
        return l.contentHeight(l.styledCells[row][column], column: column, style: content.styles[row][column])
    }

    /// How far down a cell's contents are moved to stay in sight (see `contentShift`).
    func contentShift(of cell: Cell) -> CGFloat {
        guard cell.row < content.rowCount, cell.column < content.columnCount else { return 0 }
        let element = element(row: cell.row, column: cell.column)
        // Only a cell whose top has scrolled out of sight can move.
        guard let top = scrollingTop(sticky: stickyOffset), element.rect.minY < top else { return 0 }
        return contentShift(element, height: contentHeight(row: cell.row, column: cell.column),
                            isImage: content.image(row: cell.row, column: cell.column) != nil)
    }

    /// Where the frozen columns (and the row handles) end: anything scrolled sideways goes under them.
    private var frozenRight: CGFloat { gridLeft + layout.columnX[content.frozenColumns] }

    /// Where the frozen rows (and the column handles) end, as drawn.
    private func frozenBottom(_ sticky: CGFloat) -> CGFloat { gridTop + layout.rowY[content.frozenRows] + sticky }

    /// One drawn piece of the table: a cell, or a grab handle (row -1 is the row of column
    /// handles, column -1 the column of row handles), and the region it can show in.
    struct Element {
        var row: Int
        var column: Int
        var rect: NSRect
        var clip: NSRect
    }

    private func isRowFrozen(_ row: Int) -> Bool { row < content.frozenRows }
    private func isColumnFrozen(_ column: Int) -> Bool { column < content.frozenColumns }

    func element(row: Int, column: Int, sticky: CGFloat? = nil) -> Element {
        let l = layout
        let sticky = sticky ?? stickyOffset
        let rowFrozen = isRowFrozen(row), columnFrozen = isColumnFrozen(column)
        let x = column < 0 ? contentX : gridLeft + l.columnX[column] - (columnFrozen ? 0 : scrollX)
        let width = column < 0 ? l.metrics.handle : l.columnWidths[column]
        let y = row < 0 ? l.metrics.topPad + sticky : gridTop + l.rowY[row] + (rowFrozen ? sticky : 0)
        let height = row < 0 ? l.metrics.handle : l.rowHeights[row]
        let minX = columnFrozen ? bounds.minX : max(bounds.minX, frozenRight)
        let minY = rowFrozen ? bounds.minY : max(bounds.minY, frozenBottom(sticky))
        let clip = NSRect(x: minX, y: minY, width: max(0, bounds.maxX - minX), height: max(0, bounds.maxY - minY))
        return Element(row: row, column: column, rect: NSRect(x: x, y: y, width: width, height: height), clip: clip)
    }

    /// Every piece, in drawing order: what scrolls first, then what stays put on top of it.
    func elements() -> [Element] {
        let sticky = stickyOffset
        var out: [Element] = []
        for (rowFrozen, columnFrozen) in [(false, false), (false, true), (true, false), (true, true)] {
            for row in -1..<content.rowCount where isRowFrozen(row) == rowFrozen {
                for column in -1..<content.columnCount where isColumnFrozen(column) == columnFrozen && (row >= 0 || column >= 0) {
                    out.append(element(row: row, column: column, sticky: sticky))
                }
            }
        }
        return out
    }

    /// Where the cell is drawn, in this view.
    func rect(of cell: Cell) -> NSRect { element(row: cell.row, column: cell.column).rect }

    /// The part of the view the table covers; clicks elsewhere go to the text.
    var tableArea: NSRect {
        let l = layout
        let right = content.frozenColumns < content.columnCount ? gridLeft + l.gridSize.width + 1 - scrollX : gridLeft + l.gridSize.width + 1
        return NSRect(x: contentX, y: 0, width: max(0, min(bounds.maxX, right + 2) - contentX), height: bounds.height)
    }

    // MARK: Drawing

    override func draw(_ dirtyRect: NSRect) {
        let l = layout
        let all = elements()
        let tableActive = active != nil || cellSelection != nil
        let lineColor = NSColor.textColor
        let context = NSGraphicsContext.current?.cgContext

        for element in all where element.rect.intersects(dirtyRect) {
            let visible = element.rect.intersection(element.clip)
            guard !visible.isEmpty else { continue }
            NSGraphicsContext.saveGraphicsState()
            element.clip.clip()
            if element.row < 0 || element.column < 0 {
                drawHandle(element, tableActive: tableActive)
            } else {
                drawCell(element, metrics: l.metrics)
            }
            NSGraphicsContext.restoreGraphicsState()
        }

        // The grid lines go on as one faint layer, so where they cross isn't darker.
        context?.saveGState()
        context?.setAlpha(0.16)
        context?.beginTransparencyLayer(auxiliaryInfo: nil)
        lineColor.setFill()
        for element in all where element.row >= 0 && element.column >= 0 {
            NSGraphicsContext.saveGraphicsState()
            element.clip.clip()
            let r = element.rect
            NSRect(x: r.minX, y: r.minY, width: r.width + 1, height: 1).fill()
            NSRect(x: r.minX, y: r.minY, width: 1, height: r.height + 1).fill()
            if element.column == content.columnCount - 1 { NSRect(x: r.maxX, y: r.minY, width: 1, height: r.height + 1).fill() }
            if element.row == content.rowCount - 1 { NSRect(x: r.minX, y: r.maxY, width: r.width + 1, height: 1).fill() }
            NSGraphicsContext.restoreGraphicsState()
        }
        context?.endTransparencyLayer()
        context?.restoreGState()

        // Frozen rows and columns end in a firmer line.
        let sticky = stickyOffset
        NSColor.textColor.withAlphaComponent(0.32).setFill()
        let gridBottom = gridTop + l.gridSize.height + 1
        let drawnRight = min(bounds.maxX, tableArea.maxX - 2)
        if content.frozenColumns > 0 {
            NSRect(x: frozenRight - 0.5, y: gridTop + sticky, width: 2, height: max(0, gridBottom - gridTop - sticky)).fill()
        }
        if content.frozenRows > 0 {
            NSRect(x: gridLeft, y: frozenBottom(sticky) - 0.5, width: max(0, drawnRight - gridLeft), height: 2).fill()
        }

        if let start = startCell, start != active, start.row < content.rowCount, start.column < content.columnCount {
            let element = element(row: start.row, column: start.column, sticky: sticky)
            NSGraphicsContext.saveGraphicsState()
            element.clip.clip()
            let r = element.rect
            NSColor.controlAccentColor.withAlphaComponent(0.08).setFill()
            NSRect(x: r.minX + 1, y: r.minY + 1, width: r.width - 1, height: r.height - 1).fill(using: .sourceOver)
            NSGraphicsContext.restoreGraphicsState()
        }

        // Cells with extra cursors in them are outlined like the one being edited, in the
        // extra carets' color.
        var outlined: [Cell] = []
        for c in extraCellCursors where c.cell != active && !outlined.contains(c.cell)
            && c.cell.row < content.rowCount && c.cell.column < content.columnCount {
            outlined.append(c.cell)
            let element = element(row: c.cell.row, column: c.cell.column, sticky: sticky)
            NSGraphicsContext.saveGraphicsState()
            element.clip.clip()
            let outline = NSBezierPath(rect: element.rect.insetBy(dx: 1, dy: 1))
            outline.lineWidth = 2
            extraCaretsView.color.setStroke()
            outline.stroke()
            NSGraphicsContext.restoreGraphicsState()
        }

        if let cell = active, cell.row < content.rowCount, cell.column < content.columnCount {
            let element = element(row: cell.row, column: cell.column, sticky: sticky)
            NSGraphicsContext.saveGraphicsState()
            element.clip.clip()
            let outline = NSBezierPath(rect: editorFrame(for: element).insetBy(dx: 1, dy: 1))
            outline.lineWidth = 2
            NSColor.controlAccentColor.setStroke()
            outline.stroke()
            NSGraphicsContext.restoreGraphicsState()
        }

        if let selection = cellSelection { drawCellSelection(selection, sticky: sticky) }

        if isSelectedAsObject, textView?.window?.firstResponder === textView {
            let box = NSRect(x: gridLeft - 1, y: gridTop - 1, width: max(0, drawnRight - gridLeft + 1), height: gridBottom - gridTop + 1)
            let outline = NSBezierPath(rect: box.insetBy(dx: -1, dy: -1))
            outline.lineWidth = 2
            NSColor.controlAccentColor.setStroke()
            outline.stroke()
        }

        drawGuides(sticky: sticky, gridBottom: gridBottom, drawnRight: drawnRight)
    }

    /// Selected cells are tinted, and the selection is outlined.
    private func drawCellSelection(_ selection: CellRange, sticky: CGFloat) {
        for row in selection.rows where row < content.rowCount {
            for column in selection.columns where column < content.columnCount {
                let element = element(row: row, column: column, sticky: sticky)
                NSGraphicsContext.saveGraphicsState()
                element.clip.clip()
                let r = element.rect
                NSColor.controlAccentColor.withAlphaComponent(0.16).setFill()
                NSRect(x: r.minX + 1, y: r.minY + 1, width: r.width - 1, height: r.height - 1).fill(using: .sourceOver)
                NSColor.controlAccentColor.setFill()
                if row == selection.rows.lowerBound { NSRect(x: r.minX, y: r.minY, width: r.width + 1, height: 2).fill() }
                if row == selection.rows.upperBound { NSRect(x: r.minX, y: r.maxY - 1, width: r.width + 1, height: 2).fill() }
                if column == selection.columns.lowerBound { NSRect(x: r.minX, y: r.minY, width: 2, height: r.height + 1).fill() }
                if column == selection.columns.upperBound { NSRect(x: r.maxX - 1, y: r.minY, width: 2, height: r.height + 1).fill() }
                NSGraphicsContext.restoreGraphicsState()
            }
        }
    }

    private func drawCell(_ element: Element, metrics m: TableMetrics) {
        if let image = content.image(row: element.row, column: element.column) {
            // An image being cropped is drawn by the crop overlay instead.
            if croppingCell == Cell(row: element.row, column: element.column) { return }
            return drawImage(image, in: element)
        }
        // The cell being edited shows its editor instead.
        if let cell = active, cell.row == element.row, cell.column == element.column { return }
        let text = layout.styledCells[element.row][element.column]
        element.rect.clip()
        let shift = contentShift(of: Cell(row: element.row, column: element.column))
        let origin = NSPoint(x: element.rect.minX + m.padX, y: element.rect.minY + m.padY + shift)
        drawMarker(of: Cell(row: element.row, column: element.column), at: origin, height: contentHeight(row: element.row, column: element.column))
        guard text.length > 0 else { return }
        var styled = text
        // A cell with chips is set afresh, so a hovered chip (or stamp) shows as hovered just this once.
        if let hovered = hoveredChip, hovered.cell == Cell(row: element.row, column: element.column),
           content.hasLinks(row: element.row, column: element.column) || content.hasStamps(row: element.row, column: element.column) {
            styled = content.displayText(row: element.row, column: element.column, fonts: m.fonts)
            if hovered.index < styled.length {
                switch styled.attribute(.attachment, at: hovered.index, effectiveRange: nil) {
                case let chip as LinkChipAttachment: (chip.attachmentCell as? LinkChipCell)?.isHovered = true
                case let stamp as StampAttachment: (stamp.attachmentCell as? StampCell)?.isHovered = true
                default: break
                }
            }
        }
        drawSumHighlights(in: Cell(row: element.row, column: element.column), text: styled,
                          width: element.rect.width - 2 * m.padX, origin: origin)
        drawExtraSelections(in: Cell(row: element.row, column: element.column), text: styled,
                            width: element.rect.width - 2 * m.padX, origin: origin)
        CellText.draw(styled, width: element.rect.width - 2 * m.padX, at: origin, codeBackground: textView?.palette.codeBackground)
    }

    /// The numbers in a cell that the sum under the pointer adds up, highlighted as they are
    /// in the note's text.
    private func drawSumHighlights(in cell: Cell, text: NSAttributedString, width: CGFloat, origin: NSPoint) {
        guard let textView, let sum = textView.noteLayoutManager.hoveredSum, let location = textView.location(of: block) else { return }
        let font = text.length > 0 ? text.attribute(.font, at: 0, effectiveRange: nil) as? NSFont : nil
        WidgetColors.sumHighlight.setFill()
        for (spot, sums) in textView.widgetResults.tableHighlights
        where spot.table == location && spot.row == cell.row && spot.column == cell.column && sums.contains(sum) {
            for rect in CellText.selectionRects(in: text, width: width, range: spot.range) {
                var box = rect.offsetBy(dx: origin.x, dy: origin.y).insetBy(dx: -2, dy: 0)
                if let font, box.height > font.ascender - font.descender + 2 {
                    box.size.height = (font.ascender - font.descender + 2).rounded()
                }
                NSBezierPath(roundedRect: box, xRadius: 3.5, yRadius: 3.5).fill()
            }
        }
    }

    /// A cell's image, across the cell's width, cut off where the row is set shorter than it.
    private func drawImage(_ image: TableImage, in element: Element) {
        let rect = layout.imageRect(image, inCell: element.rect)
            .offsetBy(dx: 0, dy: contentShift(of: Cell(row: element.row, column: element.column)))
        let block = imageBlock(for: image)
        NSRect(x: element.rect.minX + 1, y: element.rect.minY + 1, width: element.rect.width - 1, height: element.rect.height - 1).clip()
        if let background = image.background {
            background.color.setFill()
            rect.fill()
        }
        if let picture = block.drawable(in: rect, view: self) {
            picture.draw(in: rect, from: block.sourceRect, operation: .sourceOver, fraction: 1, respectFlipped: true,
                         hints: [.interpolation: NSImageInterpolation.high.rawValue])
        } else {
            NSColor.labelColor.withAlphaComponent(0.06).setFill()
            rect.fill()
        }
        if block.image == nil {
            let text = "Image not found" as NSString
            let attrs: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: NSColor.secondaryLabelColor]
            let size = text.size(withAttributes: attrs)
            text.draw(at: NSPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2), withAttributes: attrs)
        }
    }

    private var imageBlocks: [TableImage: ImageBlock] = [:]

    /// The cells holding animated images (GIFs, say), with the images.
    var animatedImages: [(Cell, ImageBlock)] {
        var found: [(Cell, ImageBlock)] = []
        for (r, row) in content.images.enumerated() {
            for (c, image) in row.enumerated() {
                guard let image else { continue }
                let block = imageBlock(for: image)
                if block.animation != nil { found.append((Cell(row: r, column: c), block)) }
            }
        }
        return found
    }

    /// Redraws each animated image in the table that's due a new frame.
    func advanceImageAnimation(at now: CFTimeInterval) {
        for (cell, block) in animatedImages where !block.isBeingCropped {
            guard let animation = block.animation, animation.frameIndex(at: now) != block.frameShown,
                  let rect = imageRect(of: cell) else { continue }
            setNeedsDisplay(rect)
        }
    }

    /// The image as one in the note's text, kept for drawing (which caches the cropped image).
    func imageBlock(for image: TableImage) -> ImageBlock {
        if let block = imageBlocks[image] { return block }
        if imageBlocks.count > 64 { imageBlocks.removeAll() }
        let block = image.block
        imageBlocks[image] = block
        return block
    }

    private func drawHandle(_ element: Element, tableActive: Bool) {
        let isColumn = element.row < 0
        let index = isColumn ? element.column : element.row
        var box = element.rect
        if isColumn { box = box.insetBy(dx: 1.5, dy: 0) } else { box = box.insetBy(dx: 0, dy: 1.5) }
        let isCurrent: Bool
        if let selection = cellSelection {
            // A handle lights up when its whole row or column is selected.
            isCurrent = isColumn
                ? selection.columns.contains(index) && selection.rows == 0...(content.rowCount - 1)
                : selection.rows.contains(index) && selection.columns == 0...(content.columnCount - 1)
        } else {
            isCurrent = active.map { isColumn ? $0.column == index : $0.row == index } ?? false
        }
        let isHovered: Bool = {
            switch hovered {
            case .columnHandle(let c), .columnEdge(let c): return isColumn && c == index
            case .rowHandle(let r), .rowEdge(let r): return !isColumn && r == index
            default: return false
            }
        }()
        let color: NSColor
        if isCurrent && tableActive {
            color = NSColor.controlAccentColor.withAlphaComponent(0.55)
        } else if isHovered {
            color = NSColor.textColor.withAlphaComponent(0.2)
        } else {
            color = NSColor.textColor.withAlphaComponent(0.08)
        }
        color.setFill()
        NSBezierPath(roundedRect: box, xRadius: 2.5, yRadius: 2.5).fill()
    }

    private func drawGuides(sticky: CGFloat, gridBottom: CGFloat, drawnRight: CGFloat) {
        NSColor.controlAccentColor.set()
        if let guide = resizeGuide {
            let path = NSBezierPath()
            if let column = guide.column {
                let x = element(row: 0, column: column, sticky: sticky).rect.minX + guide.size + 0.5
                path.move(to: NSPoint(x: x, y: layout.metrics.topPad + sticky))
                path.line(to: NSPoint(x: x, y: gridBottom))
            } else if let row = guide.row {
                let y = element(row: row, column: 0, sticky: sticky).rect.minY + guide.size + 0.5
                path.move(to: NSPoint(x: contentX, y: y))
                path.line(to: NSPoint(x: drawnRight, y: y))
            }
            path.lineWidth = 1
            path.setLineDash([3, 3], count: 2, phase: 0)
            path.stroke()
        }
        if let drop = dropIndicator {
            if drop.isColumn {
                let x = drop.index < content.columnCount
                    ? element(row: 0, column: drop.index, sticky: sticky).rect.minX
                    : element(row: 0, column: content.columnCount - 1, sticky: sticky).rect.maxX
                NSRect(x: x - 1, y: layout.metrics.topPad + sticky, width: 2, height: gridBottom - layout.metrics.topPad - sticky).fill()
            } else {
                let y = drop.index < content.rowCount
                    ? element(row: drop.index, column: 0, sticky: sticky).rect.minY
                    : element(row: content.rowCount - 1, column: 0, sticky: sticky).rect.maxY
                NSRect(x: contentX, y: y - 1, width: max(0, drawnRight - contentX), height: 2).fill()
            }
        }
    }

    // MARK: Editing a cell

    /// Where the editor goes for a cell: the cell, made taller if its text doesn't fit (a row
    /// can be set shorter than its text).
    private func editorFrame(for element: Element) -> NSRect {
        var rect = element.rect
        guard element.column >= 0, element.column < layout.columnWidths.count else { return rect }
        let needed = layout.contentHeight(editor.textStorage ?? NSAttributedString(), column: element.column, style: editor.cellStyle) + 2 * layout.metrics.padY
        if needed > rect.height { rect.size.height = needed }
        return rect
    }

    func layoutEditor() {
        defer { refreshCellCursorDisplay() }
        guard let cell = active, cell.row < content.rowCount, cell.column < content.columnCount else {
            editorClip.isHidden = true
            return
        }
        let element = element(row: cell.row, column: cell.column)
        editorClip.frame = element.clip
        var frame = editorFrame(for: element)
        // Short text in a tall row stays in sight, as it does in the cells around it.
        if frame.height <= element.rect.height, activeImage == nil {
            let shift = contentShift(element, height: layout.contentHeight(editor.textStorage ?? NSAttributedString(), column: cell.column, style: editor.cellStyle))
            frame.origin.y += shift
            frame.size.height -= shift
        }
        editor.drawsBackground = frame.height > element.rect.height
        editor.backgroundColor = textView?.palette.paper ?? Theme.paper
        editor.codeBackground = textView?.palette.codeBackground
        let m = layout.metrics
        editor.textContainerInset = NSSize(width: m.padX, height: m.padY)
        editor.frame = frame.offsetBy(dx: -element.clip.minX, dy: -element.clip.minY)
        editor.textContainer?.size = NSSize(width: max(1, frame.width - 2 * m.padX), height: .greatestFiniteMagnitude)
        editorClip.isHidden = false
    }

    /// Where the caret goes in a cell that's entered.
    enum Caret {
        /// All the text is selected, so typing replaces it.
        case selectAll
        case start, end
        /// Wherever it was (moving the cell being edited), or at the end.
        case keep
    }

    /// Starts editing `cell`, with all its text selected so typing replaces it (unless `caret` says otherwise).
    /// `keepingStart` is for moves by Tab and Return, which leave the starting cell where it was.
    func activate(_ cell: Cell, caret: Caret = .selectAll, keepingStart: Bool = false) {
        guard let textView, textView.isEditable else { return }
        let cell = Cell(row: min(max(0, cell.row), content.rowCount - 1), column: min(max(0, cell.column), content.columnCount - 1))
        if !keepingStart || startCell == nil { startCell = cell }
        let keptSelection = active != nil ? editor.selectedRange() : nil
        if active != cell { commitSession() }
        cellSelection = nil
        textView.tableWillActivate(self)
        active = cell
        textView.onPlaceChange?()
        pruneEmptyEdges()
        loadEditor()
        commitSession()
        reveal(cell)
        layoutEditor()
        if let window, window.firstResponder !== editor { window.makeFirstResponder(editor) }
        let length = (editor.string as NSString).length
        switch caret {
        case .selectAll:
            editor.setSelectedRange(NSRange(location: 0, length: length))
        case .start:
            editor.setSelectedRange(NSRange(location: 0, length: 0))
        case .keep where keptSelection.map { NSMaxRange($0) <= length } == true:
            editor.setSelectedRange(keptSelection!)
        case .end, .keep:
            editor.setSelectedRange(NSRange(location: length, length: 0))
        }
        needsDisplay = true
    }

    /// Keeps editing the same cell after rows or columns went in before it, now at `cell`.
    func follow(to cell: Cell) {
        guard active != nil, active != cell else { return }
        if let start = startCell {
            startCell = Cell(row: start.row + cell.row - active!.row, column: start.column + cell.column - active!.column)
        }
        active = cell
    }

    /// Stops editing, keeping what was typed.
    func deactivate() {
        guard active != nil else { return }
        clearExtraCellCursors()
        commitSession()
        active = nil
        startCell = nil
        textView?.onPlaceChange?()
        editorClip.isHidden = true
        needsDisplay = true
        pruneEmptyEdges()
    }

    /// Drops empty columns at the right and empty rows at the bottom, except those a cursor is in: this note's, or someone
    /// else's. Others' cursors only say which table they're in, so a table with one in it keeps all its edges.
    /// It isn't an undoable step of its own: undo goes back to the edit before.
    func pruneEmptyEdges() {
        guard !holdsPruning, !othersAreIn else { return }
        var pruned = content
        let keepRow = ([active?.row, cellSelection?.rows.upperBound].compactMap { $0 } + extraCellCursors.map(\.cell.row)).max()
        let keepColumn = ([active?.column, cellSelection?.columns.upperBound].compactMap { $0 }
                          + extraCellCursors.map(\.cell.column)).max()
        guard pruned.pruneEmptyEdges(keepingRow: keepRow, keepingColumn: keepColumn) else { return }
        block.content = pruned
        commitSession()
        textView?.tableDidChange(block)
    }

    private var othersAreIn: Bool {
        guard let textView, let index = textView.location(of: block) else { return false }
        return textView.remoteCursorsView.cursors.contains { $0.ranges.contains { NSLocationInRange(index, $0) } }
    }

    /// The image in the cell being edited, if it holds one.
    var activeImage: TableImage? { active.flatMap { content.image(row: $0.row, column: $0.column) } }

    private func loadEditor() {
        guard let cell = active else { return }
        // A cell with an image shows no caret: typing replaces the image, as it would selected text.
        editor.showsCaret = activeImage == nil
        guard !editorMatchesCell else { return }
        editor.load(content.attributedText(row: cell.row, column: cell.column), style: content.styles[cell.row][cell.column])
    }

    /// Whether the editor holds the active cell's text, formatting and chips.
    private var editorMatchesCell: Bool {
        guard let cell = active, cell.row < content.rowCount, cell.column < content.columnCount else { return true }
        guard editor.string == content.cells[cell.row][cell.column], editor.cellStyle == content.styles[cell.row][cell.column],
              editor.formatting == content.formatting[cell.row][cell.column] else { return false }
        return content.objectsMatch(editor.textStorage ?? NSAttributedString(), row: cell.row, column: cell.column)
    }

    /// A new cell starts a new undoable edit.
    func commitSession() {
        sessionRegistered = false
        cellsEditor = nil
        textView?.core.breakRun()
    }

    func editorTextDidChange() {
        cellsEditor = nil
        guard let cell = active, let textView, cell.row < content.rowCount, cell.column < content.columnCount else { return }
        if !sessionRegistered {
            textView.registerTableUndo(actionName: "Typing")
            sessionRegistered = true
        } else {
            textView.tableStep = (.joined, "")
        }
        let replacesImage = activeImage != nil
        block.content.setText(editor.textStorage ?? NSAttributedString(), row: cell.row, column: cell.column)
        if replacesImage { editor.showsCaret = true }
        textView.tableDidChange(block)
    }

    func editorDidResign() { deactivate() }

    /// After the table changed (an edit, undo, or a new font): keeps the editor in step.
    func contentDidChange() {
        if let cell = active {
            if cell.row >= content.rowCount || cell.column >= content.columnCount {
                active = Cell(row: min(cell.row, content.rowCount - 1), column: min(cell.column, content.columnCount - 1))
            }
            editor.showsCaret = activeImage == nil
            if active != nil, !editorMatchesCell {
                let selection = editor.selectedRange()
                loadEditor()
                let length = (editor.string as NSString).length
                editor.setSelectedRange(NSMaxRange(selection) <= length ? selection : NSRange(location: length, length: 0))
                if !isEditingCells { commitSession() }
            }
        }
        if !isEditingCells { cellsEditor = nil }
        if let selection = cellSelection {
            cellSelection = clamped(selection)
        }
        cellCursorsFollowContent()
        setScrollX(scrollX)
        layoutEditor()
        needsDisplay = true
    }

    /// Changes the table as one undoable step.
    func update(_ actionName: String, _ change: (inout TableContent) -> Void) {
        guard let textView else { return }
        commitSession()
        let old = content
        var new = old
        change(&new)
        new.normalize()
        guard new != old else { return }
        textView.registerTableUndo(actionName: actionName)
        block.content = new
        textView.tableDidChange(block)
        commitSession()
    }

    /// Scrolls sideways, and the note up or down, so the cell can be seen.
    func reveal(_ cell: Cell) {
        if !isColumnFrozen(cell.column) {
            let l = layout
            let left = gridLeft + l.columnX[cell.column], right = left + l.columnWidths[cell.column] + 1
            var x = scrollX
            if right - x > viewRight { x = right - viewRight }
            if left - x < frozenRight { x = left - frozenRight }
            setScrollX(x)
        }
        guard let textView else { return }
        let l = layout
        let rect = NSRect(x: frame.minX + contentX, y: frame.minY + gridTop + l.rowY[cell.row], width: 1, height: l.rowHeights[cell.row])
        textView.scrollToVisible(rect.insetBy(dx: 0, dy: -4))
    }

    // MARK: Moving between cells

    func navigate(_ direction: Direction, via: Via) {
        guard let cell = active, let textView else { return }
        let keep = via != .arrow
        switch direction {
        case .right:
            if cell.column + 1 < content.columnCount {
                activate(Cell(row: cell.row, column: cell.column + 1), keepingStart: keep)
            } else if via == .tab {
                update("Add Column") { $0.insertColumn(at: $0.columnCount) }
                activate(Cell(row: cell.row, column: cell.column + 1), keepingStart: keep)
            } else {
                NSSound.beep()
            }
        case .left:
            if cell.column > 0 { activate(Cell(row: cell.row, column: cell.column - 1), keepingStart: keep) } else { NSSound.beep() }
        case .down:
            // Return goes back to the starting cell's column, in the next row.
            let column = via == .returnKey ? startCell?.column ?? cell.column : cell.column
            if cell.row + 1 < content.rowCount {
                activate(Cell(row: cell.row + 1, column: column), keepingStart: keep)
            } else if via == .returnKey {
                update("Add Row") { $0.insertRow(at: $0.rowCount) }
                activate(Cell(row: cell.row + 1, column: column), keepingStart: keep)
            } else {
                textView.leaveTable(self, below: true, byArrow: via == .arrow)
            }
        case .up:
            if cell.row > 0 {
                activate(Cell(row: cell.row - 1, column: cell.column), keepingStart: keep)
            } else {
                textView.leaveTable(self, below: false, byArrow: via == .arrow)
            }
        }
    }

    /// Moves the current cell's row (up or down) or column (left or right) one place, taking
    /// the cell along.
    func moveActive(_ direction: Direction) {
        guard let cell = active else { return }
        switch direction {
        case .up, .down:
            let to = cell.row + (direction == .up ? -1 : 1)
            guard to >= 0, to < content.rowCount else { return NSSound.beep() }
            update("Move Row") { $0.moveRow(cell.row, to: to) }
            activate(Cell(row: to, column: cell.column), caret: .keep)
        case .left, .right:
            let to = cell.column + (direction == .left ? -1 : 1)
            guard to >= 0, to < content.columnCount else { return NSSound.beep() }
            update("Move Column") { $0.moveColumn(cell.column, to: to) }
            activate(Cell(row: cell.row, column: to), caret: .keep)
        }
    }

    static let resizeStep: CGFloat = 10

    /// Makes the current cell's column narrower or wider (left, right), or its row shorter or
    /// taller (up, down), by setting its maximum size from the size it's drawn at.
    func resizeActive(_ direction: Direction) {
        guard let cell = active else { return }
        let l = layout, m = l.metrics
        switch direction {
        case .left, .right:
            let width = l.columnWidths[cell.column] + (direction == .left ? -Self.resizeStep : Self.resizeStep)
            let clamped = min(max(width, m.minColumnWidth), TableMetrics.maxColumnWidth)
            update("Column Width") { $0.columnWidths[cell.column] = Double(clamped) }
        case .up, .down:
            let height = l.rowHeights[cell.row] + (direction == .up ? -Self.resizeStep : Self.resizeStep)
            let clamped = min(max(height, m.minRowHeight), TableMetrics.maxRowHeight)
            update("Row Height") { $0.rowHeights[cell.row] = Double(clamped) }
        }
        activate(cell, caret: .keep)
        // The new maximum shows briefly, since a column or row that fits its text doesn't change size.
        switch direction {
        case .left, .right: flashGuide(column: cell.column, row: nil)
        case .up, .down: flashGuide(column: nil, row: cell.row)
        }
    }

    private var guideGeneration = 0
    /// Set while a row or column is inserted, until the cursor is in it.
    private var holdsPruning = false

    private func flashGuide(column: Int?, row: Int?) {
        if let column, let width = content.columnWidths[column] {
            resizeGuide = (column, nil, CGFloat(width))
        } else if let row, let height = content.rowHeights[row] {
            resizeGuide = (nil, row, CGFloat(height))
        } else {
            return
        }
        needsDisplay = true
        guideGeneration += 1
        let generation = guideGeneration
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) { [weak self] in
            guard let self, self.guideGeneration == generation else { return }
            self.resizeGuide = nil
            self.needsDisplay = true
        }
    }

    /// A plain arrow at the edge of a cell's text carries on into the next cell: left from the
    /// start (or up from its first line) lands at the end of the cell before; right from the end (or down from its last
    /// line) at the start of the next. Left and right wrap between rows, in reading order. Out of the top
    /// row, the bottom row, or the first or last cell, the arrow leaves the table. Returns false where the arrow just moves within the text.
    func arrowOutOfText(_ direction: Direction) -> Bool {
        guard let cell = active, let textView else { return false }
        let sel = editor.selectedRange()
        let length = (editor.string as NSString).length
        guard sel.length == 0 else { return false }
        switch direction {
        case .left:
            guard sel.location == 0 else { return false }
            if cell.column > 0 {
                activate(Cell(row: cell.row, column: cell.column - 1), caret: .end)
            } else if cell.row > 0 {
                activate(Cell(row: cell.row - 1, column: content.columnCount - 1), caret: .end)
            } else {
                textView.leaveTable(self, below: false, byArrow: true)
            }
        case .right:
            guard sel.location == length else { return false }
            if cell.column + 1 < content.columnCount {
                activate(Cell(row: cell.row, column: cell.column + 1), caret: .start)
            } else if cell.row + 1 < content.rowCount {
                activate(Cell(row: cell.row + 1, column: 0), caret: .start)
            } else {
                textView.leaveTable(self, below: true, byArrow: true)
            }
        case .up:
            guard editor.isOnSameLine(sel.location, 0) else { return false }
            if cell.row > 0 {
                activate(Cell(row: cell.row - 1, column: cell.column), caret: .end)
            } else {
                textView.leaveTable(self, below: false, byArrow: true)
            }
        case .down:
            guard editor.isOnSameLine(sel.location, length) else { return false }
            if cell.row + 1 < content.rowCount {
                activate(Cell(row: cell.row + 1, column: cell.column), caret: .start)
            } else {
                textView.leaveTable(self, below: true, byArrow: true)
            }
        }
        return true
    }

    /// The keys a cell handles before its text does. Returns false for anything else.
    func handleKey(_ event: NSEvent) -> Bool {
        if hasExtraCursors, let handled = handleMultiCursorKey(event) { return handled }
        let flags = event.modifierFlags.intersection([.shift, .control, .option, .command])
        let arrows: [UInt16: Direction] = [123: .left, 124: .right, 125: .down, 126: .up]
        switch event.keyCode {
        case 36, 76:  // Return, Enter
            if flags == [.command] {
                textView?.leaveTable(self, below: true)
                return true
            }
            if flags == [.shift] {
                insertSoftBreak()
                return true
            }
            if flags == [.option] {
                insertLineAndMove(isColumn: false)
                return true
            }
            return false
        case 48 where flags == [.option]:  // Tab
            insertLineAndMove(isColumn: true)
            return true
        default:
            guard let direction = arrows[event.keyCode] else { return false }
            switch flags {
            case []: return arrowOutOfText(direction)
            case [.shift]:
                // With all of a cell's text selected (as when it's entered), Shift and an arrow
                // select cells instead of text. Otherwise they select the cell's text until it
                // can go no further that way, and then carry on into the next cell, selecting cells.
                guard let cell = active else { return false }
                let before = editor.selectedRange()
                if before != NSRange(location: 0, length: (editor.string as NSString).length) {
                    let extend: Selector
                    switch direction {
                    case .up: extend = #selector(NSResponder.moveUpAndModifySelection(_:))
                    case .down: extend = #selector(NSResponder.moveDownAndModifySelection(_:))
                    case .left: extend = #selector(NSResponder.moveLeftAndModifySelection(_:))
                    case .right: extend = #selector(NSResponder.moveRightAndModifySelection(_:))
                    }
                    editor.doCommand(by: extend)
                    guard editor.selectedRange() == before else { return true }
                }
                extendCellSelection(from: CellRange(anchor: cell, head: cell), direction)
            case [.command]: navigate(direction, via: .arrow)
            case [.control, .option, .command]: moveActive(direction)
            case [.control, .command]: resizeActive(direction)
            default: return false
            }
            return true
        }
    }

    /// A line break within the cell's text (Shift-Return).
    func insertSoftBreak() {
        guard active != nil else { return }
        perform(.lineBreak)
    }

    /// Option-Return adds a row below the current one, and Option-Tab a column to its right,
    /// then moves into it as Return or Tab would.
    func insertLineAndMove(isColumn: Bool) {
        guard let cell = active else { return }
        holdsPruning = true
        if isColumn {
            update("Insert Column") { $0.insertColumn(at: cell.column + 1) }
        } else {
            update("Insert Row") { $0.insertRow(at: cell.row + 1) }
        }
        holdsPruning = false
        navigate(isColumn ? .right : .down, via: isColumn ? .tab : .returnKey)
    }

    // MARK: Selecting several cells

    /// Keeps a selection within the table.
    private func clamped(_ range: CellRange) -> CellRange {
        func clamp(_ c: Cell) -> Cell {
            Cell(row: min(max(0, c.row), content.rowCount - 1), column: min(max(0, c.column), content.columnCount - 1))
        }
        return CellRange(anchor: clamp(range.anchor), head: clamp(range.head))
    }

    /// Selects a rectangle of cells, ending any cell's editing.
    func selectCells(_ range: CellRange) {
        guard let textView, textView.isEditable else { return }
        textView.tableWillActivate(self)
        // Set first, so the rows and columns it covers aren't pruned as the editing ends.
        cellSelection = clamped(range)
        deactivate()
        if let window, window.firstResponder !== self { window.makeFirstResponder(self) }
        if let head = cellSelection?.head { reveal(head) }
        needsDisplay = true
    }

    /// Selects a whole row or column; extending, from the row or column selected (or edited) before.
    func selectLine(isColumn: Bool, index: Int, extending: Bool) {
        let lastRow = content.rowCount - 1, lastColumn = content.columnCount - 1
        var from = index
        if extending {
            if let selection = cellSelection {
                from = isColumn ? selection.anchor.column : selection.anchor.row
            } else if let cell = active {
                from = isColumn ? cell.column : cell.row
            }
        }
        if isColumn {
            selectCells(CellRange(anchor: Cell(row: 0, column: from), head: Cell(row: lastRow, column: index)))
        } else {
            selectCells(CellRange(anchor: Cell(row: from, column: 0), head: Cell(row: index, column: lastColumn)))
        }
    }

    /// Ends the selection of cells (without editing one).
    func clearCellSelection() {
        guard cellSelection != nil else { return }
        cellSelection = nil
        needsDisplay = true
        pruneEmptyEdges()
    }

    /// Moves the selection's head a cell, keeping its anchor.
    func extendCellSelection(from range: CellRange, _ direction: Direction) {
        var head = range.head
        switch direction {
        case .up: head.row -= 1
        case .down: head.row += 1
        case .left: head.column -= 1
        case .right: head.column += 1
        }
        guard head.row >= 0, head.row < content.rowCount, head.column >= 0, head.column < content.columnCount else {
            if cellSelection == nil { selectCells(range) }
            return NSSound.beep()
        }
        selectCells(CellRange(anchor: range.anchor, head: head))
    }

    /// Pasted text split into cells: a row per line, a column per tab. Nil when it all fits in one
    /// cell. A final line break doesn't make an extra row.
    static func grid(from text: String) -> [[String]]? {
        grid(from: NSAttributedString(string: text))?.map { $0.map(\.string) }
    }

    func pasteCells(_ grid: [[String]], at origin: Cell) {
        pasteCells(grid.map { $0.map { NSAttributedString(string: $0) } }, at: origin)
    }

    /// Puts cells copied from a table into this one, text, formatting, chips and images.
    func pasteCells(_ cells: TableContent, at origin: Cell) {
        pasteCells(TableClip.grid(of: cells), styles: cells.styles, images: cells.images, at: origin)
    }

    /// Puts `grid` (text with its formatting) into the table with its first cell at `origin`,
    /// adding rows and columns where it runs past the edge, as one undoable step, and selects the
    /// cells it filled. Any `images` (in the grid's shape) go in their cells in place of text.
    func pasteCells(_ grid: [[NSAttributedString]], styles: [[CellStyle]]? = nil, images: [[TableImage?]]? = nil, at origin: Cell) {
        guard let width = grid.first?.count, width > 0 else { return }
        let end = Cell(row: origin.row + grid.count - 1, column: origin.column + width - 1)
        update("Paste") { content in
            while content.rowCount <= end.row { content.insertRow(at: content.rowCount) }
            while content.columnCount <= end.column { content.insertColumn(at: content.columnCount) }
            for (r, row) in grid.enumerated() {
                for (c, text) in row.enumerated() {
                    content.setPasted(text, row: origin.row + r, column: origin.column + c)
                    if let styles { content.styles[origin.row + r][origin.column + c] = styles[r][c] }
                    if let images, r < images.count, c < images[r].count, let image = images[r][c] {
                        content.setImage(image, row: origin.row + r, column: origin.column + c)
                    }
                }
            }
        }
        selectCells(CellRange(anchor: origin, head: end))
        lookUpMissing(in: content.allLinks)
    }

    /// The selected cells' text, a row per line and a tab between columns.
    var selectedCellsText: String? {
        selectedCells.map { NoteDocument.flatteningCellObjects(TableClip.text(of: $0, softBreak: CellText.softBreak)).string }
    }

    /// Empties the selected cells, as one undoable step.
    func clearSelectedCells(_ actionName: String = "Clear Cells") {
        guard let selection = cellSelection else { return }
        update(actionName) { content in
            for row in selection.rows where row < content.rowCount {
                for column in selection.columns where column < content.columnCount {
                    content.setText("", row: row, column: column)
                    content.styles[row][column] = CellStyle()
                }
            }
        }
        needsDisplay = true
    }

    override var acceptsFirstResponder: Bool { cellSelection != nil }

    override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned { clearCellSelection() }
        return resigned
    }

    override func keyDown(with event: NSEvent) {
        guard cellSelection != nil else { return super.keyDown(with: event) }
        interpretKeyEvents([event])
    }

    /// Only the commands below apply to selected cells; the rest mustn't reach the note's text.
    override func doCommand(by selector: Selector) {
        guard cellSelection != nil else { return super.doCommand(by: selector) }
        if responds(to: selector) { perform(selector, with: nil) } else { NSSound.beep() }
    }

    /// Typing replaces the first selected cell's text.
    override func insertText(_ insertString: Any) {
        guard let selection = cellSelection else { return }
        activate(selection.topLeft)
        editor.insertText(insertString, replacementRange: editor.selectedRange())
    }

    @objc override func deleteBackward(_ sender: Any?) { clearSelectedCells() }
    /// ⌘⌫ deletes the selected rows or columns, when whole ones are selected (and the table
    /// when all of it is); otherwise it empties the cells, as Delete does.
    @objc override func deleteToBeginningOfLine(_ sender: Any?) { deleteSelectedLines() }

    func deleteSelectedLines() {
        guard let selection = cellSelection else { return }
        let wholeRows = selection.columns == 0...(content.columnCount - 1)
        let wholeColumns = selection.rows == 0...(content.rowCount - 1)
        if wholeRows, wholeColumns { return deleteTable(nil) }
        if wholeRows {
            let rows = selection.rows
            update(rows.count == 1 ? "Delete Row" : "Delete Rows") { content in
                for r in rows.reversed() { content.removeRow(at: r) }
            }
            activate(Cell(row: min(rows.lowerBound, content.rowCount - 1), column: 0), caret: .end)
        } else if wholeColumns {
            let columns = selection.columns
            update(columns.count == 1 ? "Delete Column" : "Delete Columns") { content in
                for c in columns.reversed() { content.removeColumn(at: c) }
            }
            activate(Cell(row: 0, column: min(columns.lowerBound, content.columnCount - 1)), caret: .end)
        } else {
            clearSelectedCells()
        }
    }
    @objc override func deleteForward(_ sender: Any?) { clearSelectedCells() }
    @objc func delete(_ sender: Any?) { clearSelectedCells() }
    @objc override func cancelOperation(_ sender: Any?) { textView?.selectTable(self) }
    /// ⌘K with cells selected makes a link in the first of them, titled with its text.
    @objc func insertLink(_ sender: Any?) {
        guard let selection = cellSelection else { return }
        activate(selection.topLeft)
        editor.insertLink(sender)
    }
    @objc override func insertNewline(_ sender: Any?) { if let s = cellSelection { activate(s.topLeft) } }
    @objc override func insertTab(_ sender: Any?) { if let s = cellSelection { activate(s.topLeft) } }

    @objc override func moveUp(_ sender: Any?) { collapseSelection(.up) }
    @objc override func moveDown(_ sender: Any?) { collapseSelection(.down) }
    @objc override func moveLeft(_ sender: Any?) { collapseSelection(.left) }
    @objc override func moveRight(_ sender: Any?) { collapseSelection(.right) }
    @objc override func moveUpAndModifySelection(_ sender: Any?) { extendSelection(.up) }
    @objc override func moveDownAndModifySelection(_ sender: Any?) { extendSelection(.down) }
    @objc override func moveLeftAndModifySelection(_ sender: Any?) { extendSelection(.left) }
    @objc override func moveRightAndModifySelection(_ sender: Any?) { extendSelection(.right) }

    @objc override func selectAll(_ sender: Any?) {
        selectCells(CellRange(anchor: Cell(row: 0, column: 0), head: Cell(row: content.rowCount - 1, column: content.columnCount - 1)))
    }

    /// Copies the selected cells with their formatting, as tab-separated text for other apps.
    @objc func copy(_ sender: Any?) {
        // A lone cell with an image copies the image.
        if let selection = cellSelection, selection.rows.count == 1, selection.columns.count == 1,
           let image = content.image(row: selection.anchor.row, column: selection.anchor.column) {
            return copyImage(image)
        }
        guard let cells = selectedCells else { return }
        TableClip.write(cells, to: .general, fontSize: font.pointSize)
        // Cells holding nothing but images also give other apps every image, as images
        // copied together from a note do.
        writeImageItems(of: cells, to: .general)
    }

    @objc func cut(_ sender: Any?) {
        copy(sender)
        clearSelectedCells("Cut")
    }

    /// Pasting starts at the first selected cell.
    @objc func paste(_ sender: Any?) {
        guard let selection = cellSelection else { return }
        // Cells copied from a table paste as cells, even when they hold only images.
        if !TableClip.hasCells(NoteTextView.imagePasteboard), pasteImages(from: NoteTextView.imagePasteboard, at: selection.topLeft) { return }
        switch TableClip.read(from: .general) {
        case .cells(let cells)?:
            return pasteCells(cells, at: selection.topLeft)
        case .text(let text, _)?:
            if let grid = Self.grid(from: text) { return pasteCells(grid, at: selection.topLeft) }
        case nil:
            return NSSound.beep()
        }
        activate(selection.topLeft)
        editor.paste(sender)
    }

    private func extendSelection(_ direction: Direction) {
        guard let selection = cellSelection else { return }
        extendCellSelection(from: selection, direction)
    }

    /// An arrow on its own leaves the selection for the cell beside its head.
    private func collapseSelection(_ direction: Direction) {
        guard let head = cellSelection?.head else { return }
        var cell = head
        switch direction {
        case .up: cell.row -= 1
        case .down: cell.row += 1
        case .left: cell.column -= 1
        case .right: cell.column += 1
        }
        activate(cell)
    }

    // MARK: Mouse

    override func hitTest(_ point: NSPoint) -> NSView? {
        guard !isHidden, tableArea.contains(convert(point, from: superview)) else { return nil }
        return super.hitTest(point)
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { false }

    /// What's under `point`. Borders of handles (for resizing) come before the handles themselves.
    func hit(at point: NSPoint) -> TableHit? {
        let all = elements()
        let edge: CGFloat = 4
        for element in all.reversed() where element.row < 0 || element.column < 0 {
            let r = element.rect
            guard element.clip.contains(point) else { continue }
            if element.row < 0, abs(point.x - r.maxX) <= edge, point.y >= r.minY - 3, point.y <= r.maxY + 3 {
                return .columnEdge(element.column)
            }
            if element.column < 0, abs(point.y - r.maxY) <= edge, point.x >= r.minX - 3, point.x <= r.maxX + 3 {
                return .rowEdge(element.row)
            }
        }
        for element in all.reversed() where element.rect.contains(point) && element.clip.contains(point) {
            if element.row < 0 { return .columnHandle(element.column) }
            if element.column < 0 { return .rowHandle(element.row) }
            return .cell(Cell(row: element.row, column: element.column))
        }
        return nil
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        // ⌘ on an image's edge crops it, from either side of the edge.
        if handleImageCropClick(event, at: point) { return }
        guard let textView, let hit = hit(at: point) else {
            textView?.mouseDown(with: event)
            return
        }
        // Clicking a chip opens its link, as it does in the note's text.
        if event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty, event.clickCount == 1,
           let (cell, index, _) = chip(at: point), let link = link(in: cell, at: index) {
            return open(link)
        }
        // Clicking a date stamp picks another day; clicking a widget changes it.
        if handleCellObjectClick(at: point, event: event) { return }
        guard textView.isEditable else { return }
        // ⌘-click adds a cursor (⌘-drag a selection) in a cell of text. A click without ⌘ goes back to one.
        if case .cell(let cell) = hit, event.modifierFlags.intersection([.shift, .command, .option, .control]) == [.command],
           content.image(row: cell.row, column: cell.column) == nil {
            if event.clickCount == 1, let (_, index, _) = chip(at: point), let link = link(in: cell, at: index) {
                return open(link)
            }
            return addCellCursor(with: event)
        }
        clearExtraCellCursors()
        switch hit {
        case .cell(let cell):
            // Selected cells holding images can be dragged out to another note or app.
            if !event.modifierFlags.contains(.shift), cellSelection?.contains(cell) == true,
               let cells = selectedCells, Self.imagesOnly(in: cells) != nil {
                if trackImageDrag(of: cells, from: event) { return }
                return activate(cell)
            }
            if event.modifierFlags.contains(.shift), let anchor = cellSelection?.anchor ?? active {
                selectCells(CellRange(anchor: anchor, head: cell))
                trackCellSelection(anchor: anchor, from: event)
            } else {
                activate(cell)
                trackCellSelection(anchor: cell, from: event)
            }
        // A double-click on the border puts the size back to the automatic one.
        case .columnEdge(let column) where event.clickCount == 2:
            guard content.columnWidths[column] != nil else { return }
            update("Column Width") { $0.columnWidths[column] = nil }
        case .rowEdge(let row) where event.clickCount == 2:
            guard content.rowHeights[row] != nil else { return }
            update("Row Height") { $0.rowHeights[row] = nil }
        case .columnEdge(let column):
            trackResize(column: column, row: nil, from: event)
        case .rowEdge(let row):
            trackResize(column: nil, row: row, from: event)
        case .columnHandle(let column):
            trackHandle(isColumn: true, index: column, from: event)
        case .rowHandle(let row):
            trackHandle(isColumn: false, index: row, from: event)
        }
    }

    /// Dragging from a cell into others selects them all.
    private func trackCellSelection(anchor: Cell, from event: NSEvent) {
        guard let window else { return }
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]), next.type == .leftMouseDragged {
            textView?.autoscroll(with: next)
            let p = convert(next.locationInWindow, from: nil)
            guard case .cell(let cell)? = hit(at: p) else { continue }
            let range = CellRange(anchor: anchor, head: cell)
            guard range != cellSelection, cell != anchor || cellSelection != nil else { continue }
            selectCells(range)
            displayIfNeeded()
        }
    }

    /// Dragging a handle moves its row or column; clicking it selects the row or column, and
    /// Shift-clicking selects the rows or columns from the one selected before.
    private func trackHandle(isColumn: Bool, index: Int, from event: NSEvent) {
        guard let window else { return }
        let origin = convert(event.locationInWindow, from: nil)
        var dragging = false
        NSCursor.closedHand.push()
        defer { NSCursor.pop() }
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]), next.type == .leftMouseDragged {
            let p = convert(next.locationInWindow, from: nil)
            if !dragging, hypot(p.x - origin.x, p.y - origin.y) < 3 { continue }
            dragging = true
            dropIndicator = (isColumn, insertionIndex(isColumn: isColumn, at: p))
            if isColumn {
                if p.x > viewRight { setScrollX(scrollX + 8) } else if p.x < frozenRight { setScrollX(scrollX - 8) }
            } else {
                textView?.autoscroll(with: next)
            }
            needsDisplay = true
            displayIfNeeded()
        }
        let target = dropIndicator?.index
        dropIndicator = nil
        needsDisplay = true
        guard dragging, let target else {
            selectLine(isColumn: isColumn, index: index, extending: event.modifierFlags.contains(.shift))
            return
        }
        guard target != index, target != index + 1 else { return }
        let destination = target > index ? target - 1 : target
        let previous = active
        if isColumn {
            update("Move Column") { $0.moveColumn(index, to: destination) }
        } else {
            update("Move Row") { $0.moveRow(index, to: destination) }
        }
        if let previous {
            let mapped = isColumn
                ? Cell(row: previous.row, column: Self.mapIndex(previous.column, from: index, to: destination))
                : Cell(row: Self.mapIndex(previous.row, from: index, to: destination), column: previous.column)
            activate(mapped, caret: .keep)
        }
    }

    /// Where an item at `i` ends up after the item at `from` moves to `to`.
    static func mapIndex(_ i: Int, from: Int, to: Int) -> Int {
        if i == from { return to }
        if from < to, i > from, i <= to { return i - 1 }
        if from > to, i >= to, i < from { return i + 1 }
        return i
    }

    /// The gap a row or column dragged to `point` would go in: before the one at this index.
    private func insertionIndex(isColumn: Bool, at point: NSPoint) -> Int {
        let count = isColumn ? content.columnCount : content.rowCount
        for i in 0..<count {
            let rect = isColumn ? element(row: 0, column: i).rect : element(row: i, column: 0).rect
            if (isColumn ? point.x < rect.midX : point.y < rect.midY) { return i }
        }
        return count
    }

    /// Dragging the border of a handle sets its column's maximum width, or row's maximum height.
    private func trackResize(column: Int?, row: Int?, from event: NSEvent) {
        guard let window, let textView else { return }
        let original = content
        let origin = convert(event.locationInWindow, from: nil)
        let l = layout, m = l.metrics
        let start = column.map { l.columnWidths[$0] } ?? row.map { l.rowHeights[$0] } ?? 0
        var moved = false
        (column != nil ? NSCursor.resizeLeftRight : NSCursor.resizeUpDown).push()
        defer { NSCursor.pop() }
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]), next.type == .leftMouseDragged {
            let p = convert(next.locationInWindow, from: nil)
            let delta = column != nil ? p.x - origin.x : p.y - origin.y
            guard moved || abs(delta) > 1 else { continue }
            moved = true
            if let column {
                let width = min(max(start + delta, m.minColumnWidth), TableMetrics.maxColumnWidth).rounded()
                block.content.columnWidths[column] = Double(width)
                resizeGuide = (column, nil, width)
            } else if let row {
                let height = min(max(start + delta, m.minRowHeight), TableMetrics.maxRowHeight).rounded()
                block.content.rowHeights[row] = Double(height)
                resizeGuide = (nil, row, height)
            }
            textView.tableDidChange(block, notify: false)
            displayIfNeeded()
        }
        resizeGuide = nil
        needsDisplay = true
        guard moved, content != original else { return }
        textView.registerTableUndo(actionName: column != nil ? "Column Width" : "Row Height")
        textView.tableDidChange(block)
        commitSession()
    }

    // MARK: Hover and cursors

    private var trackingArea: NSTrackingArea?

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let trackingArea { removeTrackingArea(trackingArea) }
        let area = NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect, .cursorUpdate],
                                  owner: self, userInfo: nil)
        addTrackingArea(area)
        trackingArea = area
    }

    func cursor(for hit: TableHit?) -> NSCursor {
        switch hit {
        case .columnEdge: return .resizeLeftRight
        case .rowEdge: return .resizeUpDown
        case .columnHandle, .rowHandle: return .openHand
        case .cell(let cell) where content.image(row: cell.row, column: cell.column) != nil: return .arrow
        default: return .iBeam
        }
    }

    private func setHovered(_ hit: TableHit?) {
        guard hit != hovered else { return }
        hovered = hit
        needsDisplay = true
    }

    /// While an image is being cropped, the crop overlay sets the cursor.
    var isCropping: Bool { textView?.cropSession != nil }

    override func mouseMoved(with event: NSEvent) {
        guard !isCropping else { return }
        let point = convert(event.locationInWindow, from: nil)
        guard tableArea.contains(point) else {
            setHoveredChip(nil)
            editor.setHoveredChip(nil)
            return setHovered(nil)
        }
        let hit = hit(at: point)
        setHovered(hit)
        let chip = chip(at: point)
        let editable = textView?.isEditable == true
        let stamp = editable ? drawnObject(at: point).flatMap { $0.attachment is StampAttachment ? ($0.cell, $0.index) : nil } : nil
        setHoveredChip(chip.map { ($0.cell, $0.index) } ?? stamp)
        // The cell being edited has its chips in its editor.
        let editorHit = active != nil && !editorClip.isHidden && editorClip.frame.contains(point)
            ? editor.attachmentHit(at: editor.convert(point, from: self)) : nil
        let editorChip = editorHit?.attachment as? LinkChipAttachment
        editor.setHoveredChip(editorChip ?? (editable ? editorHit?.attachment as? StampAttachment : nil))
        toolTip = chip.flatMap { link(in: $0.cell, at: $0.index)?.url }
        editor.toolTip = editorChip?.chip.url
        if let special = specialCursor(at: point, modifiers: event.modifierFlags) {
            special.set()
        } else if chip != nil || editorChip != nil || isOverCellWidgetOrStamp(point) {
            NSCursor.pointingHand.set()
        } else if textView?.isEditable == true {
            cursor(for: hit).set()
        }
    }

    override func cursorUpdate(with event: NSEvent) {
        guard !isCropping else { return }
        let point = convert(event.locationInWindow, from: nil)
        if tableArea.contains(point), let special = specialCursor(at: point, modifiers: event.modifierFlags) {
            special.set()
        } else if tableArea.contains(point), chip(at: point) != nil || isOverCellWidgetOrStamp(point) {
            NSCursor.pointingHand.set()
        } else if tableArea.contains(point), textView?.isEditable == true {
            cursor(for: hit(at: point)).set()
        } else {
            super.cursorUpdate(with: event)
        }
    }

    /// The cursor ⌘ calls for at `point`: over an edge of a cell's image, the one for
    /// dragging that edge to crop it, as over an image in the note.
    func specialCursor(at point: NSPoint, modifiers: NSEvent.ModifierFlags) -> NSCursor? {
        guard modifiers.contains(.command), textView?.isEditable == true, textView?.cropSession == nil else { return nil }
        return imageEdge(at: point)?.edge.cursor
    }

    /// Sets the ⌘ cursor for `event`'s location, if it calls for one.
    func applySpecialCursor(for event: NSEvent) -> Bool {
        let point = convert(event.locationInWindow, from: nil)
        guard tableArea.contains(point), let cursor = specialCursor(at: point, modifiers: event.modifierFlags) else { return false }
        cursor.set()
        return true
    }

    /// Pressing or letting go of ⌘ changes the cursor over an image's edge straight away.
    func refreshCursor(modifiers: NSEvent.ModifierFlags) {
        guard let window, textView?.isEditable == true, textView?.cropSession == nil else { return }
        let point = convert(window.mouseLocationOutsideOfEventStream, from: nil)
        guard tableArea.contains(point), !isHidden else { return }
        if let special = specialCursor(at: point, modifiers: modifiers) {
            special.set()
        } else if chip(at: point) != nil || isOverCellWidgetOrStamp(point) {
            NSCursor.pointingHand.set()
        } else {
            // Over the text of the cell being edited, the editor's own cursor.
            let inEditor = active != nil && !editorClip.isHidden && editorClip.frame.contains(point) && activeImage == nil
            (inEditor ? NSCursor.iBeam : cursor(for: hit(at: point))).set()
        }
    }

    override func flagsChanged(with event: NSEvent) {
        super.flagsChanged(with: event)
        refreshCursor(modifiers: event.modifierFlags)
    }

    override func mouseExited(with event: NSEvent) {
        setHovered(nil)
        setHoveredChip(nil)
        editor.setHoveredChip(nil)
    }

    private func setHoveredChip(_ chip: (cell: Cell, index: Int)?) {
        guard chip?.cell != hoveredChip?.cell || chip?.index != hoveredChip?.index else { return }
        hoveredChip = chip
        needsDisplay = true
    }

    // MARK: Scrolling

    /// Whether the current scroll gesture is sideways (scrolling the table) or not (the note).
    private var scrollsSideways: Bool?

    override func scrollWheel(with event: NSEvent) {
        let isGestureStart = event.phase.contains(.began) || event.phase.contains(.mayBegin)
        let isWheel = event.phase.isEmpty && event.momentumPhase.isEmpty
        if isGestureStart || isWheel || scrollsSideways == nil {
            scrollsSideways = abs(event.scrollingDeltaX) > abs(event.scrollingDeltaY)
        }
        defer {
            if event.momentumPhase.contains(.ended) || event.momentumPhase.contains(.cancelled) || event.phase.contains(.cancelled) {
                scrollsSideways = nil
            }
        }
        guard scrollsSideways == true, maxScrollX > 0 else { return super.scrollWheel(with: event) }
        let scale: CGFloat = event.hasPreciseScrollingDeltas ? 1 : 10
        setScrollX(scrollX - event.scrollingDeltaX * scale)
    }

    private weak var observedClip: NSClipView?
    private var lastSticky: CGFloat = 0
    private var lastScrollingTop: CGFloat?

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if let observedClip {
            NotificationCenter.default.removeObserver(self, name: NSView.boundsDidChangeNotification, object: observedClip)
        }
        observedClip = nil
        guard window != nil, let clip = textView?.enclosingScrollView?.contentView else { return }
        clip.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(clipBoundsChanged(_:)),
                                               name: NSView.boundsDidChangeNotification, object: clip)
        observedClip = clip
    }

    /// Scrolling the note moves the frozen rows and the handles along the top of the note.
    @objc private func clipBoundsChanged(_ notification: Notification) { updateStickiness() }

    /// Redraws what sticks in place as the note scrolls, or as what it sticks below moves:
    /// the frozen rows and handles, and the contents of cells in rows taller than they are.
    func updateStickiness() {
        let sticky = stickyOffset
        // Only while the top of what can be seen is within the grid can a cell's contents move.
        let gridBottom = gridTop + layout.gridSize.height
        let top = scrollingTop(sticky: sticky).map { min(max($0, gridTop), gridBottom).rounded() }
        guard sticky != lastSticky || top != lastScrollingTop else { return }
        lastSticky = sticky
        lastScrollingTop = top
        needsDisplay = true
        layoutEditor()
    }

    // MARK: Menus

    override func menu(for event: NSEvent) -> NSMenu? {
        guard let textView, textView.isEditable else { return nil }
        let point = convert(event.locationInWindow, from: nil)
        guard let hit = hit(at: point) else { return nil }
        // Right-clicking a chip edits it instead.
        if let (cell, index, _) = chip(at: point) {
            DispatchQueue.main.async { [weak self] in self?.editChip(in: cell, at: index, isNew: false) }
            return nil
        }
        // A date stamp has a menu of its own, as in the note's text.
        if let stampMenu = stampMenu(at: point) { return stampMenu }
        let menu = NSMenu()
        menu.autoenablesItems = false
        func add(_ title: String, _ action: Selector, _ index: Int, enabled: Bool = true, on: Bool = false,
                 lines: [Int]? = nil) {
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            item.target = self
            item.tag = index
            item.isEnabled = enabled
            item.state = on ? .on : .off
            item.representedObject = lines
        }
        func columnItems(_ c: Int) {
            add("Insert Column Left", #selector(insertColumnLeft(_:)), c)
            add("Insert Column Right", #selector(insertColumnRight(_:)), c)
            add("Delete Column", #selector(deleteColumn(_:)), c, enabled: content.columnCount > 1)
        }
        func rowItems(_ r: Int) {
            add("Insert Row Above", #selector(insertRowAbove(_:)), r)
            add("Insert Row Below", #selector(insertRowBelow(_:)), r)
            add("Delete Row", #selector(deleteRow(_:)), r, enabled: content.rowCount > 1)
        }
        switch hit {
        case .columnHandle(let c), .columnEdge(let c):
            columnItems(c)
            menu.addItem(.separator())
            add("Freeze Up to This Column", #selector(freezeColumns(_:)), c,
                enabled: c < TableContent.maxFrozen, on: content.frozenColumns == c + 1)
            menu.addItem(.separator())
            let columns = selectedLines(isColumn: true, including: c)
            add("Maximum Width…", #selector(chooseColumnWidth(_:)), c, lines: columns)
            add("Reset Maximum Width", #selector(resetColumnWidth(_:)), c,
                enabled: columns.contains { content.columnWidths[$0] != nil }, lines: columns)
        case .rowHandle(let r), .rowEdge(let r):
            rowItems(r)
            menu.addItem(.separator())
            add("Freeze Up to This Row", #selector(freezeRows(_:)), r,
                enabled: r < TableContent.maxFrozen, on: content.frozenRows == r + 1)
            menu.addItem(.separator())
            let rows = selectedLines(isColumn: false, including: r)
            add("Maximum Height…", #selector(chooseRowHeight(_:)), r, lines: rows)
            add("Reset Maximum Height", #selector(resetRowHeight(_:)), r,
                enabled: rows.contains { content.rowHeights[$0] != nil }, lines: rows)
        case .cell(let cell):
            if active != cell { activate(cell) }
            addImageItems(to: menu, for: cell)
            rowItems(cell.row)
            menu.addItem(.separator())
            columnItems(cell.column)
        }
        menu.addItem(.separator())
        add("Delete Table", #selector(deleteTable(_:)), 0)
        return menu
    }

    private func index(_ sender: Any?) -> Int { (sender as? NSMenuItem)?.tag ?? 0 }

    /// The rows or columns a menu item applies to: every one selected, or just its own.
    private func lines(_ sender: Any?) -> [Int] {
        (sender as? NSMenuItem)?.representedObject as? [Int] ?? [index(sender)]
    }

    /// The whole columns (or rows) selected, when `index` is one of them; otherwise just `index`.
    func selectedLines(isColumn: Bool, including index: Int) -> [Int] {
        guard let selection = cellSelection else { return [index] }
        if isColumn, selection.rows == 0...(content.rowCount - 1), selection.columns.contains(index) {
            return Array(selection.columns)
        }
        if !isColumn, selection.columns == 0...(content.columnCount - 1), selection.rows.contains(index) {
            return Array(selection.rows)
        }
        return [index]
    }

    /// After rows or columns are added or removed, the cell being edited stays with its text.
    private func updateKeepingActive(_ name: String, row: (Int) -> Int = { $0 }, column: (Int) -> Int = { $0 },
                                     _ change: (inout TableContent) -> Void) {
        let previous = active
        update(name, change)
        if let previous { activate(Cell(row: row(previous.row), column: column(previous.column)), caret: .keep) }
    }

    // A new row or column takes the cursor, so it isn't pruned away as empty.

    @objc func insertColumnLeft(_ sender: Any?) { insertColumn(at: index(sender)) }
    @objc func insertColumnRight(_ sender: Any?) { insertColumn(at: index(sender) + 1) }

    private func insertColumn(at c: Int) {
        let row = active?.row ?? 0
        holdsPruning = true
        update("Insert Column") { $0.insertColumn(at: c) }
        holdsPruning = false
        activate(Cell(row: row, column: c))
    }

    @objc func deleteColumn(_ sender: Any?) {
        let c = index(sender)
        updateKeepingActive("Delete Column", column: { $0 > c ? $0 - 1 : $0 }) { $0.removeColumn(at: c) }
    }

    @objc func insertRowAbove(_ sender: Any?) { insertRow(at: index(sender)) }
    @objc func insertRowBelow(_ sender: Any?) { insertRow(at: index(sender) + 1) }

    private func insertRow(at r: Int) {
        let column = active?.column ?? 0
        holdsPruning = true
        update("Insert Row") { $0.insertRow(at: r) }
        holdsPruning = false
        activate(Cell(row: r, column: column))
    }

    @objc func deleteRow(_ sender: Any?) {
        let r = index(sender)
        updateKeepingActive("Delete Row", row: { $0 > r ? $0 - 1 : $0 }) { $0.removeRow(at: r) }
    }

    /// Freezes the columns up to and including this one; chosen again, unfreezes them.
    @objc func freezeColumns(_ sender: Any?) {
        let c = index(sender)
        guard c < TableContent.maxFrozen else { return NSSound.beep() }
        let count = content.frozenColumns == c + 1 ? 0 : c + 1
        update(count == 0 ? "Unfreeze Columns" : "Freeze Columns") { $0.frozenColumns = count }
        setScrollX(scrollX)
    }

    @objc func freezeRows(_ sender: Any?) {
        let r = index(sender)
        guard r < TableContent.maxFrozen else { return NSSound.beep() }
        let count = content.frozenRows == r + 1 ? 0 : r + 1
        update(count == 0 ? "Unfreeze Rows" : "Freeze Rows") { $0.frozenRows = count }
    }

    @objc func chooseColumnWidth(_ sender: Any?) {
        let c = index(sender), columns = lines(sender)
        let l = layout
        let current = content.columnWidths[c].map { CGFloat($0) } ?? l.metrics.defaultMaxColumnWidth
        let anchor = element(row: -1, column: c).rect
        NoteTextView.presentTableSizePicker(self, "Maximum width", current,
                                            Int(l.metrics.minColumnWidth)...Int(TableMetrics.maxColumnWidth), anchor) { [weak self] width in
            guard let self, let width else { return }
            self.update("Column Width") { content in
                for column in columns where column < content.columnCount { content.columnWidths[column] = Double(width) }
            }
        }
    }

    @objc func resetColumnWidth(_ sender: Any?) {
        let columns = lines(sender)
        update("Column Width") { content in
            for column in columns where column < content.columnCount { content.columnWidths[column] = nil }
        }
    }

    @objc func chooseRowHeight(_ sender: Any?) {
        let r = index(sender), rows = lines(sender)
        let l = layout
        let current = content.rowHeights[r].map { CGFloat($0) } ?? l.rowHeights[r]
        let anchor = element(row: r, column: -1).rect
        NoteTextView.presentTableSizePicker(self, "Maximum height", current,
                                            Int(l.metrics.minRowHeight)...Int(TableMetrics.maxRowHeight), anchor) { [weak self] height in
            guard let self, let height else { return }
            self.update("Row Height") { content in
                for row in rows where row < content.rowCount { content.rowHeights[row] = Double(height) }
            }
        }
    }

    @objc func resetRowHeight(_ sender: Any?) {
        let rows = lines(sender)
        update("Row Height") { content in
            for row in rows where row < content.rowCount { content.rowHeights[row] = nil }
        }
    }

    @objc func deleteTable(_ sender: Any?) { textView?.deleteTable(self) }
}

/// What's under the pointer in a table.
enum TableHit: Equatable {
    case cell(TableView.Cell)
    case columnHandle(Int)
    case rowHandle(Int)
    /// The right-hand border of a column's handle, which sets the column's maximum width.
    case columnEdge(Int)
    /// The lower border of a row's handle, which sets the row's maximum height.
    case rowEdge(Int)
}

/// Holds the cell editor, clipped to the part of the table its cell can show in (so a cell
/// scrolled under frozen rows or columns doesn't show its editor on top of them).
final class TableClipView: NSView {
    override init(frame: NSRect) {
        super.init(frame: frame)
        clipsToBounds = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override var isFlipped: Bool { true }

    override func hitTest(_ point: NSPoint) -> NSView? {
        let view = super.hitTest(point)
        return view === self ? nil : view
    }
}

/// Edits one cell's text. Moving between cells, and the table's other keys, are passed to
/// the table.
final class TableCellEditor: NSTextView {
    weak var table: TableView?
    /// Set while the table loads a cell's text, which isn't an edit.
    var isLoading = false
    /// The stamps (and `:paste`) offered while `:name` is typed, as in a note.
    var cellCompletion: WidgetCompletion?
    /// The list put away with Escape, which stays away until the typing changes.
    var dismissedCellCompletion: WidgetCompletion?

    /// The faces the cell is set in. The text keeps only its bold, italic and other formatting
    /// flags; its fonts and colors are derived from them, and from the code in it.
    var fonts = CellFonts(.systemFont(ofSize: NSFont.systemFontSize)) {
        didSet {
            guard fonts != oldValue else { return }
            restyle()
            typingAttributes = typingAttributes
        }
    }

    /// The cell's text style, and the faces it's set in with it.
    private(set) var cellStyle = CellStyle()
    var styledFonts: CellFonts { fonts.styled(cellStyle.stored) }

    /// The panel color behind inline code.
    var codeBackground: NSColor? {
        get { (layoutManager as? CellLayoutManager)?.codeBackground }
        set {
            (layoutManager as? CellLayoutManager)?.codeBackground = newValue
            needsDisplay = true
        }
    }

    /// The cell text's bold, italic and so on.
    var formatting: CellFormatting { textStorage.map { CellFormatting(of: $0) } ?? CellFormatting() }

    init() {
        let storage = NSTextStorage()
        let layout = CellLayoutManager()
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 100, height: CGFloat.greatestFiniteMagnitude))
        container.lineFragmentPadding = 0
        container.widthTracksTextView = false
        layout.addTextContainer(container)
        super.init(frame: NSRect(x: 0, y: 0, width: 100, height: 20), textContainer: container)
        // Rich, so parts of the text can be bold or italic; but only the formatting flags are
        // ever kept, and pasted or dropped text is cleaned up the way a note's is.
        isRichText = true
        usesFontPanel = false
        usesRuler = false
        importsGraphics = false
        allowsUndo = false
        drawsBackground = false
        isVerticallyResizable = false
        isHorizontallyResizable = false
        usesFindBar = false
        isAutomaticQuoteSubstitutionEnabled = false
        isAutomaticDashSubstitutionEnabled = false
        isAutomaticTextReplacementEnabled = false
        isAutomaticLinkDetectionEnabled = false
        isAutomaticDataDetectionEnabled = false
        isContinuousSpellCheckingEnabled = false
        smartInsertDeleteEnabled = false
        focusRingType = .none
        caretColor = insertionPointColor
        caretOverlay.frame = bounds
        caretOverlay.autoresizingMask = [.width, .height]
        addSubview(caretOverlay)
    }

    /// Draws the caret while bold, italic or highlighting is on, shaped as it is in a note.
    let caretOverlay = CaretOverlayView()

    /// While bold is on the caret is thicker, while italic is on it leans, while strikethrough is
    /// on a ~ crosses it, and while highlighting is on a dot of the highlight's color hangs from
    /// its foot, as in a note.
    override func drawInsertionPoint(in rect: NSRect, color: NSColor, turnedOn flag: Bool) {
        lastCaretWidth = rect.width
        table?.extraCaretsView.textViewDrewCaret(in: rect, on: flag && showsCaret)
        let shape = caretShape
        guard flag, showsCaret, shape.isShaped else {
            caretOverlay.caret = nil
            return super.drawInsertionPoint(in: rect, color: color, turnedOn: flag)
        }
        super.drawInsertionPoint(in: rect, color: color, turnedOn: false)
        caretOverlay.caret = CaretOverlayView.Caret(rect: rect, color: color, bold: shape.bold, italic: shape.italic,
                                                    highlight: shape.highlight, strikethrough: shape.strikethrough)
    }

    /// The width of the caret last drawn, which the extra carets match.
    var lastCaretWidth: CGFloat = 1

    /// The extra cursors' carets blink along with this one.
    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        if let table, let cell = table.active {
            table.drawMarker(of: cell, at: textContainerOrigin, height: table.layout.contentHeight(textStorage ?? NSAttributedString(), column: cell.column, style: cellStyle))
        }
        if selectedRanges.count == 1, selectedRange().length == 0 { table?.extraCaretsView.textViewDrew(dirtyRect) }
    }

    /// What's typed next: bold, italic, highlighted, struck through, or any mix. Nothing while text is selected.
    var caretShape: NoteTextView.CaretShape {
        guard selectedRange().length == 0, selectedRanges.count == 1 else { return NoteTextView.CaretShape() }
        let attrs = typingAttributes
        return NoteTextView.CaretShape(bold: attrs[.stBold] != nil, italic: attrs[.stItalic] != nil,
                                       highlight: (attrs[.stHighlight] as? String).flatMap(HighlightColor.init(rawValue:)),
                                       strikethrough: attrs[.stStrikethrough] != nil)
    }

    /// The caret's usual color.
    private var caretColor: NSColor = .textColor

    /// Whether the caret shows. In a cell with an image, which has no text, it doesn't.
    var showsCaret: Bool = true {
        didSet { if showsCaret != oldValue { insertionPointColor = showsCaret ? caretColor : .clear } }
    }

    override init(frame frameRect: NSRect, textContainer container: NSTextContainer?) {
        super.init(frame: frameRect, textContainer: container)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// The editor keeps no undo of its own (given one, it would record its typing there even
    /// with undo turned off): Undo and Redo go to the note, which keeps each cell's edits.
    override var undoManager: UndoManager? { nil }

    private var noteUndoManager: UndoManager? { table?.textView?.undoManager }

    @objc func undo(_ sender: Any?) {
        guard let undo = noteUndoManager, undo.canUndo else { return NSSound.beep() }
        undo.undo()
    }

    @objc func redo(_ sender: Any?) {
        guard let undo = noteUndoManager, undo.canRedo else { return NSSound.beep() }
        undo.redo()
    }

    override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        switch item.action {
        case #selector(TableCellEditor.undo(_:)):
            (item as? NSMenuItem)?.title = noteUndoManager?.undoMenuItemTitle ?? "Undo"
            return noteUndoManager?.canUndo == true
        case #selector(TableCellEditor.redo(_:)):
            (item as? NSMenuItem)?.title = noteUndoManager?.redoMenuItemTitle ?? "Redo"
            return noteUndoManager?.canRedo == true
        case #selector(moveLinesUp(_:)), #selector(moveLinesDown(_:)), #selector(insertLink(_:)):
            return table != nil
        case #selector(copy(_:)) where table?.activeImage != nil, #selector(cut(_:)) where table?.activeImage != nil,
             #selector(delete(_:)) where table?.activeImage != nil:
            return true
        case #selector(paste(_:)) where table?.active != nil && TableView.hasImages(NoteTextView.imagePasteboard):
            return true
        case #selector(copy(_:)) where table?.hasExtraCursors == true, #selector(cut(_:)) where table?.hasExtraCursors == true:
            return table?.cellCopyRanges.isEmpty == false
        default:
            return super.validateUserInterfaceItem(item)
        }
    }

    override func didChangeText() {
        restyle()
        super.didChangeText()
        if !isLoading { table?.editorTextDidChange() }
        if !isLoading { updateCellCompletion() } else { hideCellCompletion() }
    }

    /// Puts a cell's text (with its formatting flags) in the editor. Loading isn't an edit.
    func load(_ text: NSAttributedString, style: CellStyle) {
        isLoading = true
        cellStyle = style
        textStorage?.setAttributedString(text)
        restyle()
        typingAttributes = [:]
        isLoading = false
    }

    /// Derives the fonts and colors from the formatting flags and the code in the text.
    func restyle() {
        guard let textStorage else { return }
        CellText.restyle(textStorage, fonts: styledFonts)
    }

    /// Only the formatting flags carry over into typed text; the font and color follow from
    /// them. Typing inside code is never bold or italic.
    override var typingAttributes: [NSAttributedString.Key: Any] {
        get { super.typingAttributes }
        set {
            var flags: [NSAttributedString.Key: Any] = [:]
            if newValue[.stInlineCode] == nil {
                for key in CellFormatting.keys { flags[key] = newValue[key] }
            }
            let fonts = styledFonts
            var attrs = CellText.attributes(fonts.font(bold: flags[.stBold] != nil, italic: flags[.stItalic] != nil), color: fonts.color, indent: fonts.indent)
            if flags[.stStrikethrough] != nil { attrs.merge(CellText.struckAttributes) { $1 } }
            attrs.merge(flags) { $1 }
            let oldShape = caretShape
            super.typingAttributes = attrs
            // The caret takes its new shape straight away.
            if window != nil, caretShape != oldShape { updateInsertionPointStateAndRestartTimer(true) }
        }
    }

    override func setSelectedRanges(_ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
        // A moved caret is drawn afresh where it lands.
        caretOverlay.caret = nil
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        if !stillSelecting { refreshFormattingControls() }
        if !stillSelecting, !isLoading, cellCompletion != nil { updateCellCompletion() }
    }

    /// Lights the note's bold, italic and code buttons up to match the cell.
    func refreshFormattingControls() {
        (window?.windowController as? NoteWindowController)?.chrome.bar.refreshFormatting()
    }

    /// What's typed goes in by the core's rules, at every cursor. (Text an input method composes goes in as it is.)
    override func insertText(_ string: Any, replacementRange: NSRange) {
        let text = (string as? String) ?? (string as? NSAttributedString)?.string ?? ""
        guard let table, table.active != nil, !hasMarkedText() else { return super.insertText(string, replacementRange: replacementRange) }
        let at = replacementRange.location == NSNotFound ? nil : replacementRange
        if at != nil { table.clearExtraCellCursors() } else if completeCellMacro(onTyping: text) { return }
        table.perform(.type(text: text, kinds: typingKinds), at: at)
    }

    override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned { caretOverlay.caret = nil }
        if resigned { hideCellCompletion() }
        if resigned { table?.editorDidResign() }
        return resigned
    }

    override func keyDown(with event: NSEvent) {
        if !hasMarkedText(), let selector = cellCompletionSelector(for: event), handleCellCompletionCommand(selector) { return }
        if !hasMarkedText(), let table, table.handleKey(event) { return }
        super.keyDown(with: event)
    }

    /// Clicking a chip opens its link, as in the note's text, and clicking a date stamp or a
    /// widget changes it.
    override func mouseDown(with event: NSEvent) {
        if !event.modifierFlags.contains(.control), event.clickCount == 1,
           let (index, _) = chip(at: convert(event.locationInWindow, from: nil)),
           let table, let cell = table.active, let link = table.link(in: cell, at: index) {
            return table.open(link)
        }
        if let table, table.handleCellObjectClick(at: table.convert(event.locationInWindow, from: nil), event: event) { return }
        if let table, table.handleImageCropClick(event, at: table.convert(event.locationInWindow, from: nil)) { return }
        // ⌘-click adds another cursor; a click without it goes back to one.
        if let table, event.modifierFlags.intersection([.shift, .command, .option, .control]) == [.command],
           table.activeImage == nil {
            return table.addCellCursor(with: event)
        }
        table?.clearExtraCellCursors()
        super.mouseDown(with: event)
    }

    /// Right-clicking a chip edits it; a date stamp has its own menu.
    override func menu(for event: NSEvent) -> NSMenu? {
        if let (index, _) = chip(at: convert(event.locationInWindow, from: nil)), let table, let cell = table.active {
            DispatchQueue.main.async { table.editChip(in: cell, at: index, isNew: false) }
            return nil
        }
        if let table, let stampMenu = table.stampMenu(at: table.convert(event.locationInWindow, from: nil)) { return stampMenu }
        // The table's own items: the image's, if the cell holds one, and the row's and column's.
        let tableMenu = table?.menu(for: event)
        if table?.activeImage != nil { return tableMenu }
        let menu = super.menu(for: event)
        // Format comes first, as it does in a note. Its items go to the first responder (this
        // editor), so they format the cell as their shortcuts do.
        if let menu {
            NoteTextView.putFormatMenu(isEditable ? MainMenu.contextFormatMenu(target: nil) : nil, atTopOf: menu,
                                       followedBy: isEditable ? [MainMenu.clearFormattingItem()] : [])
        }
        guard let menu, let tableMenu, !tableMenu.items.isEmpty else { return menu ?? tableMenu }
        menu.addItem(.separator())
        for item in tableMenu.items {
            tableMenu.removeItem(item)
            // This menu enables its items itself, so one the table turned off has no action.
            if !item.isEnabled, item.submenu == nil { item.action = nil }
            menu.addItem(item)
        }
        return menu
    }

    // An image's cell, being edited, is under the editor: ⌘ over the image's edges is for
    // cropping it, as it is in any other cell.

    override func mouseMoved(with event: NSEvent) {
        if let table, table.isCropping || table.applySpecialCursor(for: event) { return }
        super.mouseMoved(with: event)
    }

    override func cursorUpdate(with event: NSEvent) {
        if let table, table.isCropping || table.applySpecialCursor(for: event) { return }
        super.cursorUpdate(with: event)
    }

    override func flagsChanged(with event: NSEvent) {
        super.flagsChanged(with: event)
        table?.refreshCursor(modifiers: event.modifierFlags)
    }

    private weak var hoveredChip: NSTextAttachment?

    /// Shows the chip (or date stamp) under the pointer (the table tracks it) as hovered.
    func setHoveredChip(_ attachment: NSTextAttachment?) {
        guard attachment !== hoveredChip else { return }
        for (candidate, on) in [(hoveredChip, false), (attachment, true)] {
            guard let candidate else { continue }
            switch candidate.attachmentCell {
            case let cell as LinkChipCell: cell.isHovered = on
            case let cell as StampCell: cell.isHovered = on
            default: continue
            }
            if let index = textStorage?.location(of: candidate) {
                layoutManager?.invalidateDisplay(forCharacterRange: NSRange(location: index, length: 1))
            }
        }
        hoveredChip = attachment
    }

    override func doCommand(by selector: Selector) {
        guard let table, !hasMarkedText() else { return super.doCommand(by: selector) }
        if handleCellCompletionCommand(selector) { return }
        if table.hasExtraCursors, table.handleCellCursorCommand(selector) { return }
        switch selector {
        case #selector(insertNewline(_:)), #selector(insertNewlineIgnoringFieldEditor(_:)):
            table.navigate(.down, via: .returnKey)
        case #selector(insertTab(_:)), #selector(insertTabIgnoringFieldEditor(_:)):
            table.navigate(.right, via: .tab)
        case #selector(insertBacktab(_:)):
            table.navigate(.left, via: .tab)
        case #selector(insertLineBreak(_:)), #selector(insertParagraphSeparator(_:)):
            break
        case #selector(cancelOperation(_:)), #selector(complete(_:)):
            table.textView?.selectTable(table)
        case _ where table.activeImage != nil && NSStringFromSelector(selector).hasPrefix("delete"):
            // Backspace, Delete and the like take out the cell's image.
            table.removeActiveImage()
        case _ where NSStringFromSelector(selector).hasPrefix("delete") && string.isEmpty && cellStyle == CellStyle()
            && table.content.rowCount == 1 && table.content.columnCount == 1:
            // A table that's down to one empty cell goes altogether.
            table.deleteTable(nil)
        case _ where TableView.deletions.contains(NSStringFromSelector(selector)):
            table.deleteAtCellCursors(NSStringFromSelector(selector))
        default:
            super.doCommand(by: selector)
        }
    }

    /// Select All, and typing that's being composed, go back to a single cursor.
    override func selectAll(_ sender: Any?) {
        table?.clearExtraCellCursors()
        super.selectAll(sender)
    }

    override func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
        table?.clearExtraCellCursors()
        super.setMarkedText(string, selectedRange: selectedRange, replacementRange: replacementRange)
    }

    // ⌥↑ and ⌥↓ are the note's Move Line Up and Down; in a cell they do what they do in any
    // text, moving to the start or end of the paragraph.
    @objc func moveLinesUp(_ sender: Any?) { moveToBeginningOfParagraph(sender) }
    @objc func moveLinesDown(_ sender: Any?) { moveToEndOfParagraph(sender) }

    override func paste(_ sender: Any?) {
        if let table, table.hasExtraCursors {
            if table.pasteAtCellCursors(from: .general) { return }
            table.clearExtraCellCursors()
        }
        // Images go in the cell in place of its text.
        if !TableClip.hasCells(NoteTextView.imagePasteboard), let table, let cell = table.active,
           table.pasteImages(from: NoteTextView.imagePasteboard, at: cell) { return }
        paste(from: .general)
    }

    override func pasteAsPlainText(_ sender: Any?) {
        guard let text = NSPasteboard.general.string(forType: .string) else { return }
        if let table, table.hasExtraCursors, table.pasteAtCellCursors(text: text) { return }
        paste(text: text)
    }

    override func pasteAsRichText(_ sender: Any?) { paste(sender) }

    /// Plain Paste: a cell's paste is plain already.
    @objc func pasteAsIs(_ sender: Any?) { pasteAsPlainText(sender) }

    /// Plain Copy: the cell's selected text, with line breaks as new lines and no objects.
    @objc func plainCopy(_ sender: Any?) {
        let text = (string as NSString).substring(with: selectedRange())
        guard !text.isEmpty else { return NSSound.beep() }
        NSPasteboard.general.clearContents()
        // shortcut: drops a cell's chips and stamps rather than spelling them out; upgrade if that's missed.
        NSPasteboard.general.setString(text.replacingOccurrences(of: "\u{2028}", with: "\n")
            .replacingOccurrences(of: "\u{FFFC}", with: ""), forType: .string)
    }

    // In a cell with an image, which has no text to select, the image is what's copied and deleted.

    override func copy(_ sender: Any?) {
        if let table, table.hasExtraCursors {
            if !table.copyAtCellCursors(to: .general) { NSSound.beep() }
            return
        }
        guard let table, let image = table.activeImage else { return super.copy(sender) }
        table.copyImage(image)
    }

    override func cut(_ sender: Any?) {
        if let table, table.hasExtraCursors { return table.cutAtCellCursors(to: .general) }
        guard let table else { return super.cut(sender) }
        guard let image = table.activeImage else {
            guard selectedRange().length > 0 else { return NSSound.beep() }
            copy(sender)
            table.perform(.deleteSelection, name: "Cut", alone: true)
            return
        }
        table.copyImage(image)
        table.removeActiveImage()
    }

    override func delete(_ sender: Any?) {
        guard let table else { return super.delete(sender) }
        if table.activeImage != nil { table.removeActiveImage() } else { table.perform(.deleteSelection, name: "Delete", alone: true) }
    }

    /// Cells copied from a table go into this one and on from it. Other text with tabs or line
    /// breaks fills cells, a row per line and a column per tab, starting at this one. Anything
    /// else goes into this cell's text as one line, keeping its bold and italic.
    func paste(from pboard: NSPasteboard) {
        guard let clip = TableClip.read(from: pboard) else { return NSSound.beep() }
        switch clip {
        case .cells(let cells) where cells.rowCount == 1 && cells.columnCount == 1:
            if let image = cells.image(row: 0, column: 0), let table, let cell = table.active {
                return table.putImages([image], at: cell, actionName: "Paste Image")
            }
            insertCellText(cells.attributedText(row: 0, column: 0))
        case .cells(let cells):
            if let table, let cell = table.active { table.pasteCells(cells, at: cell) }
        case .text(let text, let plain):
            if let grid = TableView.grid(from: text), let table, let cell = table.active {
                table.pasteCells(grid, at: cell)
            } else if plain || Self.chipping(Self.singleLine(text.string)).containsAttachments {
                // An address on its own, and links (which come as Markdown), become chips, as
                // they do in a note. Like `TableContent.setPasted`, that leaves bold and italic behind.
                insertPlain(Self.singleLine(text.string))
            } else {
                insertCellText(Self.singleLine(text))
            }
        }
    }

    /// Plain text with tabs or line breaks fills cells; anything else goes into this cell's text
    /// as one line, picking up the current bold and italic like typing would.
    func paste(text: String) {
        if let grid = TableView.grid(from: text), let table, let cell = table.active {
            table.pasteCells(grid, at: cell)
        } else {
            insertPlain(Self.singleLine(text))
        }
    }

    /// Pastes one line of plain text, in which an address on its own, links, stamps and a checkbox are read.
    private func insertPlain(_ text: String) {
        table?.perform(.paste(text: text, plain: false), name: "Paste", alone: true)
        if let table { table.lookUpMissing(in: table.content.allLinks) }
    }

    /// Inserts text with its own formatting flags (and no others) in place of the selection.
    func insertCellText(_ text: NSAttributedString) {
        table?.perform(.pasteNote(note: NoteTextView.noteJSON(text)), name: "Paste", alone: true)
    }

    static func singleLine(_ text: String) -> String {
        text.components(separatedBy: .newlines).map { $0.replacingOccurrences(of: "\t", with: " ") }
            .filter { !$0.isEmpty }.joined(separator: " ")
    }

    /// The same, keeping the text's formatting.
    static func singleLine(_ text: NSAttributedString) -> NSAttributedString {
        let ns = text.string as NSString
        let out = NSMutableAttributedString()
        var start = 0
        for i in 0...ns.length {
            let isBreak = i < ns.length && Unicode.Scalar(ns.character(at: i)).map { CharacterSet.newlines.contains($0) } == true
            guard i == ns.length || isBreak else { continue }
            if i > start {
                if out.length > 0 { out.append(NSAttributedString(string: " ")) }
                out.append(text.attributedSubstring(from: NSRange(location: start, length: i - start)))
            }
            start = i + 1
        }
        out.mutableString.replaceOccurrences(of: "\t", with: " ", options: [.literal], range: NSRange(location: 0, length: out.length))
        return out
    }

    // Copying (or dragging) text out of a cell takes its formatting along: back into a table,
    // into a note, or into another app as rich text.
    override var writablePasteboardTypes: [NSPasteboard.PasteboardType] {
        [TableClip.type, NoteDocument.noteFragmentType, .rtf, .string]
    }

    override func writeSelection(to pboard: NSPasteboard, type: NSPasteboard.PasteboardType) -> Bool {
        guard let textStorage, selectedRange().length > 0 else { return false }
        let selection = textStorage.attributedSubstring(from: selectedRange())
        return TableClip.write(TableContent(cells: [[selection.string]], formatting: [[CellFormatting(of: selection)]]),
                               to: pboard, type: type, fontSize: fonts.regular.pointSize)
    }

    override var readablePasteboardTypes: [NSPasteboard.PasteboardType] { TableClip.readableTypes }

    /// A drop goes into this cell's text as one line.
    override func readSelection(from pboard: NSPasteboard, type: NSPasteboard.PasteboardType) -> Bool {
        guard let clip = TableClip.read(from: pboard, types: [type]) else { return false }
        switch clip {
        case .cells(let cells):
            let text = NSMutableAttributedString()
            for row in 0..<cells.rowCount {
                for column in 0..<cells.columnCount {
                    if text.length > 0 { text.append(NSAttributedString(string: " ")) }
                    text.append(cells.attributedText(row: row, column: column))
                }
            }
            insertCellText(Self.singleLine(text))
        case .text(let text, _):
            insertCellText(Self.singleLine(text))
        }
        return true
    }
}
