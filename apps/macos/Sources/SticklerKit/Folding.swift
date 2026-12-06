import AppKit
import SticklerCore

extension NSAttributedString.Key {
    /// Display-only: on a collapsed line's last character, the room kept after it (as kerning)
    /// for the line's ellipsis. The value is a `CGFloat`.
    static let stEllipsisRoom = NSAttributedString.Key("app.stickler.ellipsisRoom")
    /// Persisted: the paragraph holding it is collapsed, hiding what's nested under it.
    /// Any character of a paragraph may carry it; it's applied to the whole paragraph.
    static let stCollapsed = NSAttributedString.Key("app.stickler.collapsed")
    /// Display-only: the character is hidden inside a collapsed section. Derived from
    /// `stCollapsed` and the text after every edit.
    static let stFolded = NSAttributedString.Key("app.stickler.folded")
}

/// Which paragraphs can be collapsed, and what collapsing them hides.
enum FoldParser {
    /// What collapsing the paragraph at `para` would hide, or nil when it has nothing under it.
    /// - A heading hides everything up to the next heading of the same or a higher level,
    ///   except blank lines just before it, which keep the sections apart.
    /// - Any other paragraph hides the lines straight after it that are indented deeper.
    static func hiddenRange(ofParagraph para: NSRange, in storage: NSAttributedString) -> NSRange? {
        let ns = storage.string as NSString
        let end = NSMaxRange(para)
        guard para.length > 0, end < ns.length,
              LineParser.isNewline(ns.character(at: end - 1)), !isCode(storage, para.location) else { return nil }
        let prefix = LineParser.parse(storage, paragraphRange: para)
        if isDoneHeader(prefix, in: storage) { return doneItems(after: para, base: prefix.indent, in: storage) }
        let level = HeadingParser.level(ns, prefix)
        var loc = end
        var last = end
        while loc < ns.length {
            let next = ns.paragraphRange(for: NSRange(location: loc, length: 0))
            guard next.length > 0 else { break }
            let line = LineParser.parse(storage, paragraphRange: next)
            if level > 0 {
                let nextLevel = isCode(storage, next.location) ? 0 : HeadingParser.level(ns, line)
                if nextLevel > 0, nextLevel <= level { break }
                if !isBlank(ns, line) { last = NSMaxRange(next) }
            } else {
                guard line.indent > prefix.indent else { break }
                last = NSMaxRange(next)
            }
            loc = NSMaxRange(next)
        }
        return last > end ? NSRange(location: end, length: last - end) : nil
    }

    static func isDoneHeader(_ prefix: LinePrefix, in storage: NSAttributedString) -> Bool {
        prefix.marker == nil && prefix.contentRange.length == 1
            && storage.attribute(.attachment, at: prefix.contentStart, effectiveRange: nil) is DoneAttachment
    }

    /// A Done section's items: the lines after its header that belong to its checklist group.
    private static func doneItems(after header: NSRange, base: Int, in storage: NSAttributedString) -> NSRange? {
        let ns = storage.string as NSString
        let end = NSMaxRange(header)
        var loc = end
        while loc < ns.length {
            let next = ns.paragraphRange(for: NSRange(location: loc, length: 0))
            guard next.length > 0, !isCode(storage, next.location) else { break }
            let line = LineParser.parse(storage, paragraphRange: next)
            if line.marker?.isCheckbox == true || isDoneHeader(line, in: storage) {
                guard line.indent >= base else { break }
            } else if line.indent <= base || isBlank(ns, line) {
                break
            }
            loc = NSMaxRange(next)
        }
        return loc > end ? NSRange(location: end, length: loc - end) : nil
    }

    static func isBlank(_ ns: NSString, _ line: LinePrefix) -> Bool {
        line.marker == nil && ns.substring(with: line.contentRange).trimmingCharacters(in: .whitespaces).isEmpty
    }

    private static func isCode(_ storage: NSAttributedString, _ location: Int) -> Bool {
        storage.attribute(.stCodeBlock, at: location, effectiveRange: nil) != nil
    }

