import AppKit
import GobyCore
import GobyRust

// A checklist widget (specs/features/checklist-widget.md) in the note's text: a view laid over the widget's character, as
// a table's is. Its list is a `NoteTextView` of its own over the core's editor for the list, whose edits are made in the
// note (`inputAtChecklist`), so undo is the note's. What's Done is worked out by the core, and shown in another that
// can't be typed in, under a header that folds it.

final class ChecklistView: NSView {
    let block: WidgetBlock
    unowned let note: NoteTextView
    let list: NoteTextView
    let done: NoteTextView
    let header = DoneHeaderView()
    let menuButton = BarButton(symbol: "ellipsis", label: "Checklist Options")
    /// Where the widget is in the note, and what of it shows.
    private(set) var at: Int
    private var shown: Int?
    /// Where the list's editor thinks the widget is, which it's told again before an edit.
    private var editorAt: Int
    /// The width it's laid out at, when nothing has changed since.
    private var laidOut: (width: CGFloat, height: CGFloat)?
    private var settings: [AnyHashable] = []
    private var doneInfo: DoneInfo?
    /// What each line of `done` is.
    var rows: [DoneRow] { doneInfo?.rows ?? [] }
    /// The list's own edit is going into the note: its text has it already.
    private var isOwnEdit = false
    /// The list's text isn't what its editor holds (an edit there put it all somewhere else).
    private var isStale = false
    var isSelectedAsObject = false { didSet { if isSelectedAsObject != oldValue { needsDisplay = true } } }

    /// Room to the left of the text, where Done's chevron is.
    static let margin = NoteTextView.chevronSize + NoteTextView.chevronGap

