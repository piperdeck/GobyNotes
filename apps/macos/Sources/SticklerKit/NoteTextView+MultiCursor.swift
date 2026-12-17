import AppKit
import SticklerCore

/// One of several carets (or selections) typed at together. `anchor` is where a selection
/// started and `head` where it ends up, so extending it with Shift and an arrow moves the
/// right end.
struct TextCursor: Equatable {
    var anchor: Int
    var head: Int

    init(anchor: Int, head: Int) {
        self.anchor = anchor
        self.head = head
    }

    init(_ range: NSRange) {
        anchor = range.location
        head = NSMaxRange(range)
    }

    static func caret(_ location: Int) -> TextCursor { TextCursor(anchor: location, head: location) }

    var range: NSRange { NSRange(location: min(anchor, head), length: abs(head - anchor)) }

    /// A selection from the word (or paragraph) a drag started in to the one it's reached,
    /// its head at the far end of the second.
    init(spanning start: NSRange, _ reached: NSRange) {
        if reached.location < start.location {
            self.init(anchor: NSMaxRange(start), head: reached.location)
        } else {
            self.init(anchor: start.location, head: max(NSMaxRange(reached), NSMaxRange(start)))
        }
    }
}

extension NSAttributedString {
    /// What clicking `clickCount` times on the character at `index` selects: its word for a
    /// double-click, its paragraph (line break and all) for a triple-click.
    func clickUnit(at index: Int, clickCount: Int) -> NSRange {
        guard length > 0 else { return NSRange(location: 0, length: 0) }
        let index = min(max(index, 0), length - 1)
        if clickCount >= 3 { return (string as NSString).paragraphRange(for: NSRange(location: index, length: 0)) }
        return doubleClick(at: index)
    }
}

/// The kinds of change made at every cursor at once. Runs of typing (or of deleting) are
/// undone together, as NSTextView does for a single caret.
enum MultiEditKind {
    case typing, deleting, paste, cut, indent, outdent, surround, code, breakOut

    var actionName: String {
        switch self {
        case .typing: "Typing"
        case .deleting: "Delete"
        case .paste: "Paste"
        case .cut: "Cut"
        case .indent: "Indent"
        case .outdent: "Outdent"
        case .surround: "Typing"
        case .code: "Code"
        case .breakOut: "Break Out to New Note"
        }
    }

    var coalesces: Bool { self == .typing || self == .deleting }
}

/// Multi-cursor editing. The text view's own selection is the primary cursor (the one the
/// view scrolls to and takes bold and italic from); ⌘-click adds others, kept in
/// `extraCursors`. Typing, deleting, arrowing, pasting and copying act at all of them.
/// Clicking without ⌘, or Escape, goes back to a single cursor.
extension NoteTextView {
    var hasExtraCursors: Bool { !extraCursors.isEmpty }

    /// Every cursor in text order, and which of them is the primary one.
    func cursorsWithPrimary() -> (cursors: [TextCursor], primary: Int) {
        let native = selectedRanges.map(\.rangeValue)
        var tagged: [(TextCursor, Bool)] = []
        for (i, range) in native.enumerated() {
            var cursor = TextCursor(range)
            if i == 0, let anchor = primaryAnchor, range.length > 0, anchor == NSMaxRange(range) {
                cursor = TextCursor(anchor: anchor, head: range.location)
            }
            tagged.append((cursor, i == 0))
        }
        tagged += extraCursors.map { ($0, false) }
        tagged.sort { $0.0.range.location < $1.0.range.location }
        return (tagged.map(\.0), tagged.firstIndex { $0.1 } ?? 0)
    }

