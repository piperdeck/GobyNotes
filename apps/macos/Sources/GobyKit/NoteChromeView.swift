import AppKit

/// The note's content view: the scrolling text, an optional title strip above it, and the
/// title bar laid over the top edge.
final class NoteChromeView: NSView {
    /// Height of the strip along the top edge that brings up the title bar.
    var hotZoneHeight: CGFloat = 14
    var barHeight: CGFloat = 28 { didSet { bar.frame = barFrame; needsLayout = true } }
    var onHoverChange: ((Bool) -> Void)?
    /// While true (a bar menu is open), leaving the bar doesn't hide it.
    var holdsBar = false
    private(set) var isBarVisible = false
    /// With title bars set not to auto-hide, room is kept for the bar above the text.
    var barAlwaysShown = false
    /// A collapsed note at rest: only the strip along the top shows, with the note's title
    /// in it, and the text is hidden.
    var isShowingStrip = false {
        didSet {
            guard isShowingStrip != oldValue else { return }
            scroll?.isHidden = isShowingStrip
            refreshTitleVisibility()
            refreshBadges(animated: true)
        }
    }
    var onPointerInsideChange: ((Bool) -> Void)?
    private(set) var isPointerInside = false
    let bar = NoteTitleBar()
    let titleField = NoteTitleField()
    /// The note's title as worked out from its text, shown in a collapsed note's strip when
    /// it has no title of its own.
    let stripLabel = NSTextField(labelWithString: "")
    /// While the bar is hidden, a faint copy of a button stays where it is when it's on: the
    /// pin on a pinned note, the chevron on a collapsed one, and the formatting that applies at
    /// the caret. One badge per button, all made and drawn the same way.
    private var badges: [ObjectIdentifier: BadgeView] = [:]
    private var hasTitle = false
    private var scroll: NSScrollView?
    private var areas: [NSTrackingArea] = []
    /// Height reserved above the text for the note's title, 0 when it has none.
    private(set) var titleStripHeight: CGFloat = 0
    private var pinned = false
    private var collapsed = false

    var palette = NotePalette.of(.yellow) {
        didSet {
            bar.palette = palette
            islands.forEach { $0.color = palette.titleBar }
        }
    }
    /// On an open note without a title, its text runs right up under the bar, so the badges sit
    /// on little islands of the bar's color: one for each run of them side by side.
    private var islands: [BadgeIsland] = []

    /// The strip that brings up the bar: the top edge, or the whole title strip when the note
    /// has a title, since there's no editable text there to keep clickable.
    var hotZone: NSRect {
        let height = max(hotZoneHeight, titleStripHeight)
        return NSRect(x: 0, y: bounds.maxY - height, width: bounds.width, height: height)
    }
    var barFrame: NSRect { NSRect(x: 0, y: bounds.maxY - barHeight, width: bounds.width, height: barHeight) }

    func install(scroll: NSScrollView) {
        self.scroll = scroll
        addSubview(scroll)

        bar.frame = barFrame
        bar.autoresizingMask = [.width, .minYMargin]
        bar.alphaValue = 0
        bar.isHidden = true
        addSubview(bar)

        titleField.autoresizingMask = [.minYMargin]
        addSubview(titleField)

        stripLabel.font = titleField.font
        stripLabel.textColor = .secondaryLabelColor
        stripLabel.lineBreakMode = .byTruncatingTail
        stripLabel.isHidden = true
        addSubview(stripLabel)

        for button in badgeButtons {
            let badge = BadgeView()
            badge.isHidden = true
            badges[ObjectIdentifier(button)] = badge
            addSubview(badge)
        }
        needsLayout = true
    }

    /// The bar buttons that leave a badge behind while they're on.
    private var badgeButtons: [BarButton] {
        [bar.pinButton, bar.collapseButton, bar.archiveButton] + NoteTitleBar.Item.formatting.map(bar.button)
    }

    private func badge(for button: BarButton) -> BadgeView? { badges[ObjectIdentifier(button)] }

