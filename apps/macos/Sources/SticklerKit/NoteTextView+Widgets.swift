import AppKit
import SticklerCore

extension NSAttributedString.Key {
    /// Display-only: a number seen by one or more sums. The value is where the sums are, `[Int]`.
    static let stNumberHighlight = NSAttributedString.Key("app.stickler.numberHighlight")
    /// Display-only: the answer to a math line, drawn after this character. The value is a `String`.
    static let stMathAnswer = NSAttributedString.Key("app.stickler.mathAnswer")
    /// On the character before a math answer (its `=`): the room kept after it for the answer,
    /// made with kerning so lines wrap around the answer, and the `=` wraps along with it.
    static let stMathAnswerRoom = NSAttributedString.Key("app.stickler.mathAnswerRoom")
}

/// What can be made by typing `:name` at the start of an empty line: a widget, or a table.
/// (Date stamps can be typed in the middle of a line too.)
enum NoteMacro: Equatable {
    case widget(NoteWidget.Kind)
    case table
    case stamp(NoteStamp.Kind)

    /// A table comes before a table of contents, so `:t` still offers it first.
    static let builtIn: [NoteMacro] = NoteWidget.Kind.allCases.filter { $0 != .toc }.map { .widget($0) } + [.table, .widget(.toc)]
        + NoteStamp.Kind.allCases.map { .stamp($0) }
    static var all: [NoteMacro] { builtIn }

    /// The macro typed as `name` (after the colon): by its own name or one of its aliases.
    static func named(_ name: String) -> NoteMacro? {
        let name = name.lowercased()
        let own = Settings.shared.widgetName(forAlias: name) ?? name
        return builtIn.first { $0.name == own }
    }

    /// What it's offered as for a typed `query`: its name if that matches, otherwise the first
    /// alias that does. Nil when neither does.
    func offeredName(for query: String) -> String? {
        let query = query.lowercased()
        if name.hasPrefix(query) { return name }
        return (Settings.shared.widgetAliases[name] ?? []).first { $0.hasPrefix(query) }
    }

    /// What it's typed as, after the colon.
    var name: String {
        switch self {
        case .widget(let kind): return kind.name
        case .table: return "table"
        case .stamp(let kind): return kind.name
        }
    }

    /// Shown beside the name in the list.
    var summary: String {
        switch self {
        case .widget(let kind): return kind.summary
        case .table: return "A grid of cells, like a small spreadsheet"
        case .stamp(let kind): return kind.summary
        }
    }
}

/// The list of widgets (and tables) offered while `:name` is typed at the start of an empty line.
struct WidgetCompletion: Equatable {
    /// From the start of the line through the caret: what a chosen widget replaces.
    var range: NSRange
    /// What was typed after the colon.
    var query: String
    var matches: [NoteMacro]
    var selected: Int

    var selectedMacro: NoteMacro { matches[selected] }
}

/// The variables offered while a name is typed in a math area.
struct VariableCompletion: Equatable {
    /// The part of the name typed so far: what a chosen variable replaces.
    var range: NSRange
    var query: String
    var matches: [WidgetEngine.Variable]
    var selected: Int

    var selectedVariable: WidgetEngine.Variable { matches[selected] }
}

extension NoteTextView {
    // MARK: Working out what widgets show

    /// Every widget in the note, with its location.
    var widgetAttachments: [(location: Int, attachment: WidgetAttachment)] { ownedStorage.attachments(WidgetAttachment.self) }

    /// Recomputes sums, word counts and answers, and the highlights on the numbers sums see.
    /// Runs after every edit, since a widget can see the whole note.
    func refreshWidgets() {
        let found = widgetAttachments
        guard !found.isEmpty || hasWidgetDecorations else { return }
        if selectedAnswer != nil { selectedAnswer = nil }
        syncCore()
        let tocs = found.filter { $0.1.block.kind == .toc }
        // Tables of contents read the objects in headings by their text, which only the editor knows.
        var objects: [Int: String] = [:]
        if !tocs.isEmpty {
            ownedStorage.enumerateAttribute(.attachment, in: NSRange(location: 0, length: ownedStorage.length), options: []) { value, run, _ in
                guard let text = HeadingLinks.objectText(value) else { return }
                for i in run.location..<NSMaxRange(run) { objects[i] = text }
            }
        }
        let results = WidgetEngine.evaluate(coreNote, widgets: found.map {
            WidgetEngine.Widget(location: $0.0, kind: $0.1.block.kind, direction: $0.1.block.direction,
                                count: $0.1.block.count, math: $0.1.block.math, sum: $0.1.block.sum, json: $0.1.block.json)
        }, tables: Dictionary(tableAttachments.map { ($0.0, $0.1.block.content.cells) },
                              uniquingKeysWith: { a, _ in a }), folded: foldedRanges, objects: objects)

        var changed: [Int] = []
        for (location, attachment) in found {
            let display = results.displays[location]
            if attachment.block.display != display {
                attachment.block.display = display
                changed.append(location)
            }
        }
        // Tables of contents list the headings, and know which one they're under (both the core's).
        // Only a change to the headings' text or levels changes a table's size; the rest just redraws it.
        var redrawn: [Int] = []
        if !tocs.isEmpty {
            let entries = results.headings
            for (location, attachment) in tocs {
                let block = attachment.block
                let current = results.tocCurrent[location]
                #if DEBUG
                assert(entries == headings.map { WidgetBlock.TOCEntry(level: $0.level, text: $0.text, location: $0.location) },
                       "The core's headings differ from the editor's")
                #endif
                guard block.toc != entries || block.tocCurrent != current else { continue }
                let resized = block.toc.count != entries.count
                    || zip(block.toc, entries).contains { $0.level != $1.level || $0.text != $1.text }
                block.toc = entries
                block.tocCurrent = current
                if resized { changed.append(location) } else { redrawn.append(location) }
            }
        }

        // Highlights, answers and terms are kept by the layout manager, beside the text: as
        // attributes, rewriting them after every edit made TextKit lay the text out again. The
        // room kept for an answer changes layout (it's kerning), so it is an attribute, changed
        // only where it changes.
        let length = ownedStorage.length
        var wantedRooms: [Int: CGFloat] = [:]
        for answer in results.answers where answer.location >= 0 && answer.location < length {
            if let (location, room) = answerRoom(for: answer) { wantedRooms[location] = room }
        }
        var currentRooms: [Int: CGFloat] = [:]
        ownedStorage.enumerateAttribute(.stMathAnswerRoom, in: NSRange(location: 0, length: length), options: []) { value, range, _ in
            guard let room = value as? CGFloat else { return }
            for location in range.location..<NSMaxRange(range) { currentRooms[location] = room }
        }
        if wantedRooms != currentRooms {
            isRestyling = true
            for (location, _) in currentRooms where wantedRooms[location] == nil {
                ownedStorage.removeAttribute(.kern, range: NSRange(location: location, length: 1))
                ownedStorage.removeAttribute(.stMathAnswerRoom, range: NSRange(location: location, length: 1))
            }
            for (location, room) in wantedRooms where currentRooms[location] != room {
                ownedStorage.addAttributes([.kern: room, .stMathAnswerRoom: room], range: NSRange(location: location, length: 1))
            }
            isRestyling = false
        }
        noteLayoutManager.numberHighlights = results.highlights.filter { NSMaxRange($0.range) <= length }
            .sorted { $0.range.location < $1.range.location }
        noteLayoutManager.mathTerms = results.terms.filter { NSMaxRange($0.range) <= length }
            .sorted { $0.range.location < $1.range.location }
        noteLayoutManager.mathAnswers = Dictionary(results.answers.filter { $0.location >= 0 && $0.location < length }
            .map { ($0.location, $0.text) }, uniquingKeysWith: { a, _ in a })
        hasWidgetDecorations = !found.isEmpty
        let unchanged = widgetResults == results
        widgetResults = results
        noteLayoutManager.answerSums = results.answerSums
        // The hovered sum may have moved.
        let oldHover = noteLayoutManager.hoveredSum
        noteLayoutManager.hoveredSum = hoveredSum.flatMap { sum in found.first { $0.1.block === sum }?.0 }
        updateSystemMathCompletion()
        updateClipboardWatch()

        // A chip whose value changed may have changed width.
        for location in changed {
            noteLayoutManager.invalidateLayout(forCharacterRange: NSRange(location: location, length: 1), actualCharacterRange: nil)
        }
        for location in redrawn {
            noteLayoutManager.invalidateDisplay(forCharacterRange: NSRange(location: location, length: 1))
        }
        // Redrawing the whole view lays out what's visible again, so only when something widgets show changed.
        if !changed.isEmpty || !unchanged || oldHover != noteLayoutManager.hoveredSum { needsDisplay = true }
    }