    /// Makes `cursors` the cursors, merging any that overlap or meet. The primary one becomes
    /// the text view's own selection.
    func setCursors(_ cursors: [TextCursor], primary: Int, scroll: Bool = false) {
        let length = ns.length
        var tagged = cursors.enumerated().map { i, c -> (TextCursor, Bool) in
            var c = TextCursor(anchor: min(max(c.anchor, 0), length), head: min(max(c.head, 0), length))
            if c.anchor == c.head { c = .caret(locationOutsideMarker(c.head)) }
            return (c, i == primary)
        }
        tagged.sort { $0.0.range.location < $1.0.range.location }
        var merged: [(TextCursor, Bool)] = []
        for (cursor, isPrimary) in tagged {
            if let (last, lastPrimary) = merged.last {
                let a = last.range, b = cursor.range
                if b.location < NSMaxRange(a) || b.location == a.location || (b.length == 0 && b.location == NSMaxRange(a)) {
                    let union = NSUnionRange(a, b)
                    var joined = TextCursor(union)
                    if (lastPrimary ? last : cursor).anchor > (lastPrimary ? last : cursor).head {
                        joined = TextCursor(anchor: NSMaxRange(union), head: union.location)
                    }
                    merged[merged.count - 1] = (joined, lastPrimary || isPrimary)
                    continue
                }
            }
            merged.append((cursor, isPrimary))
        }
        guard !merged.isEmpty else { return }
        let primaryIndex = merged.firstIndex { $0.1 } ?? merged.count - 1
        let main = merged[primaryIndex].0
        isDrivingCursors = true
        extraCursors = merged.enumerated().filter { $0.offset != primaryIndex }.map(\.element.0)
        primaryAnchor = main.anchor
        setSelectedRange(main.range)
        isDrivingCursors = false
        if scroll { scrollRangeToVisible(main.range) }
        refreshExtraCursorDisplay()
    }

    /// Goes back to just the primary cursor.
    func clearExtraCursors() {
        guard !extraCursors.isEmpty else { return }
        extraCursors = []
        refreshExtraCursorDisplay()
    }

