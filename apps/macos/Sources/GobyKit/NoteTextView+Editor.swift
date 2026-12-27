import AppKit
import GobyCore
import GobyRust

// The note's editor is the Rust core's (`NoteEditor`, core/src/editor/; specs/old/edit-api.md): it holds the note's
// text, formatting, objects and lines' data, decides what an edit does, and keeps undo. The text view sends it what the
// person did (`perform`) and makes the changes it gives back (`apply`).
//
// What the view changes itself (a spelling correction, text dragged in, an image resized, AppKit's own commands) goes to
// the core as it is once it's made (`recordNativeEdit`), and is undone like any other edit. Text an input method is
// composing is the view's alone, until it's finished and typed.

/// A note's undo history, which the core keeps: what the window, the Edit menu and the note's tables ask.
final class NoteUndoManager: UndoManager {
    private unowned let view: NoteTextView
    /// What each step is called, by how many steps there were once it was made.
    private var names: [Int: String] = [:]
    private var level = 0
    private var changing: Change?
    private enum Change { case undo, redo }
    /// Whether the next edit the view makes is part of the last one's step: it's the same event's, and nothing has
    /// parted them.
    private(set) var joins = false
    private var registering = true

    init(_ view: NoteTextView) {
        self.view = view
        super.init()
    }

    private var count: Int { Int(view.core.undoCount()) }

    override var canUndo: Bool { view.core.canUndo() }
    override var canRedo: Bool { view.core.canRedo() }
    override var isUndoing: Bool { changing == .undo }
    override var isRedoing: Bool { changing == .redo }
    override var undoActionName: String { canUndo ? names[count] ?? "" : "" }
    override var redoActionName: String { canRedo ? names[count + 1] ?? "" : "" }
    override var undoMenuItemTitle: String { undoMenuTitle(forUndoActionName: undoActionName) }
    override var redoMenuItemTitle: String { redoMenuTitle(forUndoActionName: redoActionName) }
    override func setActionName(_ name: String) { if count > 0, changing == nil { names[count] = name } }

    override func undo() { change(.undo) }
    override func redo() { change(.redo) }

    private func change(_ kind: Change) {
        guard kind == .undo ? canUndo : canRedo else { return }
        view.settleNativeEdits()
        part()
        changing = kind
        view.changeHistory(redo: kind == .redo)
        changing = nil
        NotificationCenter.default.post(name: kind == .undo ? .NSUndoManagerDidUndoChange : .NSUndoManagerDidRedoChange, object: self)
    }

    override var groupingLevel: Int { level }
    override func beginUndoGrouping() {
        if level == 0 { joins = false }
        level += 1
    }
    override func endUndoGrouping() {
        level = max(0, level - 1)
        if level == 0 { part() }
    }
    override func removeAllActions() { view.core.forgetUndo(); names = [:]; part() }
    override func disableUndoRegistration() { registering = false }
    override func enableUndoRegistration() { registering = true }
    /// (AppKit registers its own edits with any manager that says it takes them.)
    override var isUndoRegistrationEnabled: Bool { false }

    /// The next edit the view makes is a step of its own.
    func part() { joins = false }

    /// How the edit the view just made counts.
    func next() -> RecordedEdit {
        guard registering, changing == nil else { return .unrecorded }
        return joins ? .joined : .step
    }

    /// After an edit, when there were `before` steps: those it made are called `name` (a paste's second is its formatting).
    func edited(from before: Int, name: String) {
        if count > before { names = names.filter { $0.key <= before }; (before + 1...count).forEach { names[$0] = $0 > before + 1 && name == "Paste" ? "Paste Formatting" : name } }
        NotificationCenter.default.post(name: .NSUndoManagerDidCloseUndoGroup, object: self)
    }

    /// After an edit the view made: those that follow in this event join it.
    func recorded(from before: Int, name: String) {
        guard registering else { return }
        edited(from: before, name: name)
        joins = true
        if level == 0 { DispatchQueue.main.async { [weak self] in self?.part() } }
    }

