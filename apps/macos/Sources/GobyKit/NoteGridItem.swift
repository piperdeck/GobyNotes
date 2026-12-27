import AppKit
import GobyCore

/// A note as a card in the grid: the top of the note as it looks, on its own paper.
final class NoteGridItem: NSCollectionViewItem {
    /// Whether the star and archive buttons are showing, as they do while the pointer is over the card.
    var isHovered: Bool { hovered }

    static let identifier = NSUserInterfaceItemIdentifier("NoteGridItem")
    /// The smallest a card gets; cards grow from this to fill the row.
    static let cardSize = NSSize(width: 180, height: 162)
    /// Room under the card for the note's title and date.
    static let captionHeight: CGFloat = 46
    static let size = NSSize(width: cardSize.width, height: cardSize.height + captionHeight)

    /// The size of each card in a grid `width` wide (less its insets and spacing), as many to
    /// a row as fit, no wider than 1.4 times the smallest.
    static func size(forWidth width: CGFloat) -> NSSize {
        let inset: CGFloat = 40, spacing: CGFloat = 16
        let room = width - inset
        let columns = max(1, floor((room + spacing) / (cardSize.width + spacing)))
        let share = floor((room - spacing * (columns - 1)) / columns) - 1
        let cardWidth = min(cardSize.width * 1.4, max(cardSize.width, share), max(1, room - 1))
        return NSSize(width: cardWidth, height: (cardWidth * cardSize.height / cardSize.width).rounded() + captionHeight)
    }

    private let card = CardView()
    let titleLabel = NSTextField(labelWithString: "")
    private let dateLabel = NSTextField(labelWithString: "")
    private let buttons = NoteItemButtons()
    private var note: Note?
    private var section: AllNotesSection = .active
    private var hovered = false

    override func loadView() {
        let root = HoverView(frame: NSRect(origin: .zero, size: Self.size))
        titleLabel.font = .systemFont(ofSize: 12, weight: .semibold)
        titleLabel.alignment = .center
        titleLabel.lineBreakMode = .byTruncatingTail
        dateLabel.font = .systemFont(ofSize: 11)
        dateLabel.textColor = .secondaryLabelColor
        dateLabel.alignment = .center
        dateLabel.lineBreakMode = .byTruncatingTail
        let caption = NSStackView(views: [titleLabel, dateLabel])
        caption.orientation = .vertical
        caption.spacing = 2
        for v in [card, caption, buttons] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        for label in [titleLabel, dateLabel] {
            label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        }
        NSLayoutConstraint.activate([
            card.topAnchor.constraint(equalTo: root.topAnchor),
            card.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            card.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            card.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -Self.captionHeight),
            caption.topAnchor.constraint(equalTo: card.bottomAnchor, constant: 6),
            caption.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 4),
            caption.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -4),
            buttons.topAnchor.constraint(equalTo: card.topAnchor, constant: 5),
            buttons.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -5),
        ])
        root.onHover = { [weak self] inside in
            self?.hovered = inside
            self?.refreshButtons()
        }
        view = root
    }

    func configure(_ note: Note, section: AllNotesSection, isWindowed: Bool, controller: AllNotesWindowController) {
        self.note = note
        self.section = section
        card.note = note
        card.isWindowed = isWindowed
        // The title, if it has one, then the date.
        let title = note.explicitTitle.map(NoteListItem.withoutTags)
        titleLabel.stringValue = title ?? ""
        titleLabel.isHidden = title == nil
        dateLabel.stringValue = NoteListItem.caption(for: note, section: section)
        let id = note.id
        buttons.onStar = { [weak controller] in controller?.toggleStar(id) }
        buttons.onArchive = { [weak controller] in controller?.toggleArchived(id) }
        refreshButtons()
        view.setAccessibilityLabel(note.title.isEmpty ? "Untitled Note" : note.title)
    }

    private func refreshButtons() {
        buttons.configure(section: section, starred: note?.starred ?? false, hovered: hovered)
    }

    override var isSelected: Bool {
        didSet { card.isSelected = isSelected }
    }

    override var highlightState: NSCollectionViewItem.HighlightState {
        didSet { card.isSelected = isSelected || highlightState == .forSelection }
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        (view as? HoverView)?.resetHover()
        hovered = false
        refreshButtons()
    }
}

/// The card: a rendering of the top of the note, with a selection ring.
final class CardView: NSView {
    var note: Note? { didSet { needsDisplay = true } }
    var isSelected = false { didSet { needsDisplay = true } }
    /// Notes open in windows show a small window badge.
    var isWindowed = false { didSet { needsDisplay = true } }

    override var isFlipped: Bool { true }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let note else { return }
        let rect = bounds.insetBy(dx: 2, dy: 2)
        let shape = NSBezierPath(roundedRect: rect, xRadius: 8, yRadius: 8)
        NSGraphicsContext.saveGraphicsState()
        let shadow = NSShadow()
        shadow.shadowColor = NSColor.black.withAlphaComponent(0.18)
        shadow.shadowBlurRadius = 2
        shadow.shadowOffset = NSSize(width: 0, height: -1)
        shadow.set()
        NotePalette.of(note.color).paper.setFill()
        shape.fill()
        NSGraphicsContext.restoreGraphicsState()
        NSGraphicsContext.saveGraphicsState()
        shape.addClip()
        if let image = NotePreviewRenderer.shared.image(of: note, appearance: effectiveAppearance) {
            image.draw(in: NSRect(x: rect.minX, y: rect.minY, width: rect.width, height: rect.width * image.size.height / image.size.width),
                       from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        }
        NSGraphicsContext.restoreGraphicsState()
        if isWindowed, let badge = NSImage(systemSymbolName: "macwindow", accessibilityDescription: "Open in a window")?
            .withSymbolConfiguration(.init(pointSize: 10, weight: .medium)) {
            let size = badge.size
            let at = NSRect(x: rect.maxX - size.width - 8, y: rect.maxY - size.height - 7, width: size.width, height: size.height)
            NSColor.secondaryLabelColor.set()
            badge.isTemplate = true
            let tinted = NSImage(size: size, flipped: false) { r in
                badge.draw(in: r)
                NSColor.secondaryLabelColor.set()
                r.fill(using: .sourceAtop)
                return true
            }
            tinted.draw(in: at, from: .zero, operation: .sourceOver, fraction: 0.8, respectFlipped: true, hints: nil)
        }
        if isSelected {
            NSColor.controlAccentColor.setStroke()
            let ring = NSBezierPath(roundedRect: bounds.insetBy(dx: 1.5, dy: 1.5), xRadius: 9, yRadius: 9)
            ring.lineWidth = 3
            ring.stroke()
        } else {
            NSColor.separatorColor.setStroke()
            shape.lineWidth = 0.5
            shape.stroke()
        }
    }
}