    init?(block: WidgetBlock, at index: Int, in note: NoteTextView) {
        guard let editor = note.core.checklistEditor(at: UInt32(index)) else { return nil }
        self.block = block
        self.note = note
        at = index
        editorAt = index
        list = NoteTextView(frame: NSRect(x: Self.margin, y: 0, width: 200, height: 20), fontSize: note.style.fontSize)
        done = NoteTextView(frame: NSRect(x: Self.margin, y: 0, width: 200, height: 20), fontSize: note.style.fontSize)
        super.init(frame: .zero)
        for view in [list, done] {
            view.host = note
            view.textContainerInset = .zero
            view.isVerticallyResizable = false
            view.autoresizingMask = []
            view.usesFindBar = false
            view.isIncrementalSearchingEnabled = false
            addSubview(view)
        }
        addSubview(header)
        // (Until there's something Done.)
        header.isHidden = true
        done.isHidden = true
        list.checklist = self
        done.doneOf = self
        header.checklist = self
        menuButton.target = self
        menuButton.action = #selector(showOptions(_:))
        addSubview(menuButton)
        list.bind(to: editor)
        list.onTypingAttributesChange = { [weak note] in note?.onTypingAttributesChange?() }
        list.onChipChange = { [weak note] in note?.onChipChange?() }
        takeStyle()
        takeSettings(Self.settings(of: note))
        list.setAccessibilityLabel("Checklist")
        done.setAccessibilityLabel("Done")
        list.show(list.core.whole())
        update(at: index)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override var isFlipped: Bool { true }

    /// Whether its Done is folded away, as the widget's line is (for this person).
    var isFolded: Bool { note.isCollapsed(note.ns.paragraphRange(for: NSRange(location: at, length: 0))) }

    // MARK: Following the note

    /// Shows the widget at `index` as the note now has it.
    func update(at index: Int) {
        let isOwn = isOwnEdit && index == at
        at = index
        guard block.revision != shown || isStale || isFolded != header.isFolded else { return }
        if isOwn { shown = block.revision }
        if block.revision != shown || isStale {
            shown = block.revision
            guard refresh() else { return }
        }
        laidOut = nil
        let info = note.core.doneRows(at: UInt32(index)).flatMap { $0.rows.isEmpty ? nil : $0 }
        guard info != doneInfo || isFolded != header.isFolded else { return }
        doneInfo = info
        header.isFolded = isFolded
        header.count = info.map { info in zip(info.rows, info.whole.lines).filter { !$0.context && $1.style?.contains("\"checklist\"") == true }.count } ?? 0
        header.isHidden = info == nil
        done.isHidden = info == nil || header.isFolded
        if let info, !header.isFolded { done.showDone(info) }
    }

    /// Has the list's editor and view as the note's widget is.
    @discardableResult
    private func refresh() -> Bool {
        let selection = list.coreSelection
        guard let result = note.core.refreshChecklist(list: list.core, at: UInt32(at), selection: selection) else { return false }
        editorAt = at
        if isStale {
            isStale = false
            list.show(list.core.whole())
        } else {
            list.apply(result, sent: selection)
        }
        return true
    }

    /// Makes sure it's laid out again, after a change to the list that isn't in the note yet.
    func setNeedsLayingOut() { laidOut = nil }

    func takeStyle() {
        laidOut = nil
        for view in [list, done] {
            view.style = note.style
            view.palette = note.palette
        }
        header.font = note.style.regular
        needsDisplay = true
    }

    /// What a list takes from its note.
    static func settings(of note: NoteTextView) -> [AnyHashable] {
        [note.isEditable, note.noteID, note.autoPairsEnabled, note.autoPairOpeners, note.isAutomaticQuoteSubstitutionEnabled,
         note.isContinuousSpellCheckingEnabled, note.isAutomaticSpellingCorrectionEnabled, note.style.regular, note.palette.paper]
    }

    /// Has the list go by the note's settings, `now` (asked for with each edit to the note, and seldom different).
    func takeSettings(_ now: [AnyHashable]) {
        guard now != settings else { return }
        settings = now
        list.isEditable = note.isEditable
        done.isEditable = false
        menuButton.isHidden = !note.isEditable
        for view in [list, done] { view.noteID = note.noteID }
        list.otherNotesTags = { [weak note] in note?.otherNotesTags() ?? [] }
        list.autoPairsEnabled = note.autoPairsEnabled
        list.autoPairOpeners = note.autoPairOpeners
        list.isAutomaticQuoteSubstitutionEnabled = note.isAutomaticQuoteSubstitutionEnabled
        list.isContinuousSpellCheckingEnabled = note.isContinuousSpellCheckingEnabled
        list.isAutomaticSpellingCorrectionEnabled = note.isAutomaticSpellingCorrectionEnabled
        done.isContinuousSpellCheckingEnabled = false
        takeStyle()
    }

    /// Lays it out `width` wide, giving its height.
    func layOut(width full: CGFloat) -> CGFloat {
        if let laidOut, laidOut.width == full { return laidOut.height }
        // Inside the border: Done's chevron to the left of the text, and the ⋯ button to its right.
        let font = note.style.regular, button = NoteTitleBar.buttonSize
        let pad = WidgetCell.metrics(for: font).padX, left = pad + Self.margin
        let width = max(40, full - left - button.width - pad)
        func place(_ view: NoteTextView, at y: CGFloat) -> CGFloat {
            if view.frame.width != width { view.setFrameSize(NSSize(width: width, height: view.frame.height)) }
            guard let container = view.textContainer else { return y }
            view.noteLayoutManager.ensureLayout(for: container)
            let used = view.noteLayoutManager.usedRect(for: container)
            let height = max(used.maxY, view.noteLayoutManager.extraLineFragmentRect.maxY).rounded(.up)
            let frame = NSRect(x: left, y: y, width: width, height: height)
            if view.frame != frame { view.frame = frame }
            return y + height
        }
        menuButton.frame = NSRect(x: full - button.width - 3, y: pad + ((ceil(font.ascender - font.descender) - button.height) / 2).rounded(),
                                  width: button.width, height: button.height)
        var y = place(list, at: pad)
        if !header.isHidden {
            let height = header.preferredHeight
            header.frame = NSRect(x: pad, y: y, width: width + Self.margin, height: height)
            y += height
            if !done.isHidden { y = place(done, at: y) }
        }
        y += pad
        laidOut = (full, y)
        return y
    }

    // MARK: Editing

    /// Does `input` in the list, at its cursors (or at `ranges`, the main one first). False when nothing came of it.
    func perform(_ input: EditInput, at ranges: [NSRange]?, name: String) -> Bool {
        guard note.isEditable else { return false }
        list.settleNativeEdits()
        prepare()
        note.noteUndo.part()
        let sent = ranges?.map(\.span) ?? list.coreSelection
        let before = Int(note.core.undoCount())
        let result = note.core.inputAtChecklist(list: list.core, input: input, cursors: sent)
        take(result, sent: ranges == nil ? sent : nil)
        note.noteUndo.edited(from: before, name: name)
        return !result.edit.changes.isEmpty || !result.inside || result.list.selection != sent
    }

    /// Gives the note an edit the list's view has made itself.
    func record(location: Int, length: Int, with json: String, lines: [LineInfo], before: [TextSpan], how: RecordedEdit, name: String) {
        prepare()
        let steps = Int(note.core.undoCount())
        let after = list.coreSelection
        let result = note.core.recordAtChecklist(list: list.core, location: UInt32(location), length: UInt32(length), with: json, lines: lines,
                                                 before: before, after: after, how: how)
        take(result, sent: after)
        if how != .unrecorded { note.noteUndo.recorded(from: steps, name: name) }
    }

    /// The core has the note, its settings and where the widget is as they are now.
    private func prepare() {
        note.settleNativeEdits()
        note.updateCoreSettings()
        list.updateCoreSettings()
        if let index = note.location(of: block) { update(at: index) }
        if editorAt != at { refresh() }
    }

    /// Makes what an edit in the list gave, in it and in the note, and puts the caret where it's gone.
    private func take(_ result: ListEdit, sent: [TextSpan]?) {
        guard result.inside else {
            // Out into the note.
            isStale = true
            note.window?.makeFirstResponder(note)
            note.apply(result.edit)
            note.positionTables()
            note.scrollRangeToVisible(note.selectedRange())
            return
        }
        list.apply(result.list, sent: sent)
        var edit = result.edit
        // The note's own cursor stays where it is.
        edit.selection = []
        editorAt = Int(result.at)
        isOwnEdit = editorAt == at
        setNeedsLayingOut()
        note.apply(edit)
        isOwnEdit = false
        // The widget may have split, and the caret gone on in the other part.
        if let other = note.checklistView(at: Int(result.at)), other !== self { other.focus(result.list.selection.map(NSRange.init)) }
    }

    /// Puts the cursors in the list, at `ranges`.
    func focus(_ ranges: [NSRange]) {
        if note.window?.firstResponder !== list { note.window?.makeFirstResponder(list) }
        list.place(ranges)
        list.scrollRangeToVisible(list.selectedRange())
    }

    /// Goes into the list from above or below; `x`, in the note, is where the caret was, when it moved by lines.
    func enter(fromAbove: Bool, x: CGFloat? = nil) {
        var target = fromAbove ? list.linePrefix(containing: 0).contentStart : list.ns.length
        if let x, let container = list.textContainer {
            let used = list.noteLayoutManager.usedRect(for: container)
            let point = NSPoint(x: list.convert(NSPoint(x: x, y: 0), from: note).x, y: fromAbove ? 2 : max(2, used.maxY - 2))
            target = list.characterIndexForInsertion(at: point)
        }
        focus([NSRange(location: target, length: 0)])
    }

    // MARK: Done

    private func act(_ input: EditInput, _ name: String) { note.perform(input, name: name) }

    func toggleFold() {
        note.setCollapsed(!isFolded, [note.ns.paragraphRange(for: NSRange(location: at, length: 0))])
        note.positionTables()
        note.needsDisplay = true
    }

    /// Whether the whole list's first item is done.
    var startsDone: Bool { rows.first.map { $0.line == 0 && !$0.context } ?? false }

    /// The line of `done` that `prefix` is.
    private func row(_ prefix: LinePrefix) -> DoneRow? {
        let line = done.ns.substring(to: prefix.start).utf16.filter { $0 == 0x0A }.count
        return rows.indices.contains(line) ? rows[line] : nil
    }

    /// Whether the line isn't done itself, only shown for what's under it.
    func isContext(_ prefix: LinePrefix) -> Bool { row(prefix)?.context ?? true }

    /// A click in Done: on a checkbox, or a line's ✕. False when it's on neither.
    func click(at point: NSPoint) -> Bool {
        guard note.isEditable else { return false }
        if let start = done.doneItemDelete(at: point), let row = row(LineParser.parse(done.ownedStorage, paragraphContaining: start)) {
            done.hoveredDoneItem = nil
            act(.deleteChecklistItem(at: UInt32(at), line: row.line), "Delete Item")
            return true
        }
        guard let prefix = done.checkboxParagraph(at: point), let row = row(prefix) else { return false }
        act(.toggleChecklistItem(at: UInt32(at), line: row.line), row.context ? "Check" : "Uncheck")
        return true
    }

    var doneMenu: NSMenu {
        let menu = NSMenu()
        for (title, action) in [("Uncheck All Items", #selector(uncheckAll(_:))), ("Delete Checked Items", #selector(deleteChecked(_:)))] {
            menu.addItem(withTitle: title, action: action, keyEquivalent: "").target = self
        }
        return menu
    }

    @objc func uncheckAll(_ sender: Any?) { act(.uncheckChecklistDone(at: UInt32(at)), "Uncheck All Items") }
    @objc func deleteChecked(_ sender: Any?) { act(.deleteChecklistDone(at: UInt32(at)), "Delete Checked Items") }

    /// Puts the items back as ordinary lines of the note.
    @objc func dissolve(_ sender: Any?) {
        note.window?.makeFirstResponder(note)
        act(.dissolveChecklist(at: UInt32(at)), "Dissolve Checklist Widget")
    }

    // MARK: Options

    /// The ⋯ button's menu.
    var optionsMenu: NSMenu {
        let menu = NSMenu()
        let section = menu.addItem(withTitle: "Done Section", action: #selector(toggleDoneSection(_:)), keyEquivalent: "")
        section.state = hasDoneSection ? .on : .off
        menu.addItem(.separator())
        menu.addItem(withTitle: "Dissolve Checklist Widget", action: #selector(dissolve(_:)), keyEquivalent: "")
        for item in menu.items { item.target = self }
        return menu
    }

    /// Whether checked items go in a Done section, for everyone with the note.
    var hasDoneSection: Bool { block.extras.values["doneSection"] != .bool(false) }

    @objc private func showOptions(_ sender: NSView) {
        optionsMenu.popUp(positioning: nil, at: NSPoint(x: 0, y: sender.isFlipped ? sender.bounds.maxY + 2 : -2), in: sender)
    }

    @objc func toggleDoneSection(_ sender: Any?) {
        act(.setChecklistDone(at: UInt32(at), on: !hasDoneSection), hasDoneSection ? "Hide Done Section" : "Show Done Section")
    }

    // MARK: Hovering and drawing

    /// A click inside the border, beside the text, is one in the list.
    override func mouseDown(with event: NSEvent) { list.mouseDown(with: event) }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        guard !header.isHidden else { return }
        let rect = done.isHidden ? header.frame : header.frame.union(done.frame)
        addTrackingArea(NSTrackingArea(rect: rect, options: [.mouseEnteredAndExited, .activeInKeyWindow], owner: self, userInfo: nil))
    }

    override func mouseEntered(with event: NSEvent) { header.isHovered = true }
    override func mouseExited(with event: NSEvent) { header.isHovered = false }

    override func draw(_ dirtyRect: NSRect) {
        WidgetCell.drawBox(bounds, font: note.style.regular, isSelected: isSelectedAsObject)
    }
}

/// The header of a checklist widget's Done: "Done" and how many items it holds, which folds it, and while the pointer's
/// over it, a chevron and a ⋯ menu.
final class DoneHeaderView: NSView {
    weak var checklist: ChecklistView?
    var font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
    var count = 0 { didSet { needsDisplay = true } }
    var isHovered = false { didSet { needsDisplay = true } }
    var isFolded = true { didSet { needsDisplay = true } }

    override var isFlipped: Bool { true }

    var preferredHeight: CGFloat { (ceil(font.ascender - font.descender) * 1.3).rounded() }
    private var labelSize: CGFloat { (font.pointSize * 0.86).rounded() }
    private var labelFont: NSFont {
        NSFontManager.shared.convert(NSFont(descriptor: font.fontDescriptor, size: labelSize) ?? font, toHaveTrait: .boldFontMask)
    }
    private var label: NSAttributedString {
        let s = NSMutableAttributedString(string: "Done", attributes: [.font: labelFont, .foregroundColor: NSColor.secondaryLabelColor])
        if count > 0 {
            s.append(NSAttributedString(string: "  \(count)", attributes: [
                .font: NSFont(descriptor: font.fontDescriptor, size: labelSize) ?? font, .foregroundColor: NSColor.tertiaryLabelColor,
            ]))
        }
        return s
    }
    private var baseline: CGFloat { (bounds.height - ceil(font.ascender - font.descender)) / 2 + font.ascender }
    /// Halfway up the label's capitals, for lining things up with it.
    private var labelCenterY: CGFloat { baseline - labelFont.capHeight / 2 }

    /// The ⋯ button, just after the label.
    private var dotsRect: NSRect {
        let side = (font.pointSize * 1.3).rounded()
        let x = ChecklistView.margin + ceil(label.size().width) + (font.pointSize * 0.35).rounded()
        return NSRect(x: x, y: (labelCenterY - side / 2).rounded(), width: side, height: side)
    }
    var menuRect: NSRect { dotsRect.insetBy(dx: -3, dy: -3) }

    override func draw(_ dirtyRect: NSRect) {
        label.draw(at: NSPoint(x: ChecklistView.margin, y: baseline - labelFont.ascender))
        guard isHovered else { return }
        let menu = dotsRect
        let dot = max(2, (font.pointSize * 0.16).rounded())
        NSColor.secondaryLabelColor.setFill()
        for i in -1...1 {
            NSBezierPath(ovalIn: NSRect(x: menu.midX + CGFloat(i) * dot * 2.6 - dot / 2, y: menu.midY - dot / 2, width: dot, height: dot)).fill()
        }
        let size = NoteTextView.chevronSize
        NoteTextView.drawChevron(collapsed: isFolded, in: NSRect(x: 0, y: (labelCenterY - size / 2).rounded(),
                                                                 width: size, height: size))
    }

    override func mouseDown(with event: NSEvent) {
        let menu = menuRect
        if checklist?.note.isEditable == true, menu.contains(convert(event.locationInWindow, from: nil)) {
            checklist?.doneMenu.popUp(positioning: nil, at: NSPoint(x: menu.minX, y: menu.maxY + 2), in: self)
        } else {
            checklist?.toggleFold()
        }
    }

    override func menu(for event: NSEvent) -> NSMenu? { checklist?.note.isEditable == true ? checklist?.doneMenu : nil }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .pointingHand) }

    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .disclosureTriangle }
    override func accessibilityLabel() -> String? { "Done, \(count) \(count == 1 ? "item" : "items")" }
    override func accessibilityValue() -> Any? { isFolded ? 0 : 1 }
    override func accessibilityPerformPress() -> Bool { checklist?.toggleFold(); return checklist != nil }
    override func accessibilityPerformShowMenu() -> Bool {
        guard let checklist, checklist.note.isEditable else { return false }
        checklist.doneMenu.popUp(positioning: nil, at: NSPoint(x: menuRect.minX, y: menuRect.maxY + 2), in: self)
        return true
    }
}

