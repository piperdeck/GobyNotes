import AppKit
import SticklerCore

/// Watches the clipboard for a note holding a `:paste`. It runs while the note is open (on
/// screen or not: hidden with the app, say), and only looks at the clipboard's change count
/// until something new is copied.
final class ClipboardWatch {
    var timer: Timer?
    /// Stops the watch when the note's window closes.
    var closeObserver: NSObjectProtocol?
    /// Redraws the widgets' pulsing dots while watching.
    var pulse: Timer?
    /// The clipboard's change count when it was last looked at.
    var lastChangeCount = 0
    /// Until when to keep looking at a copy that had nothing worth writing yet.
    var retryUntil: Date?

    var isRunning: Bool { timer != nil }

    func stop() {
        if let closeObserver { NotificationCenter.default.removeObserver(closeObserver) }
        closeObserver = nil
        timer?.invalidate()
        timer = nil
        pulse?.invalidate()
        pulse = nil
    }

    deinit {
        if let closeObserver { NotificationCenter.default.removeObserver(closeObserver) }
        timer?.invalidate()
        pulse?.invalidate()
        // The menu bar icon goes once nothing is left watching.
        DispatchQueue.main.async { MainActor.assumeIsolated { PasteMenuBar.shared.prune() } }
    }
}

/// Where a `:paste` in the note's text writes the next thing copied. (One in a table cell
/// steps through cells instead: see `TableContent.pasteStep`.)
enum PasteTarget: Equatable {
    /// A new line goes on the widget's far side (before it, looking down; after it, looking up).
    case insert
    /// The text line at `line` (a paragraph range) is overwritten, after the widget hops over
    /// the lines in `skipping` (images, tables and other widgets), which it leaves as they are.
    case overwrite(line: NSRange, skipping: NSRange?)
    /// Overwriting, the widget has reached an `:end`, so it turns into an insert widget.
    case atEnd
}

extension NoteTextView {
    /// The clipboard `:paste` widgets watch. Checks swap in a private pasteboard.
    nonisolated(unsafe) static var clipboard: NSPasteboard = .general

    /// How often the clipboard's change count is looked at, while a note with a `:paste` is open.
    static let clipboardPollInterval: TimeInterval = 0.4

    /// How long a copy with nothing to write yet keeps being looked at.
    static let clipboardRetryTime: TimeInterval = 5

    /// Where each `:paste` in the note's text is.
    var pasteWidgetLocations: [Int] { widgetAttachments.filter { $0.1.block.kind == .paste }.map(\.0) }

    /// How many `:paste` widgets the note holds, in its text and in its tables' cells.
    var pasteWidgetCount: Int { pasteWidgetLocations.count + cellPasteWidgets.count }

    /// How often the pulsing dots on `:paste` widgets are redrawn.
    static let pulseInterval: TimeInterval = 1.0 / 30

