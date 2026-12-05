import AppKit
import SticklerCore

extension NoteTextView {
    // MARK: Working out the numbers

    /// Gives numbered markers that lack an item one, then works out every item's number and
    /// look, and how far in each succession's text starts. Runs after every edit, since an
    /// item's number depends on the lines above it.
    func refreshNumlists() {
        guard ns.range(of: "\u{FFFC}").location != NSNotFound else { numlistItems = [:]; return }
        isRestyling = true
        ownedStorage.beginEditing()
        NumberedLists.attachMissing(in: ownedStorage)
        ownedStorage.endEditing()
        isRestyling = false

        let (options, blocks, ends) = NumberedLists.scan(ownedStorage)
        guard !blocks.isEmpty else { numlistItems = [:]; return }
        let items = NumberedLists.evaluate(ownedStorage, items: options, ends: ends)
        numlistItems = items

        let font = style.regular
        var slots: [Int: CGFloat] = [:]
        for (head, members) in NumberedLists.successions(items) {
            let m = NumlistCell.metrics(font: font, style: style, format: members[0].format)
            let widest = members.map { NumlistCell.boxWidth($0.label, m, format: $0.format) }.max() ?? 0
            slots[head] = NumlistCell.slotWidth(widestBox: widest, m)
        }

        var changed: [Int] = []
        var indents: [(NSRange, CGFloat)] = []
        for (location, block) in blocks {
            guard let item = items[location] else { continue }
            let slot = slots[item.head] ?? style.markerWidth
            if block.number != item.number || block.label != item.label || block.format != item.format || block.slotWidth != slot {
                block.number = item.number
                block.label = item.label
                block.format = item.format
                block.slotWidth = slot
                changed.append(location)
            }
            // Wrapped lines of the item's text line up with its first line.
            let paragraph = ns.paragraphRange(for: NSRange(location: location, length: 0))
            guard let current = ownedStorage.attribute(.paragraphStyle, at: paragraph.location, effectiveRange: nil) as? NSParagraphStyle
            else { continue }
            let headIndent = CGFloat(item.indent) * style.indentWidth + slot + current.firstLineHeadIndent
            if abs(current.headIndent - headIndent) > 0.01 { indents.append((paragraph, headIndent)) }
        }
        if !indents.isEmpty {
            isRestyling = true
            ownedStorage.beginEditing()
            for (paragraph, headIndent) in indents {
                guard let current = ownedStorage.attribute(.paragraphStyle, at: paragraph.location, effectiveRange: nil) as? NSParagraphStyle,
                      let adjusted = current.mutableCopy() as? NSMutableParagraphStyle else { continue }
                adjusted.headIndent = headIndent
                ownedStorage.addAttribute(.paragraphStyle, value: adjusted, range: paragraph)
            }
            ownedStorage.endEditing()
            isRestyling = false
        }
        for location in changed {
            noteLayoutManager.invalidateLayout(forCharacterRange: NSRange(location: location, length: 1), actualCharacterRange: nil)
            noteLayoutManager.invalidateDisplay(forCharacterRange: NSRange(location: location, length: 1))
        }
    }

    // MARK: Making items