    /// A caret can't sit in a line's indentation or list marker.
    private func locationOutsideMarker(_ location: Int) -> Int {
        guard location <= ns.length else { return ns.length }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: location)
        if prefix.length > 0, location >= prefix.start, location < prefix.contentStart { return prefix.contentStart }
        return location
    }

    // MARK: Adding cursors

    /// ⌘-click adds a cursor where it lands, in place of any selection it lands in; ⌘-drag
    /// adds a selection. ⌘-clicking one of several carets takes it away again.
    func addCursor(with event: NSEvent) {
        guard let window else { return }
        window.makeFirstResponder(self)
        if event.clickCount >= 2 { return addUnitCursor(with: event) }
        let start = characterIndexForInsertion(at: convert(event.locationInWindow, from: nil))
        let before = Self.removingSelection(at: start, from: cursorsWithPrimary())
        var head = start
        var dragged = false
        addCursor(TextCursor.caret(start), to: before)
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            if next.type == .leftMouseUp { break }
            autoscroll(with: next)
            head = characterIndexForInsertion(at: convert(next.locationInWindow, from: nil))
            dragged = dragged || head != start
            addCursor(TextCursor(anchor: start, head: head), to: before)
        }
        if !dragged, event.clickCount == 1 { toggleOffCursor(at: start, in: before) }
    }

    /// ⌘-double-click adds the word clicked on as a selection, and ⌘-triple-click the
    /// paragraph; dragging on adds whole words or paragraphs. The caret the click's first
    /// half added is taken into it.
    private func addUnitCursor(with event: NSEvent) {
        guard let window else { return }
        let clicks = event.clickCount
        let unit = { (point: NSPoint) in self.ownedStorage.clickUnit(at: self.characterIndex(under: point), clickCount: clicks) }
        let first = unit(convert(event.locationInWindow, from: nil))
        let before = cursorsWithPrimary()
        addCursor(TextCursor(first), to: before)
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            if next.type == .leftMouseUp { break }
            autoscroll(with: next)
            addCursor(TextCursor(spanning: first, unit(convert(next.locationInWindow, from: nil))), to: before)
        }
    }

    /// The character drawn under `point` (in view coordinates), or the nearest one.
    func characterIndex(under point: NSPoint) -> Int {
        guard let container = textContainer, noteLayoutManager.numberOfGlyphs > 0 else { return 0 }
        let p = NSPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        let glyph = noteLayoutManager.glyphIndex(for: p, in: container, fractionOfDistanceThroughGlyph: nil)
        return noteLayoutManager.characterIndexForGlyph(at: glyph)
    }

    /// `existing` without the selection that `location` lands in, if it lands in one.
    static func removingSelection(at location: Int, from existing: (cursors: [TextCursor], primary: Int))
        -> (cursors: [TextCursor], primary: Int) {
        guard let index = existing.cursors.firstIndex(where: {
            $0.range.length > 0 && location >= $0.range.location && location <= NSMaxRange($0.range)
        }) else { return existing }
        var rest = existing.cursors
        rest.remove(at: index)
        return (rest, existing.primary - (index < existing.primary ? 1 : 0))
    }

    /// Adds `cursor` to `existing` (as they were before the click), making it the primary one.
    func addCursor(_ cursor: TextCursor, to existing: (cursors: [TextCursor], primary: Int)) {
        setCursors(existing.cursors + [cursor], primary: existing.cursors.count)
    }

    /// A ⌘-click on a caret that was already there, when there are others, removes it.
    func toggleOffCursor(at location: Int, in existing: (cursors: [TextCursor], primary: Int)) {
        let target = locationOutsideMarker(location)
        guard existing.cursors.count > 1,
              let index = existing.cursors.firstIndex(where: { $0.range == NSRange(location: target, length: 0) })
        else { return }
        var rest = existing.cursors
        rest.remove(at: index)
        let primary = index == existing.primary ? rest.count - 1
                                                : existing.primary - (index < existing.primary ? 1 : 0)
        setCursors(rest, primary: primary)
    }

    // MARK: Keeping cursors in place

    /// Called for every change to the text's characters. Extra cursors follow changes made
    /// elsewhere (by a widget, say), and a run of typing ends.
    func textDidChangeUnderCursors(editedRange: NSRange, delta: Int) {
        guard !isEditingAtCursors else { return }
        guard !extraCursors.isEmpty else { return }
        let oldEnd = NSMaxRange(editedRange) - delta
        func map(_ p: Int) -> Int {
            if p >= oldEnd { return p + delta }
            if p > editedRange.location { return min(p, NSMaxRange(editedRange)) }
            return p
        }
        extraCursors = extraCursors.map { TextCursor(anchor: map($0.anchor), head: map($0.head)) }
        primaryAnchor = primaryAnchor.map(map)
        // The text view puts its own selection right after the change; that mustn't drop the others.
        isFollowingEdit = true
        DispatchQueue.main.async { [weak self] in
            self?.isFollowingEdit = false
            self?.refreshExtraCursorDisplay()
        }
    }

    // MARK: Drawing

    /// Highlights the extra selections and has their carets drawn.
    func refreshExtraCursorDisplay() {
        guard let layout = layoutManager else { return }
        let whole = NSRange(location: 0, length: ownedStorage.length)
        if hasExtraHighlights {
            layout.removeTemporaryAttribute(.backgroundColor, forCharacterRange: whole)
            hasExtraHighlights = false
        }
        let emphasized = window?.isKeyWindow == true && window?.firstResponder === self
        let color = emphasized ? NSColor.selectedTextBackgroundColor : NSColor.unemphasizedSelectedTextBackgroundColor
        for cursor in extraCursors where cursor.range.length > 0 && NSMaxRange(cursor.range) <= whole.length {
            layout.addTemporaryAttribute(.backgroundColor, value: color, forCharacterRange: cursor.range)
            hasExtraHighlights = true
        }
        extraHighlightsEmphasized = emphasized
        extraCaretsView.rects = extraCursors.filter { $0.range.length == 0 && $0.head <= ns.length }
                                            .map { extraCaretRect(at: $0.head) }
    }

    /// Selections go grey, like the main one, while the note isn't being typed in.
    func refreshExtraHighlightEmphasis() {
        let emphasized = window?.isKeyWindow == true && window?.firstResponder === self
        if hasExtraHighlights, emphasized != extraHighlightsEmphasized { refreshExtraCursorDisplay() }
    }

    /// Where a caret at `index` is drawn: just where the text view would draw its own caret
    /// there, the same height, centred on the nearest whole point so it's as crisp.
    func extraCaretRect(at index: Int) -> NSRect {
        guard let layout = layoutManager, let container = textContainer else { return .zero }
        let width = max(1, lastCaretWidth)
        let caret = NSRange(location: min(index, ns.length), length: 0)
        var count = 0
        guard let rects = layout.rectArray(forCharacterRange: caret, withinSelectedCharacterRange: caret,
                                           in: container, rectCount: &count), count > 0 else { return .zero }
        let rect = rects[0]
        return NSRect(x: (rect.minX + textContainerOrigin.x).rounded() - width / 2, y: rect.minY + textContainerOrigin.y,
                      width: width, height: rect.height)
    }

    // MARK: Commands

    /// Handles a key command at every cursor. Returns false to let the text view handle it
    /// (after going back to a single cursor, for anything that wouldn't make sense at several).
    func handleMultiCursorCommand(_ selector: Selector) -> Bool {
        let name = NSStringFromSelector(selector)
        switch selector {
        case #selector(cancelOperation(_:)), #selector(complete(_:)):
            clearExtraCursors()
            return true
        case #selector(deleteBackward(_:)), #selector(deleteBackwardByDecomposingPreviousCharacter(_:)):
            if !perform(.backspace) { NSSound.beep() }
            return true
        case #selector(deleteForward(_:)):
            if !perform(.delete) { NSSound.beep() }
            return true
        case #selector(deleteWordBackward(_:)):
            perform(.deleteWordBackward, name: "Delete")
            return true
        case #selector(deleteWordForward(_:)):
            perform(.deleteWordForward, name: "Delete")
            return true
        case #selector(deleteToBeginningOfLine(_:)), #selector(deleteToEndOfLine(_:)),
             #selector(deleteToBeginningOfParagraph(_:)), #selector(deleteToEndOfParagraph(_:)):
            deleteAtCursors(selector)
            return true
        case #selector(insertNewline(_:)), #selector(insertParagraphSeparator(_:)):
            insertNewline(nil)
            return true
        case #selector(insertLineBreak(_:)):
            perform(.lineBreak)
            return true
        case #selector(insertNewlineIgnoringFieldEditor(_:)):
            perform(.type(text: "\n", kinds: []))
            return true
        case #selector(insertTab(_:)), #selector(insertTabIgnoringFieldEditor(_:)):
            perform(.tab, name: "Indent")
            return true
        case #selector(insertBacktab(_:)):
            perform(.backtab, name: "Outdent")
            return true
        default:
            break
        }
        // Scrolling leaves the cursors be, and so does a key that does nothing (it just beeps).
        if name.hasPrefix("scroll") || name == "noop:" { return false }
        if name.hasPrefix("move") || name.hasPrefix("page") {
            if name.hasSuffix("AndModifySelection:") {
                let base = Selector(String(name.dropLast("AndModifySelection:".count)) + ":")
                if responds(to: base) { moveCursors(base, extending: true); return true }
            } else if !name.contains("AndModify") {
                moveCursors(selector, extending: false)
                return true
            }
        }
        clearExtraCursors()
        return false
    }

    /// Runs a movement command at each cursor in turn, through the text view's own handling
    /// of it. Extending moves each cursor's head and keeps its anchor.
    func moveCursors(_ selector: Selector, extending: Bool) {
        let (cursors, primary) = cursorsWithPrimary()
        var moved: [TextCursor] = []
        isDrivingCursors = true
        for cursor in cursors {
            setSelectedRange(extending ? NSRange(location: cursor.head, length: 0) : cursor.range)
            _ = perform(selector, with: nil)
            let landed = selectedRange()
            if extending {
                moved.append(TextCursor(anchor: cursor.anchor, head: landed.location))
            } else {
                moved.append(TextCursor(landed))
            }
        }
        isDrivingCursors = false
        setCursors(moved, primary: primary, scroll: true)
    }

    /// The text a delete command takes away at `cursor`.
    private func deletionRange(for cursor: TextCursor, _ selector: Selector) -> NSRange {
        let range = cursor.range
        if range.length > 0 { return range }
        let name = NSStringFromSelector(selector)
        let move = Selector("move" + String(name.dropFirst("delete".count).dropLast()) + "AndModifySelection:")
        isDrivingCursors = true
        setSelectedRange(range)
        if responds(to: move) { _ = perform(move, with: nil) }
        let result = selectedRange()
        isDrivingCursors = false
        return result
    }

    func deleteAtCursors(_ selector: Selector) {
        let (cursors, primary) = cursorsWithPrimary()
        var ranges = cursors.map { deletionRange(for: $0, selector) }
        ranges.insert(ranges.remove(at: primary), at: 0)
        setCursors(cursors, primary: primary)
        if !perform(.deleteSelection, at: ranges, name: "Delete") { NSSound.beep() }
    }

    // MARK: Editing at every cursor

    /// Makes the edits as one change. `perCursor[i]` replaces part of the text at
    /// `cursors[i]`, which then ends up as a caret after it; cursors without one (and every
    /// cursor, for `others`) just move with the text. Overlapping deletions (two carets
    /// deleting the same character) are made once.
    @discardableResult
    func performMultiEdit(_ perCursor: [(NSRange, NSAttributedString)?], others: [(NSRange, NSAttributedString)] = [],
                          cursors: [TextCursor], primary: Int, kind: MultiEditKind) -> Bool {
        var merged: [(NSRange, NSAttributedString)] = []
        for (range, string) in (perCursor.compactMap { $0 } + others).sorted(by: { $0.0.location < $1.0.location }) {
            if let last = merged.last, range.location < NSMaxRange(last.0) {
                if string.length == 0, last.1.length == 0 { merged[merged.count - 1].0 = NSUnionRange(last.0, range) }
                continue
            }
            merged.append((range, string))
        }
        merged.removeAll { $0.0.length == 0 && $0.1.length == 0 }
        guard !merged.isEmpty else { return false }
        let plain = merged.map { ($0.0, $0.1.string) }
        noteUndo.part()
        guard shouldChangeText(inRanges: merged.map { NSValue(range: $0.0) }, replacementStrings: plain.map(\.1)) else { return false }
        isEditingAtCursors = true
        ownedStorage.beginEditing()
        for (range, string) in merged.reversed() {
            ownedStorage.replaceCharacters(in: range, with: string)
        }
        ownedStorage.endEditing()
        isEditingAtCursors = false
        didChangeText()
        noteUndo.setActionName(kind.actionName)

        let after = cursors.enumerated().map { i, cursor -> TextCursor in
            if perCursor.indices.contains(i), let (range, _) = perCursor[i] {
                return .caret(Self.map(NSMaxRange(range), through: plain))
            }
            return TextCursor(anchor: Self.map(cursor.anchor, through: plain), head: Self.map(cursor.head, through: plain))
        }
        setCursors(after, primary: primary, scroll: true)
        return true
    }

    // MARK: Copy and paste

    /// What Copy takes: every cursor's selection, in order.
    var copyRanges: [NSRange] { allSelectedRanges.filter { $0.length > 0 } }

    /// Every cursor's selection (or caret), the ⌘-clicked ones included, in order: what
    /// formatting applies to.
    var allSelectedRanges: [NSRange] {
        hasExtraCursors ? cursorsWithPrimary().cursors.map(\.range) : selectedRanges.map(\.rangeValue)
    }

    /// Copies every cursor's selection, one per line.
    func copyAtCursors(to pboard: NSPasteboard) -> Bool {
        guard !copyRanges.isEmpty else { return false }
        pboard.clearContents()
        pboard.declareTypes(writablePasteboardTypes, owner: nil)
        var wrote = false
        for type in writablePasteboardTypes { wrote = writeSelection(to: pboard, type: type) || wrote }
        return wrote
    }

    /// Break Out to New Note: every cursor's selection goes into a new note, a line each, and
    /// a link chip to that note takes the primary cursor's place.
    @objc func breakOutToNewNote(_ sender: Any?) {
        let (cursors, primary) = cursorsWithPrimary()
        let pieces = cursors.map(\.range).filter { $0.length > 0 }
        guard isEditable, !pieces.isEmpty, let notes = Self.noteLinks else { return NSSound.beep() }
        let taken = NSMutableAttributedString()
        for range in pieces {
            if taken.length > 0 { taken.append(NSAttributedString(string: "\n")) }
            taken.append(ownedStorage.attributedSubstring(from: range))
        }
        let content = NoteDocument.content(of: taken)
        let at = cursors[primary].range
        let attrs = ownedStorage.length > 0 ? ownedStorage.attributes(at: min(at.location, ownedStorage.length - 1), effectiveRange: nil) : typingAttributes
        let chip = LinkChipAttachment.string(for: LinkChip(url: NoteLinkTarget(note: content.id).url), attributes: attrs)
        let edits = cursors.enumerated().map { i, cursor -> (NSRange, NSAttributedString)? in
            i == primary ? (cursor.range, chip) : (cursor.range, NSAttributedString())
        }
        guard performMultiEdit(edits, cursors: cursors, primary: primary, kind: .breakOut) else { return NSSound.beep() }
        notes.makeNote(from: content)
    }

    func cutAtCursors(to pboard: NSPasteboard) {
        guard isEditable, copyAtCursors(to: pboard) else { NSSound.beep(); return }
        perform(.deleteSelection, name: "Cut")
    }

    /// Reads the pasteboard's text the way pasting does: web addresses become chips and
    /// widget lines widgets (outside code), and plain text picks up the current bold or italic.
    private func pastedText(from pboard: NSPasteboard) -> (NSMutableAttributedString, [LinkChip])? {
        guard let type = pboard.availableType(from: NoteDocument.readableTypes),
              let incoming = NoteDocument.read(from: pboard, type: type) else { return nil }
        if type == .string {
            let range = NSRange(location: 0, length: incoming.length)
            for key in [NSAttributedString.Key.stBold, .stItalic] where typingAttributes[key] != nil {
                incoming.addAttribute(key, value: true, range: range)
            }
        }
        let fragment = type == NoteDocument.noteFragmentType
        let chips = fragment || isSelectionInCode ? [] : NoteDocument.makeChips(in: incoming)
        if !fragment, !isSelectionInCode { NoteDocument.makeWidgets(in: incoming) }
        return (incoming, chips)
    }

    /// Pastes at every cursor. Text of several lines is shared out a line per cursor, in
    /// order; the last cursor takes any lines left over, and cursors beyond the last line get
    /// nothing. Text without a line break goes in at every cursor. Returns false when the
    /// pasteboard has something else (images, tables), which is pasted at the primary cursor.
    @discardableResult
    func pasteAtCursors(from pboard: NSPasteboard) -> Bool {
        guard isEditable, let (incoming, firstChips) = pastedText(from: pboard) else { return false }
        guard !incoming.holdsLineObjects else { return false }
        let (cursors, primary) = cursorsWithPrimary()
        let text = incoming.string as NSString
        // The lines, without a final line break.
        var lines: [NSRange] = []
        var loc = 0
        while loc <= text.length {
            let newline = text.rangeOfCharacter(from: .newlines, options: [], range: NSRange(location: loc, length: text.length - loc))
            if newline.location == NSNotFound {
                lines.append(NSRange(location: loc, length: text.length - loc))
                break
            }
            lines.append(NSRange(location: loc, length: newline.location - loc))
            loc = NSMaxRange(newline)
        }
        if lines.count > 1, lines.last?.length == 0 { lines.removeLast() }

        var pieces: [(NSRange, NSAttributedString)?] = []
        var chips = lines.count == 1 ? [] : firstChips
        for (i, cursor) in cursors.enumerated() {
            let piece: NSMutableAttributedString
            if lines.count == 1 {
                // Each cursor gets its own copy, so no chip is in two places.
                guard let (fresh, freshChips) = pastedText(from: pboard) else { return false }
                piece = fresh
                chips += freshChips
            } else if i < lines.count {
                let last = i == cursors.count - 1 ? lines[lines.count - 1] : lines[i]
                let range = NSRange(location: lines[i].location, length: NSMaxRange(last) - lines[i].location)
                piece = NSMutableAttributedString(attributedString: incoming.attributedSubstring(from: range))
            } else {
                pieces.append(nil)
                continue
            }
            let prefix = LineParser.parse(ownedStorage, paragraphContaining: cursor.range.location)
            let at = cursor.range.location
            let mode: NoteDocument.FirstLineMode = at == prefix.start ? .convert
                : at == prefix.contentStart ? (prefix.marker == nil ? .convert : .strip) : .keep
            NoteDocument.normalizeLists(piece, firstLine: mode)
            pieces.append((cursor.range, piece))
        }
        performMultiEdit(pieces, cursors: cursors, primary: primary, kind: .paste)
        for chip in chips { lookUp(chip, title: chip.title.isEmpty, icon: true) }
        return true
    }
}

