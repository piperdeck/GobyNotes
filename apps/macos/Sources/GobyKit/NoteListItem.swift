import AppKit
import GobySync
import GobyCore

/// A note as a row in the list: its title (if it has one) with its tags beside it, as much of
/// its text as fits, and thumbnails of its images. Rows are divided by a hairline.
final class NoteListItem: NSCollectionViewItem {
    static let identifier = NSUserInterfaceItemIdentifier("NoteListItem")
    static let thumbnailSize: CGFloat = 40
    static let maxThumbnails = 6
    static let titleLineHeight: CGFloat = 17
    static let textLineHeight: CGFloat = 16
    static let padY: CGFloat = 10
    /// Where the text starts, after the color dot.
    static let textX: CGFloat = 34

    static func height(for note: Note?) -> CGFloat {
        guard let note else { return 56 }
        var height = padY * 2 + titleLineHeight + 3 + textLineHeight
        if !note.imageFiles.isEmpty { height += thumbnailSize + 7 }
        return height
    }

    /// The date shown with a note: when it was changed, archived or put in the trash (with
    /// how long it has left there).
    static func caption(for note: Note, section: AllNotesSection) -> String {
        switch section {
        case .active:
            // A note someone else shared with this person says whose it is.
            if let entry = MainActor.assumeIsolated({ SyncSession.shared.notes[note.id] }), entry.role != "owner", let owner = entry.owner {
                return "Shared by \(owner.displayName) · " + shortDate(note.modifiedAt)
            }
            return shortDate(note.modifiedAt)
        case .archive:
            return "Archived " + shortDate(note.archivedAt ?? note.modifiedAt)
        case .trash:
            guard let purge = note.purgeDate else { return shortDate(note.modifiedAt) }
            let days = max(0, Calendar.current.dateComponents([.day], from: Calendar.current.startOfDay(for: Date()),
                                                              to: Calendar.current.startOfDay(for: purge)).day ?? 0)
            return days <= 1 ? "Deleted tomorrow" : "Deleted in \(days) days"
        }
    }

    static func shortDate(_ date: Date) -> String {
        let calendar = Calendar.current
        if calendar.isDateInToday(date) { return date.formatted(date: .omitted, time: .shortened) }
        if calendar.isDateInYesterday(date) { return "Yesterday" }
        if calendar.isDate(date, equalTo: Date(), toGranularity: .year) {
            return date.formatted(.dateTime.month(.abbreviated).day())
        }
        return date.formatted(date: .numeric, time: .omitted)
    }

    /// `text` without its tags, unless that leaves nothing.
    static func withoutTags(_ text: String) -> String {
        var out = text
        for span in TagParser.allSpans(StyledLines(text, styles: [])).reversed() {
            out = (out as NSString).replacingCharacters(in: span, with: "")
        }
        let trimmed = out.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return trimmed.isEmpty ? text : trimmed
    }

    /// A note's tags, each once whatever case it's written in.
    static func uniqueTags(_ note: Note) -> [String] {
        var seen = Set<String>()
        return note.tags.filter { seen.insert(TagParser.key($0)).inserted }
    }

    private let row = ListRowView()

    override func loadView() { view = row }

    func configure(_ note: Note, section: AllNotesSection, isWindowed: Bool, isLast: Bool, controller: AllNotesWindowController) {
        row.configure(note, section: section, isWindowed: isWindowed, isLast: isLast)
        let id = note.id
        row.buttons.onStar = { [weak controller] in controller?.toggleStar(id) }
        row.buttons.onArchive = { [weak controller] in controller?.toggleArchived(id) }
    }

    var tagNames: [String] { row.tagPills.tags }

    override var isSelected: Bool {
        didSet { row.isSelected = isSelected }
    }

    override var highlightState: NSCollectionViewItem.HighlightState {
        didSet { row.isSelected = isSelected || highlightState == .forSelection }
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        row.resetHover()
        row.isHovered = false
    }
}

/// The row's views, laid out by hand: the title and tags share the first line, and the text
/// takes whatever lines are left.
final class ListRowView: HoverView {
    let swatch = NSImageView()
    let titleLabel = NSTextField(labelWithString: "")
    let tagPills = TagPillsView()
    let snippetLabel = NSTextField(wrappingLabelWithString: "")
    private let dateLabel = NSTextField(labelWithString: "")
    private let windowBadge = NSImageView()
    private var thumbnails: [NSImageView] = []
    let buttons = NoteItemButtons()
    private var section: AllNotesSection = .active
    private var starred = false
    private var isLast = false

