import AppKit
import GobyCore

/// A note or heading the link editor's Link field offers as its address is typed.
struct LinkSuggestion {
    var note: String
    /// Nil for the whole note.
    var heading: String?
    /// The heading's level, 1…6; 0 for a note.
    var level: Int = 0
    var isArchived = false
    /// The note the link is in.
    var isThisNote = false
    /// The link's address and title, once picked (giving a heading its anchor).
    var choose: () -> (address: String, title: String)? = { nil }

    var isHeading: Bool { heading != nil }

    /// What it's listed as, and a chip linking here would show with no title of its own.
    var title: String { LinkTitle(note: note, heading: heading).text }

    /// The suggestions matching `query`, notes with the headings under them. A note is listed
    /// when its title holds every word typed; a heading when the heading holds some of them
    /// and it and its note's title together hold them all, under its note even when the note
    /// doesn't match by itself. Those starting with what was typed come first. Nothing for a
    /// query that looks like a web address. `suggestions` come as each note, then its headings.
    static func filter(_ suggestions: [LinkSuggestion], by query: String, limit: Int = 60) -> [LinkSuggestion] {
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty, !looksLikeAddress(query) else { return [] }
        let words = query.split(whereSeparator: \.isWhitespace).map(String.init)
        let options: String.CompareOptions = [.caseInsensitive, .diacriticInsensitive]
        func holds(_ text: String, _ word: String) -> Bool { text.range(of: word, options: options) != nil }
        func starts(_ text: String) -> Bool { text.range(of: query, options: options.union(.anchored)) != nil }

        var groups: [(note: LinkSuggestion, headings: [LinkSuggestion])] = []
        for s in suggestions {
            if !s.isHeading { groups.append((s, [])) } else if !groups.isEmpty { groups[groups.count - 1].headings.append(s) }
        }
        var first: [LinkSuggestion] = [], rest: [LinkSuggestion] = []
        for group in groups {
            let note = group.note.note
            let noteMatches = words.allSatisfy { holds(note, $0) }
            let headings = group.headings.filter { h in
                let text = h.heading ?? ""
                return words.contains { holds(text, $0) } && words.allSatisfy { holds(text, $0) || holds(note, $0) }
            }
            guard noteMatches || !headings.isEmpty else { continue }
            let rows = [group.note] + headings
            if starts(note) || headings.contains(where: { starts($0.heading ?? "") }) { first += rows } else { rest += rows }
        }
        return Array((first + rest).prefix(limit))
    }

    static func looksLikeAddress(_ text: String) -> Bool {
        let lowered = text.lowercased()
        if text.contains("://") || lowered.hasPrefix("www.") || lowered.hasPrefix("mailto:") { return true }
        return text.range(of: #"^\S+\.[A-Za-z]{2,}(/\S*)?$"#, options: .regularExpression) != nil
    }
}

/// The list of suggestions, floating under the Link field like a popover of its own. It never
/// takes the keyboard: typing, ↑, ↓, Return and Escape stay with the field, which passes them on.
final class LinkSuggestionPanel: NSPanel, NSTableViewDataSource, NSTableViewDelegate {
    static let rowHeight: CGFloat = 26
    private static let maxRows = 10
    private static let inset: CGFloat = 6

    private(set) var rows: [LinkSuggestion] = []
    /// Called with the row clicked.
    var onPick: ((Int) -> Void)?

    private let table = NSTableView()
    private let scroll = NSScrollView()