/// Where extra carets are drawn: a note's text, or a table whose cell is being edited.
@MainActor
protocol ExtraCaretsHost: AnyObject {
    var hasExtraCursors: Bool { get }
    /// Whether the extra carets show: while what they're in is being typed in.
    var showsExtraCarets: Bool { get }
    /// Selections go grey, like the main one, while nothing is being typed in.
    func refreshExtraHighlightEmphasis()
}

/// Draws the extra cursors' carets, in the text's color, blinking along with the text view's
/// own caret (the primary cursor's).
final class ExtraCaretsView: NSView {
    weak var host: ExtraCaretsHost?
    var color: NSColor = Theme.text

    var rects: [NSRect] = [] {
        didSet {
            guard rects != oldValue else { return }
            for rect in oldValue + rects { setNeedsDisplay(rect.insetBy(dx: -2, dy: -2)) }
            // Moved or added carets show straight away, unless they're keeping time with the
            // text view's caret, which shows straight away itself when it moves.
            if !isFollowing { isOn = true }
            scheduleBlink(after: isFollowing ? Self.blinkPeriod + Self.followSlack : Self.blinkPeriod)
        }
    }

    /// How long AppKit's caret stays on, and then off.
    static let blinkPeriod: TimeInterval = 0.56
    /// How late the text view's caret can be before the carets blink by themselves.
    static let followSlack: TimeInterval = 0.15