    var isSelected = false { didSet { needsDisplay = true } }
    var isHovered = false {
        didSet {
            needsDisplay = true
            buttons.configure(section: section, starred: starred, hovered: isHovered)
            needsLayout = true
        }
    }

    override var isFlipped: Bool { true }

    init() {
        super.init(frame: NSRect(x: 0, y: 0, width: 400, height: 56))
        titleLabel.font = .systemFont(ofSize: 13, weight: .semibold)
        titleLabel.lineBreakMode = .byTruncatingTail
        snippetLabel.font = .systemFont(ofSize: 12)
        snippetLabel.textColor = .secondaryLabelColor
        // Text in a row can't be selected: a click anywhere on it selects the note.
        snippetLabel.isSelectable = false
        snippetLabel.lineBreakMode = .byWordWrapping
        snippetLabel.cell?.wraps = true
        snippetLabel.cell?.truncatesLastVisibleLine = true
        dateLabel.font = .systemFont(ofSize: 11)
        dateLabel.textColor = .secondaryLabelColor
        dateLabel.alignment = .right
        windowBadge.image = NSImage(systemSymbolName: "macwindow", accessibilityDescription: "Open in a window")
        windowBadge.symbolConfiguration = .init(pointSize: 10, weight: .medium)
        windowBadge.contentTintColor = .tertiaryLabelColor
        windowBadge.toolTip = "Open in a window"
        buttons.translatesAutoresizingMaskIntoConstraints = true
        for v in [swatch, titleLabel, tagPills, snippetLabel, dateLabel, windowBadge, buttons] as [NSView] { addSubview(v) }
        onHover = { [weak self] inside in self?.isHovered = inside }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func configure(_ note: Note, section: AllNotesSection, isWindowed: Bool, isLast: Bool) {
        self.section = section
        self.starred = note.starred
        self.isLast = isLast
        swatch.image = NotePalette.brightSwatch(note.color, diameter: 12)
        let title = note.explicitTitle.map(NoteListItem.withoutTags)
        titleLabel.stringValue = title ?? ""
        titleLabel.isHidden = title == nil
        tagPills.tags = NoteListItem.uniqueTags(note)
        let hasFirstLine = title != nil || !tagPills.tags.isEmpty
        // Tags are shown as pills, so the text leaves them out.
        let text = note.previewLines.map(NoteListItem.withoutTags).joined(separator: "  ")
        snippetLabel.stringValue = text.isEmpty ? (title == nil && tagPills.tags.isEmpty ? "Empty note" : "No additional text") : text
        snippetLabel.textColor = text.isEmpty ? .tertiaryLabelColor : .secondaryLabelColor
        // With nothing on the first line, the text starts there, and runs on to the second.
        snippetLabel.maximumNumberOfLines = hasFirstLine ? 1 : 2
        dateLabel.stringValue = NoteListItem.caption(for: note, section: section)
        windowBadge.isHidden = !isWindowed
        thumbnails.forEach { $0.removeFromSuperview() }
        thumbnails = note.imageFiles.prefix(NoteListItem.maxThumbnails).map(Self.thumbnail)
        thumbnails.forEach(addSubview)
        buttons.configure(section: section, starred: starred, hovered: isHovered)
        setAccessibilityLabel(title ?? (note.title.isEmpty ? "Untitled Note" : note.title))
        needsLayout = true
        needsDisplay = true
    }

    private static func thumbnail(_ file: String) -> NSImageView {
        let view = NSImageView()
        view.image = NotePreviewRenderer.shared.thumbnail(file, size: NoteListItem.thumbnailSize)
        view.imageScaling = .scaleProportionallyUpOrDown
        view.wantsLayer = true
        view.layer?.cornerRadius = 4
        view.layer?.masksToBounds = true
        view.layer?.borderWidth = 0.5
        view.layer?.borderColor = NSColor.separatorColor.cgColor
        return view
    }

    override func layout() {
        super.layout()
        let L = NoteListItem.self
        let width = bounds.width
        swatch.frame = NSRect(x: 12, y: L.padY + 3, width: 12, height: 12)
        dateLabel.sizeToFit()
        let dateWidth = ceil(dateLabel.frame.width)
        dateLabel.frame = NSRect(x: width - 14 - dateWidth, y: L.padY, width: dateWidth, height: L.titleLineHeight)
        windowBadge.frame = NSRect(x: width - 14 - 16, y: L.padY + L.titleLineHeight + 4, width: 16, height: 12)
        let buttonsSize = buttons.fittingSize
        buttons.frame = NSRect(x: dateLabel.frame.minX - 6 - buttonsSize.width, y: L.padY - 3,
                               width: buttonsSize.width, height: buttonsSize.height)
        let fixedRight = buttons.isHiddenOrEmpty ? dateLabel.frame.minX : buttons.frame.minX
        let right = fixedRight - 10
        let textWidth = max(0, right - L.textX)
        var y = L.padY
        let hasFirstLine = !titleLabel.isHidden || !tagPills.tags.isEmpty
        if hasFirstLine {
            var x = L.textX
            if !titleLabel.isHidden {
                // The title takes what it needs, leaving the tags at least a little room.
                let wanted = ceil(titleLabel.fittingSize.width)
                let room = tagPills.tags.isEmpty ? textWidth : max(textWidth * 0.6, textWidth - tagPills.intrinsicContentSize.width - 8)
                let w = min(wanted, room)
                titleLabel.frame = NSRect(x: x, y: y, width: w, height: L.titleLineHeight)
                x += w + 8
            }
            tagPills.frame = NSRect(x: x, y: y, width: max(0, right - x), height: L.titleLineHeight)
            y += L.titleLineHeight + 3
        } else {
            tagPills.frame = .zero
        }
        let lines = CGFloat(snippetLabel.maximumNumberOfLines)
        snippetLabel.preferredMaxLayoutWidth = textWidth
        snippetLabel.frame = NSRect(x: L.textX - 2, y: y, width: textWidth + 2, height: lines * L.textLineHeight + (lines > 1 ? 2 : 0))
        y = L.padY + L.titleLineHeight + 3 + L.textLineHeight + 7
        var x = L.textX
        for thumb in thumbnails {
            thumb.frame = NSRect(x: x, y: y, width: L.thumbnailSize, height: L.thumbnailSize)
            x += L.thumbnailSize + 6
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        let shape = NSBezierPath(roundedRect: bounds.insetBy(dx: 0, dy: 1), xRadius: 7, yRadius: 7)
        if isSelected {
            NSColor.controlAccentColor.withAlphaComponent(0.22).setFill()
            shape.fill()
        } else if isHovered {
            NSColor.labelColor.withAlphaComponent(0.05).setFill()
            shape.fill()
        }
        // A hairline between rows.
        if !isLast {
            NSColor.separatorColor.setFill()
            let scale = window?.backingScaleFactor ?? 2
            NSRect(x: NoteListItem.textX, y: bounds.maxY - 1 / scale, width: bounds.width - NoteListItem.textX - 12, height: 1 / scale).fill()
        }
    }
}

private extension NSView {
    /// Whether the view shows nothing: hidden, or a stack whose views are all hidden.
    var isHiddenOrEmpty: Bool {
        if isHidden { return true }
        if let stack = self as? NSStackView { return stack.arrangedSubviews.allSatisfy(\.isHidden) }
        return false
    }
}

/// Tags drawn as small pills in their colors, as many as fit.
final class TagPillsView: NSView {
    var tags: [String] = [] {
        didSet {
            invalidateIntrinsicContentSize()
            needsDisplay = true
        }
    }

    static let font = NSFont.systemFont(ofSize: 11, weight: .semibold)
    static let padX: CGFloat = 6
    static let gap: CGFloat = 4

    override var isFlipped: Bool { true }

    private static func width(of tag: String) -> CGFloat {
        ceil(("#" + tag as NSString).size(withAttributes: [.font: font]).width) + padX * 2
    }

    override var intrinsicContentSize: NSSize {
        let total = tags.map(Self.width).reduce(0, +) + CGFloat(max(0, tags.count - 1)) * Self.gap
        return NSSize(width: total, height: 17)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        var x: CGFloat = 0
        let height: CGFloat = 16
        let y = ((bounds.height - height) / 2).rounded()
        for tag in tags {
            let w = Self.width(of: tag)
            guard x + w <= bounds.width else { break }
            let pill = NSRect(x: x, y: y, width: w, height: height)
            TagColors.fill(for: tag).setFill()
            NSBezierPath(roundedRect: pill, xRadius: height / 2, yRadius: height / 2).fill()
            let text = NSMutableAttributedString(string: "#" + tag, attributes: [
                .font: Self.font, .foregroundColor: NSColor.black.withAlphaComponent(0.78),
            ])
            text.addAttribute(.foregroundColor, value: NSColor.black.withAlphaComponent(0.4), range: NSRange(location: 0, length: 1))
            let size = text.size()
            text.draw(at: NSPoint(x: pill.minX + Self.padX, y: pill.midY - size.height / 2))
            x += w + Self.gap
        }
    }
}