    /// After changes from elsewhere took `gone` steps from the oldest.
    func dropped(_ gone: Int) {
        guard gone > 0 else { return }
        names = Dictionary(uniqueKeysWithValues: names.filter { $0.key > gone }.map { ($0.key - gone, $0.value) })
    }
}

/// Characters the view has changed itself: where they are now, and how many there were.
struct NativeEdit {
    var range: NSRange
    var oldLength: Int
    /// The cursors before it.
    var before: [TextSpan]

    /// Taking in another edit, which left `edited` changed by `delta` characters.
    mutating func join(_ edited: NSRange, delta: Int) {
        let start = min(range.location, edited.location)
        let end = max(NSMaxRange(range) + (edited.location < NSMaxRange(range) || delta >= 0 && edited.location <= NSMaxRange(range) ? delta : 0), NSMaxRange(edited))
        let change = range.length - oldLength + delta
        range = NSRange(location: start, length: end - start)
        oldLength = range.length - change
    }
}

extension NSRange {
    init(_ s: TextSpan) { self.init(location: Int(s.location), length: Int(s.length)) }
    var span: TextSpan { TextSpan(location: UInt32(location), length: UInt32(length)) }
}

extension NoteTextView {
    // MARK: Asking the core

    var coreSettings: EditSettings {
        let quotes = [0x22, 0x27].compactMap { smartQuotes(for: $0) }.flatMap { [$0.open, $0.close] }
        let formats = (0..<max(1, Settings.shared.numlistLevels.count)).map { OpenNote.format(Settings.shared.numlistFormat(forIndent: $0)) }
        return EditSettings(autoPairs: autoPairsEnabled ? autoPairOpeners.sorted().map { String(utf16CodeUnits: [$0], count: 1) } : [],
                            smartQuotes: quotes.count == 4 ? quotes.map { String(utf16CodeUnits: [$0], count: 1) } : nil,
                            tabTypesTab: Settings.shared.tabKey == .typesTab, numberedFormats: formats, widgetChar: NoteWidget.character,
                            widgetAliases: Settings.shared.widgetAliases.flatMap { name, aliases in aliases.map { WidgetAlias(alias: $0, name: name) } }
                                .sorted { ($0.name, $0.alias) < ($1.name, $1.alias) },
                            autoChecklistWidgets: autoChecklistWidgets)
    }

    /// Gives the core the settings, if any has changed.
    func updateCoreSettings() {
        let settings = coreSettings
        guard settings != sentSettings else { return }
        sentSettings = settings
        core.setSettings(settings: settings)
    }

    /// Every cursor, the primary one first. One just past a collapsed line's ellipsis is at the end of what's hidden.
    var coreSelection: [TextSpan] {
        if let section = sectionPastEllipsis { return [NSRange(location: endOfHidden(section.hidden), length: 0).span] }
        let (cursors, primary) = cursorsWithPrimary()
        return [cursors[primary].range.span] + cursors.enumerated().filter { $0.offset != primary }.map(\.element.range.span)
    }

    private func endOfHidden(_ hidden: NSRange) -> Int {
        let end = NSMaxRange(hidden)
        return end > hidden.location && LineParser.isNewline(ns.character(at: end - 1)) ? end - 1 : end
    }

    /// Does what the person did, at the cursors (or at `ranges`, the main one first). False when nothing came of it.
    @discardableResult
    func perform(_ input: EditInput, at ranges: [NSRange]? = nil, name: String = "Typing") -> Bool {
        guard isEditable else { return false }
        if let checklist { return checklist.perform(input, at: ranges, name: name) }
        settleNativeEdits()
        updateCoreSettings()
        noteUndo.part()
        let sent = ranges?.map(\.span) ?? coreSelection
        let before = Int(core.undoCount())
        let result = core.input(input: input, selection: sent)
        apply(result, sent: ranges == nil ? sent : nil)
        noteUndo.edited(from: before, name: name)
        enterChecklist(result)
        return !result.changes.isEmpty || result.selection != sent
    }