    /// Every collapsed paragraph that has something to hide, with what it hides.
    static func sections(in storage: NSAttributedString) -> [(paragraph: NSRange, hidden: NSRange)] {
        let ns = storage.string as NSString
        var result: [(NSRange, NSRange)] = []
        var lastStart = -1
        storage.enumerateAttribute(.stCollapsed, in: NSRange(location: 0, length: storage.length), options: []) { value, range, _ in
            guard value != nil else { return }
            for para in ns.paragraphs(in: range) {
                if para.location != lastStart, let hidden = hiddenRange(ofParagraph: para, in: storage) {
                    result.append((para, hidden))
                }
                lastStart = para.location
            }
        }
        return result
    }

    /// The hidden ranges of all collapsed sections, merged, in order.
    static func merged(_ ranges: [NSRange]) -> [NSRange] {
        var out: [NSRange] = []
        for r in ranges.sorted(by: { $0.location < $1.location }) {
            if let last = out.last, r.location <= NSMaxRange(last) {
                out[out.count - 1] = NSUnionRange(last, r)
            } else {
                out.append(r)
            }
        }
        return out
    }

    /// Whether a caret at `position` would sit inside `hidden`: anywhere from its start up to
    /// (not including) its end, or at its very end when that's the end of the text and the
    /// hidden text doesn't finish its line.
    static func hides(_ hidden: NSRange, caret position: Int, in ns: NSString) -> Bool {
        if position >= hidden.location, position < NSMaxRange(hidden) { return true }
        return position == NSMaxRange(hidden) && position == ns.length && hidden.length > 0
            && !LineParser.isNewline(ns.character(at: position - 1))
    }
}

extension NoteTextView {
    /// The hidden ranges currently laid out as hidden.
    var foldedRanges: [NSRange] { NoteDocument.spans(of: .stFolded, in: ownedStorage).map(\.range) }

    /// The paragraphs that are collapsed and have something under them, by start offset.
    /// Where the collapsed paragraphs start, in the note as it's saved.
    var collapsedParagraphs: [Int] {
        FoldParser.sections(in: ownedStorage).map { NoteDocument.expandedLocation($0.paragraph.location, in: ownedStorage) }
    }

    func isCollapsed(_ para: NSRange) -> Bool {
        var found = false
        ownedStorage.enumerateAttribute(.stCollapsed, in: para, options: []) { value, _, stop in
            if value != nil { found = true; stop.pointee = true }
        }
        return found
    }

    /// Re-derives what's hidden from the collapsed paragraphs and the text, dropping the
    /// collapsed flag from paragraphs that no longer have anything under them, and keeps room
    /// for each collapsed line's ellipsis.
    func refreshFolds() {
        refreshFoldedRanges()
        refreshEllipsisRooms()
    }

    /// Keeps room at the end of each collapsed line for its ellipsis, as kerning after the
    /// line's last character (as math answers do), so the line wraps with the ellipsis on it.
    func refreshEllipsisRooms() {
        let all = NSRange(location: 0, length: ownedStorage.length)
        var stale: [(NSRange, CGFloat)] = []
        ownedStorage.enumerateAttribute(.stEllipsisRoom, in: all, options: []) { value, range, _ in
            if let room = value as? CGFloat { stale.append((range, room)) }
        }
        var wanted: [(Int, CGFloat)] = []
        for section in ellipsisSections {
            let prefix = LineParser.parse(ownedStorage, paragraphRange: section.paragraph)
            let anchor = prefix.contentEnd - 1
            guard anchor >= section.paragraph.location,
                  ownedStorage.attribute(.stMathAnswerRoom, at: anchor, effectiveRange: nil) == nil else { continue }
            let font = ownedStorage.attribute(.font, at: anchor, effectiveRange: nil) as? NSFont ?? style.regular
            wanted.append((anchor, Self.ellipsisRoom(font)))
        }
        let current = Dictionary(stale.flatMap { range, room in (range.location..<NSMaxRange(range)).map { ($0, room) } },
                                 uniquingKeysWith: { a, _ in a })
        let wantedRooms = Dictionary(wanted, uniquingKeysWith: { a, _ in a })
        guard current != wantedRooms else { return }
        // Changed one at a time, only where they change: in one batch, the edit would run from
        // the first to the last, and TextKit would lay out everything between them again.
        let wasRestyling = isRestyling
        isRestyling = true
        for (location, _) in current where wantedRooms[location] == nil {
            ownedStorage.removeAttribute(.kern, range: NSRange(location: location, length: 1))
            ownedStorage.removeAttribute(.stEllipsisRoom, range: NSRange(location: location, length: 1))
        }
        for (location, room) in wantedRooms where current[location] != room {
            ownedStorage.addAttributes([.kern: room, .stEllipsisRoom: room], range: NSRange(location: location, length: 1))
        }
        isRestyling = wasRestyling
    }