    init() {
        super.init(contentRect: NSRect(x: 0, y: 0, width: 300, height: 100),
                   styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        isFloatingPanel = true
        becomesKeyOnlyIfNeeded = true
        hidesOnDeactivate = false
        backgroundColor = .clear
        isOpaque = false
        hasShadow = true
        isReleasedWhenClosed = false

        let background = NSVisualEffectView()
        background.material = .popover
        background.state = .active
        background.wantsLayer = true
        background.layer?.cornerRadius = 10
        background.layer?.masksToBounds = true
        background.layer?.borderWidth = 0.5
        background.layer?.borderColor = NSColor.separatorColor.cgColor

        let column = NSTableColumn(identifier: .init("suggestion"))
        column.resizingMask = .autoresizingMask
        table.addTableColumn(column)
        table.headerView = nil
        table.rowHeight = Self.rowHeight
        table.intercellSpacing = .zero
        table.style = .plain
        table.backgroundColor = .clear
        table.refusesFirstResponder = true
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.action = #selector(clicked(_:))
        table.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
        scroll.documentView = table
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.automaticallyAdjustsContentInsets = false
        scroll.contentInsets = NSEdgeInsets(top: Self.inset, left: 0, bottom: Self.inset, right: 0)
        scroll.translatesAutoresizingMaskIntoConstraints = false
        background.addSubview(scroll)
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: background.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: background.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: background.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: background.bottomAnchor),
        ])
        contentView = background
    }

    override func setFrame(_ frameRect: NSRect, display flag: Bool) {
        super.setFrame(frameRect, display: flag)
        // Rows are as wide as the panel, so long names are cut short with an ellipsis.
        table.tableColumns.first?.width = frameRect.width
        table.frame.size.width = frameRect.width
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    /// Shows `rows`, the first one selected.
    func setRows(_ rows: [LinkSuggestion]) {
        self.rows = rows
        table.reloadData()
        if !rows.isEmpty {
            table.selectRowIndexes([0], byExtendingSelection: false)
            table.scrollRowToVisible(0)
        }
    }

    /// The height that shows up to `maxRows` rows.
    var fittingHeight: CGFloat { CGFloat(min(rows.count, Self.maxRows)) * Self.rowHeight + Self.inset * 2 }

    var selectedRow: Int { table.selectedRow }

    func moveSelection(by delta: Int) {
        guard !rows.isEmpty else { return }
        let current = table.selectedRow
        let next = current < 0 ? (delta > 0 ? 0 : rows.count - 1) : min(max(current + delta, 0), rows.count - 1)
        table.selectRowIndexes([next], byExtendingSelection: false)
        table.scrollRowToVisible(next)
    }

    /// Shows it under `field`, as wide as it is or a bit wider, in front of `field`'s window.
    func show(below field: NSView) {
        guard let parent = field.window else { return }
        let fieldRect = parent.convertToScreen(field.convert(field.bounds, to: nil))
        let width = max(fieldRect.width + 40, 300)
        let frame = NSRect(x: fieldRect.minX - 4, y: fieldRect.minY - 6 - fittingHeight, width: width, height: fittingHeight)
        setFrame(frame, display: true)
        if self.parent !== parent {
            self.parent?.removeChildWindow(self)
            parent.addChildWindow(self, ordered: .above)
        }
        orderFront(nil)
    }

    func hide() {
        parent?.removeChildWindow(self)
        orderOut(nil)
    }

    @objc private func clicked(_ sender: Any?) {
        if table.clickedRow >= 0 { onPick?(table.clickedRow) }
    }

    // MARK: Table

    func numberOfRows(in tableView: NSTableView) -> Int { rows.count }

    func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? { SuggestionRowView() }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let cell = tableView.makeView(withIdentifier: SuggestionCell.identifier, owner: self) as? SuggestionCell ?? SuggestionCell()
        cell.show(rows[row])
        return cell
    }
}

/// One suggestion: a note with its icon, or a heading indented under it.
private final class SuggestionCell: NSTableCellView {
    static let identifier = NSUserInterfaceItemIdentifier("suggestionCell")
    private let icon = NSImageView()
    private let label = NSTextField(labelWithString: "")
    private var indent: NSLayoutConstraint!

    init() {
        super.init(frame: .zero)
        identifier = Self.identifier
        label.lineBreakMode = .byTruncatingTail
        label.maximumNumberOfLines = 1
        label.cell?.wraps = false
        label.cell?.usesSingleLineMode = true
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        icon.imageScaling = .scaleProportionallyDown
        for v in [icon, label] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            addSubview(v)
        }
        indent = icon.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 10)
        NSLayoutConstraint.activate([
            indent,
            icon.centerYAnchor.constraint(equalTo: centerYAnchor),
            icon.widthAnchor.constraint(equalToConstant: 16),
            icon.heightAnchor.constraint(equalToConstant: 16),
            label.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 6),
            label.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -10),
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        imageView = icon
        textField = label
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    private var shown: LinkSuggestion?

    override var backgroundStyle: NSView.BackgroundStyle {
        didSet { if let shown, backgroundStyle != oldValue { show(shown) } }
    }

    func show(_ s: LinkSuggestion) {
        shown = s
        let selected = backgroundStyle == .emphasized
        let primary: NSColor = selected ? .alternateSelectedControlTextColor : .labelColor
        let faint: NSColor = selected ? NSColor.alternateSelectedControlTextColor.withAlphaComponent(0.65) : .tertiaryLabelColor
        let font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
        let text = NSMutableAttributedString()
        if let heading = s.heading {
            indent.constant = 10 + 18 + CGFloat(max(s.level - 1, 0)) * 14
            icon.image = NSImage(systemSymbolName: "number", accessibilityDescription: "Heading")
            icon.contentTintColor = faint
            text.append(NSAttributedString(string: heading, attributes: [.font: font, .foregroundColor: primary]))
        } else {
            indent.constant = 10
            icon.image = NSImage(systemSymbolName: s.isArchived ? "archivebox" : "note.text", accessibilityDescription: "Note")
            icon.contentTintColor = selected ? primary : .secondaryLabelColor
            text.append(NSAttributedString(string: s.note, attributes: [.font: font, .foregroundColor: primary]))
            let aside = s.isThisNote ? "This Note" : s.isArchived ? "Archived" : nil
            if let aside {
                text.append(NSAttributedString(string: "  " + aside, attributes: [
                    .font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize), .foregroundColor: faint]))
            }
        }
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = .byTruncatingTail
        text.addAttribute(.paragraphStyle, value: paragraph, range: NSRange(location: 0, length: text.length))
        label.attributedStringValue = text
        toolTip = s.title
    }
}

/// Draws the selected suggestion in the accent color even though the Link field, not the
/// list, has the keyboard.
private final class SuggestionRowView: NSTableRowView {
    override var isEmphasized: Bool {
        get { true }
        set {}
    }

    override func drawSelection(in dirtyRect: NSRect) {
        NSColor.selectedContentBackgroundColor.setFill()
        NSBezierPath(roundedRect: bounds.insetBy(dx: 5, dy: 1), xRadius: 5, yRadius: 5).fill()
    }

    override var interiorBackgroundStyle: NSView.BackgroundStyle { isSelected ? .emphasized : .normal }
}