    /// Goes into the checklist widget an edit put the caret in (one just made, or one an undo was in). False when it's in none.
    @discardableResult
    func enterChecklist(_ result: EditResult) -> Bool {
        guard !result.cells.isEmpty, let view = result.selection.first.flatMap({ checklistView(at: Int($0.location)) }) else { return false }
        view.focus(result.cells.map { NSRange($0.span) })
        return true
    }

    /// The formatting typed next, as the core names it.
    var typingKinds: [String] {
        let attrs = typingAttributes
        var kinds: [String] = []
        if attrs[.stBold] != nil { kinds.append("bold") }
        if attrs[.stItalic] != nil { kinds.append("italic") }
        if attrs[.stStrikethrough] != nil { kinds.append("strikethrough") }
        if let color = attrs[.stHighlight] as? String { kinds.append("highlight-" + color) }
        return kinds
    }

    /// Formatting set at a caret, for what's typed next, is what the core says.
    func takeTypingKinds() {
        let kinds = core.typingKinds(at: UInt32(selectedRange().location))
        var attrs = typingAttributes
        for (key, kind) in [(NSAttributedString.Key.stBold, "bold"), (.stItalic, "italic"), (.stStrikethrough, "strikethrough")] {
            attrs[key] = kinds.contains(kind) ? true : nil
        }
        attrs[.stHighlight] = kinds.first { $0.hasPrefix("highlight-") }.map { String($0.dropFirst("highlight-".count)) }
        attrs[.stInlineCode] = nil
        attrs[.stCodeBlock] = nil
        typingAttributes = attrs
    }

    // MARK: Making the core's changes

    /// Makes the changes an edit gave, and puts the cursors where it says. `sent`: the cursors as they were, if they
    /// were what the edit was made at.
    func apply(_ result: EditResult, sent: [TextSpan]? = nil) {
        let lists = result.changes.compactMap(checklistChange), tables = lists.isEmpty ? result.changes.compactMap(tableChange) : []
        if !lists.isEmpty, lists.count == result.changes.count {
            take(checklists: lists)
            verifyCore()
        } else if !tables.isEmpty, tables.count == result.changes.count {
            // Only what's in tables has changed: the text stays as it is, which saves laying the note out again.
            take(tables)
            verifyCore()
        } else if !result.changes.isEmpty {
            isApplyingCore = true
            let trailingBefore = ownedStorage.trailingLineStyle
            var pool = AttachmentPool()
            for change in result.changes { make(change, &pool) }
            isApplyingCore = false
            let lastStart = ownedStorage.lastParagraphStart
            lastLine = NSTextStorage.LastLine(style: ownedStorage.lineStyle(atParagraph: lastStart), isEmpty: lastStart == ns.length, start: lastStart)
            isFromCore = true
            didChangeText()
            isFromCore = false
            // A style given to an empty last line changes no text, so nothing after an edit numbered it.
            if ownedStorage.trailingLineStyle != trailingBefore { refreshNumlists() }
            pendingFoldReveal = false
            take(pool.changedTables)
            verifyCore()
        }
        if !result.selection.isEmpty, !(result.changes.isEmpty && result.selection == sent) { place(result.selection.map(NSRange.init)) }
        // An empty last line's look comes from the typing attributes, so they follow its style.
        if !result.changes.isEmpty, ownedStorage.lastParagraphStart == ns.length { typingAttributes = typingAttributes }
        if result.effects.contains(.beep) { NSSound.beep() }
    }

    /// The checklist widget a change leaves where it is, and its new JSON, when that's all the change does.
    private func checklistChange(_ c: TextChange) -> (WidgetBlock, String)? {
        let at = Int(c.location)
        guard c.length == 1, c.text == "\u{FFFC}", c.marks.isEmpty, c.objects.count == 1, c.lines.count == 1, c.objects[0].list == "widgets", at < ns.length,
              let old = ownedStorage.attribute(.attachment, at: at, effectiveRange: nil) as? WidgetAttachment, old.block.kind == .checklist,
              // (A quote in the list's own text is escaped.)
              c.objects[0].json.utf8.withContiguousStorageIfAvailable({ json in
                  "\"kind\":\"checklist\"".utf8CString.withUnsafeBytes { memmem(json.baseAddress, json.count, $0.baseAddress, $0.count - 1) != nil }
              }) ?? c.objects[0].json.contains("\"kind\":\"checklist\""),
              case let para = ns.paragraphRange(for: NSRange(location: at, length: 0)), isCollapsed(para) == c.lines[0].folded,
              Self.lineStyle(c.lines[0]) == ownedStorage.lineStyle(atParagraph: para.location) ?? .body else { return nil }
        return (old.block, c.objects[0].json)
    }