extension NoteTextView {
    // MARK: Checklist widgets in the note

    var checklistAttachments: [(location: Int, attachment: WidgetAttachment)] { widgetAttachments.filter { $0.attachment.block.kind == .checklist } }

    func location(of block: WidgetBlock) -> Int? { ownedStorage.location(of: WidgetAttachment.self) { $0.block === block } }

    /// Whether the line at `para` is a checklist widget's, whose fold is its Done's.
    func isChecklistLine(_ para: NSRange) -> Bool {
        let start = LineParser.parse(ownedStorage, paragraphRange: para).contentStart
        return start < ns.length && (ownedStorage.attribute(.attachment, at: start, effectiveRange: nil) as? WidgetAttachment)?.block.kind == .checklist
    }

    func checklistView(at index: Int) -> ChecklistView? {
        guard index >= 0, index < ns.length, let attachment = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? WidgetAttachment else { return nil }
        return checklistViews[ObjectIdentifier(attachment.block)]
    }

    /// The checklist widget on the line holding `index`.
    func checklistView(onLineOf index: Int) -> ChecklistView? {
        guard hasChecklists, index <= ns.length else { return nil }
        return checklistView(at: LineParser.parse(ownedStorage, paragraphContaining: index).contentStart)
    }

    /// The list being typed in, if one is.
    var editingChecklist: ChecklistView? {
        guard let view = window?.firstResponder as? NoteTextView, view.host === self else { return nil }
        return view.checklist
    }

