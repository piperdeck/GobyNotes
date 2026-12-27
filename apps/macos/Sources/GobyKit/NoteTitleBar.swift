import AppKit
import GobyCore

/// The hover bar: the close button's strip on the left, free space to drag the note by,
/// formatting and note buttons, a ⋯ menu for whatever doesn't fit, and the pin at the far right.
final class NoteTitleBar: NSView {
    enum Item: CaseIterable {
        case undo, bold, italic, strikethrough, code, highlight, textStyle, font, color

        /// The ones that are on while they apply at the caret, and leave a badge while the bar is hidden.
        static let formatting: [Item] = [.bold, .italic, .strikethrough, .code, .highlight, .textStyle]
        /// Left to right, as shown.
        static let visualOrder: [Item] = [.undo, .bold, .italic, .strikethrough, .code, .highlight, .textStyle, .font, .color]
        /// Most important first: the last ones move into the ⋯ menu first as the note narrows.
        static let priority: [Item] = [.color, .undo, .bold, .italic, .strikethrough, .code, .highlight, .textStyle, .font]

        var title: String {
            switch self {
            case .undo: return "Undo"
            case .bold: return "Bold"
            case .italic: return "Italic"
            case .strikethrough: return "Strikethrough"
            case .code: return "Code"
            case .highlight: return "Highlight"
            case .textStyle: return "Text Style"
            case .font: return "Font"
            case .color: return "Color"
            }
        }

        /// The text style and font pickers have none: they show what's chosen, as text.
        var symbol: String? {
            switch self {
            case .undo: return "arrow.uturn.backward"
            case .bold: return "bold"
            case .italic: return "italic"
            case .strikethrough: return "strikethrough"
            case .code: return "chevron.left.forwardslash.chevron.right"
            case .highlight: return "highlighter"
            case .textStyle, .font: return nil
            case .color: return "circle"
            }
        }

        var action: Selector? {
            switch self {
            case .bold: return #selector(NoteTextView.toggleBold(_:))
            case .italic: return #selector(NoteTextView.toggleItalic(_:))
            case .strikethrough: return #selector(NoteTextView.toggleStrikethrough(_:))
            case .code: return #selector(NoteTextView.toggleCode(_:))
            case .highlight: return #selector(NoteTextView.toggleHighlight(_:))
            default: return nil
            }
        }
    }

    /// Where the collapse button sits, just right of the close button.
    static let collapseButtonX: CGFloat = 24
    /// Empty bar that is always left free for dragging the note.
    static let minimumDragWidth: CGFloat = 48
    static let buttonSize = NSSize(width: 22, height: 20)
    static let spacing: CGFloat = 2

    weak var controller: NoteWindowController?
    var palette = NotePalette.of(.yellow) { didSet { needsDisplay = true } }
    private var buttons: [Item: BarButton] = [:]
    let moreButton = BarButton(symbol: "ellipsis", label: "More")
    let pinButton = BarButton(symbol: "pin", label: "Pin")
    /// Archives the note: just left of the ⋯ menu, and never moved into it.
    let archiveButton = BarButton(symbol: "archivebox", label: "Archive")
    /// Collapses the note, or opens it for good: right of the close button, before the title,
    /// and never moved into the ⋯ menu.
    let collapseButton = BarButton(symbol: "chevron.down", label: "Collapse Note")
    private(set) var hiddenItems: [Item] = []
    /// The free part of the bar, in the bar's coordinates.
    private(set) var dragRegion = NSRect.zero