    /// Replaces `range` (the text of an otherwise empty line) with a numbered item, keeping
    /// the line's indentation, and leaves the caret after it. With `startsOver`, it starts a
    /// list of its own rather than carrying on from one directly above.
    func insertNumlist(replacing range: NSRange, format: NumlistFormat? = nil, startsOver: Bool = false) {
        dismissedWidgetCompletion = nil
        hideCompletionMenu()
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: range.location)
        let target = NSRange(location: prefix.contentStart, length: max(0, NSMaxRange(range) - prefix.contentStart))
        var attrs = attributesForInsertion(at: target)
        attrs[.stBold] = nil
        attrs[.stItalic] = nil
        let block = NumlistBlock(options: NumlistOptions(format: format))
        let marker = NumlistAttachment.marker(for: block, attributes: attrs)
        asSeparateUndoStep {
            guard shouldChangeText(in: target, replacementString: marker.string) else { return }
            ownedStorage.replaceCharacters(in: target, with: marker)
            didChangeText()
            // The item is new, so undoing takes it away whatever it's been told since.
            if startsOver, numlistItems[target.location]?.continues == true {
                block.options.start = .restart
                refreshNumlists()
            }
            undoManager?.setActionName("Numbered List")
        }
        setSelectedRange(NSRange(location: target.location + marker.length, length: 0))
        scrollRangeToVisible(selectedRange())
    }

    /// After a space typed at the start of a line, turns a list's first label typed before it
    /// (`1. `, `a) `, `(i) `…) into a numbered item that looks like that. Returns whether it did.
    func applyNumlistShortcut(lead: String, prefix: LinePrefix, caret: Int) -> Bool {
        guard prefix.marker == nil, lead.hasSuffix(" "),
              let typed = NumlistFormat.typedStart(String(lead.dropLast())) else { return false }
        let level = Settings.shared.numlistFormat(forIndent: prefix.indent)
        var format = level
        format.style = typed.style
        format.punctuation = typed.punctuation
        insertNumlist(replacing: NSRange(location: prefix.contentStart, length: caret - prefix.contentStart),
                      format: format == level ? nil : format, startsOver: true)
        return true
    }

    @objc public func toggleNumberedList(_ sender: Any?) { toggleList(.numbered) }

    /// The edit that moves a line `delta` levels in or out. A numbered item is given a fresh
    /// item as it goes, so it counts and looks like its new level (or carries on from the list
    /// it joins); out from the top level, it stops being numbered.
    func indentEdit(_ prefix: LinePrefix, by delta: Int) -> (NSRange, String)? {
        let indent = prefix.indent + delta
        if prefix.marker == .numbered {
            if indent < 0 { return prefix.markerRange.map { ($0, "") } }
            guard indent <= LineParser.maxIndent else { return nil }
            return (NSRange(location: prefix.start, length: prefix.indent + 1), String(repeating: "\t", count: indent) + "\u{FFFC}")
        }
        if delta > 0, prefix.indent < LineParser.maxIndent {
            return (NSRange(location: prefix.start, length: 0), "\t")
        } else if delta < 0, prefix.indent > 0 {
            return (NSRange(location: prefix.start, length: 1), "")
        }
        return nil
    }

    // MARK: Options

    /// The numbered item whose label is under `point` (view coordinates), with the label's rect.
    func numlistLabel(at point: NSPoint) -> (index: Int, rect: NSRect)? {
        guard let hit = attachment(NumlistAttachment.self, at: point), !noteLayoutManager.isFolded(hit.index),
              let cell = hit.attachment.attachmentCell as? NumlistCell,
              let box = numlistBox(at: hit.index, cell: cell) else { return nil }
        return box.insetBy(dx: -3, dy: -3).contains(point) ? (hit.index, box) : nil
    }

    /// The label's box of the numbered item at `index`, in view coordinates.
    private func numlistBox(at index: Int, cell: NumlistCell) -> NSRect? {
        let lm = noteLayoutManager
        let glyph = lm.glyphIndexForCharacter(at: index)
        guard glyph < lm.numberOfGlyphs else { return nil }
        let line = lm.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        guard !line.isEmpty else { return nil }
        let location = lm.location(forGlyphAt: glyph)
        let size = lm.attachmentSize(forGlyphAt: glyph)
        let font = WidgetCell.font(at: index, in: lm)
        let baseline = line.minY + location.y
        let frame = NSRect(x: line.minX + location.x, y: baseline - font.descender - size.height, width: size.width, height: size.height)
        return cell.boxRect(inCell: frame, font: font, style: style)
            .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    /// Shows the options of the numbered item at `index`.
    func showNumlistOptions(at index: Int, rect: NSRect) {
        guard let item = numlistItems[index] else { return }
        Self.presentNumlistOptions(self, item, rect) { [weak self] change in
            guard let self else { return nil }
            switch change {
            case .continues(let continues): self.setNumlistContinues(continues, at: index)
            case .format(let format): self.setNumlistFormat(format, at: index)
            }
            return self.numlistItems[index]
        }
    }

    /// Shows the numbered item options popover. Checks swap it out so no popover appears.
    /// Each change hands back the item as it is after the change.
    nonisolated(unsafe) static var presentNumlistOptions: (NoteTextView, NumberedLists.Item, NSRect,
                                                           @escaping NumlistOptionsEditor.OnChange) -> Void = { view, item, rect, change in
        NumlistOptionsEditor.show(item, relativeTo: rect, of: view, onChange: change)
    }

    /// Makes the item at `index` carry on from the list above it, or start over.
    func setNumlistContinues(_ continues: Bool, at index: Int) {
        guard let item = numlistItems[index], continues != item.continues, !continues || item.canResume else { return }
        // Left to itself, does it carry on? Then that's all it needs.
        var options = numlistItems.keys.reduce(into: [Int: NumlistOptions]()) { all, location in
            all[location] = (ownedStorage.attribute(.attachment, at: location, effectiveRange: nil) as? NumlistAttachment)?.block.options
        }
        options[index]?.start = .auto
        let (_, _, ends) = NumberedLists.scan(ownedStorage)
        let automatic = NumberedLists.evaluate(ownedStorage, items: options, ends: ends)[index]?.continues ?? false
        let start: NumlistOptions.Start = automatic == continues ? .auto : continues ? .resume : .restart
        replaceNumlists([index], actionName: continues ? "Continue Sequence" : "Start Over") { $0.start = start }
    }

    /// Changes how the list the item at `index` belongs to looks: every item in its succession.
    func setNumlistFormat(_ format: NumlistFormat, at index: Int) {
        guard let item = numlistItems[index] else { return }
        let members = numlistItems.values.filter { $0.head == item.head }.map(\.location)
        replaceNumlists(members, actionName: "Change List Style") { $0.format = format }
    }

    /// Replaces the numbered items at `locations` with changed copies, as one undoable step.
    private func replaceNumlists(_ locations: [Int], actionName: String, _ change: (inout NumlistOptions) -> Void) {
        guard isEditable else { return }
        var edits: [(NSRange, NSAttributedString)] = []
        for location in locations.sorted() where location < ownedStorage.length {
            guard let old = ownedStorage.attribute(.attachment, at: location, effectiveRange: nil) as? NumlistAttachment else { continue }
            let block = old.block.duplicate()
            change(&block.options)
            guard block.options != old.block.options else { continue }
            var attrs = Self.withoutDerivedKeys(ownedStorage.attributes(at: location, effectiveRange: nil))
            attrs[.attachment] = NumlistAttachment(block)
            edits.append((NSRange(location: location, length: 1), NSAttributedString(string: "\u{FFFC}", attributes: attrs)))
        }
        guard !edits.isEmpty else { return }
        let selection = selectedRange()
        breakUndoCoalescing()
        guard shouldChangeText(inRanges: edits.map { NSValue(range: $0.0) }, replacementStrings: edits.map(\.1.string)) else { return }
        ownedStorage.beginEditing()
        for (range, replacement) in edits.reversed() { ownedStorage.replaceCharacters(in: range, with: replacement) }
        ownedStorage.endEditing()
        didChangeText()
        undoManager?.setActionName(actionName)
        breakUndoCoalescing()
        setSelectedRange(selection)
    }
}

