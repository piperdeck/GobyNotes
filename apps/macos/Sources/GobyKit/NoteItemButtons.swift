import AppKit

/// The star and archive buttons on a note in All Notes, shown while the pointer is over it
/// (the star stays while the note is starred).
final class NoteItemButtons: NSStackView {
    let star = NoteItemButton(symbol: "star", label: "Star")
    let archive = NoteItemButton(symbol: "archivebox", label: "Archive")
    var onStar: (() -> Void)?
    var onArchive: (() -> Void)?

    init() {
        super.init(frame: .zero)
        orientation = .horizontal
        spacing = 2
        setViews([star, archive], in: .trailing)
        star.target = self
        star.action = #selector(starClicked)
        archive.target = self
        archive.action = #selector(archiveClicked)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    @objc private func starClicked() { onStar?() }
    @objc private func archiveClicked() { onArchive?() }

    func configure(section: AllNotesSection, starred: Bool, hovered: Bool) {
        star.setSymbol(starred ? "star.fill" : "star")
        star.contentTintColor = starred ? .systemYellow : .secondaryLabelColor
        star.toolTip = starred ? "Unstar (⌃⌘S)" : "Star, to keep it first (⌃⌘S)"
        star.isHidden = section != .active || !(starred || hovered)
        archive.setSymbol(section == .archive ? "arrow.up.bin" : "archivebox")
        archive.toolTip = section == .archive ? "Unarchive, back to Active Notes (⌃⌘A)" : "Archive (⌃⌘A)"
        archive.isHidden = section == .trash || !hovered
    }
}

final class NoteItemButton: NSButton {
    init(symbol: String, label: String) {
        super.init(frame: NSRect(x: 0, y: 0, width: 24, height: 22))
        isBordered = false
        imagePosition = .imageOnly
        refusesFirstResponder = true
        contentTintColor = .secondaryLabelColor
        setAccessibilityLabel(label)
        setSymbol(symbol)
        translatesAutoresizingMaskIntoConstraints = false
        widthAnchor.constraint(equalToConstant: 24).isActive = true
        heightAnchor.constraint(equalToConstant: 22).isActive = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func setSymbol(_ symbol: String) {
        image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 12, weight: .medium))
    }
}

/// A view that reports the pointer entering and leaving it.
class HoverView: NSView {
    var onHover: ((Bool) -> Void)?
    /// Whether the pointer was last known to be over the view.
    private(set) var isPointerInside = false

    private func setPointerInside(_ inside: Bool) {
        guard inside != isPointerInside else { return }
        isPointerInside = inside
        onHover?(inside)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
                                       owner: self, userInfo: nil))
    }

    override func mouseEntered(with event: NSEvent) { setPointerInside(true) }
    override func mouseExited(with event: NSEvent) { setPointerInside(false) }

    /// Looks again at where the pointer is. Scrolling moves views under a pointer that stays
    /// still, and AppKit doesn't always say it left them.
    func refreshHover() {
        guard let window, window.isKeyWindow, !isHiddenOrHasHiddenAncestor else { return setPointerInside(false) }
        let point = convert(window.mouseLocationOutsideOfEventStream, from: nil)
        let visible = visibleRect
        setPointerInside(!visible.isEmpty && visible.contains(point) && bounds.contains(point))
    }

    /// A view reused for another note starts out without the pointer.
    func resetHover() { setPointerInside(false) }

    /// Only buttons take clicks themselves; anywhere else, the click is the note's, so it
    /// selects, drags or opens it.
    override func hitTest(_ point: NSPoint) -> NSView? {
        guard let hit = super.hitTest(point) else { return nil }
        var view: NSView? = hit
        while let v = view, v !== self {
            if v is NSButton { return hit }
            view = v.superview
        }
        return self
    }

    /// The pointer stays an arrow over a note, text and all.
    /// Not within a few points of the window's edges, though: there the resize pointer
    /// belongs, and a cursor rect over it makes the two take turns, so the window can't be resized.
    override func resetCursorRects() {
        guard let content = window?.contentView else { return }
        let rect = bounds.intersection(convert(content.bounds.insetBy(dx: 6, dy: 6), from: content))
        if !rect.isEmpty { addCursorRect(rect, cursor: .arrow) }
    }
}