    /// The room kept for an ellipsis: a gap, the ellipsis, and a gap for the caret after it.
    static func ellipsisRoom(_ font: NSFont) -> CGFloat {
        ellipsisGap(font) * 2 + ellipsisSize(font).width
    }

    static func ellipsisSize(_ font: NSFont) -> NSSize {
        NSSize(width: (font.pointSize * 1.45).rounded(), height: (font.pointSize * 0.8).rounded())
    }

    private func refreshFoldedRanges() {
        let ns = self.ns
        let all = NSRange(location: 0, length: ownedStorage.length)
        var stale: [NSRange] = []
        var lastStart = -1
        ownedStorage.enumerateAttribute(.stCollapsed, in: all, options: []) { value, range, _ in
            guard value != nil else { return }
            for para in ns.paragraphs(in: range) {
                if para.location != lastStart, FoldParser.hiddenRange(ofParagraph: para, in: ownedStorage) == nil {
                    stale.append(para)
                }
                lastStart = para.location
            }
        }
        // A collapsed line can have nothing under it for a moment: halfway through an undo,
        // which puts an edit back a piece at a time, or after an edit that leaves checklists
        // out of order, until they're put in order. It keeps its flag till then, so undoing
        // finds it as it was.
        if isChangingHistory || checklistTidyScheduled { stale.removeAll() }
        let desired = FoldParser.merged(FoldParser.sections(in: ownedStorage).map(\.hidden))
        let current = foldedRanges
        guard !stale.isEmpty || desired != current else { return }
        let wasRestyling = isRestyling
        isRestyling = true
        ownedStorage.beginEditing()
        for para in stale { ownedStorage.removeAttribute(.stCollapsed, range: para) }
        if desired != current {
            for r in current { ownedStorage.removeAttribute(.stFolded, range: r) }
            for r in desired { ownedStorage.addAttribute(.stFolded, value: true, range: r) }
        }
        ownedStorage.endEditing()
        isRestyling = wasRestyling
        guard desired != current, let layoutManager else { return }
        let changed = (current + desired).reduce(nil as NSRange?) { acc, r in acc.map { NSUnionRange($0, r) } ?? r }
        if let changed {
            // Hidden lines keep their place in the text, so glyphs and layout from the line
            // above (whose chevron changes) through the end are redone.
            let start = changed.location > 0 ? ns.paragraphRange(for: NSRange(location: changed.location - 1, length: 0)).location : 0
            let range = NSRange(location: start, length: ownedStorage.length - start)
            layoutManager.invalidateGlyphs(forCharacterRange: range, changeInLength: 0, actualCharacterRange: nil)
            layoutManager.invalidateLayout(forCharacterRange: range, actualCharacterRange: nil)
        }
        if let container = textContainer { layoutManager.ensureLayout(for: container) }
        needsDisplay = true
    }

    /// Collapses or expands the paragraph starting at `start`.
    /// With `recursive`, every collapsible paragraph under it is set the same way too.
    func toggleFold(atParagraph start: Int, recursive: Bool = false) {
        let para = ns.paragraphRange(for: NSRange(location: start, length: 0))
        guard let hidden = FoldParser.hiddenRange(ofParagraph: para, in: ownedStorage) else { return }
        var paragraphs = [para]
        if recursive {
            for inner in ns.paragraphs(in: hidden) {
                if FoldParser.hiddenRange(ofParagraph: inner, in: ownedStorage) != nil { paragraphs.append(inner) }
            }
        }
        setCollapsed(!isCollapsed(para), paragraphs)
    }

