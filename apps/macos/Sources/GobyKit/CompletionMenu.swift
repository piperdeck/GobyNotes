import AppKit

// MARK: - The list of widgets, variables or tags

/// A small popover under the caret listing the widgets or variables that match what's been
/// typed. It never takes the keyboard: the note keeps typing, and arrow keys, Return, Tab and
/// Escape are passed to it by the note.
final class CompletionMenu: NSViewController {

    struct Row: Equatable {
        var title: String
        var detail: String
    }

    struct Content: Equatable {
        var rows: [Row]
        var selected: Int
        /// The character the popover points at.
        var anchor: Int
        /// Points at the caret just before `anchor`, rather than at the character there.
        var atCaret = false
        /// For a list narrowed by typing that doesn't go into the note: what's been typed,
        /// shown above the rows.
        var filter: String?
    }

    private static var shown: (popover: NSPopover, menu: CompletionMenu, view: NSView)?

    private(set) var content: Content
    private weak var textView: CompletionMenuHost?
    private let stack = NSStackView()

    init(content: Content, textView: CompletionMenuHost) {
        self.content = content
        self.textView = textView
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    static func update(for view: CompletionMenuHost, content: Content?) {
        guard let content, view.window != nil else {
            if let shown, shown.view === view {
                shown.popover.close()
                Self.shown = nil
            }
            return
        }
        let anchor = view.completionAnchor(content)
        // Moving the highlight redraws the list in place; a different list gets a popover of its own size.
        if let shown, shown.view === view, shown.menu.content.rows == content.rows, shown.menu.content.anchor == content.anchor,
           shown.menu.content.filter == content.filter {
            shown.menu.content = content
            shown.menu.reload()
            return
        }
        shown?.popover.close()
        let menu = CompletionMenu(content: content, textView: view)
        let popover = NSPopover()
        popover.behavior = .applicationDefined
        popover.animates = false
        popover.contentViewController = menu
        popover.show(relativeTo: anchor, of: view, preferredEdge: .maxY)
        shown = (popover, menu, view)
    }

    override func loadView() {
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 2
        stack.edgeInsets = NSEdgeInsets(top: 6, left: 6, bottom: 6, right: 6)
        view = stack
        reload()
    }

    func reload() {
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        // The details line up in a column after the widest title.
        let titleWidth = max(52, ceil(content.rows.map { CompletionMenuRow.titleWidth($0.title) }.max() ?? 0))
        let rows = content.rows.enumerated().map { i, row in
            CompletionMenuRow(row, selected: i == content.selected, titleWidth: titleWidth) { [weak self] in self?.choose(i) }
        }
        // Sized from the rows: the popover pins its view's frame, so the stack can't report a
        // smaller size by itself when the list gets shorter.
        var views: [NSView] = rows
        if let filter = content.filter {
            let label = NSTextField(labelWithString: filter.isEmpty ? "Type to find an operation" : filter)
            label.font = filter.isEmpty ? .systemFont(ofSize: 12) : .systemFont(ofSize: 12, weight: .medium)
            label.textColor = filter.isEmpty ? .tertiaryLabelColor : .labelColor
            let icon = NSImageView(image: NSImage(systemSymbolName: "magnifyingglass", accessibilityDescription: "Find")?
                .withSymbolConfiguration(.init(pointSize: 11, weight: .medium)) ?? NSImage())
            icon.contentTintColor = .secondaryLabelColor
            let header = NSStackView(views: [icon, label])
            header.spacing = 5
            header.edgeInsets = NSEdgeInsets(top: 2, left: 8, bottom: 3, right: 10)
            views.insert(header, at: 0)
        }
        let width = ceil(views.map(\.fittingSize.width).max() ?? 0)
        var height = stack.edgeInsets.top + stack.edgeInsets.bottom + stack.spacing * CGFloat(max(0, views.count - 1))
        for row in views {
            height += row.fittingSize.height
            stack.addArrangedSubview(row)
            row.widthAnchor.constraint(equalToConstant: width).isActive = true
        }
        let size = NSSize(width: width + stack.edgeInsets.left + stack.edgeInsets.right, height: ceil(height))
        preferredContentSize = size
        view.setFrameSize(size)
    }

    private func choose(_ index: Int) {
        guard let textView else { return }
        textView.window?.makeKey()
        textView.window?.makeFirstResponder(textView)
        textView.chooseCompletion(at: index)
    }
}

/// One row of the list: a name, and what it does or holds.
private final class CompletionMenuRow: NSView {
    private let onChoose: () -> Void
    private let selected: Bool

    static let titleFont = NSFont.monospacedSystemFont(ofSize: 13, weight: .semibold)

    static func titleWidth(_ title: String) -> CGFloat {
        let label = NSTextField(labelWithString: title)
        label.font = titleFont
        return label.fittingSize.width
    }

    init(_ content: CompletionMenu.Row, selected: Bool, titleWidth: CGFloat, onChoose: @escaping () -> Void) {
        self.onChoose = onChoose
        self.selected = selected
        super.init(frame: .zero)
        let name = NSTextField(labelWithString: content.title)
        name.font = Self.titleFont
        let detail = NSTextField(labelWithString: content.detail)
        detail.font = .systemFont(ofSize: 12)
        detail.textColor = selected ? .alternateSelectedControlTextColor : .secondaryLabelColor
        name.textColor = selected ? .alternateSelectedControlTextColor : .labelColor
        let row = NSStackView(views: [name, detail])
        row.spacing = 10
        row.edgeInsets = NSEdgeInsets(top: 3, left: 8, bottom: 3, right: 10)
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: leadingAnchor), row.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor),
            row.topAnchor.constraint(equalTo: topAnchor), row.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        name.widthAnchor.constraint(equalToConstant: titleWidth).isActive = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func draw(_ dirtyRect: NSRect) {
        guard selected else { return }
        NSColor.selectedContentBackgroundColor.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 5, yRadius: 5).fill()
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) { onChoose() }
}

/// A text view the list of widgets can be shown for: a note's text, or a table cell's.
protocol CompletionMenuHost: NSTextView {
    /// Where the list points, for `content`.
    func completionAnchor(_ content: CompletionMenu.Content) -> NSRect
    /// Takes the row at `index`.
    func chooseCompletion(at index: Int)
}

extension NoteTextView: CompletionMenuHost {
    func completionAnchor(_ content: CompletionMenu.Content) -> NSRect {
        content.atCaret ? caretRect(at: content.anchor) : rect(forCharacterAt: content.anchor)
    }
}