    /// Whether `button`'s badge belongs in the note while the bar is hidden.
    private func wantsBadge(_ button: BarButton) -> Bool {
        if button === bar.pinButton { return pinned }
        if button === bar.collapseButton { return collapsed }
        return button.isActive && !button.isHidden
    }

    /// Whether the badges need islands under them: the note is open and has no title, so its
    /// text is where they sit.
    private var badgesNeedIslands: Bool { !hasTitle && !isShowingStrip }

    /// The islands for the badges showing: each run of neighbouring buttons gets one, as tall
    /// as the buttons, so there's a little room between it and the note's top edge.
    private func islandFrames(for buttons: [BarButton]) -> [NSRect] {
        let spots = buttons.map { convert($0.frame, from: bar) }.sorted { $0.minX < $1.minX }
        var runs: [NSRect] = []
        for spot in spots {
            if let last = runs.last, spot.minX - last.maxX <= NoteTitleBar.spacing + 5 {
                runs[runs.count - 1] = last.union(spot)
            } else {
                runs.append(spot)
            }
        }
        return runs
    }

    override func layout() {
        super.layout()
        bar.frame = barFrame
        bar.layoutSubtreeIfNeeded()
        if let scroll {
            let frame = NSRect(x: 0, y: 0, width: bounds.width, height: bounds.height - titleStripHeight)
            if scroll.frame != frame { scroll.frame = frame }
        }
        layoutTitle()
        layoutToast()
        // Narrowing the note can move a formatting button into the ⋯ menu.
        refreshBadges()
    }

    /// Each badge sits exactly over its button, with the button's image in the same place.
    private func placeBadge(_ badge: BadgeView, for button: BarButton) {
        badge.frame = convert(button.frame, from: bar)
    }

    /// The title starts beside the close button. With the bar up it keeps to the bar's free
    /// space; at rest it may run on to the pin.
    private func layoutTitle() {
        let drag = convert(bar.dragRegion, from: bar)
        let pin = convert(bar.pinButton.frame, from: bar)
        let end = isBarVisible || titleField.isEditing ? drag.maxX - 4 : pin.minX - 4
        let fieldHeight = ceil(titleField.intrinsicContentSize.height)
        titleField.frame = NSRect(x: drag.minX, y: (bounds.maxY - barHeight / 2 - fieldHeight / 2).rounded(),
                                  width: max(0, end - drag.minX), height: fieldHeight)
        stripLabel.frame = titleField.frame
    }

    /// The title shows when the note has one; a collapsed note at rest shows the title from
    /// its text otherwise.
    private func refreshTitleVisibility() {
        titleField.isHidden = !hasTitle
        stripLabel.isHidden = hasTitle || !isShowingStrip
    }

    /// Re-reads whether the pointer is over the note, for when the window changed size under
    /// it without sending entered or exited events.
    func refreshPointerInside() {
        guard let window else { return }
        let inside = bounds.contains(convert(window.mouseLocationOutsideOfEventStream, from: nil))
        guard inside != isPointerInside else { return }
        isPointerInside = inside
        onPointerInsideChange?(inside)
    }

    /// Reserves room above the text for the title, or gives it back.
    func updateTitleStrip(hasTitle: Bool) {
        self.hasTitle = hasTitle
        refreshTitleVisibility()
        refreshBadges()
        let strip: CGFloat = hasTitle || barAlwaysShown ? barHeight - 8 : 0
        guard strip != titleStripHeight else { return }
        titleStripHeight = strip
        needsLayout = true
        layoutSubtreeIfNeeded()
        updateTrackingAreas()
        window?.invalidateCursorRects(for: self)
    }

    func setPinBadgeVisible(_ visible: Bool) {
        pinned = visible
        refreshBadges()
    }

    func setCollapseBadgeVisible(_ visible: Bool) {
        collapsed = visible
        refreshBadges()
    }