    /// Where the room for `answer` goes (the line's last character that isn't a space, its
    /// `=`), and how wide it is: a space and the answer.
    func answerRoom(for answer: WidgetEngine.Answer) -> (Int, CGFloat)? {
        let para = ns.paragraphRange(for: NSRange(location: answer.location, length: 0))
        var location = answer.location
        while location > para.location, ns.character(at: location) == 0x20 || ns.character(at: location) == 0x09 { location -= 1 }
        guard ns.character(at: location) != 0x20 else { return nil }
        let font = ownedStorage.attribute(.font, at: location, effectiveRange: nil) as? NSFont ?? style.regular
        return (location, NoteLayoutManager.answerWidth(answer.text, font: font))
    }

    // MARK: Keeping widgets on lines of their own

    /// Whether the character at `index` is a widget or a table, which keep to lines of their own.
    func isLineBlock(at index: Int) -> Bool {
        guard index >= 0, index < ownedStorage.length else { return false }
        let attachment = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil)
        return attachment is WidgetAttachment || attachment is TableAttachment
    }

    /// Typing right after a widget starts a new line first; typing right before one (at the
    /// start of its line) pushes it down a line.
    func keepTypingOffWidgetLines() {
        let sel = selectedRange()
        guard isEditable, selectedRanges.count == 1, sel.length == 0 else { return }
        if sel.location > 0, isLineBlock(at: sel.location - 1),
           sel.location == ns.length || LineParser.isNewline(ns.character(at: sel.location)) {
            super.insertText("\n", replacementRange: sel)
        } else if sel.location < ns.length,
                  isLineBlock(at: sel.location),
                  sel.location == 0 || LineParser.isNewline(ns.character(at: sel.location - 1)) {
            super.insertText("\n", replacementRange: sel)
            setSelectedRange(NSRange(location: sel.location, length: 0))
        }
    }

    /// Backspace at the start of a line that follows a widget selects the widget, rather than
    /// pulling the line up beside it. Returns false when that doesn't apply.
    func selectWidgetBeforeLine() -> Bool {
        let sel = selectedRange()
        guard sel.length == 0, sel.location >= 2, ns.character(at: sel.location - 1) == 0x0A,
              isLineBlock(at: sel.location - 2) else { return false }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: sel.location)
        guard prefix.start == sel.location, !(prefix.isContentEmpty && prefix.length == 0) else { return false }
        setSelectedRange(NSRange(location: sel.location - 2, length: 1))
        return true
    }

    /// Where the variable whose name is selected on the line that sets it appears in its math
    /// area: that name, then every other place it's set or used, in order. Nil unless exactly
    /// the name of a variable being set is selected.
    func variableAppearances(of selection: NSRange) -> [NSRange]? {
        guard selection.length > 0, NSMaxRange(selection) <= ns.length else { return nil }
        let para = ns.paragraphRange(for: NSRange(location: selection.location, length: 0))
        let selected = MathLine(ns, LineParser.parse(ownedStorage, paragraphRange: para))
        guard selected.isDeclaration, selected.names.contains(selection),
              let key = MathExpression.variableName(ns.substring(with: selection)),
              let variable = widgetResults.variables.first(where: { $0.line == para.location && $0.key == key }) else { return nil }
        // Every variable in the area, so a longer name (`unit price`) isn't taken for a shorter one.
        var known: [String: Double] = [:]
        for v in widgetResults.variables where v.area == variable.area { known[v.key] = v.value }
        var found: [NSRange] = []
        func uses(in piece: NSRange) {
            for term in MathExpression.termRanges(in: ns.substring(with: piece), variables: known) {
                let range = NSRange(location: piece.location + term.location, length: term.length)
                if MathExpression.variableName(ns.substring(with: range)) == key { found.append(range) }
            }
        }
        for lineRange in ns.paragraphs(in: variable.area) {
            let prefix = LineParser.parse(ownedStorage, paragraphRange: lineRange)
            let line = MathLine(ns, prefix)
            if line.isDeclaration {
                found += line.names.filter { MathExpression.variableName(ns.substring(with: $0)) == key }
                for value in line.values { uses(in: value) }
            } else {
                uses(in: prefix.contentRange)
            }
        }
        return found.count > 1 ? found : nil
    }

    /// Selecting a variable's name on the line that sets it selects it everywhere else in its
    /// math area too, with a cursor at each, so it can be renamed in one go.
    func selectVariableEverywhere() {
        guard isEditable, !hasExtraCursors, selectedRanges.count == 1,
              let found = variableAppearances(of: selectedRange()) else { return }
        let primary = found.firstIndex(of: selectedRange()) ?? 0
        setCursors(found.map { TextCursor($0) }, primary: primary)
    }

    /// Highlights the numbers the sum chip `hit` adds up, while the pointer is on it.
    func setHoveredSum(_ hit: (index: Int, block: WidgetBlock, rect: NSRect)?) {
        guard hit?.block !== hoveredSum || noteLayoutManager.hoveredSum != hit?.index else { return }
        hoveredSum = hit?.block
        noteLayoutManager.hoveredSum = hit?.index
        needsDisplay = true
        // Numbers in tables are highlighted by their tables.
        for (_, attachment) in tableAttachments { tableView(for: attachment.block)?.needsDisplay = true }
    }

    // MARK: Changing direction

    /// The widget whose direction arrow is under `point` (view coordinates), if there is one.
    func widgetArrow(at point: NSPoint) -> Int? {
        guard let hit = attachment(WidgetAttachment.self, at: point),
              let cell = hit.attachment.attachmentCell as? WidgetCell else { return nil }
        let line = hit.rect
        // Other widgets' arrows open their options, direction and all, like the rest of the chip.
        guard hit.attachment.block.kind == .paste else { return nil }
        let size = noteLayoutManager.attachmentSize(forGlyphAt: hit.glyph)
        let font = WidgetCell.font(at: hit.index, in: noteLayoutManager)
        let chip = NSRect(x: line.minX, y: line.minY, width: size.width, height: line.height)
        guard let arrow = cell.arrowRect(inCell: chip, font: font) else { return nil }
        let target = NSRect(x: arrow.minX - 4, y: line.minY, width: chip.maxX - arrow.minX + 4, height: line.height)
        return target.contains(point) ? hit.index : nil
    }

    /// The widget chip under `point` (view coordinates), with the chip's rect, if there is one.
    func widgetChip(at point: NSPoint) -> (index: Int, block: WidgetBlock, rect: NSRect)? {
        guard let hit = attachment(WidgetAttachment.self, at: point) else { return nil }
        let size = noteLayoutManager.attachmentSize(forGlyphAt: hit.glyph)
        let chip = NSRect(x: hit.rect.minX, y: hit.rect.minY, width: size.width, height: hit.rect.height)
        return chip.contains(point) ? (hit.index, hit.attachment.block, chip) : nil
    }

    /// Where the `:toc` at `index` is drawn, in view coordinates. (An attachment glyph's
    /// location is its cell's bottom left corner, already moved off the baseline.)
    func tocFrame(at index: Int) -> NSRect? {
        guard index < ownedStorage.length, let container = textContainer,
              let cell = (ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? WidgetAttachment)?
                .attachmentCell as? WidgetCell, cell.block.kind == .toc else { return nil }
        let glyph = noteLayoutManager.glyphIndexForCharacter(at: index)
        guard glyph < noteLayoutManager.numberOfGlyphs else { return nil }
        let fragment = noteLayoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        let origin = noteLayoutManager.location(forGlyphAt: glyph)
        let frame = cell.cellFrame(for: container, proposedLineFragment: fragment, glyphPosition: origin, characterIndex: index)
        let bottom = fragment.minY + origin.y
        return NSRect(x: fragment.minX + origin.x + textContainerOrigin.x, y: bottom - frame.height + textContainerOrigin.y,
                      width: frame.width, height: frame.height)
    }

    /// The heading whose row of a `:toc` is under `point` (view coordinates): where its paragraph starts.
    func tocHeading(at point: NSPoint) -> Int? {
        guard let hit = widgetChip(at: point), hit.block.kind == .toc, let frame = tocFrame(at: hit.index),
              let cell = (ownedStorage.attribute(.attachment, at: hit.index, effectiveRange: nil) as? WidgetAttachment)?
                .attachmentCell as? WidgetCell,
              let row = cell.tocRow(at: point, inCell: frame, font: WidgetCell.font(at: hit.index, in: noteLayoutManager),
                                    flipped: isFlipped) else { return nil }
        return hit.block.toc[row].location
    }

    /// Clicking a heading in a `:toc` goes to it.
    func followTOC(at point: NSPoint) -> Bool {
        guard let location = tocHeading(at: point) else { return false }
        window?.makeFirstResponder(self)
        revealHeading(at: location)
        return true
    }

    /// The `:count`, `:math`, `:paste` or `:sum` chip under `point` (but not its arrow), which opens its options when clicked.
    func optionsChip(at point: NSPoint) -> (index: Int, kind: NoteWidget.Kind, rect: NSRect)? {
        guard isEditable, widgetArrow(at: point) == nil, let hit = widgetChip(at: point),
              [.count, .math, .paste, .sum].contains(hit.block.kind) else { return nil }
        return (hit.index, hit.block.kind, hit.rect)
    }

    /// The `:count` chip under `point` (but not its arrow).
    func countChip(at point: NSPoint) -> (index: Int, rect: NSRect)? {
        optionsChip(at: point).flatMap { $0.kind == .count ? ($0.index, $0.rect) : nil }
    }

    /// Opens the options of the widget chip at `index`.
    func showWidgetOptions(at index: Int, rect: NSRect) {
        guard index < ownedStorage.length,
              let attachment = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? WidgetAttachment
        else { return }
        let onDirection: (NoteWidget.Direction) -> Void = { [weak self] in self?.setWidgetDirection($0, at: index) }
        switch attachment.block.kind {
        case .count: showCountOptions(at: index, rect: rect)
        case .math:
            Self.presentMathOptions(self, attachment.block.math, attachment.block.direction, rect, { [weak self] options in
                self?.setMathOptions(options, forWidgetAt: index)
            }, onDirection)
        case .paste: showPasteOptions(at: index, rect: rect)
        case .sum:
            Self.presentSumOptions(self, attachment.block.sum, attachment.block.direction, rect, { [weak self] options in
                self?.setSumOptions(options, forWidgetAt: index)
            }, onDirection)
        default: break
        }
    }

    /// Shows the sum options popover. Checks swap it out so no popover appears.
    nonisolated(unsafe) static var presentSumOptions: (NoteTextView, NoteWidget.SumOptions, NoteWidget.Direction, NSRect,
                                                       @escaping (NoteWidget.SumOptions) -> Void,
                                                       @escaping (NoteWidget.Direction) -> Void) -> Void = { view, options, direction, rect, change, turn in
        SumOptionsEditor(options: options, direction: direction, onChange: change, onDirection: turn).showInPopover(relativeTo: rect, of: view)
    }

    /// Changes what the `:sum` at `index` adds up, as one undoable step.
    func setSumOptions(_ options: NoteWidget.SumOptions, forWidgetAt index: Int) {
        replaceWidget(at: index, actionName: "Change Sum") { block in
            guard block.kind == .sum, block.sum != options else { return false }
            block.take(block.noteWidget(at: index).setting("sum", to: options))
            return true
        }
    }

    /// Shows the math options popover. Checks swap it out so no popover appears.
    nonisolated(unsafe) static var presentMathOptions: (NoteTextView, NoteWidget.MathOptions, NoteWidget.Direction, NSRect,
                                                        @escaping (NoteWidget.MathOptions) -> Void,
                                                        @escaping (NoteWidget.Direction) -> Void) -> Void = { view, options, direction, rect, change, turn in
        MathOptionsEditor(options: options, direction: direction, onChange: change, onDirection: turn).showInPopover(relativeTo: rect, of: view)
    }

    /// Changes how the `:math` at `index` shows answers, as one undoable step.
    func setMathOptions(_ options: NoteWidget.MathOptions, forWidgetAt index: Int) {
        replaceWidget(at: index, actionName: "Change Math") { block in
            guard block.kind == .math, block.math != options else { return false }
            block.take(block.noteWidget(at: index).setting("math", to: options))
            return true
        }
    }

    /// Shows what the `:count` at `index` counts, for changing.
    func showCountOptions(at index: Int, rect: NSRect) {
        guard let attachment = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? WidgetAttachment
        else { return }
        Self.presentCountOptions(self, attachment.block.count, attachment.block.direction, rect, { [weak self] options in
            self?.setCountOptions(options, forWidgetAt: index)
        }, { [weak self] in self?.setWidgetDirection($0, at: index) })
    }

    /// Shows the count options popover. Checks swap it out so no popover appears.
    nonisolated(unsafe) static var presentCountOptions: (NoteTextView, NoteWidget.CountOptions, NoteWidget.Direction, NSRect,
                                                         @escaping (NoteWidget.CountOptions) -> Void,
                                                         @escaping (NoteWidget.Direction) -> Void) -> Void = { view, options, direction, rect, change, turn in
        CountOptionsEditor(options: options, direction: direction, onChange: change, onDirection: turn).showInPopover(relativeTo: rect, of: view)
    }

    /// Changes what the `:count` at `index` counts, as one undoable step.
    func setCountOptions(_ options: NoteWidget.CountOptions, forWidgetAt index: Int) {
        replaceWidget(at: index, actionName: "Change Count") { block in
            guard block.kind == .count, block.count != options else { return false }
            block.take(block.noteWidget(at: index).setting("count", to: options))
            return true
        }
    }

    /// A `:paste`'s arrow click: it turns the other way.
    func toggleWidgetDirection(at index: Int) {
        guard index < ownedStorage.length,
              let old = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? WidgetAttachment else { return }
        setWidgetDirection(old.block.noteWidget(at: index).turned(inCell: false).direction, at: index)
    }

    /// Points the widget at `index` `direction`'s way, as one undoable step.
    func setWidgetDirection(_ direction: NoteWidget.Direction, at index: Int) {
        replaceWidget(at: index, actionName: "Look " + direction.title) { block in
            guard block.kind.hasDirection, block.direction != direction else { return false }
            block.take(block.noteWidget(at: index).pointing(direction))
            return true
        }
    }

    /// Replaces the widget at `index` with a changed copy, as one undoable step. `change`
    /// returns false to leave it as it is.
    func replaceWidget(at index: Int, actionName: String, _ change: (WidgetBlock) -> Bool) {
        guard isEditable, index < ownedStorage.length,
              let old = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? WidgetAttachment else { return }
        let block = old.block.duplicate()
        guard change(block) else { return }
        let range = NSRange(location: index, length: 1)
        let selection = selectedRange()
        let attrs = Self.withoutDerivedKeys(ownedStorage.attributes(at: index, effectiveRange: nil))
        let replacement = WidgetAttachment.string(for: block, attributes: attrs)
        breakUndoCoalescing()
        guard shouldChangeText(in: range, replacementString: replacement.string) else { return }
        ownedStorage.replaceCharacters(in: range, with: replacement)
        didChangeText()
        undoManager?.setActionName(actionName)
        breakUndoCoalescing()
        setSelectedRange(selection)
    }

    // MARK: Making widgets

    /// What would be offered for the text at the caret: a line holding only `:` and letters,
    /// with the caret at its end, outside code.
    func widgetCompletionCandidate() -> WidgetCompletion? {
        let sel = selectedRange()
        guard isEditable, !hasMarkedText(), !hasExtraCursors, selectedRanges.count == 1, sel.length == 0 else { return nil }
        if let inline = stampCompletionCandidate() { return inline }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: sel.location)
        guard prefix.marker == nil, sel.location == prefix.contentEnd, !prefix.isContentEmpty, !isInCodeBlock(prefix) else { return nil }
        let content = ns.substring(with: prefix.contentRange)
        guard content.hasPrefix(":") else { return nil }
        let query = String(content.dropFirst())
        guard query.allSatisfy({ $0.isLetter }) else { return nil }
        let matches = NoteMacro.all.filter { $0.offeredName(for: query) != nil }
        guard !matches.isEmpty else { return nil }
        return WidgetCompletion(range: NSRange(location: prefix.start, length: prefix.contentEnd - prefix.start),
                                query: query, matches: matches, selected: 0)
    }

    /// Shows, updates or hides the list of widgets, or of variables, to match the text at the
    /// caret. Only typing opens the list of variables; moving the caret just keeps it up to date.
    func updateWidgetCompletion(typing: Bool = true) {
        var next = widgetCompletionCandidate()
        if let dismissed = dismissedWidgetCompletion {
            if let candidate = next, candidate.range == dismissed.range, candidate.query == dismissed.query {
                next = nil
            } else {
                dismissedWidgetCompletion = nil
            }
        }
        // Keep the highlighted row while it still matches.
        if let current = widgetCompletion, var candidate = next,
           let kept = candidate.matches.firstIndex(of: current.selectedMacro) {
            candidate.selected = kept
            next = candidate
        }

        var nextOperations = next == nil ? operationCompletionCandidate() : nil
        if let dismissed = dismissedOperationCompletion {
            if let candidate = nextOperations, candidate.range.location == dismissed.range.location {
                nextOperations = nil
            } else {
                dismissedOperationCompletion = nil
            }
        }
        if !typing && operationCompletion == nil { nextOperations = nil }
        // The list opened with ⌘. stays while the selection does.
        if nextOperations == nil, next == nil, let current = operationCompletion, current.explicit,
           selectedRanges.count == 1, selectedRange() == current.range {
            nextOperations = current
        }
        if let current = operationCompletion, var candidate = nextOperations,
           let kept = candidate.matches.firstIndex(of: current.selectedOperation) {
            candidate.selected = kept
            nextOperations = candidate
        }

        var nextVariables = next == nil && nextOperations == nil ? variableCompletionCandidate() : nil
        if let dismissed = dismissedVariableCompletion {
            if let candidate = nextVariables, candidate.range.location == dismissed.range.location {
                nextVariables = nil
            } else {
                dismissedVariableCompletion = nil
            }
        }
        if !typing && variableCompletion == nil { nextVariables = nil }
        if let current = variableCompletion, var candidate = nextVariables,
           let kept = candidate.matches.firstIndex(where: { $0.key == current.selectedVariable.key }) {
            candidate.selected = kept
            nextVariables = candidate
        }

        let nextTags = next == nil && nextOperations == nil && nextVariables == nil
            ? nextTagCompletion(typing: typing) : nil

        guard next != widgetCompletion || nextVariables != variableCompletion
                || nextOperations != operationCompletion || nextTags != tagCompletion
        else { return }
        widgetCompletion = next
        operationCompletion = nextOperations
        variableCompletion = nextVariables
        tagCompletion = nextTags
        showCompletionMenu()
    }

    /// Whether the caret (or any part of the selection) is in the text a `:math` can see.
    var selectionIsInMathArea: Bool {
        let areas = widgetResults.mathAreas
        guard !areas.isEmpty else { return false }
        return selectedRanges.map(\.rangeValue).contains { sel in
            areas.contains { area in
                sel.location >= area.location && sel.location <= NSMaxRange(area)
                    || NSIntersectionRange(sel, area).length > 0
            }
        }
    }

    /// macOS offers its own answers to math typed in a text view (Math Results), which would
    /// clash with a `:math`'s answers. It's turned off while the caret is in a math area.
    func updateSystemMathCompletion() {
        guard #available(macOS 15.0, *) else { return }
        let wanted: NSTextInputTraitType = selectionIsInMathArea ? .no : .default
        if mathExpressionCompletionType != wanted { mathExpressionCompletionType = wanted }
    }

    /// The variables set above the caret's line in the math area it's in, matching the name
    /// being typed. A name can be several words, so the longest typed run that matches wins.
    func variableCompletionCandidate() -> VariableCompletion? {
        let sel = selectedRange()
        guard isEditable, !hasMarkedText(), !hasExtraCursors, selectedRanges.count == 1, sel.length == 0,
              !widgetResults.variables.isEmpty else { return nil }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: sel.location)
        guard sel.location > prefix.contentStart, sel.location <= prefix.contentEnd, !isInCodeBlock(prefix) else { return nil }
        let isWordChar: (Character) -> Bool = { $0.isLetter || $0.isNumber || $0 == "_" }
        if sel.location < prefix.contentEnd,
           let next = ns.substring(with: NSRange(location: sel.location, length: 1)).first, isWordChar(next) { return nil }

        // What this line can use: the variables set on earlier lines of its area, latest value.
        var known: [WidgetEngine.Variable] = []
        for variable in widgetResults.variables
        where variable.line < prefix.start && prefix.start >= variable.area.location && prefix.start <= NSMaxRange(variable.area) {
            if let i = known.firstIndex(where: { $0.key == variable.key }) {
                known[i].value = variable.value
            } else {
                known.append(variable)
            }
        }
        guard !known.isEmpty else { return nil }

        let typed = Array(ns.substring(with: NSRange(location: prefix.contentStart, length: sel.location - prefix.contentStart)))
        guard let last = typed.last, isWordChar(last) else { return nil }
        var runStart = typed.count
        while runStart > 0, isWordChar(typed[runStart - 1]) || typed[runStart - 1] == " " { runStart -= 1 }
        for start in runStart..<typed.count {
            guard typed[start].isLetter || typed[start] == "_", start == 0 || !isWordChar(typed[start - 1]) else { continue }
            let query = String(typed[start...])
            let normalized = query.split(separator: " ").joined(separator: " ").lowercased()
            let matches = known.filter { $0.key.hasPrefix(normalized) && $0.key != normalized }
            guard !matches.isEmpty else { continue }
            let length = (query as NSString).length
            return VariableCompletion(range: NSRange(location: sel.location - length, length: length),
                                      query: query, matches: matches, selected: 0)
        }
        return nil
    }

    /// What the list shows now: widgets or variables, or nothing.
    var completionMenuContent: CompletionMenu.Content? {
        if let completion = widgetCompletion {
            return CompletionMenu.Content(
                rows: completion.matches.map { macro in
                    let offered = macro.offeredName(for: completion.query) ?? macro.name
                    let detail = offered == macro.name ? macro.summary : "\(macro.summary) (:\(macro.name))"
                    return CompletionMenu.Row(title: ":" + offered, detail: detail)
                },
                selected: completion.selected, anchor: completion.range.location)
        }
        if let completion = operationCompletion {
            return CompletionMenu.Content(
                rows: completion.matches.map { CompletionMenu.Row(title: $0.template, detail: $0.name) },
                selected: completion.selected, anchor: completion.range.location, atCaret: completion.explicit,
                filter: completion.explicit ? completion.query : nil)
        }
        if let completion = variableCompletion {
            return CompletionMenu.Content(
                rows: completion.matches.map { CompletionMenu.Row(title: $0.name, detail: "= " + Numbers.format($0.value)) },
                selected: completion.selected, anchor: completion.range.location)
        }
        if let completion = tagCompletion { return completion.menuContent }
        return nil
    }

    func showCompletionMenu() { Self.presentCompletionMenu(self, completionMenuContent) }

    /// Shows the list. Checks swap it out so no popover appears.
    nonisolated(unsafe) static var presentCompletionMenu: (NoteTextView, CompletionMenu.Content?) -> Void = { view, content in
        CompletionMenu.update(for: view, content: content)
    }

    func hideCompletionMenu() {
        guard widgetCompletion != nil || variableCompletion != nil || operationCompletion != nil
                || tagCompletion != nil
        else { return }
        widgetCompletion = nil
        variableCompletion = nil
        operationCompletion = nil
        tagCompletion = nil
        showCompletionMenu()
    }

    /// Takes the row at `index` of whichever list is showing.
    func chooseCompletion(at index: Int) {
        if let completion = widgetCompletion, completion.matches.indices.contains(index) {
            insertMacro(completion.matches[index], replacing: completion.range)
        } else if let completion = operationCompletion, completion.matches.indices.contains(index) {
            insertOperation(completion.matches[index], completion: completion)
        } else if let completion = variableCompletion, completion.matches.indices.contains(index) {
            insertVariable(completion.matches[index], replacing: completion.range)
        } else if let completion = tagCompletion, let name = completion.name(at: index) {
            insertTag(name, replacing: completion.range)
        }
    }

    /// Handles a key while a list is showing. Returns false to handle it normally.
    func handleWidgetMenuCommand(_ selector: Selector) -> Bool {
        guard let content = completionMenuContent else { return false }
        let count = content.rows.count
        var selected = content.selected
        switch selector {
        case #selector(moveDown(_:)):
            selected = (selected + 1) % count
        case #selector(moveUp(_:)):
            selected = (selected + count - 1) % count
        case #selector(insertNewline(_:)), #selector(insertTab(_:)), #selector(insertLineBreak(_:)):
            chooseCompletion(at: selected)
            return true
        case #selector(cancelOperation(_:)), #selector(complete(_:)):
            dismissedWidgetCompletion = widgetCompletion
            dismissedVariableCompletion = variableCompletion
            dismissedOperationCompletion = operationCompletion
            hideCompletionMenu()
            return true
        default:
            return false
        }
        widgetCompletion?.selected = selected
        variableCompletion?.selected = selected
        operationCompletion?.selected = selected
        tagCompletion?.selected = selected
        showCompletionMenu()
        return true
    }

    /// Typing a space right after a widget's whole name (`:sum `) makes the widget.
    func completeWidget(onTyping typed: String) -> Bool {
        guard typed == " ", let candidate = widgetCompletionCandidate(),
              let macro = NoteMacro.named(candidate.query), candidate.matches.contains(macro) else { return false }
        insertMacro(macro, replacing: candidate.range)
        return true
    }

    func insertMacro(_ macro: NoteMacro, replacing range: NSRange) {
        switch macro {
        case .widget(.numlist): insertNumlist(replacing: range)
        case .widget(let kind): insertWidget(kind, replacing: range)
        case .table: insertTable(replacing: range)
        case .stamp(let kind): insertStamp(kind, replacing: range)
        }
    }

    /// Replaces `range` (a line's text) with a widget, and leaves the caret on an empty line
    /// below it.
    func insertWidget(_ kind: NoteWidget.Kind, replacing range: NSRange) {
        dismissedWidgetCompletion = nil
        hideCompletionMenu()
        var attrs = attributesForInsertion(at: range)
        attrs[.stBold] = nil
        attrs[.stItalic] = nil
        attrs[.stHighlight] = nil
        attrs[.stStrikethrough] = nil
        let out = WidgetAttachment.string(for: WidgetBlock(kind: kind), attributes: attrs)
        let end = NSMaxRange(range)
        let nextLine = end < ns.length ? LineParser.parse(ownedStorage, paragraphContaining: end + 1) : nil
        let reuseNextLine = end < ns.length && nextLine.map { $0.start == end + 1 && $0.paragraphRange.length <= 1 && $0.isContentEmpty } == true
        if !reuseNextLine { out.append(NSAttributedString(string: "\n", attributes: attrs)) }
        asSeparateUndoStep {
            guard shouldChangeText(in: range, replacementString: out.string) else { return }
            ownedStorage.replaceCharacters(in: range, with: out)
            didChangeText()
            undoManager?.setActionName("Insert Widget")
        }
        setSelectedRange(NSRange(location: range.location + 2, length: 0))
        scrollRangeToVisible(selectedRange())
    }

    /// Replaces the typed part of a name with the whole variable name.
    func insertVariable(_ variable: WidgetEngine.Variable, replacing range: NSRange) {
        hideCompletionMenu()
        let length = (variable.name as NSString).length
        asSeparateUndoStep {
            applyEdits([(range, variable.name)], selection: NSRange(location: range.location + length, length: 0),
                       actionName: "Complete Name")
        }
        // Completing never reopens the list for the same name.
        hideCompletionMenu()
    }

    // MARK: Selecting answers

    /// Where the answer drawn after `location` is, in view coordinates.
    func answerRect(at location: Int) -> NSRect? {
        noteLayoutManager.mathAnswerLayout(at: location)?.rect.offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    /// The answer under `point` (view coordinates): the location of the character it's drawn after.
    func mathAnswer(at point: NSPoint) -> Int? {
        noteLayoutManager.mathAnswers.keys.sorted().first { location in
            answerRect(at: location).map { $0.insetBy(dx: -2, dy: -1).contains(point) } ?? false
        }
    }

    /// Selects the answer drawn after `location`, as one piece. The caret waits at the end of
    /// its line, hidden, so typing carries on there.
    func selectAnswer(at location: Int) {
        guard noteLayoutManager.mathAnswers[location] != nil else { return }
        window?.makeFirstResponder(self)
        isSelectingAnswer = true
        setSelectedRange(NSRange(location: location + 1, length: 0))
        isSelectingAnswer = false
        selectedAnswer = location
    }

    /// The selected answer's text, as shown.
    var selectedAnswerText: String? {
        selectedAnswer.flatMap { noteLayoutManager.mathAnswers[$0] }
    }
}