    /// The text being edited: the note's, or a checklist widget's.
    var focused: NoteTextView { editingChecklist?.list ?? self }

    /// Lays each checklist widget's view over its character, as `positionTables` does tables'.
    func positionChecklists() {
        let found = checklistAttachments
        hasChecklists = !found.isEmpty
        guard hasChecklists || !checklistViews.isEmpty else { return }
        // While the core hasn't been given an edit yet, only where they are can be known (`recordNativeEdit` comes back).
        let isCurrent = nativeEdit == nil && !isLoadingCore && composing == nil
        // Laid out all at once first: asking about each line by itself has TextKit set every line after an edit again.
        if hasChecklists, let container = textContainer { noteLayoutManager.ensureLayout(for: container) }
        let settings = ChecklistView.settings(of: self)
        let hasNewSettings = settings != checklistSettings
        checklistSettings = settings
        var kept = Set<ObjectIdentifier>()
        var resized: [NSRange] = []
        for (index, attachment) in found {
            let id = ObjectIdentifier(attachment.block)
            guard kept.insert(id).inserted else { continue }
            if isCurrent {
                if let view = checklistViews[id] {
                    if hasNewSettings { view.takeSettings(settings) }
                    view.update(at: index)
                } else if let view = ChecklistView(block: attachment.block, at: index, in: self) {
                    addSubview(view, positioned: .below, relativeTo: chevronView)
                    checklistViews[id] = view
                }
            }
            guard let view = checklistViews[id] else { continue }
            let height = view.layOut(width: checklistWidth(at: index))
            if attachment.block.height != height {
                attachment.block.height = height
                resized.append(NSRange(location: index, length: 1))
            }
        }
        for range in resized { noteLayoutManager.invalidateLayout(forCharacterRange: range, actualCharacterRange: nil) }
        if !resized.isEmpty { needsDisplay = true }
        if let container = textContainer, !resized.isEmpty { noteLayoutManager.ensureLayout(for: container) }
        for (index, attachment) in found {
            guard let view = checklistViews[ObjectIdentifier(attachment.block)] else { continue }
            view.isHidden = noteLayoutManager.isFolded(index)
            let line = rect(forCharacterAt: index)
            let frame = NSRect(x: line.minX, y: line.minY, width: checklistWidth(at: index), height: attachment.block.height)
            if view.frame != frame {
                if view.frame.size != frame.size { view.needsDisplay = true }
                view.frame = frame
            }
        }
        for (id, view) in checklistViews where !kept.contains(id) {
            if editingChecklist === view { window?.makeFirstResponder(self) }
            view.removeFromSuperview()
            checklistViews[id] = nil
        }
        refreshChecklistHighlights()
    }