    /// The table a change leaves where it is, and what it makes of it, when that's all the change does.
    private func tableChange(_ c: TextChange) -> (TableBlock, TableBlock)? {
        let at = Int(c.location)
        guard c.length == 1, c.text == "\u{FFFC}", c.marks.isEmpty, c.objects.count == 1, c.lines.count == 1, c.objects[0].list == "tables", at < ns.length,
              let old = ownedStorage.attribute(.attachment, at: at, effectiveRange: nil) as? TableAttachment,
              Self.lineStyle(c.lines[0]) == ownedStorage.lineStyle(atParagraph: ns.paragraphRange(for: NSRange(location: at, length: 0)).location) ?? .body,
              let new = AttachmentPool.attachment(c.objects[0]) as? TableAttachment else { return nil }
        return (old.block, new.block)
    }

    /// Makes each table what the core says it is now.
    private func take(_ tables: [(TableBlock, TableBlock)]) {
        isApplyingCore = true
        for (block, new) in tables {
            block.extras = new.extras
            block.content = new.content
            tableDidChange(block)
        }
        isApplyingCore = false
    }

    /// Puts the cursors at `ranges`, the main one first.
    func place(_ ranges: [NSRange]) {
        if ranges.count == 1, ranges[0].length == 0,
           let section = ellipsisSections.first(where: { endOfHidden($0.hidden) == ranges[0].location }) {
            clearExtraCursors()
            return placeCaretPastEllipsis(section)
        }
        if ranges.count > 1 || hasExtraCursors {
            setCursors(ranges.map { TextCursor($0) }, primary: 0, scroll: true)
        } else {
            setSelectedRange(ranges[0])
        }
    }

    /// Makes one of the core's changes to the text.
    private func make(_ c: TextChange, _ pool: inout AttachmentPool) {
        let range = NSRange(location: Int(c.location), length: Int(c.length))
        let styles = c.lines.map { (style: Self.lineStyle($0), anchor: Self.anchor($0), folded: $0.folded) }
        ownedStorage.enumerateAttribute(.attachment, in: range, options: []) { value, _, _ in
            if let attachment = value as? NSTextAttachment { pool.add(attachment) }
        }
        let text = NSMutableAttributedString(string: c.text, attributes: style.defaultAttributes)
        for mark in c.marks {
            let at = NSRange(location: Int(mark.location), length: Int(mark.length))
            switch mark.kind {
            case "bold": text.addAttribute(.stBold, value: true, range: at)
            case "italic": text.addAttribute(.stItalic, value: true, range: at)
            case "strikethrough": text.addAttribute(.stStrikethrough, value: true, range: at)
            case let kind where kind.hasPrefix("highlight-"):
                text.addAttribute(.stHighlight, value: String(kind.dropFirst("highlight-".count)), range: at)
            default: break
            }
        }
        for object in c.objects {
            if let attachment = pool.take(object) {
                text.addAttribute(.attachment, value: attachment, range: NSRange(location: Int(object.location), length: 1))
            }
            // Tags can't be formatted.
            if object.list == "tags" { for key in [NSAttributedString.Key.stBold, .stItalic] { text.removeAttribute(key, range: NSRange(location: Int(object.location), length: 1)) } }
        }
        // Each inserted character has its line's data, so typing needs no edit but its own.
        let inserted = text.string as NSString
        var from = 0
        for line in styles {
            let newline = inserted.range(of: "\n", options: .literal, range: NSRange(location: from, length: inserted.length - from))
            let end = newline.location == NSNotFound ? inserted.length : newline.location
            let next = newline.location == NSNotFound ? inserted.length : NSMaxRange(newline)
            let whole = NSRange(location: from, length: next - from)
            if whole.length > 0 {
                text.addAttribute(.stLineStyle, value: line.style, range: whole)
                if line.folded { text.addAttribute(.stCollapsed, value: true, range: whole) }
                if let anchor = line.anchor, end > from { text.addAttribute(.stAnchor, value: anchor, range: NSRange(location: from, length: end - from)) }
            }
            from = next
        }
        let start = ns.paragraphRange(for: NSRange(location: range.location, length: 0)).location
        if styles.count == 1, ownedStorage.lineStyle(atParagraph: start) == styles[0].style { proposeTextEdit([range], [c.text]) }
        if range.length > 0 || text.length > 0 { ownedStorage.replaceCharacters(in: range, with: text) }
        // The rest of the lines it touches.
        var at = start
        for line in styles {
            guard at < ns.length else {
                if (ownedStorage.trailingLineStyle ?? .body) != line.style || ownedStorage.trailingLineStyle == nil {
                    ownedStorage.trailingLineStyle = line.style
                    needsDisplay = true
                }
                break
            }
            let para = ns.paragraphRange(for: NSRange(location: at, length: 0))
            let newline = LineParser.isNewline(ns.character(at: NSMaxRange(para) - 1)) ? 1 : 0
            give(para, .stLineStyle, line.style)
            give(para, .stCollapsed, line.folded ? true as NSNumber : nil)
            give(NSRange(location: para.location, length: para.length - newline), .stAnchor, line.anchor as NSString?)
            at = NSMaxRange(para)
        }
    }