    /// Starts watching the clipboard while the note is open on screen and holds a `:paste`,
    /// and stops otherwise. What's on the clipboard already when watching starts is never pasted.
    func updateClipboardWatch() {
        let count = pasteWidgetCount
        let wanted = isEditable && window != nil && count > 0
        PasteMenuBar.shared.report(self, count: wanted ? count : 0)
        guard wanted != clipboardWatch.isRunning else { return }
        guard wanted else { return stopClipboardWatch() }
        clipboardWatch.lastChangeCount = Self.clipboard.changeCount
        let timer = Timer(timeInterval: Self.clipboardPollInterval, repeats: true) { [weak self] timer in
            MainActor.assumeIsolated {
                guard let self else { return timer.invalidate() }
                self.clipboardTick()
            }
        }
        timer.tolerance = 0.1
        RunLoop.main.add(timer, forMode: .common)
        clipboardWatch.timer = timer
        let pulse = Timer(timeInterval: Self.pulseInterval, repeats: true) { [weak self] timer in
            MainActor.assumeIsolated {
                guard let self else { return timer.invalidate() }
                self.redrawPulses()
            }
        }
        RunLoop.main.add(pulse, forMode: .common)
        clipboardWatch.pulse = pulse
        // A closed note's window lingers, still holding the note. Merely being off screen (the
        // app hidden, or the window not yet shown as the app starts) doesn't stop the watch,
        // since nothing would start it again when the note comes back.
        clipboardWatch.closeObserver = NotificationCenter.default.addObserver(
            forName: NSWindow.willCloseNotification, object: window, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.stopClipboardWatch() }
        }
    }

    private func stopClipboardWatch() {
        clipboardWatch.stop()
        PasteMenuBar.shared.report(self, count: 0)
        needsDisplay = true
    }

    private func clipboardTick() {
        guard window != nil, isEditable else { return stopClipboardWatch() }
        checkClipboard()
    }

    /// Redraws the dots on the `:paste` widgets in sight, which pulse while they watch.
    private func redrawPulses() {
        guard let window, window.occlusionState.contains(.visible),
              let layoutManager, let textContainer else { return }
        let origin = textContainerOrigin
        let visible = visibleRect
        for location in pasteWidgetLocations {
            let glyphs = layoutManager.glyphRange(forCharacterRange: NSRange(location: location, length: 1), actualCharacterRange: nil)
            var rect = layoutManager.boundingRect(forGlyphRange: glyphs, in: textContainer)
            rect = rect.offsetBy(dx: origin.x, dy: origin.y)
            guard rect.intersects(visible) else { continue }
            setNeedsDisplay(rect)
        }
        for (block, cell, _) in cellPasteWidgets {
            tableView(for: block)?.redrawPulse(in: cell)
        }
    }

    /// Deletes every `:paste` in the note, with its line, as one undoable step.
    func deletePasteWidgets() {
        guard isEditable else { return }
        var ranges: [NSRange] = []
        for location in pasteWidgetLocations {
            var line = ns.paragraphRange(for: NSRange(location: location, length: 0))
            // The note's last line takes the line break before it instead.
            if NSMaxRange(line) == ns.length, !(line.length > 0 && LineParser.isNewline(ns.character(at: NSMaxRange(line) - 1))),
               line.location > 0 {
                line = NSRange(location: line.location - 1, length: line.length + 1)
            }
            if let last = ranges.last, NSMaxRange(last) >= line.location {
                ranges[ranges.count - 1] = NSUnionRange(last, line)
            } else {
                ranges.append(line)
            }
        }
        guard !ranges.isEmpty else { return }
        let selection = selectedRange()
        let edit = ranges.map { ($0, "") }
        asSeparateUndoStep {
            guard shouldChangeText(inRanges: ranges.map { NSValue(range: $0) },
                                   replacementStrings: ranges.map { _ in "" }) else { return }
            ownedStorage.beginEditing()
            for range in ranges.reversed() { ownedStorage.deleteCharacters(in: range) }
            ownedStorage.endEditing()
            didChangeText()
            undoManager?.setActionName("Delete Paste Widgets")
        }
        let start = min(Self.map(selection.location, through: edit), ns.length)
        let end = min(Self.map(NSMaxRange(selection), through: edit), ns.length)
        setSelectedRange(NSRange(location: start, length: max(0, end - start)))
    }

    /// Pastes whatever's been copied since the last look into every `:paste` in the note.
    /// Returns whether anything was written.
    @discardableResult
    func checkClipboard() -> Bool {
        let pboard = Self.clipboard
        let count = pboard.changeCount
        if count != clipboardWatch.lastChangeCount {
            clipboardWatch.lastChangeCount = count
            clipboardWatch.retryUntil = Date().addingTimeInterval(Self.clipboardRetryTime)
        } else {
            guard let until = clipboardWatch.retryUntil, Date() < until else { return false }
        }
        guard isEditable, !hasMarkedText() else { return false }
        // An app can say it's copied something before it's finished writing it (a browser
        // copying a large image announces it, then writes the picture a moment later, which
        // doesn't count as a new copy), so a copy with nothing to write is looked at again
        // for a little while.
        guard let found = Self.clipboardEntry(from: pboard) else { return false }
        var first: (text: NSMutableAttributedString, chips: [LinkChip])? = found
        clipboardWatch.retryUntil = nil
        // Each widget is found again by its attachment after the one before it has written,
        // since writing moves things about.
        let widgets = widgetAttachments.filter { $0.1.block.kind == .paste }.map(\.1)
        var wrote = false
        for widget in widgets {
            guard let location = widgetAttachments.first(where: { $0.1 === widget })?.0,
                  let entry = first ?? Self.clipboardEntry(from: pboard) else { continue }
            first = nil
            if pasteEntry(entry.text, forWidgetAt: location) {
                wrote = true
                for chip in entry.chips { lookUp(chip, title: chip.title.isEmpty, icon: true) }
            }
        }
        // Then those in tables' cells, which look their chips up themselves.
        if pasteEntryIntoTables({
            defer { first = nil }
            return (first ?? Self.clipboardEntry(from: pboard))?.text
        }) { wrote = true }
        // A note being worked in keeps its place; one in the background shows what came in.
        if wrote, window?.isKeyWindow != true {
            if let location = widgetAttachments.first(where: { $0.1.block.kind == .paste })?.0 {
                scrollRangeToVisible(NSRange(location: location, length: 1))
            } else if let (block, cell, _) = cellPasteWidgets.first {
                tableView(for: block)?.reveal(cell)
            }
        }
        if wrote { PasteMenuBar.shared.didPaste() }
        return wrote
    }

    /// What's on the clipboard, made ready to go in a note as a paste would: text (with web
    /// addresses as chips and Markdown tables as tables), or images on lines of their own.
    /// Nil when there's nothing worth writing.
    static func clipboardEntry(from pboard: NSPasteboard) -> (text: NSMutableAttributedString, chips: [LinkChip])? {
        let images = ImagePasteboard.images(from: pboard)
        if !images.isEmpty {
            let out = NSMutableAttributedString()
            for item in images {
                guard let file = ImageStore.shared.add(item.data, type: item.type) else { continue }
                let block = ImageBlock(file: file)
                block.setStartingWidth(lineLength: Settings.shared.readerLineLengthIfOn)
                if out.length > 0 { out.append(NSAttributedString(string: "\n")) }
                out.append(ImageAttachment.string(for: block))
            }
            return out.length > 0 ? (out, []) : nil
        }
        guard let type = pboard.availableType(from: NoteDocument.readableTypes),
              let incoming = NoteDocument.read(from: pboard, type: type) else { return nil }
        // Line breaks around what was copied would only leave empty lines.
        let ns = incoming.string as NSString
        var end = ns.length
        while end > 0, LineParser.isNewline(ns.character(at: end - 1)) { end -= 1 }
        var start = 0
        while start < end, LineParser.isNewline(ns.character(at: start)) { start += 1 }
        let text = NSMutableAttributedString(attributedString: incoming.attributedSubstring(from: NSRange(location: start, length: end - start)))
        guard !text.string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        let chips = type == NoteDocument.noteFragmentType ? [] : NoteDocument.makeChips(in: text)
        if type != NoteDocument.noteFragmentType { NoteDocument.makeTables(in: text) }
        return (text, chips)
    }

    /// Whether the line `para` holds nothing but an image, table or widget.
    private func isBlockLine(_ para: NSRange) -> Bool {
        let prefix = LineParser.parse(ownedStorage, paragraphRange: para)
        guard prefix.contentEnd - prefix.contentStart == 1 else { return false }
        return isLineBlock(at: prefix.contentStart)
            || ownedStorage.attribute(.attachment, at: prefix.contentStart, effectiveRange: nil) is ImageAttachment
    }

    private func isEndLine(_ para: NSRange) -> Bool {
        let prefix = LineParser.parse(ownedStorage, paragraphRange: para)
        guard prefix.contentEnd - prefix.contentStart == 1,
              let widget = ownedStorage.attribute(.attachment, at: prefix.contentStart, effectiveRange: nil) as? WidgetAttachment
        else { return false }
        return widget.block.kind == .end
    }

    /// Where the `:paste` at `location` writes next.
    func pasteTarget(forWidgetAt location: Int, block: WidgetBlock) -> PasteTarget {
        guard block.paste.overwrite else { return .insert }
        let own = ns.paragraphRange(for: NSRange(location: location, length: 0))
        var skipped: NSRange?
        var para = own
        while true {
            switch block.direction.vertical {
            case .down, .right, .both:
                let next = NSMaxRange(para)
                // Past the end of the note there's nothing left to overwrite, so a line is added.
                guard next < ns.length else { return .insert }
                para = ns.paragraphRange(for: NSRange(location: next, length: 0))
            case .up, .left:
                guard para.location > 0 else { return .insert }
                para = ns.paragraphRange(for: NSRange(location: para.location - 1, length: 0))
            }
            if isEndLine(para) { return .atEnd }
            if isBlockLine(para) {
                skipped = skipped.map { NSUnionRange($0, para) } ?? para
                continue
            }
            return .overwrite(line: para, skipping: skipped)
        }
    }

    /// What a `:paste` chip shows after its name.
    func pasteStatus(at location: Int, block: WidgetBlock) -> String {
        block.paste.overwrite ? "overwrite" : "insert"
    }

    /// Writes `entry` where the `:paste` at `location` points, and moves the widget on past
    /// it, as one undoable step. An overwriting widget that reaches an `:end` turns into an
    /// inserting one, in the same step. Returns whether anything was written.
    @discardableResult
    func pasteEntry(_ entry: NSMutableAttributedString, forWidgetAt location: Int) -> Bool {
        guard location < ownedStorage.length,
              let attachment = ownedStorage.attribute(.attachment, at: location, effectiveRange: nil) as? WidgetAttachment,
              attachment.block.kind == .paste else { return false }
        var done = false
        asSeparateUndoStep {
            // One set to overwrite while already up against an `:end` inserts from the start.
            var widget = attachment
            if pasteTarget(forWidgetAt: location, block: widget.block) == .atEnd {
                guard let switched = switchToInsert(at: location) else { return }
                widget = switched
            }
            guard let (range, replacement) = pasteEdit(entry, forWidgetAt: location, block: widget.block) else { return }
            let selection = selectedRange()
            guard shouldChangeText(in: range, replacementString: replacement.string) else { return }
            ownedStorage.replaceCharacters(in: range, with: replacement)
            didChangeText()
            let edit = [(range, replacement.string)]
            let start = Self.map(selection.location, through: edit)
            let end = Self.map(NSMaxRange(selection), through: edit)
            setSelectedRange(NSRange(location: min(start, ns.length), length: max(0, min(end, ns.length) - min(start, ns.length))))
            // The write carries the widget along, so it's found again by its attachment.
            if widget.block.paste.overwrite, let moved = widgetAttachments.first(where: { $0.1 === widget })?.0,
               pasteTarget(forWidgetAt: moved, block: widget.block) == .atEnd {
                switchToInsert(at: moved)
            }
            undoManager?.setActionName("Paste Copied Item")
            done = true
        }
        return done
    }

    /// Makes the `:paste` at `index` insert lines, and returns its new attachment.
    @discardableResult
    private func switchToInsert(at index: Int) -> WidgetAttachment? {
        setPasteOptions(.init(overwrite: false), forWidgetAt: index)
        return ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? WidgetAttachment
    }

    /// The range to replace, and what with, to write `entry` where the `:paste` at `location`
    /// points. Nil when there's nowhere to write.
    private func pasteEdit(_ entry: NSMutableAttributedString, forWidgetAt location: Int,
                           block: WidgetBlock) -> (NSRange, NSMutableAttributedString)? {
        let own = LineParser.parse(ownedStorage, paragraphContaining: location)
        var attrs = attributesForInsertion(at: NSRange(location: location, length: 1))
        attrs[.stBold] = nil
        attrs[.stItalic] = nil
        attrs[.attachment] = nil
        let newline = NSAttributedString(string: "\n", attributes: attrs)
        let hasBlocks = entry.holdsLineObjects

        let range: NSRange
        let replacement = NSMutableAttributedString()
        switch pasteTarget(forWidgetAt: location, block: block) {
        case .atEnd:
            return nil
        case .insert:
            // The new line keeps the widget's indentation.
            NoteDocument.normalizeLists(entry, firstLine: .convert)
            let line = NSMutableAttributedString(string: String(repeating: "\t", count: own.indent), attributes: attrs)
            line.append(entry)
            if block.direction.vertical == .down {
                range = NSRange(location: own.start, length: 0)
                replacement.append(line)
                replacement.append(newline)
            } else {
                range = NSRange(location: own.contentEnd, length: 0)
                replacement.append(newline)
                replacement.append(line)
            }
        case .overwrite(let target, let skipping):
            let ownLine = ownedStorage.attributedSubstring(from: NSRange(location: own.start, length: own.contentEnd - own.start))
            let written = NSMutableAttributedString(attributedString: body(of: target))
            let prefix = LineParser.parse(ownedStorage, paragraphRange: target)
            if hasBlocks {
                // An image goes on a line of its own, so it takes the whole line.
                written.setAttributedString(entry)
            } else {
                // The line keeps its indentation, list marker and heading marks.
                NoteDocument.normalizeLists(entry, firstLine: prefix.marker == nil ? .convert : .strip)
                let keep = prefix.contentStart - prefix.start
                written.replaceCharacters(in: NSRange(location: keep, length: written.length - keep), with: entry)
                // Its style too, kept beside its text.
                if written.length > 0, let style = ownedStorage.lineStyle(atParagraph: target.location) {
                    written.addAttribute(.stLineStyle, value: style, range: NSRange(location: 0, length: written.length))
                }
            }
            var lines: [NSAttributedString]
            let between = skipping.map { body(of: $0) }
            if block.direction.vertical == .down {
                range = NSUnionRange(own.paragraphRange, target)
                lines = (between.map { [$0] } ?? []) + [written, ownLine]
            } else {
                range = NSUnionRange(target, own.paragraphRange)
                lines = [ownLine, written] + (between.map { [$0] } ?? [])
            }
            for (i, line) in lines.enumerated() {
                if i > 0 { replacement.append(newline) }
                replacement.append(line)
            }
            if NSMaxRange(range) > 0, LineParser.isNewline(ns.character(at: NSMaxRange(range) - 1)) {
                replacement.append(newline)
            }
        }
        NoteDocument.fillLineStyles(replacement)
        return (range, replacement)
    }

    /// The text of the lines in `para`, without the last line break.
    private func body(of para: NSRange) -> NSAttributedString {
        var length = para.length
        if length > 0, LineParser.isNewline(ns.character(at: para.location + length - 1)) { length -= 1 }
        return ownedStorage.attributedSubstring(from: NSRange(location: para.location, length: length))
    }

    // MARK: Insert or overwrite

    /// Shows how the `:paste` at `index` writes, for changing.
    func showPasteOptions(at index: Int, rect: NSRect) {
        guard let attachment = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? WidgetAttachment
        else { return }
        Self.presentPasteOptions(self, attachment.block.paste, rect) { [weak self] options in
            self?.setPasteOptions(options, forWidgetAt: index)
        }
    }

    /// Shows the paste options popover. Checks swap it out so no popover appears.
    nonisolated(unsafe) static var presentPasteOptions: (NoteTextView, NoteWidget.PasteOptions, NSRect,
                                                         @escaping (NoteWidget.PasteOptions) -> Void) -> Void = { view, options, rect, change in
        PasteOptionsEditor.show(options, relativeTo: rect, of: view, onChange: change)
    }

    /// Changes how the `:paste` at `index` writes, as one undoable step.
    func setPasteOptions(_ options: NoteWidget.PasteOptions, forWidgetAt index: Int) {
        replaceWidget(at: index, actionName: options.overwrite ? "Overwrite Lines" : "Insert Lines") { block in
            guard block.kind == .paste, block.paste != options else { return false }
            block.paste = options
            return true
        }
    }
}