    override init(frame: NSRect) {
        super.init(frame: frame)
        for item in Item.allCases {
            let button = BarButton(symbol: item.symbol ?? "", label: item.title)
            button.target = self
            button.action = #selector(itemClicked(_:))
            if item == .textStyle || item == .font { button.setText(item.title) }
            buttons[item] = button
            addSubview(button)
        }
        // Right-clicking (or Control-clicking) the highlighter picks its color.
        let highlighter = buttons[.highlight]!
        highlighter.toolTip = "Highlight (right-click for colors)"
        highlighter.onRightClick = { [weak self, weak highlighter] in
            guard let self, let highlighter, let controller = self.controller else { return }
            controller.popUp(controller.highlightColorMenu(), from: highlighter)
            self.refreshFormatting()
        }
        moreButton.target = self
        moreButton.action = #selector(moreClicked(_:))
        pinButton.target = self
        pinButton.action = #selector(pinClicked(_:))
        collapseButton.target = self
        collapseButton.action = #selector(collapseClicked(_:))
        archiveButton.target = self
        archiveButton.action = #selector(archiveClicked(_:))
        archiveButton.toolTip = "Archive, out of sight in All Notes (⌃⌘A)"
        addSubview(archiveButton)
        addSubview(moreButton)
        addSubview(pinButton)
        addSubview(collapseButton)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override var mouseDownCanMoveWindow: Bool { true }

    func button(_ item: Item) -> BarButton { buttons[item]! }
    var visibleItems: [Item] { Item.visualOrder.filter { !hiddenItems.contains($0) } }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        layoutButtons()
    }

    override func layout() {
        super.layout()
        layoutButtons()
    }

    /// Fits as many buttons as the width allows, by priority, keeping the drag space free.
    private func layoutButtons() {
        let size = Self.buttonSize
        let y = ((bounds.height - size.height) / 2).rounded()
        let step = size.width + Self.spacing
        pinButton.frame = NSRect(x: bounds.maxX - 6 - size.width, y: y, width: size.width, height: size.height)
        moreButton.frame = pinButton.frame.offsetBy(dx: -step, dy: 0)
        collapseButton.frame = NSRect(x: Self.collapseButtonX, y: y, width: size.width, height: size.height)
        let dragStart = collapseButton.frame.maxX + Self.spacing
        var room = moreButton.frame.minX - Self.spacing - 4 - dragStart - Self.minimumDragWidth
        // By priority while they fit; the archive button goes after the color button, and before the rest
        // (it's in the ⋯ menu too).
        var shown: Set<Item> = []
        archiveButton.isHidden = true
        for item in Item.priority {
            let width = buttons[item]!.preferredWidth + Self.spacing
            guard width <= room else { break }
            shown.insert(item)
            room -= width
            if item == .color, step <= room {
                archiveButton.isHidden = false
                room -= step
            }
        }
        hiddenItems = Item.visualOrder.filter { !shown.contains($0) }
        archiveButton.frame = moreButton.frame.offsetBy(dx: -step, dy: 0)
        var x = (archiveButton.isHidden ? moreButton.frame.minX : archiveButton.frame.minX) - Self.spacing - 4
        for item in Item.visualOrder.reversed() {
            let button = buttons[item]!
            button.isHidden = !shown.contains(item)
            guard shown.contains(item) else { continue }
            x -= button.preferredWidth
            button.frame = NSRect(x: x, y: y, width: button.preferredWidth, height: size.height)
            x -= Self.spacing
        }
        let lastFixed = archiveButton.isHidden ? moreButton : archiveButton
        let freeEnd = (visibleItems.first.map { buttons[$0]!.frame.minX } ?? lastFixed.frame.minX) - Self.spacing
        dragRegion = NSRect(x: dragStart, y: 0, width: max(0, freeEnd - dragStart), height: bounds.height)
    }