    /// Collapses or expands `paragraphs`; the first is the one acted on.
    func setCollapsed(_ collapsed: Bool, _ paragraphs: [NSRange]) {
        guard let para = paragraphs.first else { return }
        let wasRestyling = isRestyling
        isRestyling = true
        ownedStorage.beginEditing()
        for range in paragraphs {
            if collapsed {
                ownedStorage.addAttribute(.stCollapsed, value: true, range: range)
            } else {
                ownedStorage.removeAttribute(.stCollapsed, range: range)
            }
        }
        ownedStorage.endEditing()
        isRestyling = wasRestyling
        refreshFolds()
        if collapsed {
            // A caret or selection end that just got hidden moves up to the collapsed line.
            let contentEnd = LineParser.parse(ownedStorage, paragraphRange: para).contentEnd
            let sel = selectedRange()
            if foldedRanges.contains(where: { FoldParser.hides($0, caret: sel.location, in: ns) || FoldParser.hides($0, caret: NSMaxRange(sel), in: ns) }) {
                let start = min(sel.location, contentEnd)
                super.setSelectedRanges([NSValue(range: NSRange(location: start, length: contentEnd - start))],
                                        affinity: .downstream, stillSelecting: false)
            }
        }
        onFoldChange?()
    }

    /// The collapsed section whose line ends at `location` (its last character, before the line
    /// break), with what it hides. A Done section has its own header, with no ellipsis.
    func collapsedSection(endingAt location: Int) -> (paragraph: NSRange, hidden: NSRange)? {
        guard foldedRanges.count > 0 else { return nil }
        return FoldParser.sections(in: ownedStorage).first { section in
            let prefix = LineParser.parse(ownedStorage, paragraphRange: section.paragraph)
            return prefix.contentEnd == location && !FoldParser.isDoneHeader(prefix, in: ownedStorage)
                && !noteLayoutManager.isFolded(section.paragraph.location)
        }
    }

    /// Every collapsed line on show, with what it hides: the ones with an ellipsis.
    var ellipsisSections: [(paragraph: NSRange, hidden: NSRange)] {
        foldedRanges.compactMap { folded -> (NSRange, NSRange)? in
            guard folded.location > 0 else { return nil }
            let para = ns.paragraphRange(for: NSRange(location: folded.location - 1, length: 0))
            let prefix = LineParser.parse(ownedStorage, paragraphRange: para)
            guard !FoldParser.isDoneHeader(prefix, in: ownedStorage) else { return nil }
            return (para, folded)
        }
    }

    /// The ellipsis at the end of a collapsed line, standing in for what it hides, in view
    /// coordinates.
    func ellipsisRect(forParagraph para: NSRange) -> NSRect? {
        guard let container = textContainer else { return nil }
        let lm = noteLayoutManager
        let prefix = LineParser.parse(ownedStorage, paragraphRange: para)
        let glyph = lm.glyphIndexForCharacter(at: prefix.contentEnd)
        guard glyph < lm.numberOfGlyphs else { return nil }
        let line = lm.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil, withoutAdditionalLayout: true)
        guard line.height > 0 else { return nil }
        let at = lm.location(forGlyphAt: glyph)
        let font = ownedStorage.attribute(.font, at: max(prefix.contentEnd - 1, para.location), effectiveRange: nil) as? NSFont
            ?? style.regular
        let size = Self.ellipsisSize(font), width = size.width, height = size.height
        let centerY = line.minY + at.y - font.xHeight / 2
        // In the room kept for it after the line's text, when there is one.
        let room = prefix.contentEnd > para.location
            ? ownedStorage.attribute(.stEllipsisRoom, at: prefix.contentEnd - 1, effectiveRange: nil) as? CGFloat : nil
        var x = line.minX + at.x + Self.ellipsisGap(font) - (room ?? 0)
        // Kept inside the text's right edge.
        x = min(x, line.maxX - container.lineFragmentPadding - width)
        return NSRect(x: x, y: (centerY - height / 2).rounded(), width: width, height: height)
            .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    static func ellipsisGap(_ font: NSFont) -> CGFloat { (font.pointSize * 0.3).rounded() }