// MARK: - The list of widgets, variables or tags

/// A small popover under the caret listing the widgets or variables that match what's been
/// typed. It never takes the keyboard: the note keeps typing, and arrow keys, Return, Tab and
/// Escape are passed to it by the note.
final class CompletionMenu: NSViewController {

    struct Row: Equatable {
        var title: String
        var detail: String
    }

    struct Content: Equatable {
        var rows: [Row]
        var selected: Int
        /// The character the popover points at.
        var anchor: Int
        /// Points at the caret just before `anchor`, rather than at the character there.
        var atCaret = false
        /// For a list narrowed by typing that doesn't go into the note: what's been typed,
        /// shown above the rows.
        var filter: String?
    }

    private static var shown: (popover: NSPopover, menu: CompletionMenu, view: NSView)?

    private(set) var content: Content
    private weak var textView: CompletionMenuHost?
    private let stack = NSStackView()

    init(content: Content, textView: CompletionMenuHost) {
        self.content = content
        self.textView = textView
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    static func update(for view: CompletionMenuHost, content: Content?) {
        guard let content, view.window != nil else {
            if let shown, shown.view === view {
                shown.popover.close()
                Self.shown = nil
            }
            return
        }
        let anchor = view.completionAnchor(content)
        // Moving the highlight redraws the list in place; a different list gets a popover of its own size.
        if let shown, shown.view === view, shown.menu.content.rows == content.rows, shown.menu.content.anchor == content.anchor,
           shown.menu.content.filter == content.filter {
            shown.menu.content = content
            shown.menu.reload()
            return
        }
        shown?.popover.close()
        let menu = CompletionMenu(content: content, textView: view)
        let popover = NSPopover()
        popover.behavior = .applicationDefined
        popover.animates = false
        popover.contentViewController = menu
        popover.show(relativeTo: anchor, of: view, preferredEdge: .maxY)
        shown = (popover, menu, view)
    }

    override func loadView() {
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 2
        stack.edgeInsets = NSEdgeInsets(top: 6, left: 6, bottom: 6, right: 6)
        view = stack
        reload()
    }

    func reload() {
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        // The details line up in a column after the widest title.
        let titleWidth = max(52, ceil(content.rows.map { CompletionMenuRow.titleWidth($0.title) }.max() ?? 0))
        let rows = content.rows.enumerated().map { i, row in
            CompletionMenuRow(row, selected: i == content.selected, titleWidth: titleWidth) { [weak self] in self?.choose(i) }
        }
        // Sized from the rows: the popover pins its view's frame, so the stack can't report a
        // smaller size by itself when the list gets shorter.
        var views: [NSView] = rows
        if let filter = content.filter {
            let label = NSTextField(labelWithString: filter.isEmpty ? "Type to find an operation" : filter)
            label.font = filter.isEmpty ? .systemFont(ofSize: 12) : .systemFont(ofSize: 12, weight: .medium)
            label.textColor = filter.isEmpty ? .tertiaryLabelColor : .labelColor
            let icon = NSImageView(image: NSImage(systemSymbolName: "magnifyingglass", accessibilityDescription: "Find")?
                .withSymbolConfiguration(.init(pointSize: 11, weight: .medium)) ?? NSImage())
            icon.contentTintColor = .secondaryLabelColor
            let header = NSStackView(views: [icon, label])
            header.spacing = 5
            header.edgeInsets = NSEdgeInsets(top: 2, left: 8, bottom: 3, right: 10)
            views.insert(header, at: 0)
        }
        let width = ceil(views.map(\.fittingSize.width).max() ?? 0)
        var height = stack.edgeInsets.top + stack.edgeInsets.bottom + stack.spacing * CGFloat(max(0, views.count - 1))
        for row in views {
            height += row.fittingSize.height
            stack.addArrangedSubview(row)
            row.widthAnchor.constraint(equalToConstant: width).isActive = true
        }
        let size = NSSize(width: width + stack.edgeInsets.left + stack.edgeInsets.right, height: ceil(height))
        preferredContentSize = size
        view.setFrameSize(size)
    }

    private func choose(_ index: Int) {
        guard let textView else { return }
        textView.window?.makeKey()
        textView.window?.makeFirstResponder(textView)
        textView.chooseCompletion(at: index)
    }
}

/// One row of the list: a name, and what it does or holds.
private final class CompletionMenuRow: NSView {
    private let onChoose: () -> Void
    private let selected: Bool

