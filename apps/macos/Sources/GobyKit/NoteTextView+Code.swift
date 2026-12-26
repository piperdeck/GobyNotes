import AppKit
import GobyCore

extension NoteTextView {
    // MARK: Code

    /// Inline code spans and fenced blocks that overlap `range`.
    func codeRanges(overlapping range: NSRange) -> [NSRange] {
        var result = fencedBlocks.filter { NSIntersectionRange($0, range).length > 0 }
        for start in LineParser.paragraphStarts(ns, covering: range) {
            let prefix = LineParser.parse(ownedStorage, paragraphContaining: start)
            guard !isInCodeBlock(prefix) else { continue }
            result += CodeParser.inlineSpans(ns, in: prefix.contentRange).filter { NSIntersectionRange($0, range).length > 0 }
        }
        return result.sorted { $0.location < $1.location }
    }

    /// The parts of `range` that aren't code.
    func textOutsideCode(_ range: NSRange) -> [NSRange] {
        CodeParser.outside(codeRanges(overlapping: range), in: range)
    }

    var hasSelection: Bool { allSelectedRanges.contains { $0.length > 0 } }

    /// Whether toggling `key` now would turn it on: for a caret, always worth making room for;
    /// for a selection, unless all of its text outside code already has it.
    func isTurningOn(_ key: NSAttributedString.Key) -> Bool {
        let outside = allSelectedRanges.filter { $0.length > 0 }.flatMap(textOutsideCode)
        return !hasSelection || outside.isEmpty || !isApplied(key, in: outside)
    }

    /// Makes room for formatting where code is: inline code the selection touches loses its
    /// backticks, keeping the same text selected; a caret inside inline code steps out of it,
    /// before the opening backticks from its start, and past the closing ones from anywhere
    /// else. Fenced blocks stay.
    func leaveInlineCode() {
        guard selectedRanges.count == 1, !hasExtraCursors else { return }
        let sel = selectedRange()
        func ticks(at location: Int) -> Int {
            var n = 0
            while location + n < ns.length, ns.character(at: location + n) == 0x60 { n += 1 }
            return n
        }
        if sel.length == 0 {
            let prefix = LineParser.parse(ownedStorage, paragraphContaining: sel.location)
            guard !isInCodeBlock(prefix), let span = CodeParser.inlineSpans(ns, in: prefix.contentRange).first(where: {
                sel.location > $0.location && sel.location < NSMaxRange($0)
            }) else { return }
            // (Closing and reopening it at the caret can't work: the two sets of backticks
            // would meet and read as one longer run, keeping it all code.)
            let n = ticks(at: span.location)
            let target = sel.location <= span.location + n ? span.location : NSMaxRange(span)
            setSelectedRange(NSRange(location: target, length: 0))
            return
        }
        var spans: [NSRange] = []
        for start in LineParser.paragraphStarts(ns, covering: sel) {
            let prefix = LineParser.parse(ownedStorage, paragraphContaining: start)
            guard !isInCodeBlock(prefix) else { continue }
            spans += CodeParser.inlineSpans(ns, in: prefix.contentRange).filter { NSIntersectionRange($0, sel).length > 0 }
        }
        guard !spans.isEmpty else { return }
        var removed: [NSRange] = []
        for span in spans {
            let n = ticks(at: span.location)
            removed.append(NSRange(location: span.location, length: n))
            removed.append(NSRange(location: NSMaxRange(span) - n, length: n))
        }
        // Where a place in the text ends up once the backticks are gone.
        func mapped(_ p: Int) -> Int {
            p - removed.reduce(0) { $0 + max(0, min(p, NSMaxRange($1)) - $1.location) }
        }
        let start = mapped(sel.location), end = mapped(NSMaxRange(sel))
        applyEdits(removed.map { ($0, "") }, selection: NSRange(location: start, length: end - start), actionName: "Code")
    }

    /// Whether the caret is inside code, between its backticks or within a fenced block.
    var isCaretInCode: Bool {
        let caret = selectedRange().location
        return codeContaining(caret) != nil
    }

    /// The inline span or fenced block that a caret at `location` would type into.
    private func codeContaining(_ location: Int) -> NSRange? {
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: location)
        if isInCodeBlock(prefix) {
            return fencedBlocks.first { NSLocationInRange(prefix.start, $0) }
        }
        return CodeParser.inlineSpans(ns, in: prefix.contentRange).first {
            location > $0.location && location < NSMaxRange($0)
        }
    }

    /// Whether the selection is inline code, inside one span. A code block is a text style, not code formatting.
    var isSelectionCode: Bool {
        if let table = editingTable { return table.isSelectionCode }
        let sel = selectedRange()
        guard !isInCodeBlock(LineParser.parse(ownedStorage, paragraphContaining: sel.location)),
              let code = codeContaining(sel.location) ?? codeContaining(sel.location + 1) else { return false }
        return sel.location >= code.location && NSMaxRange(sel) <= NSMaxRange(code)
    }

    /// Turns the selection into inline code, or back into text. Bold, italic and strikethrough are removed
    /// from text that becomes code. A selection across lines becomes a fenced block. In a code block there's
    /// no formatting: the text style picker takes the block away.
    @objc public func toggleCode(_ sender: Any?) {
        if isEditable, let table = editingTable { return table.toggleCode() }
        guard isEditable, canStyleSelection else { NSSound.beep(); return }
        perform(.toggleCode, name: "Code")
    }
}