    /// Where the collapsed lines whose ellipsis the selection takes in start.
    var selectedEllipses: Set<Int> {
        guard selectedRanges.contains(where: { $0.rangeValue.length > 0 }), !foldedRanges.isEmpty else { return [] }
        return Set(ellipsisSections.filter(isEllipsisSelected).map(\.paragraph.location))
    }

    /// Whether the selection takes in the ellipsis, and so everything it stands for.
    func isEllipsisSelected(_ section: (paragraph: NSRange, hidden: NSRange)) -> Bool {
        let contentEnd = LineParser.parse(ownedStorage, paragraphRange: section.paragraph).contentEnd
        return selectedRanges.map(\.rangeValue).contains { r in
            r.length > 0 && r.location <= contentEnd && NSMaxRange(r) >= NSMaxRange(section.hidden)
        }
    }

    /// The ellipses, faint, in a faint capsule; one that's selected sits on the selection color.
    func drawEllipses(in dirtyRect: NSRect) {
        for section in ellipsisSections {
            guard let rect = ellipsisRect(forParagraph: section.paragraph), rect.intersects(dirtyRect) else { continue }
            let capsule = NSBezierPath(roundedRect: rect, xRadius: rect.height / 2, yRadius: rect.height / 2)
            if isEllipsisSelected(section) {
                let focused = window?.isKeyWindow == true && window?.firstResponder === self
                (focused ? NSColor.selectedTextBackgroundColor : NSColor.unemphasizedSelectedTextBackgroundColor).setFill()
            } else {
                Theme.text.withAlphaComponent(0.08).setFill()
            }
            capsule.fill()
            Theme.text.withAlphaComponent(0.45).setFill()
            let dot = max(2, (rect.height * 0.22).rounded())
            let spacing = (rect.width - dot * 3) / 4
            for i in 0..<3 {
                NSBezierPath(ovalIn: NSRect(x: rect.minX + spacing + CGFloat(i) * (dot + spacing), y: rect.midY - dot / 2,
                                            width: dot, height: dot)).fill()
            }
        }
    }

    /// The collapsed section whose ellipsis the caret is just past, if it is.
    var sectionPastEllipsis: (paragraph: NSRange, hidden: NSRange)? {
        guard caretPastEllipsis, selectedRanges.count == 1, !hasExtraCursors, selectedRange().length == 0 else { return nil }
        return collapsedSection(endingAt: selectedRange().location)
    }

    /// Puts the caret just past the ellipsis on `section`'s line: at the end of the line's
    /// text, drawn after the ellipsis.
    func placeCaretPastEllipsis(_ section: (paragraph: NSRange, hidden: NSRange)) {
        let contentEnd = LineParser.parse(ownedStorage, paragraphRange: section.paragraph).contentEnd
        isPlacingEllipsisCaret = true
        setSelectedRange(NSRange(location: contentEnd, length: 0))
        isPlacingEllipsisCaret = false
        caretPastEllipsis = true
        updateInsertionPointStateAndRestartTimer(true)
    }

    /// Back before the ellipsis, staying at the end of the line's text.
    func placeCaretBeforeEllipsis() {
        caretPastEllipsis = false
        updateInsertionPointStateAndRestartTimer(true)
    }

    /// Past the ellipsis is past what it hides: typing or deleting there opens the section up
    /// and carries on from the end of its last line. Returns whether it did.
    @discardableResult
    func openSectionPastEllipsis() -> Bool {
        guard let section = sectionPastEllipsis else { return false }
        openSection(section, caretAtEnd: true)
        return true
    }