    static let titleFont = NSFont.monospacedSystemFont(ofSize: 13, weight: .semibold)

    static func titleWidth(_ title: String) -> CGFloat {
        let label = NSTextField(labelWithString: title)
        label.font = titleFont
        return label.fittingSize.width
    }

    init(_ content: CompletionMenu.Row, selected: Bool, titleWidth: CGFloat, onChoose: @escaping () -> Void) {
        self.onChoose = onChoose
        self.selected = selected
        super.init(frame: .zero)
        let name = NSTextField(labelWithString: content.title)
        name.font = Self.titleFont
        let detail = NSTextField(labelWithString: content.detail)
        detail.font = .systemFont(ofSize: 12)
        detail.textColor = selected ? .alternateSelectedControlTextColor : .secondaryLabelColor
        name.textColor = selected ? .alternateSelectedControlTextColor : .labelColor
        let row = NSStackView(views: [name, detail])
        row.spacing = 10
        row.edgeInsets = NSEdgeInsets(top: 3, left: 8, bottom: 3, right: 10)
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: leadingAnchor), row.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor),
            row.topAnchor.constraint(equalTo: topAnchor), row.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        name.widthAnchor.constraint(equalToConstant: titleWidth).isActive = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func draw(_ dirtyRect: NSRect) {
        guard selected else { return }
        NSColor.selectedContentBackgroundColor.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 5, yRadius: 5).fill()
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) { onChoose() }
}