/// The popover for a `:paste`: whether what's copied goes on new lines or overwrites the
/// lines in the widget's way, and in a table cell, whether it goes back and forth across rows,
/// and how many cells to a row. Changes apply as they're made.
final class PasteOptionsEditor: NSViewController {
    private var options: NoteWidget.PasteOptions
    private let onChange: (NoteWidget.PasteOptions) -> Void
    /// For a `:paste` in a table cell, which writes cells rather than lines.
    private let inTable: Bool
    private let mode: NSSegmentedControl
    private let detail = NSTextField(wrappingLabelWithString: "")
    /// Going back and forth, how many cells to a row, until it has started.
    private let countRow = NSStackView()
    private let countField = NSTextField()
    private let countStepper = NSStepper()
    /// Going back and forth, once it has started: starts the count again where it is.
    private let resetButton = NSButton(title: "Reset Position", target: nil, action: nil)

    init(options: NoteWidget.PasteOptions, inTable: Bool = false, onChange: @escaping (NoteWidget.PasteOptions) -> Void) {
        self.options = options
        self.inTable = inTable
        self.onChange = onChange
        mode = NSSegmentedControl(labels: inTable ? ["Insert Cells", "Overwrite Cells", "Back and Forth"]
                                                  : ["Insert Lines", "Overwrite Lines"],
                                  trackingMode: .selectOne, target: nil, action: nil)
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    static func show(_ options: NoteWidget.PasteOptions, inTable: Bool = false, relativeTo rect: NSRect, of view: NSView,
                     onChange: @escaping (NoteWidget.PasteOptions) -> Void) {
        let editor = PasteOptionsEditor(options: options, inTable: inTable, onChange: onChange)
        editor.showInPopover(relativeTo: rect, of: view)
    }

    static func explanation(_ options: NoteWidget.PasteOptions, inTable: Bool = false) -> String {
        if inTable {
            if options.backAndForth != nil {
                return "Each thing you copy replaces the next cell along the row. After so many cells it goes back to the column it started in, a row down. At the table's edge it adds a row or column."
            }
            return options.overwrite
                ? "Each thing you copy replaces the next cell the arrow points at, and the widget moves past it. At the table's edge, or its frozen rows and columns, it adds a row or column."
                : "Each thing you copy goes in a new row (or column, pointing sideways) where the widget is, and the widget moves on the way the arrow points."
        }
        return options.overwrite
            ? "Each thing you copy replaces the next line the arrow points at, and the widget moves past it. At an :end it switches to inserting lines."
            : "Each thing you copy goes on a new line where the widget is, and the widget moves on the way the arrow points."
    }

    override func loadView() {
        mode.target = self
        mode.action = #selector(changed(_:))
        detail.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        detail.textColor = .secondaryLabelColor
        detail.preferredMaxLayoutWidth = 240

        let max = NoteWidget.PasteOptions.maxBackAndForth
        let formatter = NumberFormatter()
        formatter.allowsFloats = false
        formatter.minimum = 1
        formatter.maximum = NSNumber(value: max)
        countField.formatter = formatter
        countField.alignment = .right
        countField.cell?.sendsActionOnEndEditing = true
        countField.target = self
        countField.action = #selector(countTyped(_:))
        countStepper.minValue = 1
        countStepper.maxValue = Double(max)
        countStepper.increment = 1
        countStepper.valueWraps = false
        countStepper.target = self
        countStepper.action = #selector(countStepped(_:))
        let label = NSTextField(labelWithString: "Cells in a row:")
        countRow.orientation = .horizontal
        countRow.spacing = 6
        for view in [label, countField, countStepper] { countRow.addArrangedSubview(view) }
        countField.widthAnchor.constraint(equalToConstant: 44).isActive = true
        resetButton.bezelStyle = .rounded
        resetButton.target = self
        resetButton.action = #selector(reset(_:))

        let views: [NSView] = inTable ? [mode, countRow, resetButton, detail] : [mode, detail]
        let (container, _) = Self.popoverContent(views, spacing: 10)
        NSLayoutConstraint.activate([
            detail.widthAnchor.constraint(equalToConstant: 240),
        ])
        view = container
        // The explanation keeps the height of the longest, so the popover doesn't jump as the
        // mode changes; only the count or the reset button showing or not changes its size.
        let all: [NoteWidget.PasteOptions] = [.init(), .init(overwrite: true), .init(backAndForth: 1)]
        detail.stringValue = all.map { Self.explanation($0, inTable: inTable) }.max { $0.count < $1.count } ?? ""
        container.layoutSubtreeIfNeeded()
        detail.heightAnchor.constraint(equalToConstant: detail.fittingSize.height).isActive = true
        refresh()
    }

    private func refresh() {
        mode.selectedSegment = options.backAndForth != nil ? 2 : options.overwrite ? 1 : 0
        let across = options.backAndForth
        countRow.isHidden = across == nil || options.crossedCount > 0
        resetButton.isHidden = across == nil || options.crossedCount == 0
        if let across {
            countField.integerValue = across
            countStepper.integerValue = across
        }
        detail.stringValue = Self.explanation(options, inTable: inTable)
        fitToContent()
    }

    /// Sizes the popover to what's showing.
    private func fitToContent() {
        view.layoutSubtreeIfNeeded()
        let size = view.fittingSize
        preferredContentSize = size
        view.setFrameSize(size)
    }

    @objc private func changed(_ sender: Any?) {
        switch mode.selectedSegment {
        case 2:
            guard options.backAndForth == nil else { return }
            options = .init(backAndForth: NoteWidget.PasteOptions.defaultBackAndForth)
        case 1: options = .init(overwrite: true)
        default: options = .init()
        }
        refresh()
        onChange(options)
    }

    private func setCount(_ count: Int) {
        let count = min(max(1, count), NoteWidget.PasteOptions.maxBackAndForth)
        guard options.backAndForth != nil, options.backAndForth != count else { return refresh() }
        options.backAndForth = count
        refresh()
        onChange(options)
    }

    @objc private func countTyped(_ sender: Any?) { setCount(countField.integerValue) }

    override func viewWillDisappear() {
        super.viewWillDisappear()
        // A number typed but not yet entered still counts.
        if countField.currentEditor() != nil, !countRow.isHidden {
            countField.validateEditing()
            setCount(countField.integerValue)
        }
    }
    @objc private func countStepped(_ sender: Any?) { setCount(countStepper.integerValue) }

    @objc private func reset(_ sender: Any?) {
        guard options.crossedCount > 0 else { return }
        options.crossed = nil
        refresh()
        onChange(options)
        view.window?.makeFirstResponder(countField)
    }
}
