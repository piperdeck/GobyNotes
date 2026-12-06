import AppKit
import SticklerCore

extension NoteTextView {
    // MARK: Working out the numbers

    /// Works out every item's number and look, and how far in each succession's text starts. Runs after every edit,
    /// since an item's number depends on the lines above it.
    func refreshNumlists() {
        let (options, _, ends) = NumberedLists.scan(ownedStorage)
        let old = numlistItems
        var items = NumberedLists.evaluate(ownedStorage, items: options, ends: ends)

        let font = style.regular
        var slots: [Int: CGFloat] = [:]
        for (head, members) in NumberedLists.successions(items) {
            let m = NumlistCell.metrics(font: font, style: style, format: members[0].format)
            let widest = members.map { NumlistCell.boxWidth($0.label, m, format: $0.format) }.max() ?? 0
            slots[head] = NumlistCell.slotWidth(widestBox: widest, m)
        }
        var indents: [(NSRange, NSParagraphStyle)] = []
        for (location, var item) in items {
            item.slot = slots[item.head] ?? style.markerWidth
            items[location] = item
            guard location < ownedStorage.length,
                  let current = ownedStorage.attribute(.paragraphStyle, at: location, effectiveRange: nil) as? NSParagraphStyle else { continue }
            // A wider label than a marker's moves the item's text along, its wrapped lines and the tab stops its
            // indentation goes to too.
            let base = style.paragraphStyle(indent: item.indent, hasMarker: true,
                                            shift: NoteStyler.storedShift(ownedStorage, at: location).offset, markerRoom: true)
            let extra = item.slot - style.markerWidth
            guard abs(current.firstLineHeadIndent - (base.firstLineHeadIndent + extra)) > 0.01
                    || abs(current.headIndent - (base.headIndent + extra)) > 0.01 else { continue }
            let adjusted = base.mutableCopy() as! NSMutableParagraphStyle
            adjusted.firstLineHeadIndent += extra
            adjusted.headIndent += extra
            adjusted.tabStops = base.tabStops.map { NSTextTab(textAlignment: $0.alignment, location: $0.location + extra) }
            indents.append((ns.paragraphRange(for: NSRange(location: location, length: 0)), adjusted))
        }
        numlistItems = items
        if !indents.isEmpty {
            isRestyling = true
            ownedStorage.beginEditing()
            for (paragraph, adjusted) in indents { ownedStorage.addAttribute(.paragraphStyle, value: adjusted, range: paragraph) }
            ownedStorage.endEditing()
            isRestyling = false
        }
        // Labels are drawn beside the text, so ones that changed need drawing again.
        for (location, item) in items where old[location] != item {
            if location < ownedStorage.length {
                noteLayoutManager.invalidateDisplay(forCharacterRange: ns.paragraphRange(for: NSRange(location: location, length: 0)))
            } else {
                needsDisplay = true
            }
        }
    }

    // MARK: Making items

    /// Makes the line holding `range` (the text of an otherwise empty line) a numbered item, throwing that text away,
    /// and leaves the caret at its start. With `startsOver`, it starts a list of its own rather than carrying on from
    /// one directly above.
    func insertNumlist(replacing range: NSRange, format: NumlistFormat? = nil, startsOver: Bool = false) {
        dismissedWidgetCompletion = nil
        hideCompletionMenu()
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: range.location)
        let target = NSRange(location: prefix.contentStart, length: max(0, NSMaxRange(range) - prefix.contentStart))
        asSeparateUndoStep {
            if target.length > 0 {
                guard shouldChangeText(in: target, replacementString: "") else { return }
                ownedStorage.replaceCharacters(in: target, with: "")
                didChangeText()
            }
            var options = NumlistOptions(format: format)
            setLineStyles([(prefix.start, .numbered(options))])
            if startsOver {
                let (items, _, ends) = NumberedLists.scan(ownedStorage)
                if NumberedLists.evaluate(ownedStorage, items: items, ends: ends)[prefix.start]?.continues == true {
                    options.start = .restart
                    setLineStyles([(prefix.start, .numbered(options))])
                }
            }
            undoManager?.setActionName("Numbered List")
        }
        setSelectedRange(NSRange(location: target.location, length: 0))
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
            if indent < 0 {
                // The style goes straight away; the edit changes nothing.
                return markerChanges([prefix], to: nil).first ?? (NSRange(location: prefix.start, length: 0), "")
            }
            guard indent <= LineParser.maxIndent else { return nil }
            // A fresh marker, made the line's style once it's in (`liftMarkers`).
            return (NSRange(location: prefix.start, length: prefix.indent + prefix.markerLength),
                    String(repeating: "\t", count: indent) + Marker.numbered.text)
        }
        if delta > 0, prefix.indent < LineParser.maxIndent {
            return (NSRange(location: prefix.start, length: 0), "\t")
        } else if delta < 0, prefix.indent > 0 {
            return (NSRange(location: prefix.start, length: 1), "")
        }
        return nil
    }

    // MARK: Options

    /// The numbered item whose label is under `point` (view coordinates), by its paragraph's start, with the label's
    /// rect.
    func numlistLabel(at point: NSPoint) -> (index: Int, rect: NSRect)? {
        let index = characterIndexForInsertion(at: point)
        let start = index >= ns.length && ownedStorage.lastParagraphStart == ns.length
            ? ns.length : ns.paragraphRange(for: NSRange(location: min(index, ns.length), length: 0)).location
        guard let item = numlistItems[start], !noteLayoutManager.isFolded(start),
              let marker = noteLayoutManager.markerRect(for: LineParser.parse(ownedStorage, paragraphContaining: start))
        else { return nil }
        let box = noteLayoutManager.numlistBox(item, markerRect: marker).box
            .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
        return box.insetBy(dx: -3, dy: -3).contains(point) ? (start, box) : nil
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
        var (options, _, ends) = NumberedLists.scan(ownedStorage)
        options[index]?.start = .auto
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

    /// Changes the options of the numbered items whose paragraphs start at `locations`, as one undoable step.
    private func replaceNumlists(_ locations: [Int], actionName: String, _ change: (inout NumlistOptions) -> Void) {
        guard isEditable else { return }
        let changes: [(start: Int, style: LineStyleValue)] = locations.sorted().compactMap { start in
            guard let old = ownedStorage.lineStyle(atParagraph: start)?.style, old.style == "numbered" else { return nil }
            var options = old.numlist ?? NumlistOptions()
            change(&options)
            return (start, .numbered(options, extras: old.extras))
        }
        guard !changes.isEmpty else { return }
        breakUndoCoalescing()
        setLineStyles(changes, actionName: actionName)
        breakUndoCoalescing()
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