    /// The badges show while the bar, which has the real buttons, is hidden.
    /// They crossfade with the bar's buttons, faint copy in as the button goes out and back,
    /// rather than one vanishing before the other appears, which flashed.
    func refreshBadges(animated: Bool = false) {
        // Badges and islands sit over their buttons, which a picker's new text (Body → Checklist) resizes.
        bar.layoutSubtreeIfNeeded()
        refreshIslands(animated: animated)
        for button in badgeButtons {
            guard let badge = badge(for: button) else { continue }
            let show = wantsBadge(button)
            if show {
                // The button's own symbol, as the button draws it (a filled pin, a right chevron).
                if badge.image !== button.image { badge.image = button.image }
                // The pickers' badges are their text.
                badge.text = button.imagePosition == .noImage ? button.title : nil
                badge.fill = button.isActive ? button.activeFill : nil
                placeBadge(badge, for: button)
            }
            let alpha: CGFloat = isBarVisible ? 0 : 1
            if show && badge.isHidden {
                // Coming in from nothing: start from clear.
                badge.alphaValue = animated ? 0 : alpha
                badge.isHidden = false
            } else if !show {
                badge.isHidden = true
                continue
            }
            if animated { badge.animator().alphaValue = alpha } else { badge.alphaValue = alpha }
        }
    }

    static let badgeAlpha: CGFloat = 0.45

    private func refreshIslands(animated: Bool) {
        let frames = badgesNeedIslands ? islandFrames(for: badgeButtons.filter(wantsBadge)) : []
        while islands.count < frames.count {
            let island = BadgeIsland()
            island.color = palette.titleBar
            island.isHidden = true
            // Under every badge.
            if let lowest = subviews.first(where: { view in badges.values.contains { $0 === view } }) {
                addSubview(island, positioned: .below, relativeTo: lowest)
            } else {
                addSubview(island)
            }
            islands.append(island)
        }
        let alpha: CGFloat = isBarVisible ? 0 : 1
        for (i, island) in islands.enumerated() {
            guard i < frames.count else { island.isHidden = true; continue }
            island.frame = frames[i]
            if island.isHidden {
                island.alphaValue = animated ? 0 : alpha
                island.isHidden = false
            }
            if animated { island.animator().alphaValue = alpha } else { island.alphaValue = alpha }
        }
    }

    /// How many badge islands are showing, for checks.
    var visibleIslandFrames: [NSRect] { islands.filter { !$0.isHidden && $0.alphaValue > 0 }.map(\.frame) }

    /// Whether `button`'s faint badge is showing (or fading in).
    func isBadgeShowing(for button: BarButton) -> Bool {
        wantsBadge(button) && !isBarVisible && badge(for: button)?.isHidden == false
    }

    /// Whether the faint chevron is showing (or fading in).
    var isCollapseBadgeShowing: Bool { isBadgeShowing(for: bar.collapseButton) }

    func setBarVisible(_ visible: Bool, animated: Bool) {
        guard visible != isBarVisible else { return }
        isBarVisible = visible
        layoutTitle()
        if visible {
            bar.isHidden = false
            bar.refreshFormatting()
        }
        let finish = { [weak self] in
            guard let self, !self.isBarVisible else { return }
            self.bar.isHidden = true
        }
        guard animated else {
            bar.alphaValue = visible ? 1 : 0
            refreshBadges()
            finish()
            return
        }
        NSAnimationContext.runAnimationGroup({ context in
            context.duration = visible ? 0.12 : 0.25
            bar.animator().alphaValue = visible ? 1 : 0
            refreshBadges(animated: true)
        }, completionHandler: finish)
    }

    // MARK: Toast

    private(set) var toast: ToastView?