/// A text view the list of widgets can be shown for: a note's text, or a table cell's.
protocol CompletionMenuHost: NSTextView {
    /// Where the list points, for `content`.
    func completionAnchor(_ content: CompletionMenu.Content) -> NSRect
    /// Takes the row at `index`.
    func chooseCompletion(at index: Int)
}

extension NoteTextView: CompletionMenuHost {
    func completionAnchor(_ content: CompletionMenu.Content) -> NSRect {
        content.atCaret ? caretRect(at: content.anchor) : rect(forCharacterAt: content.anchor)
    }
}

// MARK: - What a count counts

/// Which way a `:count`, `:sum` or `:math` looks, at the top of its options: Up & Down, Up or Down.
final class DirectionPopUp: NSPopUpButton {
    static let choices: [NoteWidget.Direction] = [.both, .up, .down]
    private var onChange: (NoteWidget.Direction) -> Void = { _ in }

    convenience init(_ direction: NoteWidget.Direction, onChange: @escaping (NoteWidget.Direction) -> Void) {
        self.init(frame: .zero, pullsDown: false)
        self.onChange = onChange
        addItems(withTitles: Self.choices.map { $0.arrow + "  " + $0.title })
        selectItem(at: Self.choices.firstIndex(of: direction) ?? 0)
        toolTip = "Which way it looks, to the nearest :end"
        target = self
        action = #selector(chose(_:))
    }