    func refresh(pinned: Bool, collapsed: Bool, color: NoteColor, archived: Bool) {
        // Lit while the note is in the archive (opened from it), like formatting that's on.
        archiveButton.isActive = archived
        archiveButton.toolTip = archived ? "Unarchive, back to Active Notes (⌃⌘A)" : "Archive, out of sight in All Notes (⌃⌘A)"
        pinButton.setSymbol(pinned ? "pin.fill" : "pin")
        pinButton.isActive = pinned
        pinButton.toolTip = pinned ? "Unpin, to stop floating over other apps (⌥⌘P)" : "Pin, to float over other apps (⌥⌘P)"
        // Down while the note stays open; right while it's collapsed (opening only while the
        // pointer is on it or it's being worked in).
        collapseButton.toolTip = collapsed ? "Expand, to keep the note open (⌃⌘C)" : "Collapse, down to the title bar (⌃⌘C)"
        collapseButton.setSymbol(collapsed ? "chevron.right" : "chevron.down")
        collapseButton.setAccessibilityLabel(collapsed ? "Expand Note" : "Collapse Note")
        button(.color).image = NotePalette.swatch(color, diameter: 13)
        shownFormatting = nil
        refreshFormatting()
    }

    /// What the buttons show about the text and the selection.
    private struct Formatting: Equatable {
        var undo: String?
        var active: [Bool]
        var highlight: HighlightColor?
        var style: NoteTextView.TextStyle
        var font: NoteFont
        var canStyle: Bool
    }
    private var shownFormatting: Formatting?

    /// Bold, italic, code and highlight light up when they apply to the selection; undo is available
    /// when there's something to undo.
    func refreshFormatting() {
        // Kept up to date while the bar is hidden too, for the badges of what's on.
        guard let controller else { return }
        let textView = controller.textView.focused
        let items: [Item] = [.bold, .italic, .strikethrough, .highlight, .code]
        let now = Formatting(undo: controller.canUndo ? controller.undoTitle : nil,
                             active: [.stBold, .stItalic, .stStrikethrough, .stHighlight].map(textView.isActive) + [textView.isSelectionCode],
                             highlight: textView.activeHighlightColor, style: textView.currentTextStyle, font: textView.style.family,
                             canStyle: textView.canStyleSelection)
        // Several things ask for this on every keystroke, and laying the bar and its badges out again is slow.
        guard now != shownFormatting else { return }
        shownFormatting = now
        let undo = button(.undo)
        undo.isEnabled = now.undo != nil
        undo.toolTip = now.undo ?? "Undo"
        for (item, active) in zip(items, now.active) {
            button(item).isActive = active
            button(item).isEnabled = now.canStyle
        }
        // The highlighter, while on, sits on the color it's highlighting in.
        button(.highlight).activeFill = now.highlight?.fill
        // The pickers show what's chosen; the text style's is on unless it's body text, the font's never is.
        button(.textStyle).isActive = now.style != .body
        button(.textStyle).setText(now.style.shortName)
        button(.font).setText(now.font.shortName)
        (superview as? NoteChromeView)?.refreshBadges()
    }

    @objc private func itemClicked(_ sender: BarButton) {
        guard let controller, let item = buttons.first(where: { $0.value === sender })?.key else { return }
        switch item {
        case .undo:
            controller.undoInNote(sender)
        case .bold, .italic, .strikethrough, .code, .highlight:
            if let action = item.action { NSApp.sendAction(action, to: controller.textView.focused, from: sender) }
            refreshFormatting()
        case .textStyle: controller.popUp(controller.textStyleMenu(), from: sender)
        case .font: controller.popUp(controller.fontMenu(), from: sender)
        case .color: controller.popUp(controller.colorMenu(), from: sender)
        }
    }

    @objc private func moreClicked(_ sender: BarButton) {
        guard let controller else { return }
        controller.popUp(controller.moreMenu(hidden: hiddenItems), from: sender)
    }

    @objc private func collapseClicked(_ sender: BarButton) {
        // Clicked in a note that isn't the one in use (say, a pinned note floating over
        // another app), it becomes the one in use, as a click anywhere else in it would.
        if let window, !(NSApp.isActive && window.isKeyWindow) {
            NSApp.activate()
            window.makeKeyAndOrderFront(nil)
        }
        controller?.toggleCollapsed(sender)
    }