    /// Opens `section`, putting the caret at the end of its last line or its first.
    func openSection(_ section: (paragraph: NSRange, hidden: NSRange), caretAtEnd: Bool) {
        let target: Int
        if caretAtEnd {
            let last = ns.paragraphRange(for: NSRange(location: NSMaxRange(section.hidden) - 1, length: 0))
            target = LineParser.parse(ownedStorage, paragraphRange: last).contentEnd
        } else {
            target = LineParser.parse(ownedStorage, paragraphRange: section.paragraph).contentEnd
        }
        setCollapsed(false, [section.paragraph])
        revealFolds(containing: [NSRange(location: target, length: 0)])
        setSelectedRange(NSRange(location: target, length: 0))
    }

    /// Expands every collapsed section that hides one of `ranges`' ends, outermost first, so
    /// whatever an edit just put there can be seen. Returns whether anything was expanded.
    @discardableResult
    func revealFolds(containing ranges: [NSRange]) -> Bool {
        var expanded = false
        for _ in 0..<32 {
            let sections = FoldParser.sections(in: ownedStorage)
            let ns = self.ns
            let hit = sections.first { section in
                ranges.contains { r in
                    FoldParser.hides(section.hidden, caret: r.location, in: ns)
                        || (r.length > 0 && FoldParser.hides(section.hidden, caret: NSMaxRange(r), in: ns))
                }
            }
            guard let hit else { break }
            let wasRestyling = isRestyling
            isRestyling = true
            ownedStorage.removeAttribute(.stCollapsed, range: hit.paragraph)
            isRestyling = wasRestyling
            expanded = true
        }
        if expanded {
            refreshFolds()
            onFoldChange?()
        }
        return expanded
    }

    /// Keeps the caret and selection ends out of hidden text. A caret moving forward into a
    /// hidden section skips to the line after it, and one moving back stops at the end of the
    /// collapsed line. A selection with an end inside one stretches to take it all in, and a
    /// selection wholly inside one (as from Find) expands it instead.
    func adjustingForFolds(_ ranges: [NSValue], from old: NSRange) -> [NSValue] {
        let folded = foldedRanges
        guard !folded.isEmpty else { return ranges }
        let ns = self.ns
        func section(_ p: Int) -> NSRange? { folded.first { FoldParser.hides($0, caret: p, in: ns) } }
        var result: [NSValue] = []
        var toReveal: [NSRange] = []
        for value in ranges {
            var r = value.rangeValue
            if r.length == 0 {
                if let hidden = section(r.location) {
                    let forward = r.location >= old.location
                    let after = NSMaxRange(hidden)
                    let canGoForward = !FoldParser.hides(hidden, caret: after, in: ns)
                    r.location = forward && canGoForward ? after : max(0, hidden.location - 1)
                }
            } else {
                let startHidden = section(r.location), endHidden = section(NSMaxRange(r))
                if let s = startHidden, let e = endHidden, s == e {
                    toReveal.append(r)
                } else {
                    var start = r.location, end = NSMaxRange(r)
                    if let s = startHidden { start = s.location }
                    if let e = endHidden { end = NSMaxRange(e) }
                    r = NSRange(location: start, length: end - start)
                }
            }
            result.append(NSValue(range: r))
        }
        if !toReveal.isEmpty { revealFolds(containing: toReveal) }
        return result
    }

    // MARK: Chevrons

    static let chevronSize: CGFloat = 9
    static let chevronGap: CGFloat = 4