    /// Sets `key` over `range` to `value` (nil: takes it off), where it isn't that already.
    private func give(_ range: NSRange, _ key: NSAttributedString.Key, _ value: NSObject?) {
        guard range.length > 0 else { return }
        var same = true
        ownedStorage.enumerateAttribute(key, in: range, options: []) { old, _, stop in
            if (old as? NSObject) != value { same = false; stop.pointee = true }
        }
        guard !same else { return }
        if let value { ownedStorage.addAttribute(key, value: value, range: range) } else { ownedStorage.removeAttribute(key, range: range) }
    }

    // MARK: Lines' data

    nonisolated(unsafe) private static var parsedStyles: [String: LineStyle] = [:]

    private static func parsedStyle(_ line: LineInfo) -> LineStyle? {
        guard let json = line.style else { return nil }
        if let known = parsedStyles[json] { return known }
        let parsed = try? JSONDecoder().decode(LineStyle.self, from: Data("{\"line\":0,\(json.dropFirst())".utf8))
        if parsedStyles.count > 500 { parsedStyles = [:] }
        parsedStyles[json] = parsed
        return parsed
    }

    private static func lineStyle(_ line: LineInfo) -> LineStyleValue {
        guard var style = parsedStyle(line) else { return .body }
        // Keys the Mac doesn't know are the core's to keep (it holds the library's note), whatever the view has.
        style.extras = UnknownKeys()
        return LineStyleValue(style)
    }