    @objc private func chose(_ sender: Any?) { onChange(Self.choices[max(0, indexOfSelectedItem)]) }
}

/// The popover for a `:count`: what it counts, picked from a menu, then the options for that
/// mode, then the ones every mode has. Changes apply as they're made; a regex once it's entered.
final class CountOptionsEditor: NSViewController {
    private var options: NoteWidget.CountOptions
    private let onChange: (NoteWidget.CountOptions) -> Void
    private let direction: DirectionPopUp
    private let mode = NSPopUpButton(frame: .zero, pullsDown: false)
    private let whitespace = NSButton(checkboxWithTitle: "Include spaces", target: nil, action: nil)
    private let punctuation = NSButton(checkboxWithTitle: "Include punctuation and symbols", target: nil, action: nil)
    private let blankLines = NSButton(checkboxWithTitle: "Include blank lines", target: nil, action: nil)
    private let pattern = NSTextField()
    private let cheatSheet = NSButton(title: "Regular expression syntax cheat sheet", target: nil, action: nil)
    private let ignoreCase = NSButton(checkboxWithTitle: "Case-insensitive", target: nil, action: nil)
    private let ignoreHeadings = NSButton(checkboxWithTitle: "Ignore headings", target: nil, action: nil)
    private let ignoreCode = NSButton(checkboxWithTitle: "Ignore code", target: nil, action: nil)
    private let ignoreCollapsed = NSButton(checkboxWithTitle: "Ignore collapsed sections", target: nil, action: nil)
    private let ignoreTables = NSButton(checkboxWithTitle: "Ignore tables", target: nil, action: nil)