    /// How wide the widget is.
    private func checklistWidth(at index: Int) -> CGFloat {
        let glyph = noteLayoutManager.glyphIndexForCharacter(at: index)
        guard glyph < noteLayoutManager.numberOfGlyphs else { return 40 }
        return max(40, noteLayoutManager.attachmentSize(forGlyphAt: glyph).width)
    }

    /// Makes each checklist what the core says it is now, where it is.
    func take(checklists: [(WidgetBlock, String)]) {
        for (block, json) in checklists { block.take(checklist: json) }
        positionTables()
        NotificationCenter.default.post(name: NSText.didChangeNotification, object: self)
        if widgetAttachments.contains(where: { [.sum, .count].contains($0.attachment.block.kind) }) { refreshWidgets(inLists: true) }
    }

    /// The numbers sums see in checklist widgets, for the lists' views to highlight.
    func refreshChecklistHighlights() {
        let hasNumbers = !widgetResults.tableHighlights.isEmpty
        for view in checklistViews.values where hasNumbers || !view.list.noteLayoutManager.numberHighlights.isEmpty || !view.done.noteLayoutManager.numberHighlights.isEmpty {
            let done = Set(view.rows.filter { !$0.context }.map { Int($0.line) })
            // Where each line of the whole list is in the list, or in Done.
            let spots = widgetResults.tableHighlights.filter { $0.key.table == view.at }
            var inList: [WidgetEngine.Highlight] = [], inDone: [WidgetEngine.Highlight] = []
            for (spot, sums) in spots {
                let isDone = done.contains(spot.row)
                let text = isDone ? view.done : view.list
                let line = isDone ? view.rows.firstIndex { Int($0.line) == spot.row } ?? 0 : spot.row - done.filter { $0 < spot.row }.count
                let starts = LineParser.paragraphStarts(text.ns, covering: NSRange(location: 0, length: text.ns.length))
                guard starts.indices.contains(line) else { continue }
                let range = NSRange(location: starts[line] + spot.range.location, length: spot.range.length)
                guard NSMaxRange(range) <= text.ns.length else { continue }
                if isDone { inDone.append(.init(range: range, sums: sums)) } else { inList.append(.init(range: range, sums: sums)) }
            }
            for (text, highlights) in [(view.list, inList), (view.done, inDone)] {
                let sorted = highlights.sorted { $0.range.location < $1.range.location }
                let sum = noteLayoutManager.hoveredSum
                guard text.noteLayoutManager.numberHighlights != sorted || text.noteLayoutManager.hoveredSum != sum else { continue }
                text.noteLayoutManager.numberHighlights = sorted
                text.noteLayoutManager.hoveredSum = sum
                text.needsDisplay = true
            }
        }
    }