    /// Shows `message` in a small rounded label near the bottom of the note for a moment.
    func showToast(_ message: String) {
        toast?.removeFromSuperview()
        let toast = ToastView(message: message)
        self.toast = toast
        addSubview(toast)
        layoutToast()
        toast.alphaValue = 0
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0.15
            toast.animator().alphaValue = 1
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.8) { [weak self, weak toast] in
            guard let toast else { return }
            NSAnimationContext.runAnimationGroup({ context in
                context.duration = 0.4
                toast.animator().alphaValue = 0
            }, completionHandler: {
                toast.removeFromSuperview()
                if self?.toast === toast { self?.toast = nil }
            })
        }
    }

    private func layoutToast() {
        guard let toast else { return }
        let size = toast.fittingSize(maxWidth: bounds.width - 24)
        toast.frame = NSRect(x: ((bounds.width - size.width) / 2).rounded(), y: 16,
                             width: size.width, height: size.height)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        areas.forEach(removeTrackingArea)
        areas = [("hot", hotZone), ("bar", barFrame), ("all", bounds)].map { name, rect in
            let area = NSTrackingArea(rect: rect, options: [.mouseEnteredAndExited, .activeAlways],
                                      owner: self, userInfo: ["zone": name])
            addTrackingArea(area)
            return area
        }
    }

    /// An arrow over the hot zone, so the pointer doesn't pick up the text's I-beam there
    /// before the bar has come up. (Left alone while the title is being edited.)
    override func resetCursorRects() {
        guard !titleField.isEditing else { return }
        addCursorRect(hotZone, cursor: .arrow)
    }

    /// Whether the pointer is over the hot zone right now, for when no entered event was sent.
    var isPointerInHotZone: Bool {
        guard let window else { return false }
        return hotZone.contains(convert(window.mouseLocationOutsideOfEventStream, from: nil))
    }

    override func mouseEntered(with event: NSEvent) {
        if event.trackingArea?.userInfo?["zone"] as? String == "all" {
            isPointerInside = true
            onPointerInsideChange?(true)
            return
        }
        if event.trackingArea?.userInfo?["zone"] as? String == "hot" {
            NSCursor.arrow.set()
            onHoverChange?(true)
        }
    }

    /// Where the pointer is now, in this view's coordinates.
    private var pointerLocation: NSPoint? {
        window.map { convert($0.mouseLocationOutsideOfEventStream, from: nil) }
    }

    override func mouseExited(with event: NSEvent) {
        // When the window grows or shrinks under the pointer (a collapsed note opening), the
        // tracking areas lag behind its new size for a moment and send an exit for a pointer
        // that never left. Going by where the pointer really is keeps the bar from flashing.
        if let p = pointerLocation, Self.mouseExitIsStale(zone: event.trackingArea?.userInfo?["zone"] as? String,
                                                          pointer: p, bounds: bounds, barFrame: barFrame) {
            return
        }
        if event.trackingArea?.userInfo?["zone"] as? String == "all" {
            isPointerInside = false
            onPointerInsideChange?(false)
            return
        }
        if event.trackingArea?.userInfo?["zone"] as? String == "bar", !holdsBar { onHoverChange?(false) }
    }

    /// An exit from a zone the pointer is in fact still inside.
    static func mouseExitIsStale(zone: String?, pointer: NSPoint, bounds: NSRect, barFrame: NSRect) -> Bool {
        switch zone {
        case "all": return bounds.contains(pointer)
        case "bar": return barFrame.contains(pointer)
        default: return false
        }
    }
}

/// A short message in a dark rounded label, shown over the note for a moment.
final class ToastView: NSView {
    let label: NSTextField
    private static let pad = NSSize(width: 12, height: 6)

    init(message: String) {
        label = NSTextField(wrappingLabelWithString: message)
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 9
        layer?.backgroundColor = NSColor.black.withAlphaComponent(0.72).cgColor
        label.font = .systemFont(ofSize: 12, weight: .medium)
        label.textColor = .white
        label.alignment = .center
        label.isSelectable = false
        addSubview(label)
        setAccessibilityRole(.staticText)
        setAccessibilityLabel(message)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func fittingSize(maxWidth: CGFloat) -> NSSize {
        let room = max(40, maxWidth - 2 * Self.pad.width)
        label.preferredMaxLayoutWidth = room
        let fit = label.cell?.cellSize(forBounds: NSRect(x: 0, y: 0, width: room, height: .greatestFiniteMagnitude)) ?? .zero
        let size = NSSize(width: ceil(min(fit.width, room)), height: ceil(fit.height))
        label.frame = NSRect(x: Self.pad.width, y: Self.pad.height, width: size.width, height: size.height)
        return NSSize(width: size.width + 2 * Self.pad.width, height: size.height + 2 * Self.pad.height)
    }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}