// MARK: - The options popover

/// The popover for a numbered item: whether it carries on from the list above or starts
/// over, and how its whole list looks. Changes apply as they're made.
final class NumlistOptionsEditor: NSViewController {
    enum Change: Equatable {
        case continues(Bool)
        case format(NumlistFormat)
    }

    /// Makes a change, and hands back the item as it is afterwards.
    typealias OnChange = (Change) -> NumberedLists.Item?

    private var item: NumberedLists.Item
    private let onChange: OnChange
    private let sequence = NSSegmentedControl(labels: ["Continue", "Start Over"], trackingMode: .selectOne, target: nil, action: nil)
    private let styles = NSPopUpButton()
    private let punctuation = NSPopUpButton()
    private let background = NSButton(checkboxWithTitle: "Background", target: nil, action: nil)
    private let backgroundColor = NSPopUpButton()

    init(item: NumberedLists.Item, onChange: @escaping OnChange) {
        self.item = item
        self.onChange = onChange
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    static func show(_ item: NumberedLists.Item, relativeTo rect: NSRect, of view: NSView, onChange: @escaping OnChange) {
        let editor = NumlistOptionsEditor(item: item, onChange: onChange)
        editor.showInPopover(relativeTo: rect, of: view)
    }

    private static func label(_ text: String) -> NSTextField {
        let field = NSTextField(labelWithString: text)
        field.font = .systemFont(ofSize: NSFont.smallSystemFontSize, weight: .medium)
        field.textColor = .secondaryLabelColor
        return field
    }

    override func loadView() {
        sequence.target = self
        sequence.action = #selector(sequenceChanged(_:))
        sequence.isEnabled = item.canResume
        if !item.canResume { sequence.toolTip = "There’s no numbered list above this one to carry on from" }
        for control in [styles, punctuation, background, backgroundColor] as [NSControl] {
            control.target = self
            control.action = #selector(formatChanged(_:))
        }
        let sequenceDetail = NSTextField(wrappingLabelWithString: item.canResume
            ? "Carry on from the numbered list above, at the same indentation."
            : "There’s no numbered list above this one to carry on from.")
        sequenceDetail.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        sequenceDetail.textColor = .secondaryLabelColor
        sequenceDetail.preferredMaxLayoutWidth = 230

        let formatDetail = NSTextField(wrappingLabelWithString: "Applies to the whole list.")
        formatDetail.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        formatDetail.textColor = .secondaryLabelColor

        let backgroundRow = NSStackView(views: [background, backgroundColor])
        backgroundRow.spacing = 8
        let (container, stack) = Self.popoverContent([Self.label("Sequence"), sequence, sequenceDetail,
                                                      Self.label("Style"), styles, punctuation, backgroundRow, formatDetail],
                                                     spacing: 6)
        stack.setCustomSpacing(14, after: sequenceDetail)
        stack.setCustomSpacing(8, after: backgroundRow)
        NSLayoutConstraint.activate([
            sequenceDetail.widthAnchor.constraint(equalToConstant: 230),
            sequence.widthAnchor.constraint(equalToConstant: 230),
            styles.widthAnchor.constraint(equalToConstant: 230),
            punctuation.widthAnchor.constraint(equalToConstant: 230),
        ])
        view = container
        refresh()
        container.layoutSubtreeIfNeeded()
        preferredContentSize = container.fittingSize
        container.setFrameSize(container.fittingSize)
    }

    private static func menuItem(_ image: NSImage, _ title: String) -> NSMenuItem {
        let menuItem = NSMenuItem(title: "", action: nil, keyEquivalent: "")
        menuItem.image = image
        menuItem.setAccessibilityLabel(title)
        return menuItem
    }

    private func refresh() {
        let format = item.format
        sequence.selectedSegment = item.continues ? 0 : 1

        styles.removeAllItems()
        for style in NumlistFormat.Style.allCases {
            var f = format
            f.style = style
            styles.menu?.addItem(Self.menuItem(NumlistCell.image((1...3).map(f.label), format: f), style.example))
        }
        styles.selectItem(at: NumlistFormat.Style.allCases.firstIndex(of: format.style) ?? 0)

        // Each punctuation around this item's own number.
        punctuation.removeAllItems()
        let counter = NumlistFormat.counter(item.number, format.style)
        for mark in NumlistFormat.Punctuation.allCases {
            var f = format
            f.punctuation = mark
            punctuation.menu?.addItem(Self.menuItem(NumlistCell.image([f.label(item.number)], format: f), mark.example(counter)))
        }
        punctuation.selectItem(at: NumlistFormat.Punctuation.allCases.firstIndex(of: format.punctuation) ?? 0)

        background.state = format.background ? .on : .off
        backgroundColor.removeAllItems()
        for (i, name) in NumlistFormat.colorNames.enumerated() {
            var f = format
            f.backgroundColor = i == 0 ? nil : i - 1
            let menuItem = NSMenuItem(title: name, action: nil, keyEquivalent: "")
            menuItem.image = NumlistCell.swatch(f)
            backgroundColor.menu?.addItem(menuItem)
        }
        backgroundColor.selectItem(at: format.backgroundColor.map { $0 + 1 } ?? 0)
        backgroundColor.isEnabled = format.background
    }

    @objc private func sequenceChanged(_ sender: Any?) {
        let continues = sequence.selectedSegment == 0
        guard continues != item.continues else { return }
        item.continues = continues
        if let updated = onChange(.continues(continues)) { item = updated }
        // Carrying on or starting over can change the look: it's the list's, wherever it starts.
        refresh()
    }

    @objc private func formatChanged(_ sender: Any?) {
        var format = item.format
        format.style = NumlistFormat.Style.allCases[max(0, styles.indexOfSelectedItem)]
        format.punctuation = NumlistFormat.Punctuation.allCases[max(0, punctuation.indexOfSelectedItem)]
        format.background = background.state == .on
        let color = backgroundColor.indexOfSelectedItem
        format.backgroundColor = color <= 0 ? nil : color - 1
        guard format != item.format else { return }
        item.format = format
        if let updated = onChange(.format(format)) { item = updated }
        refresh()
    }
}