    /// The chevron of the paragraph at `para`, in view coordinates, if it's laid out.
    func chevronRect(forParagraph para: NSRange) -> NSRect? {
        let prefix = LineParser.parse(ownedStorage, paragraphRange: para)
        let lm = noteLayoutManager
        let glyph = lm.glyphIndexForCharacter(at: prefix.markerLocation)
        guard glyph < lm.numberOfGlyphs else { return nil }
        let line = lm.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil, withoutAdditionalLayout: true)
        guard line.height > 0 else { return nil }
        let at = lm.location(forGlyphAt: glyph)
        let font = ownedStorage.attribute(.font, at: min(prefix.contentStart, ownedStorage.length - 1), effectiveRange: nil) as? NSFont
            ?? style.regular
        // The chevron is the same size at every text size, so it always fits in the margin.
        let size = Self.chevronSize
        var centerY = line.minY + at.y - font.capHeight / 2
        if doneBlock(at: para.location) != nil, let container = textContainer {
            // A Done header's label is smaller than the text: the chevron lines up with it.
            let cell = lm.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
            centerY = DoneCell.labelCenterY(inCell: cell, font: WidgetCell.font(at: prefix.contentStart, in: lm))
        }
        // Left of the marker, which, kept beside the text, is drawn a marker's width before it.
        var x = line.minX + at.x - size - Self.chevronGap - (prefix.marker != nil && prefix.markerLength == 0 ? style.markerWidth : 0)
        let depth = lm.threadDepth(ofParagraph: para)
        if depth > 0, let container = textContainer {
            // On a line with thread lines, the chevron sits on its own thread, the tip of the
            // downward one on the line.
            let shift = lm.indentShift(ofParagraphAt: para.location).threadOffset(level: depth)
            x = NoteLayoutManager.threadLineCenter(level: depth, shift: shift, lineStart: line.minX, container: container, style: style) - size / 2
        }
        return NSRect(x: x, y: (centerY - size / 2).rounded(), width: size, height: size)
            .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    /// Room kept clear of thread lines around a chevron.
    static let chevronPadding: CGFloat = 3