    static let cheatSheetURL = URL(string: "https://developer.mozilla.org/en-US/docs/Web/JavaScript/Guide/Regular_expressions/Cheatsheet")!

    init(options: NoteWidget.CountOptions, direction: NoteWidget.Direction = .both,
         onChange: @escaping (NoteWidget.CountOptions) -> Void, onDirection: @escaping (NoteWidget.Direction) -> Void = { _ in }) {
        self.options = options
        self.onChange = onChange
        self.direction = DirectionPopUp(direction, onChange: onDirection)
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func loadView() {
        mode.addItems(withTitles: NoteWidget.CountOptions.Mode.allCases.map(\.title))
        for control in [mode, whitespace, punctuation, blankLines, pattern, ignoreCase,
                        ignoreHeadings, ignoreCode, ignoreCollapsed, ignoreTables] as [NSControl] {
            control.target = self
            control.action = #selector(changed(_:))
        }
        ignoreCode.toolTip = "Leaves out text in backticks and code blocks"
        pattern.placeholderString = "Regular expression"
        pattern.font = .monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
        pattern.cell?.sendsActionOnEndEditing = true
        cheatSheet.isBordered = false
        cheatSheet.attributedTitle = NSAttributedString(string: cheatSheet.title, attributes: [
            .foregroundColor: NSColor.linkColor, .font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize),
        ])
        cheatSheet.target = self
        cheatSheet.action = #selector(openCheatSheet(_:))
        cheatSheet.toolTip = Self.cheatSheetURL.absoluteString

        let top = NSStackView(views: [mode, direction])
        top.spacing = 8
        let views: [NSView] = [top, pattern, cheatSheet, whitespace, punctuation, blankLines, ignoreCase,
                               ignoreHeadings, ignoreCode, ignoreCollapsed, ignoreTables]
        let (container, stack) = Self.popoverContent(views, spacing: 6)
        stack.setCustomSpacing(12, after: top)
        stack.setCustomSpacing(10, after: cheatSheet)
        NSLayoutConstraint.activate([
            mode.widthAnchor.constraint(greaterThanOrEqualToConstant: 120),
            pattern.widthAnchor.constraint(equalToConstant: 240),
        ])
        view = container
        refresh()
    }

    private func refresh() {
        mode.selectItem(at: NoteWidget.CountOptions.Mode.allCases.firstIndex(of: options.mode) ?? 0)
        for (box, on) in [(whitespace, options.whitespace), (punctuation, options.punctuation),
                          (blankLines, options.blankLines), (ignoreCase, options.ignoreCase),
                          (ignoreHeadings, options.ignoreHeadings), (ignoreCode, options.ignoreCode),
                          (ignoreCollapsed, options.ignoreCollapsed), (ignoreTables, options.ignoreTables)] {
            box.state = on ? .on : .off
        }
        if pattern.currentEditor() == nil { pattern.stringValue = options.pattern }
        let shown: [NoteWidget.CountOptions.Mode: [NSView]] = [
            .characters: [whitespace, punctuation], .lines: [blankLines], .regex: [pattern, cheatSheet, ignoreCase],
        ]
        for view in [whitespace, punctuation, blankLines, pattern, cheatSheet, ignoreCase] as [NSView] {
            view.isHidden = !(shown[options.mode] ?? []).contains(view)
        }
        // Sized to what's showing.
        view.layoutSubtreeIfNeeded()
        preferredContentSize = view.fittingSize
        view.setFrameSize(view.fittingSize)
    }