    private(set) var isOn = true
    private var lastFollowed: CFAbsoluteTime = -.infinity
    private var timer: Timer?

    /// Where the text view last drew its caret (in its own coordinates), and whether it drew
    /// it in the drawing being checked.
    private var caretRect: NSRect?
    private var drewCaret = false
    private var isCheckingCaret = false

    /// Whether the text view's caret has been seen blinking lately. It isn't while the
    /// primary cursor is a selection, and then the carets blink by themselves.
    private var isFollowing: Bool {
        CFAbsoluteTimeGetCurrent() - lastFollowed < Self.blinkPeriod + Self.followSlack
    }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// Called from the text view's `drawInsertionPoint`: where its caret is, and whether it's on.
    func textViewDrewCaret(in rect: NSRect, on: Bool) {
        caretRect = rect
        if on { drewCaret = true }
    }

    /// Called from the text view's `draw(_:)` while its selection is a caret. Its caret blinks
    /// by redrawing its spot, drawing it there (just after `draw(_:)`) only while it's on. Once
    /// it has, the extra carets go on or off with it.
    func textViewDrew(_ dirtyRect: NSRect) {
        guard host?.hasExtraCursors == true, let caretRect, dirtyRect.intersects(caretRect), !isCheckingCaret else { return }
        isCheckingCaret = true
        drewCaret = false
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            isCheckingCaret = false
            if host?.hasExtraCursors == true { followCaret(on: drewCaret) }
        }
    }

    /// The text view drew its caret's spot with the caret `on` or off: the carets do the same,
    /// so they come on together when it restarts after a click or a keystroke.
    func followCaret(on: Bool) {
        lastFollowed = CFAbsoluteTimeGetCurrent()
        if on != isOn {
            isOn = on
            redraw()
            host?.refreshExtraHighlightEmphasis()
        }
        // Should the caret stop blinking, the carets carry on a little after it would have.
        scheduleBlink(after: Self.blinkPeriod + Self.followSlack)
    }

    private func scheduleBlink(after delay: TimeInterval) {
        guard host?.hasExtraCursors == true else {
            timer?.invalidate()
            timer = nil
            return
        }
        if let timer {
            timer.fireDate = Date().addingTimeInterval(delay)
        } else {
            let timer = Timer(fire: Date().addingTimeInterval(delay), interval: Self.blinkPeriod, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.blink() }
            }
            RunLoop.main.add(timer, forMode: .common)
            self.timer = timer
        }
    }

    private func blink() {
        guard let host, host.hasExtraCursors else {
            timer?.invalidate()
            timer = nil
            return
        }
        isOn.toggle()
        redraw()
        host.refreshExtraHighlightEmphasis()
    }

    func redraw() {
        for rect in rects { setNeedsDisplay(rect.insetBy(dx: -2, dy: -2)) }
    }

    override func draw(_ dirtyRect: NSRect) {
        guard isOn, host?.showsExtraCarets == true else { return }
        color.setFill()
        for rect in rects where rect.intersects(dirtyRect) { rect.fill() }
    }
}

extension NoteTextView: ExtraCaretsHost {
    var showsExtraCarets: Bool { window?.isKeyWindow == true && window?.firstResponder === self }
}

extension NoteTextView {
    /// With several cursors, spelling is still underlined, but nothing is corrected or
    /// replaced as you type: that would happen at the primary cursor alone.
    public override func handleTextCheckingResults(_ results: [NSTextCheckingResult], forRange range: NSRange,
                                                   types checkingTypes: NSTextCheckingTypes,
                                                   options: [NSSpellChecker.OptionKey: Any] = [:],
                                                   orthography: NSOrthography, wordCount: Int) {
        guard hasExtraCursors else {
            return super.handleTextCheckingResults(results, forRange: range, types: checkingTypes, options: options,
                                                   orthography: orthography, wordCount: wordCount)
        }
        let marking: NSTextCheckingResult.CheckingType = [.spelling, .grammar]
        let kept = results.filter { marking.contains($0.resultType) }
        super.handleTextCheckingResults(kept, forRange: range, types: checkingTypes & marking.rawValue, options: options,
                                        orthography: orthography, wordCount: wordCount)
    }
}
