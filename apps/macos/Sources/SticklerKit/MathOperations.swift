import AppKit
import SticklerCore
import SticklerRust

extension NoteTextView {
    // MARK: Math areas and terms

    /// The math area the line at `location` is in, if any.
    func mathArea(containing location: Int) -> NSRange? {
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: location)
        guard !isLineBlock(at: prefix.start) else { return nil }
        return widgetResults.mathAreas.first {
            NSLocationInRange(prefix.start, $0) || (prefix.start == NSMaxRange($0) && prefix.start == ns.length)
        }
    }

    /// The numbers and slots math works with in `area`.
    func mathTerms(in area: NSRange) -> [WidgetEngine.Term] {
        widgetResults.terms.filter { NSLocationInRange($0.range.location, area) }
    }

    /// The math term drawn under `point` (view coordinates), if there is one.
    func mathTerm(at point: NSPoint) -> WidgetEngine.Term? {
        guard !widgetResults.terms.isEmpty, ownedStorage.length > 0, let container = textContainer else { return nil }
        let p = NSPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        let glyph = noteLayoutManager.glyphIndex(for: p, in: container, fractionOfDistanceThroughGlyph: nil)
        guard glyph < noteLayoutManager.numberOfGlyphs else { return nil }
        let index = noteLayoutManager.characterIndexForGlyph(at: glyph)
        guard let term = widgetResults.terms.first(where: { NSLocationInRange(index, $0.range) }) else { return nil }
        let glyphs = noteLayoutManager.glyphRange(forCharacterRange: term.range, actualCharacterRange: nil)
        let rect = noteLayoutManager.boundingRect(forGlyphRange: glyphs, in: container)
        return rect.insetBy(dx: -2, dy: 0).contains(p) ? term : nil
    }

    /// After a plain click on a term (not a drag, and not on one already selected), selects
    /// the whole term, so typing replaces it. A second click places the caret inside it.
    func selectClickedTerm(_ term: WidgetEngine.Term, selectionBefore: NSRange) {
        let sel = selectedRange()
        guard selectionBefore != term.range, selectedRanges.count == 1, sel.length == 0,
              sel.location >= term.range.location, sel.location <= NSMaxRange(term.range),
              NSMaxRange(term.range) <= ns.length else { return }
        setSelectedRange(term.range)
    }

    // MARK: Choosing an operation

    /// Opens the list of math operations at the caret (⌘.). Anything selected goes in the
    /// chosen operation's first slot.
    @objc func showMathOperations(_ sender: Any?) {
        guard let sel = mathOperationTarget else { return NSSound.beep() }
        dismissedOperationCompletion = nil
        widgetCompletion = nil
        variableCompletion = nil
        operationCompletion = OperationCompletion(range: sel, query: "", matches: MathOperation.all, selected: 0, explicit: true)
        showCompletionMenu()
    }

    /// While the list opened with ⌘. is showing, what's typed narrows it down by name (it
    /// doesn't go into the note), and Delete takes it back a letter at a time. Returns false
    /// for anything the list doesn't take, which is typed as usual.
    func filterOperations(typing typed: String) -> Bool {
        guard let current = operationCompletion, current.explicit else { return false }
        if typed.isEmpty {
            guard !current.query.isEmpty else { return false }
            setOperationFilter(String(current.query.dropLast()))
            return true
        }
        // Names start with a letter; a number or a space typed first goes into the note.
        let allowed = typed.allSatisfy { $0.isLetter || (!current.query.isEmpty && ($0.isNumber || $0 == " ")) }
        guard allowed else { return false }
        let query = current.query + typed
        guard query.count <= 24 else { return true }
        if MathOperation.matching(query).isEmpty { NSSound.beep() } else { setOperationFilter(query) }
        return true
    }

    private func setOperationFilter(_ query: String) {
        guard var completion = operationCompletion else { return }
        completion.query = query
        completion.matches = MathOperation.matching(query)
        completion.selected = 0
        operationCompletion = completion
        showCompletionMenu()
    }

    /// Where an operation chosen with ⌘. would go: the selection, if it's in a math area and
    /// on one line.
    var mathOperationTarget: NSRange? {
        let sel = selectedRange()
        guard isEditable, !hasMarkedText(), selectedRanges.count == 1, core.takesOperation(selection: sel.span) else { return nil }
        return sel
    }

    /// Pastes in `op` in place of the typed `@…` (or the selection), selecting its first slot.
    func insertOperation(_ op: MathOperation, completion: OperationCompletion) {
        hideCompletionMenu()
        perform(completion.explicit ? .insertOperation(name: op.name) : .complete(name: op.name), name: "Insert \(op.name)")
        hideCompletionMenu()
        scrollRangeToVisible(selectedRange())
    }
}