    @objc private func changed(_ sender: Any?) {
        options.mode = NoteWidget.CountOptions.Mode.allCases[max(0, mode.indexOfSelectedItem)]
        options.whitespace = whitespace.state == .on
        options.punctuation = punctuation.state == .on
        options.blankLines = blankLines.state == .on
        options.pattern = pattern.stringValue
        options.ignoreCase = ignoreCase.state == .on
        options.ignoreHeadings = ignoreHeadings.state == .on
        options.ignoreCode = ignoreCode.state == .on
        options.ignoreCollapsed = ignoreCollapsed.state == .on
        options.ignoreTables = ignoreTables.state == .on
        refresh()
        onChange(options)
    }

    override func viewWillDisappear() {
        super.viewWillDisappear()
        // A regex typed but not yet entered still counts.
        if pattern.currentEditor() != nil, pattern.stringValue != options.pattern { changed(pattern) }
    }

    @objc private func openCheatSheet(_ sender: Any?) { NSWorkspace.shared.open(Self.cheatSheetURL) }
}

/// The popover for a `:sum`: every number on a line or only the one that ends it, and
/// what to leave out.
final class SumOptionsEditor: NSViewController {
    private var options: NoteWidget.SumOptions
    private let onChange: (NoteWidget.SumOptions) -> Void
    private let direction: DirectionPopUp
    private let endOfLine = NSButton(radioButtonWithTitle: "End of line", target: nil, action: nil)
    private let everything = NSButton(radioButtonWithTitle: "Everything", target: nil, action: nil)
    // Worded as a count's are.
    private let headings = NSButton(checkboxWithTitle: "Ignore headings", target: nil, action: nil)
    private let code = NSButton(checkboxWithTitle: "Ignore code", target: nil, action: nil)
    private let collapsed = NSButton(checkboxWithTitle: "Ignore collapsed sections", target: nil, action: nil)
    private let tables = NSButton(checkboxWithTitle: "Ignore tables", target: nil, action: nil)
    private let quotes = NSButton(checkboxWithTitle: "Ignore quoted text", target: nil, action: nil)

    init(options: NoteWidget.SumOptions, direction: NoteWidget.Direction = .both,
         onChange: @escaping (NoteWidget.SumOptions) -> Void, onDirection: @escaping (NoteWidget.Direction) -> Void = { _ in }) {
        self.options = options
        self.onChange = onChange
        self.direction = DirectionPopUp(direction, onChange: onDirection)
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    private func detail(_ text: String) -> NSTextField {
        let label = NSTextField(wrappingLabelWithString: text)
        label.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        label.textColor = .secondaryLabelColor
        label.preferredMaxLayoutWidth = 240
        return label
    }

    override func loadView() {
        for control in [endOfLine, everything, headings, code, collapsed, tables, quotes] {
            control.target = self
            control.action = #selector(changed(_:))
        }
        code.toolTip = "Leaves out numbers in backticks and code blocks"
        quotes.toolTip = "Leaves out numbers in double quotation marks"
        let endDetail = detail("Only a number that ends its line")
        let everythingDetail = detail("Every number anywhere in a line")
        let modes = NSStackView(views: [endOfLine, endDetail, everything, everythingDetail])
        modes.orientation = .vertical
        modes.alignment = .leading
        modes.spacing = 3
        modes.setCustomSpacing(10, after: endDetail)
        let ignores = NSStackView(views: [headings, code, collapsed, tables, quotes])
        ignores.orientation = .vertical
        ignores.alignment = .leading
        ignores.spacing = 6
        let (container, _) = Self.popoverContent([direction, modes, ignores], spacing: 14)
        for label in [endDetail, everythingDetail] {
            label.leadingAnchor.constraint(equalTo: modes.leadingAnchor, constant: 20).isActive = true
        }
        view = container
        refresh()
        container.layoutSubtreeIfNeeded()
        preferredContentSize = container.fittingSize
        container.setFrameSize(container.fittingSize)
    }

    private func refresh() {
        endOfLine.state = options.endOfLine ? .on : .off
        everything.state = options.endOfLine ? .off : .on
        for (box, on) in [(headings, options.ignoreHeadings), (code, options.ignoreCode), (collapsed, options.ignoreCollapsed),
                          (tables, options.ignoreTables), (quotes, options.ignoreQuotes)] {
            box.state = on ? .on : .off
        }
    }

    @objc private func changed(_ sender: Any?) {
        if sender as? NSButton === endOfLine { options.endOfLine = true }
        if sender as? NSButton === everything { options.endOfLine = false }
        options.ignoreHeadings = headings.state == .on
        options.ignoreCode = code.state == .on
        options.ignoreCollapsed = collapsed.state == .on
        options.ignoreTables = tables.state == .on
        options.ignoreQuotes = quotes.state == .on
        refresh()
        onChange(options)
    }
}

/// The popover for a `:math`: which way it looks, whether answers that are fractions show as
/// one (and how), and whether headings are worked out.
final class MathOptionsEditor: NSViewController {
    private var options: NoteWidget.MathOptions
    private let onChange: (NoteWidget.MathOptions) -> Void
    private let direction: DirectionPopUp
    private let fractions = NSButton(checkboxWithTitle: "Show fractions", target: nil, action: nil)
    private let improper = NSButton(checkboxWithTitle: "Show as improper fraction", target: nil, action: nil)
    private let headings = NSButton(checkboxWithTitle: "Ignore headings", target: nil, action: nil)

    init(options: NoteWidget.MathOptions, direction: NoteWidget.Direction = .both,
         onChange: @escaping (NoteWidget.MathOptions) -> Void, onDirection: @escaping (NoteWidget.Direction) -> Void = { _ in }) {
        self.options = options
        self.onChange = onChange
        self.direction = DirectionPopUp(direction, onChange: onDirection)
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func loadView() {
        for control in [fractions, improper, headings] {
            control.target = self
            control.action = #selector(changed(_:))
        }
        let detail = NSTextField(wrappingLabelWithString: "Answers that are fractions show as one too, after the decimal: 3.25 (3 + 1/4)")
        detail.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        detail.textColor = .secondaryLabelColor
        detail.preferredMaxLayoutWidth = 220
        let (container, stack) = Self.popoverContent([direction, fractions, detail, improper, headings], spacing: 6)
        stack.setCustomSpacing(12, after: direction)
        stack.setCustomSpacing(12, after: improper)
        NSLayoutConstraint.activate([
            detail.widthAnchor.constraint(equalToConstant: 220),
            detail.leadingAnchor.constraint(equalTo: stack.leadingAnchor, constant: 20),
            improper.leadingAnchor.constraint(equalTo: stack.leadingAnchor, constant: 20),
        ])
        view = container
        refresh()
        container.layoutSubtreeIfNeeded()
        preferredContentSize = container.fittingSize
        container.setFrameSize(container.fittingSize)
    }

    private func refresh() {
        fractions.state = options.fractions ? .on : .off
        improper.state = options.improper ? .on : .off
        improper.isEnabled = options.fractions
        headings.state = options.ignoreHeadings ? .on : .off
    }

    @objc private func changed(_ sender: Any?) {
        options.fractions = fractions.state == .on
        options.improper = improper.state == .on
        options.ignoreHeadings = headings.state == .on
        refresh()
        onChange(options)
    }
}