    @objc private func archiveClicked(_ sender: BarButton) {
        controller?.archiveNote(sender)
    }

    @objc private func pinClicked(_ sender: BarButton) {
        controller?.togglePinned(sender)
    }

    override func resetCursorRects() {
        addCursorRect(bounds, cursor: .arrow)
    }

    override func draw(_ dirtyRect: NSRect) {
        palette.titleBar.setFill()
        bounds.fill()
    }

    override func mouseDown(with event: NSEvent) {
        window?.performDrag(with: event)
    }
}

/// A badge: a faint copy of a bar button's image where the button is, left while the bar is
/// hidden. On a color (the highlighter's), the image is drawn stronger, to stand out from it.
final class BadgeView: NSView {
    var image: NSImage? { didSet { needsDisplay = true } }
    var text: String? { didSet { if text != oldValue { needsDisplay = true } } }
    var fill: NSColor? { didSet { if fill != oldValue { needsDisplay = true } } }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        if let fill {
            fill.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 5, yRadius: 5).fill()
        }
        let tint = fill == nil ? NSColor.secondaryLabelColor.withAlphaComponent(NoteChromeView.badgeAlpha)
            : NSColor.labelColor.withAlphaComponent(0.85)
        if let text {
            let label = NSAttributedString(string: text, attributes: [.font: NSFont.systemFont(ofSize: 11, weight: .medium),
                                                                      .foregroundColor: tint])
            let size = label.size()
            return label.draw(at: NSPoint(x: (bounds.midX - size.width / 2).rounded(), y: (bounds.midY - size.height / 2).rounded()))
        }
        guard let image else { return }
        let size = image.size
        let rect = NSRect(x: (bounds.midX - size.width / 2).rounded(), y: (bounds.midY - size.height / 2).rounded(),
                          width: size.width, height: size.height)
        let tinted = NSImage(size: size, flipped: false) { r in
            image.draw(in: r)
            tint.set()
            r.fill(using: .sourceAtop)
            return true
        }
        tinted.draw(in: rect)
    }
}

/// The rounded patch of title bar color under a run of badges on a note without a title.
final class BadgeIsland: NSView {
    var color: NSColor = .clear { didSet { needsDisplay = true } }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        color.setFill()
        let radius = bounds.height / 2
        NSBezierPath(roundedRect: bounds, xRadius: radius, yRadius: radius).fill()
    }
}

/// A small borderless symbol button for the title bar.
final class BarButton: NSButton {
    /// While on, the button sits on this color instead of the usual faint grey (the
    /// highlighter, on its highlight's color).
    var activeFill: NSColor? {
        didSet { if activeFill != oldValue { needsDisplay = true } }
    }

    var isActive = false {
        didSet {
            guard isActive != oldValue else { return }
            contentTintColor = isActive ? .labelColor : .secondaryLabelColor
            needsDisplay = true
        }
    }

