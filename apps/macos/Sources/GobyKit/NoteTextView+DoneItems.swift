import AppKit
import GobyCore

/// The checked items in a checklist widget's Done.
extension NoteTextView {
    /// The checked item on the line at `point`'s height, by its paragraph.
    func doneItem(at point: NSPoint) -> LinePrefix? {
        guard let doneOf, doneOf.note.isEditable, ownedStorage.length > 0, let container = textContainer else { return nil }
        let p = NSPoint(x: max(0, point.x - textContainerOrigin.x), y: point.y - textContainerOrigin.y)
        let index = noteLayoutManager.characterIndex(for: p, in: container, fractionOfDistanceBetweenInsertionPoints: nil)
        guard index < ownedStorage.length else { return nil }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: index)
        guard prefix.marker == .checked, !doneOf.isContext(prefix) else { return nil }
        let glyphs = noteLayoutManager.glyphRange(forCharacterRange: prefix.paragraphRange, actualCharacterRange: nil)
        var band = NSRect.null
        noteLayoutManager.enumerateLineFragments(forGlyphRange: glyphs) { rect, _, _, _, _ in band = band.union(rect) }
        return !band.isNull && p.y >= band.minY && p.y < band.maxY ? prefix : nil
    }

    /// The ✕ that deletes the checked item on the line starting at `start`, at the right of
    /// its first line, in view coordinates.
    func doneItemDeleteRect(forParagraph start: Int) -> NSRect? {
        guard start < ownedStorage.length, let container = textContainer else { return nil }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: start)
        let lm = noteLayoutManager
        let glyph = lm.glyphIndexForCharacter(at: prefix.markerLocation)
        guard glyph < lm.numberOfGlyphs, let box = lm.markerRect(for: prefix) else { return nil }
        let line = lm.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil, withoutAdditionalLayout: true)
        let side = (style.checkboxDiameter * 0.8).rounded()
        return NSRect(x: line.maxX - container.lineFragmentPadding - side, y: (box.midY - side / 2).rounded(), width: side, height: side)
            .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    func setHoveredDoneItem(_ start: Int?) {
        guard start != hoveredDoneItem else { return }
        for old in [hoveredDoneItem, start].compactMap({ $0 }) {
            if let rect = doneItemDeleteRect(forParagraph: old) { chevronView.setNeedsDisplay(rect.insetBy(dx: -2, dy: -2)) }
        }
        hoveredDoneItem = start
    }

    /// Whether `point` is on the ✕ of the checked item under the pointer.
    func doneItemDelete(at point: NSPoint) -> Int? {
        guard let item = doneItem(at: point),
              let rect = doneItemDeleteRect(forParagraph: item.start), rect.insetBy(dx: -4, dy: -4).contains(point) else { return nil }
        return item.start
    }

    func drawDoneItemDelete(in dirtyRect: NSRect) {
        guard let start = hoveredDoneItem, start < ownedStorage.length,
              let rect = doneItemDeleteRect(forParagraph: start), rect.intersects(dirtyRect) else { return }
        let r = rect.insetBy(dx: rect.width * 0.22, dy: rect.height * 0.22)
        let cross = NSBezierPath()
        cross.move(to: NSPoint(x: r.minX, y: r.minY))
        cross.line(to: NSPoint(x: r.maxX, y: r.maxY))
        cross.move(to: NSPoint(x: r.minX, y: r.maxY))
        cross.line(to: NSPoint(x: r.maxX, y: r.minY))
        cross.lineWidth = 1.5
        cross.lineCapStyle = .round
        Theme.checkboxStroke.setStroke()
        cross.stroke()
    }
}
