import AppKit

/// Others' cursors and selections in a note, in their colors, with a name flag above each cursor that
/// fades a couple of seconds after it stops moving (spec, "Live editing").
final class RemoteCursorsView: NSView {
    struct Cursor: Equatable {
        let id: String
        let color: NSColor
        let label: String
        /// In the text as shown.
        var ranges: [NSRange]
        var movedAt: Date
    }

    weak var textView: NSTextView?
    var cursors: [Cursor] = [] {
        didSet {
            guard cursors != oldValue else { return }
            needsDisplay = true
            // Redraws once the flags have had their time, so they go.
            fade?.invalidate()
            if !cursors.isEmpty {
                fade = Timer.scheduledTimer(withTimeInterval: Self.flagTime + 0.1, repeats: false) { [weak self] _ in self?.needsDisplay = true }
            }
        }
    }
    private var fade: Timer?
    static let flagTime: TimeInterval = 2.5

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        guard let textView, let layoutManager = textView.layoutManager, let container = textView.textContainer,
              let length = textView.textStorage?.length else { return }
        let origin = textView.textContainerOrigin
        for cursor in cursors {
            var flagAt: NSRect?
            for range in cursor.ranges {
                let start = min(range.location, length), end = min(NSMaxRange(range), length)
                if end > start {
                    cursor.color.withAlphaComponent(0.22).setFill()
                    let glyphs = layoutManager.glyphRange(forCharacterRange: NSRange(location: start, length: end - start), actualCharacterRange: nil)
                    layoutManager.enumerateEnclosingRects(forGlyphRange: glyphs, withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0),
                                                          in: container) { rect, _ in rect.offsetBy(dx: origin.x, dy: origin.y).fill() }
                }
                let caret = caretRect(at: end, layoutManager, container, length).offsetBy(dx: origin.x, dy: origin.y)
                cursor.color.setFill()
                caret.fill()
                if flagAt == nil { flagAt = caret }
            }
            if let caret = flagAt, Date().timeIntervalSince(cursor.movedAt) < Self.flagTime { drawFlag(cursor, above: caret) }
        }
    }

    func caretRect(at index: Int, _ layoutManager: NSLayoutManager, _ container: NSTextContainer, _ length: Int) -> NSRect {
        if length == 0 || (index >= length && !layoutManager.extraLineFragmentRect.isEmpty) {
            let line = layoutManager.extraLineFragmentRect
            return NSRect(x: layoutManager.extraLineFragmentUsedRect.minX, y: line.minY, width: 2, height: max(line.height, 14))
        }
        let glyph = layoutManager.glyphIndexForCharacter(at: min(index, length - 1))
        let line = layoutManager.lineFragmentUsedRect(forGlyphAt: glyph, effectiveRange: nil)
        // A glyph's location is from its line fragment's start, not from where its used part starts (after a list's indent).
        let x = index >= length ? layoutManager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).maxX
                                : layoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil).minX + layoutManager.location(forGlyphAt: glyph).x
        return NSRect(x: x - 1, y: line.minY, width: 2, height: line.height)
    }

    private func drawFlag(_ cursor: Cursor, above caret: NSRect) {
        let text = NSAttributedString(string: cursor.label, attributes: [.font: NSFont.systemFont(ofSize: 10, weight: .semibold),
                                                                        .foregroundColor: NSColor.white])
        let size = text.size()
        var flag = NSRect(x: caret.minX, y: caret.minY - size.height - 3, width: ceil(size.width) + 8, height: ceil(size.height) + 2)
        if flag.minY < bounds.minY { flag.origin.y = caret.maxY + 1 }
        flag.origin.x = min(flag.minX, bounds.maxX - flag.width)
        cursor.color.setFill()
        NSBezierPath(roundedRect: flag, xRadius: 3, yRadius: 3).fill()
        text.draw(at: NSPoint(x: flag.minX + 4, y: flag.minY + 1))
    }
}

extension NoteTextView {
    /// The view others' cursors are drawn in, made the first time it's needed.
    var remoteCursorsView: RemoteCursorsView {
        if let view = subviews.lazy.compactMap({ $0 as? RemoteCursorsView }).first { return view }
        let view = RemoteCursorsView(frame: bounds)
        view.autoresizingMask = [.width, .height]
        view.textView = self
        addSubview(view)
        return view
    }
}