    /// The stretch of thread lines left out around the chevron of `para`, in view coordinates:
    /// the chevron and the same room above and below it. When its thread starts at that line,
    /// the gap reaches up to the top of the line, so none of the thread shows above it.
    func threadGap(forParagraph para: NSRange) -> NSRect? {
        guard let rect = chevronRect(forParagraph: para) else { return nil }
        let pad = Self.chevronPadding
        var gap = rect.insetBy(dx: -pad, dy: -pad)
        let lm = noteLayoutManager
        let depth = lm.threadDepth(ofParagraph: para)
        if depth > 0, para.location > 0 {
            // The line shown above (past anything collapsed) carries the thread on down to it.
            var above = para.location - 1
            if let hidden = foldedRanges.first(where: { NSLocationInRange(above, $0) }) { above = max(0, hidden.location - 1) }
            if lm.threadDepth(ofParagraph: ns.paragraphRange(for: NSRange(location: above, length: 0))) >= depth { return gap }
        }
        let glyph = noteLayoutManager.glyphIndexForCharacter(at: para.location)
        if glyph < noteLayoutManager.numberOfGlyphs {
            let top = noteLayoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil, withoutAdditionalLayout: true).minY
                + textContainerOrigin.y
            if top < gap.minY { gap = NSRect(x: gap.minX, y: top, width: gap.width, height: gap.maxY - top) }
        }
        return gap
    }

    /// The thread-line gaps of every chevron showing.
    var threadGaps: [NSRect] { shownChevronParagraphs().compactMap { threadGap(forParagraph: $0) } }

    /// The visible paragraph at `point`'s height, if it can be collapsed.
    func foldableParagraph(at point: NSPoint) -> NSRange? {
        guard ownedStorage.length > 0, let container = textContainer else { return nil }
        let p = NSPoint(x: max(point.x - textContainerOrigin.x, 0), y: point.y - textContainerOrigin.y)
        var index = noteLayoutManager.characterIndex(for: p, in: container, fractionOfDistanceBetweenInsertionPoints: nil)
        if let hidden = foldedRanges.first(where: { NSLocationInRange(index, $0) }) { index = max(0, hidden.location - 1) }
        let para = ns.paragraphRange(for: NSRange(location: min(index, ns.length), length: 0))
        guard FoldParser.hiddenRange(ofParagraph: para, in: ownedStorage) != nil,
              let first = chevronRect(forParagraph: para) else { return nil }
        // The whole height of the paragraph's lines counts, from the left edge of the view.
        let glyphs = noteLayoutManager.glyphRange(forCharacterRange: para, actualCharacterRange: nil)
        var lines = NSRect.null
        noteLayoutManager.enumerateLineFragments(forGlyphRange: glyphs) { rect, _, _, _, _ in lines = lines.union(rect) }
        let band = lines.isNull ? first : lines.offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
        return point.y >= min(band.minY, first.minY) && point.y < max(band.maxY, first.maxY) ? para : nil
    }

    /// The chevron under `point`, generously sized for clicking.
    func chevronParagraph(at point: NSPoint) -> NSRange? {
        guard let para = foldableParagraph(at: point), let rect = chevronRect(forParagraph: para) else { return nil }
        return rect.insetBy(dx: -4, dy: -4).contains(point) ? para : nil
    }

    /// Chevrons beside collapsed paragraphs (pointing right) and beside the one under the
    /// pointer (pointing down when it's open).
    func drawChevrons(in dirtyRect: NSRect) {
        for para in shownChevronParagraphs() {
            guard let rect = chevronRect(forParagraph: para), rect.intersects(dirtyRect) else { continue }
            drawChevron(para, in: rect)
        }
    }

    /// The paragraphs whose chevrons show: collapsed ones, the one under the pointer, and the
    /// header of the Done section under the pointer.
    func shownChevronParagraphs() -> [NSRange] {
        guard ownedStorage.length > 0 else { return [] }
        let folded = foldedRanges
        var paragraphs = FoldParser.sections(in: ownedStorage).map(\.paragraph)
            .filter { para in !folded.contains { NSLocationInRange(para.location, $0) } }
        if let hovered = hoveredFold, NSMaxRange(hovered) <= ns.length,
           FoldParser.hiddenRange(ofParagraph: hovered, in: ownedStorage) != nil,
           !paragraphs.contains(where: { $0.location == hovered.location }) {
            paragraphs.append(hovered)
        }
        // A Done section's chevron shows only while the pointer is over the section.
        paragraphs.removeAll { doneBlock(at: $0.location) != nil }
        if let hovered = hoveredDone,
           let header = doneSections.first(where: { doneBlock(at: $0.header) === hovered }) {
            paragraphs.append(ns.paragraphRange(for: NSRange(location: header.header, length: 0)))
        }
        return paragraphs
    }

    func drawChevron(_ para: NSRange, in rect: NSRect) {
        do {
            let collapsed = isCollapsed(para)
            let path = NSBezierPath()
            let r = rect.insetBy(dx: rect.width * 0.14, dy: rect.height * 0.14)
            if collapsed {
                path.move(to: NSPoint(x: r.minX + r.width * 0.25, y: r.minY))
                path.line(to: NSPoint(x: r.maxX - r.width * 0.1, y: r.midY))
                path.line(to: NSPoint(x: r.minX + r.width * 0.25, y: r.maxY))
            } else {
                path.move(to: NSPoint(x: r.minX, y: r.minY + r.height * 0.25))
                path.line(to: NSPoint(x: r.midX, y: r.maxY - r.height * 0.1))
                path.line(to: NSPoint(x: r.maxX, y: r.minY + r.height * 0.25))
            }
            path.lineWidth = 1.4
            path.lineCapStyle = .round
            path.lineJoinStyle = .round
            (collapsed ? Theme.checkboxStroke : Theme.codeDelimiter).setStroke()
            path.stroke()
        }
    }

    func setHoveredFold(_ para: NSRange?) {
        guard para != hoveredFold else { return }
        for old in [hoveredFold, para].compactMap({ $0 }) where NSMaxRange(old) <= ns.length {
            if let rect = threadGap(forParagraph: old) { setNeedsDisplay(rect.insetBy(dx: -2, dy: -2)) }
        }
        hoveredFold = para
        stickyHeadingView.redraw()
    }
}

extension NoteTextView {
    /// Expands any collapsed section the selection ended up inside after an edit.
    func revealFoldsAroundSelection() {
        if revealFolds(containing: selectedRanges.map(\.rangeValue)) { needsDisplay = true }
    }
}

/// Draws the chevrons over the text view. The text view clips its own drawing to the text
/// container, and the chevrons sit in the margin to its left. Clicks pass straight through.
final class FoldChevronView: NSView {
    weak var textView: NoteTextView?

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        textView?.drawChevrons(in: dirtyRect)
        textView?.drawDoneItemDelete(in: dirtyRect)
    }
}
