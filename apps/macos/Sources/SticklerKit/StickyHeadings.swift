import AppKit
import SticklerCore

/// A heading stuck to the top of the note while some of its section is still showing.
struct StickyHeading {
    let paragraph: NSRange
    /// Where the heading's lines are laid out, in view coordinates, less the spacing around them.
    let natural: NSRect
    /// Where it's drawn instead: the full width of the view, at its stuck height.
    let rect: NSRect
    /// How far down from its own place it's drawn.
    var offset: CGFloat { rect.minY - natural.minY }
}

extension NoteTextView {
    /// The heading level of `para` (0 for anything else, code included).
    func headingLevel(_ para: NSRange) -> Int {
        guard para.length > 0, ownedStorage.attribute(.stCodeBlock, at: para.location, effectiveRange: nil) == nil else { return 0 }
        return HeadingParser.level(ns, LineParser.parse(ownedStorage, paragraphRange: para))
    }

    /// The lines of `para`, in view coordinates, without the paragraph's spacing above and below.
    func headingBand(_ para: NSRange) -> NSRect? {
        let lm = noteLayoutManager
        let glyphs = lm.glyphRange(forCharacterRange: para, actualCharacterRange: nil)
        var rect = NSRect.null
        lm.enumerateLineFragments(forGlyphRange: glyphs) { line, _, _, _, _ in
            if line.height > 0 { rect = rect.union(line) }
        }
        guard !rect.isNull else { return nil }
        if let style = ownedStorage.attribute(.paragraphStyle, at: para.location, effectiveRange: nil) as? NSParagraphStyle {
            // TextKit leaves out the spacing before the note's first paragraph.
            let before = para.location > 0 ? style.paragraphSpacingBefore : 0
            rect.origin.y += before
            rect.size.height -= before + style.paragraphSpacing
        }
        return rect.offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    /// The bottom of the last line showing in `section`, in view coordinates.
    private func bottom(of section: NSRange, folded: [NSRange]) -> CGFloat {
        var last = NSMaxRange(section) - 1
        if let hidden = folded.first(where: { NSLocationInRange(last, $0) }) { last = max(0, hidden.location - 1) }
        let lm = noteLayoutManager
        let line = lm.lineFragmentRect(forGlyphAt: lm.glyphIndexForCharacter(at: last), effectiveRange: nil)
        return line.maxY + textContainerOrigin.y
    }

    /// The headings stuck to the top of the visible text, outermost first: each heading whose
    /// line has scrolled up under the ones above it, while some of its open section still shows.
    /// A heading whose section is ending is pushed up out of the way, with the ones inside it.
    func stickyHeadings() -> [StickyHeading] {
        guard stickyHeadingsEnabled, ownedStorage.length > 0, enclosingScrollView != nil,
              let container = textContainer else { return [] }
        let lm = noteLayoutManager
        let top = visibleRect.minY + stickyInset
        let folded = foldedRanges
        func shown(_ location: Int) -> Bool { !folded.contains { NSLocationInRange(location, $0) } }

        let glyph = lm.glyphIndex(for: NSPoint(x: 0, y: max(0, top - textContainerOrigin.y)), in: container)
        let first = ns.paragraphRange(for: NSRange(location: min(lm.characterIndexForGlyph(at: glyph), ns.length - 1), length: 0))

        // The headings the top line is inside, from the outermost.
        var ancestors: [NSRange] = []
        var minLevel = HeadingParser.maxLevel + 1
        var para = first
        while minLevel > 1 {
            let level = shown(para.location) ? headingLevel(para) : 0
            if level > 0, level < minLevel {
                ancestors.insert(para, at: 0)
                minLevel = level
            }
            guard para.location > 0 else { break }
            para = ns.paragraphRange(for: NSRange(location: para.location - 1, length: 0))
        }

        var stack: [(paragraph: NSRange, level: Int, band: NSRect, bottom: CGFloat)] = []
        var height: CGFloat { stack.reduce(0) { $0 + $1.band.height } }
        /// Adds `para` to the stack if it's a heading under it; false once headings are below it.
        func consider(_ para: NSRange) -> Bool {
            let level = headingLevel(para)
            guard level > 0, !isCollapsed(para), let band = headingBand(para),
                  let section = FoldParser.hiddenRange(ofParagraph: para, in: ownedStorage) else { return true }
            let kept = stack.filter { $0.level < level }
            guard band.minY < top + kept.reduce(0, { $0 + $1.band.height }) else { return false }
            stack = kept + [(para, level, band, bottom(of: section, folded: folded))]
            return true
        }
        for para in ancestors { _ = consider(para) }
        // Headings just below the top that have scrolled up under the stack.
        var next = NSMaxRange(first)
        while next < ns.length {
            if let hidden = folded.first(where: { NSLocationInRange(next, $0) }) { next = NSMaxRange(hidden); continue }
            let para = ns.paragraphRange(for: NSRange(location: next, length: 0))
            next = NSMaxRange(para)
            let line = lm.lineFragmentRect(forGlyphAt: lm.glyphIndexForCharacter(at: para.location), effectiveRange: nil)
            guard line.minY + textContainerOrigin.y < top + height, consider(para) else { break }
        }

        var result: [StickyHeading] = []
        var limit = top
        for entry in stack {
            let y = min(limit, entry.bottom - entry.band.height)
            limit = y + entry.band.height
            guard y > entry.band.minY, limit > top else { continue }
            result.append(StickyHeading(paragraph: entry.paragraph, natural: entry.band,
                                        rect: NSRect(x: bounds.minX, y: y, width: bounds.width, height: entry.band.height)))
        }
        return result
    }

    /// The stuck heading under `point`, drawn over whatever's beneath it.
    func stickyHeading(at point: NSPoint) -> StickyHeading? {
        stickyHeadingView.headings.first { $0.rect.contains(point) }
    }

    /// The chevron of a stuck heading, where it's drawn.
    func stickyChevronRect(_ heading: StickyHeading) -> NSRect? {
        chevronRect(forParagraph: heading.paragraph)?.offsetBy(dx: 0, dy: heading.offset)
    }

    /// The stuck heading whose chevron is under `point`, generously sized for clicking.
    func stickyChevron(at point: NSPoint) -> StickyHeading? {
        guard let heading = stickyHeading(at: point),
              stickyChevronRect(heading)?.insetBy(dx: -4, dy: -4).contains(point) == true else { return nil }
        return heading
    }

    /// Folds or unfolds a stuck heading, scrolling so it stays where it is in the window.
    func toggleStickyFold(_ heading: StickyHeading, recursive: Bool) {
        let fromTop = heading.rect.minY - visibleRect.minY
        toggleFold(atParagraph: heading.paragraph.location, recursive: recursive)
        noteLayoutManager.ensureLayout(forCharacterRange: NSRange(location: 0, length: NSMaxRange(heading.paragraph)))
        guard let band = headingBand(heading.paragraph) else { return }
        scroll(NSPoint(x: visibleRect.minX, y: band.minY - fromTop))
        stickyHeadingView.refresh()
    }
}

/// Draws the stuck headings over the text, each on the note's own color so the text scrolling
/// under it doesn't show through. Clicks reach the text view, which handles them.
final class StickyHeadingView: NSView {
    weak var textView: NoteTextView?
    private(set) var headings: [StickyHeading] = []
    private var refreshScheduled = false

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// Where the stuck headings are drawn.
    var area: NSRect { headings.reduce(NSRect.null) { $0.union($1.rect) } }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        NotificationCenter.default.removeObserver(self, name: NSView.boundsDidChangeNotification, object: nil)
        guard let clip = textView?.enclosingScrollView?.contentView else { return }
        clip.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(scrolled), name: NSView.boundsDidChangeNotification, object: clip)
    }

    @objc private func scrolled() { refresh() }

    /// Redraws the stuck headings as they are (the text under them changed).
    func redraw() {
        let area = area
        if !area.isNull { setNeedsDisplay(area) }
    }

    func refresh() {
        guard let textView else { return }
        let old = area
        headings = textView.stickyHeadings()
        let new = area
        if !old.isNull || !new.isNull { setNeedsDisplay(old.union(new)) }
        // Frozen table rows stick below the headings, so they move when the headings do.
        if old != new { textView.tableViews.values.forEach { $0.updateStickiness() } }
    }

    /// Refreshes once the current pass of layout is over.
    func refreshSoon() {
        guard !refreshScheduled else { return }
        refreshScheduled = true
        DispatchQueue.main.async { [weak self] in
            self?.refreshScheduled = false
            self?.refresh()
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let textView, !headings.isEmpty else { return }
        let lm = textView.noteLayoutManager
        let paper = textView.window?.backgroundColor ?? .textBackgroundColor
        let chevrons = Set(textView.shownChevronParagraphs().map(\.location))
        // Innermost first, so a heading being pushed up slides under the ones above it.
        for heading in headings.reversed() where heading.rect.intersects(dirtyRect) {
            NSGraphicsContext.saveGraphicsState()
            heading.rect.clip()
            paper.setFill()
            heading.rect.fill()
            let glyphs = lm.glyphRange(forCharacterRange: heading.paragraph, actualCharacterRange: nil)
            let origin = NSPoint(x: textView.textContainerOrigin.x, y: textView.textContainerOrigin.y + heading.offset)
            lm.drawBackground(forGlyphRange: glyphs, at: origin)
            lm.drawGlyphs(forGlyphRange: glyphs, at: origin)
            if chevrons.contains(heading.paragraph.location), let rect = textView.stickyChevronRect(heading) {
                textView.drawChevron(heading.paragraph, in: rect)
            }
            NSGraphicsContext.restoreGraphicsState()
        }
    }
}