    // MARK: Making and dissolving

    /// Makes the selected checklist lines a widget, or with the caret in one, puts its items back as ordinary lines.
    @objc public func toggleChecklistWidget(_ sender: Any?) {
        if let checklist { return checklist.dissolve(sender) }
        guard isEditable, editingTable == nil else { return NSSound.beep() }
        perform(.makeChecklist, name: "Make Checklist Widget")
    }

    // MARK: Moving in and out

    /// ↑ on a list's first line or ↓ on its last (← at its start, → at its end) goes out into the note. False anywhere else.
    func leaveChecklist(below: Bool, sideways: Bool = false) -> Bool {
        guard let checklist, !hasExtraCursors, selectedRanges.count == 1, selectedRange().length == 0, !hasMarkedText() else { return false }
        let caret = selectedRange().location
        if sideways {
            guard below ? caret == ns.length : caret <= linePrefix(containing: 0).contentStart else { return false }
        } else {
            guard let container = textContainer else { return false }
            let line = firstRect(ofCaretAt: caret), used = noteLayoutManager.usedRect(for: container)
            guard below ? line.maxY >= used.maxY - 1 : line.minY <= used.minY + 1 else { return false }
        }
        checklist.note.leaveBlock(at: checklist.at, below: below, column: 0, byArrow: true)
        return true
    }