    init(symbol: String, label: String) {
        super.init(frame: NSRect(origin: .zero, size: NoteTitleBar.buttonSize))
        isBordered = false
        imagePosition = .imageOnly
        refusesFirstResponder = true
        contentTintColor = .secondaryLabelColor
        toolTip = label
        setAccessibilityLabel(label)
        setSymbol(symbol)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// The SF Symbol the button shows.
    private(set) var symbolName = ""

    /// What a right-click (or Control-click) does, if anything.
    var onRightClick: (() -> Void)?

    override func rightMouseDown(with event: NSEvent) {
        guard let onRightClick, isEnabled else { return super.rightMouseDown(with: event) }
        onRightClick()
    }

    /// Shows `text` instead of the symbol (the text style and font pickers), widening to fit it.
    func setText(_ text: String) {
        guard text != title else { return }
        title = text
        image = nil
        font = .systemFont(ofSize: 11, weight: .medium)
        imagePosition = .noImage
        superview?.needsLayout = true
    }

    var preferredWidth: CGFloat {
        guard imagePosition == .noImage, let font else { return NoteTitleBar.buttonSize.width }
        return ceil((title as NSString).size(withAttributes: [.font: font]).width) + 12
    }

    func setSymbol(_ symbol: String) {
        symbolName = symbol
        image = NSImage(systemSymbolName: symbol, accessibilityDescription: toolTip)?
            .withSymbolConfiguration(.init(pointSize: 12, weight: .medium))
    }

    /// Whether the pointer is over the button. Like a toolbar button, it then gets a faint
    /// rounded background, a little stronger when the button is also on.
    private(set) var isHovered = false {
        didSet { if isHovered != oldValue { needsDisplay = true } }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.filter { $0.owner === self }.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                                       owner: self, userInfo: nil))
        refreshHover()
    }

    override func mouseEntered(with event: NSEvent) { isHovered = isEnabled }
    override func mouseExited(with event: NSEvent) { isHovered = false }

    override func mouseDown(with event: NSEvent) {
        if event.modifierFlags.contains(.control), let onRightClick, isEnabled { return onRightClick() }
        super.mouseDown(with: event)
        // A click can open a menu or move the button, so the pointer may have left meanwhile.
        refreshHover()
    }

    override func viewDidHide() {
        super.viewDidHide()
        isHovered = false
    }

    override var isEnabled: Bool {
        didSet { if !isEnabled { isHovered = false } }
    }

    /// Re-reads the pointer position, for when it may have moved without an exit event.
    func refreshHover() {
        guard let window, !isHiddenOrHasHiddenAncestor, isEnabled else { isHovered = false; return }
        let point = convert(window.mouseLocationOutsideOfEventStream, from: nil)
        isHovered = bounds.contains(point)
    }

    override func draw(_ dirtyRect: NSRect) {
        if isActive, let activeFill {
            activeFill.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 5, yRadius: 5).fill()
            if isHighlighted || isHovered {
                NSColor.labelColor.withAlphaComponent(isHighlighted ? 0.12 : 0.06).setFill()
                NSBezierPath(roundedRect: bounds, xRadius: 5, yRadius: 5).fill()
            }
            return super.draw(dirtyRect)
        }
        let alpha: CGFloat = isHighlighted ? 0.16 : isActive && isHovered ? 0.13 : isActive ? 0.09 : isHovered ? 0.07 : 0
        if alpha > 0 {
            NSColor.labelColor.withAlphaComponent(alpha).setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 5, yRadius: 5).fill()
        }
        super.draw(dirtyRect)
    }
}

/// The note's title, at the top left beside the close button. Dragging it moves the note; double-clicking edits it.
final class NoteTitleField: NSTextField {
    var onDoubleClick: (() -> Void)?

    var isEditing = false {
        didSet {
            isEditable = isEditing
            isSelectable = isEditing
            cell?.isScrollable = isEditing
            superview?.needsLayout = true
            if let superview { window?.invalidateCursorRects(for: superview) }
            placeholderString = isEditing ? "Title" : nil
        }
    }

    init() {
        super.init(frame: .zero)
        isBordered = false
        drawsBackground = false
        isEditable = false
        isSelectable = false
        alignment = .left
        font = .systemFont(ofSize: 12, weight: .semibold)
        textColor = .secondaryLabelColor
        lineBreakMode = .byTruncatingTail
        usesSingleLineMode = true
        cell?.wraps = false
        cell?.truncatesLastVisibleLine = true
        isHidden = true
        focusRingType = .none
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override var mouseDownCanMoveWindow: Bool { !isEditing }

    override func mouseDown(with event: NSEvent) {
        guard !isEditing else { return super.mouseDown(with: event) }
        if event.clickCount == 2 {
            onDoubleClick?()
        } else {
            window?.performDrag(with: event)
        }
    }
}