    private static func anchor(_ line: LineInfo) -> String? {
        line.anchor.flatMap { (try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any])?["id"] as? String }
    }

    /// The data of the line starting at `start`, as the core keeps it.
    func lineInfo(at start: Int) -> LineInfo {
        var info = LineInfo(style: nil, anchor: nil, folded: false)
        let para = start < ns.length ? ns.paragraphRange(for: NSRange(location: start, length: 0)) : NSRange(location: start, length: 0)
        if let value = ownedStorage.lineStyle(atParagraph: start), !value.isBody {
            info.style = (try? JSONEncoder().encode(value.style)).map { String(decoding: $0, as: UTF8.self) }
        }
        guard para.length > 0 else { return info }
        info.folded = isCollapsed(para)
        ownedStorage.enumerateAttribute(.stAnchor, in: para, options: []) { value, _, stop in
            if let id = value as? String { info.anchor = "{\"id\":\"\(id)\"}"; stop.pointee = true }
        }
        return info
    }

    /// The data of every line from the one holding `range`'s start through the one holding its end.
    private func lineInfos(touching range: NSRange) -> [LineInfo] {
        var infos: [LineInfo] = []
        var at = ns.paragraphRange(for: NSRange(location: range.location, length: 0)).location
        while true {
            infos.append(lineInfo(at: at))
            guard at < ns.length else { break }
            let para = ns.paragraphRange(for: NSRange(location: at, length: 0))
            let ends = LineParser.isNewline(ns.character(at: NSMaxRange(para) - 1))
            guard ends, NSMaxRange(para) <= NSMaxRange(range) else { break }
            at = NSMaxRange(para)
        }
        return infos
    }

    static func noteJSON(_ s: NSAttributedString) -> String {
        guard let data = try? NoteStore.encoder.encode(NoteDocument.content(of: s)) else { return "{}" }
        return String(decoding: data, as: UTF8.self)
    }

    // MARK: Edits the view makes itself

    /// The core starts again with the text as it is, with nothing to undo.
    func loadCore() {
        nativeEdit = nil
        let all = NSRange(location: 0, length: ownedStorage.length)
        // (Not a library's note's editor: emptying it would empty the note's documents too.)
        if !isBound { core.load(with: "{}", lines: []) }
        sentSettings = coreSettings
        core.setSettings(settings: sentSettings!)
        core.load(with: Self.noteJSON(ownedStorage), lines: lineInfos(touching: all))
        noteUndo.removeAllActions()
        verifyCore()
        // (Checklist widgets' views are over the core's own lists.)
        if hasChecklists { positionTables() }
    }

    /// Notes an edit to the text storage that isn't the core's.
    func noteNativeEdit(_ range: NSRange, delta: Int) {
        if nativeEdit == nil {
            nativeEdit = NativeEdit(range: range, oldLength: range.length - delta, before: selectionBeforeEdit ?? coreSelection)
        } else {
            nativeEdit!.join(range, delta: delta)
        }
    }

    /// Gives the core the edit the view has just made.
    func recordNativeEdit() {
        selectionBeforeEdit = nil
        guard let edit = nativeEdit, composing == nil else { return }
        nativeEdit = nil
        if let checklist {
            return checklist.record(location: edit.range.location, length: max(0, edit.oldLength), with: Self.noteJSON(ownedStorage.attributedSubstring(from: edit.range)),
                                    lines: lineInfos(touching: edit.range), before: edit.before, how: noteUndo.next(), name: "Typing")
        }
        let before = Int(core.undoCount())
        core.record(location: UInt32(edit.range.location), length: UInt32(max(0, edit.oldLength)),
                    with: Self.noteJSON(ownedStorage.attributedSubstring(from: edit.range)), lines: lineInfos(touching: edit.range),
                    before: edit.before, after: coreSelection, how: noteUndo.next(), cellsBefore: [], cellsAfter: [])
        noteUndo.recorded(from: before, name: "Typing")
        scheduleSettling()
        let lines = linesToRecord
        linesToRecord = []
        lines.forEach(recordLine)
        verifyCore()
        if hasChecklists || !checklistViews.isEmpty || !checklistAttachments.isEmpty { positionTables() }
    }

    /// A line's own data was changed outside the text's edits (folded, given an anchor): it's no undo step.
    func recordLine(at start: Int) {
        // (A list's lines have nothing of their own to fold or to link to.)
        guard host == nil, !isApplyingCore, !isLoadingCore, start <= ns.length else { return }
        // An edit on its way goes first.
        guard nativeEdit == nil else { return linesToRecord.append(start) }
        core.record(location: UInt32(start), length: 0, with: "{}", lines: [lineInfo(at: start)], before: [], after: [],
                    how: .unrecorded, cellsBefore: [], cellsAfter: [])
    }

    /// An object was changed where it is (a table's cells, a link's title).
    func recordObject(at index: Int, how: RecordedEdit, name: String = "", cellsBefore: [CellCaret] = [], cellsAfter: [CellCaret] = []) {
        guard !isApplyingCore, !isLoadingCore, nativeEdit == nil, index < ns.length else { return }
        let range = NSRange(location: index, length: 1)
        if let checklist {
            return checklist.record(location: index, length: 1, with: Self.noteJSON(ownedStorage.attributedSubstring(from: range)),
                                    lines: lineInfos(touching: range), before: coreSelection, how: how, name: name)
        }
        let before = Int(core.undoCount())
        core.record(location: UInt32(index), length: 1, with: Self.noteJSON(ownedStorage.attributedSubstring(from: range)),
                    lines: lineInfos(touching: range), before: [NSRange(location: index, length: 0).span], after: [NSRange(location: index, length: 0).span],
                    how: how, cellsBefore: cellsBefore, cellsAfter: cellsAfter)
        if how == .step { noteUndo.edited(from: before, name: name) }
        verifyCore()
    }

    /// After an edit the view has made, what it leaves to do is done once it's settled, in the same undo step.
    func scheduleSettling() {
        guard !settlingScheduled else { return }
        settlingScheduled = true
        // At the end of this pass of the run loop, just before the undo manager closes the
        // event's undo group.
        RunLoop.main.perform(#selector(runScheduledSettling), target: self, argument: nil,
                             order: Self.settlingOrdering, modes: [.default, .eventTracking, .modalPanel])
    }

    /// Before `NSUndoCloseGroupingRunLoopOrdering` (350000), which ends the event's undo group.
    static let settlingOrdering = 340_000

    @objc func runScheduledSettling() {
        if settlingScheduled, composing == nil { settleNativeEdits() }
    }

    /// Finishes what the view's own edits leave to do, with the cursors where they ended up: folds opened, as part of
    /// their undo step.
    func settleNativeEdits() {
        flushRestyle()
        guard settlingScheduled else { return }
        settlingScheduled = false
        let selection = coreSelection
        let result = core.settle(after: selection)
        apply(result, sent: selection)
    }

    // MARK: Undo

    var isChangingHistory: Bool { undoManager.map { $0.isUndoing || $0.isRedoing } ?? false }

    func changeHistory(redo: Bool) {
        _ = endComposing()
        let result = redo ? core.redo() : core.undo()
        let table = result.cells.isEmpty ? nil : result.selection.first.flatMap { tableView(at: Int($0.location)) }
        let wasInList = editingChecklist != nil
        apply(result)
        table?.placeCursors(result.cells)
        refreshFolds()
        if table == nil, enterChecklist(result) { return }
        if wasInList { window?.makeFirstResponder(self) }
        scrollRangeToVisible(selectedRange())
    }

    // MARK: Composing

    /// Ends composing with the text as it was before it, which the finished text is typed into. Gives where, or nil when
    /// nothing was being composed.
    func endComposing() -> NSRange? {
        guard let was = composing else { return nil }
        isApplyingCore = true
        isDrivingCursors = hasExtraCursors
        isEndingComposing = true
        if hasMarkedText() { super.unmarkText() }
        isEndingComposing = false
        // Whatever composing has left there.
        let left = max(0, ns.length - was.length + was.range.length)
        ownedStorage.replaceCharacters(in: NSRange(location: was.range.location, length: left), with: was.text)
        isApplyingCore = false
        composing = nil
        isFromCore = true
        flushRestyle()
        isFromCore = false
        setSelectedRange(was.range)
        isDrivingCursors = false
        return was.range
    }

    // MARK: Checking

    /// In a debug build, whether the text is exactly what the core holds (the checks fail when it isn't).
    func verifyCore() {
        #if DEBUG
        guard composing == nil, nativeEdit == nil, doneOf == nil else { return }
        let whole = core.whole()
        func mismatch(_ what: String) { Self.coreMismatches.append("the core's \(what) differ from the editor's: \(whole.text.debugDescription)") }
        guard whole.text == ownedStorage.string else { return Self.coreMismatches.append("the core's text \(whole.text.debugDescription) isn't the editor's \(ownedStorage.string.debugDescription)") }
        let lines = lineInfos(touching: NSRange(location: 0, length: ns.length))
        for (k, (a, b)) in zip(whole.lines, lines).enumerated() where Self.lineStyle(a) != Self.lineStyle(b) || Self.anchor(a) != Self.anchor(b) || a.folded != b.folded {
            return Self.coreMismatches.append("line \(k) is \(a) in the core and \(b) in the editor: \(whole.text.debugDescription)")
        }
        if whole.lines.count != lines.count { mismatch("lines") }
        func spans(_ kind: String) -> [Span] { whole.marks.filter { $0.kind == kind }.map { Span(Int($0.location), Int($0.length)) } }
        if spans("bold") != NoteDocument.spans(of: .stBold, in: ownedStorage) || spans("italic") != NoteDocument.spans(of: .stItalic, in: ownedStorage)
            || spans("strikethrough") != NoteDocument.spans(of: .stStrikethrough, in: ownedStorage) { mismatch("formatting") }
        var objects: [Int] = []
        ownedStorage.enumerateAttribute(.attachment, in: NSRange(location: 0, length: ns.length), options: []) { value, range, _ in
            if value != nil { objects += range.location..<NSMaxRange(range) }
        }
        if whole.objects.map({ Int($0.location) }).sorted() != objects { mismatch("objects") }
        #endif
    }
}