    /// The line the caret at `index` is on, in the text container.
    private func firstRect(ofCaretAt index: Int) -> NSRect {
        let lm = noteLayoutManager
        if index >= ns.length, !lm.extraLineFragmentRect.isEmpty { return lm.extraLineFragmentRect }
        guard ns.length > 0 else { return .zero }
        return lm.lineFragmentRect(forGlyphAt: lm.glyphIndexForCharacter(at: min(index, ns.length - 1)), effectiveRange: nil)
    }

    /// Escape in a list selects the whole widget, as one thing.
    func selectChecklist(_ view: ChecklistView) {
        window?.makeFirstResponder(self)
        setSelectedRange(NSRange(location: view.at, length: 1))
    }

    // MARK: What a list or a Done shows

    /// Shows `whole`, all of a list's text, in place of what's there.
    func show(_ whole: TextChange) {
        var change = whole
        (change.location, change.length) = (0, UInt32(ns.length))
        apply(EditResult(changes: [change], selection: [], effects: [], cells: []))
    }

    /// Shows a widget's Done, its lines that aren't done themselves faded.
    func showDone(_ info: DoneInfo) {
        show(info.whole)
        let starts = LineParser.paragraphStarts(ns, covering: NSRange(location: 0, length: ns.length))
        isRestyling = true
        for (start, row) in zip(starts, info.rows) where row.context && start < ns.length {
            ownedStorage.addAttribute(.stContextRow, value: true, range: ns.paragraphRange(for: NSRange(location: start, length: 0)))
        }
        NoteStyler.restyleAll(ownedStorage, style: style)
        isRestyling = false
        // Its own editor is only what's copied from it.
        core.load(with: Self.noteJSON(ownedStorage), lines: info.whole.lines)
    }
}

extension NSAttributedString.Key {
    /// Display-only: a line in a checklist widget's Done that isn't done itself, there to show what those under it are in.
    static let stContextRow = NSAttributedString.Key("app.gobynotes.contextRow")
}