/// The attachments an edit takes out of the text, for putting back the ones that are only moved: a table keeps its view,
/// an image its animation, a link its icon.
struct AttachmentPool {
    private var out: [(list: String, json: NSDictionary, attachment: NSTextAttachment)] = []
    /// Tables changed where they are, and what they hold now.
    private(set) var changedTables: [(TableBlock, TableBlock)] = []

    mutating func add(_ attachment: NSTextAttachment) {
        let s = NSAttributedString(string: "\u{FFFC}", attributes: [.attachment: attachment])
        guard let data = try? NoteStore.encoder.encode(NoteDocument.content(of: s)),
              let note = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
        for list in ["links", "images", "widgets", "tables", "stamps", "tags", "checklist"] {
            if var json = (note[list] as? [[String: Any]])?.first {
                json["location"] = nil
                out.append((list, json as NSDictionary, attachment))
            }
        }
    }

    /// The attachment for `object`: the one taken out with the same data, or a new one.
    mutating func take(_ object: PlacedObject) -> NSTextAttachment? {
        let json = (try? JSONSerialization.jsonObject(with: Data(object.json.utf8)) as? NSDictionary) ?? [:]
        if let k = out.firstIndex(where: { $0.list == object.list && $0.json == json }) { return out.remove(at: k).attachment }
        guard let made = Self.attachment(object) else { return nil }
        // A table changed where it is keeps its view.
        if object.list == "tables", let new = made as? TableAttachment, let k = out.firstIndex(where: { $0.list == "tables" }),
           let old = out[k].attachment as? TableAttachment {
            out.remove(at: k)
            changedTables.append((old.block, new.block))
            return old
        }
        // So does a checklist widget.
        if let new = made as? WidgetAttachment, new.block.kind == .checklist,
           let k = out.firstIndex(where: { ($0.attachment as? WidgetAttachment)?.block.kind == .checklist }) {
            let old = out.remove(at: k).attachment as! WidgetAttachment
            old.block.take(checklist: object.json)
            return old
        }
        return made
    }

    static func attachment(_ object: PlacedObject) -> NSTextAttachment? {
        let file = """
        {"id":"\(UUID().uuidString)","formatVersion":2,"text":"\\uFFFC","\(object.list)":[{"location":0\(object.json == "{}" ? "" : ",")\(object.json.dropFirst())]}
        """
        guard let note = try? NoteStore.decoder.decode(Note.self, from: Data(file.utf8)) else { return nil }
        let s = NoteDocument.attributedString(note)
        return s.length > 0 ? s.attribute(.attachment, at: 0, effectiveRange: nil) as? NSTextAttachment : nil
    }
}
