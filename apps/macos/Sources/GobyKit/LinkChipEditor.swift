import AppKit
import UniformTypeIdentifiers
import GobyCore

/// The popover for editing a chip's icon, title and address. Return or clicking away keeps
/// the changes; Escape throws them away.
final class LinkChipEditor: NSViewController, NSTextFieldDelegate, NSPopoverDelegate {
    struct Result {
        var url: String
        var title: String
        var icon: NSImage?
        /// The icon was changed by hand (chosen, dropped, pasted or cleared).
        var iconEdited: Bool
    }

    typealias Suggestion = LinkSuggestion

    private let chip: LinkChip
    private let isNew: Bool
    private let suggestions: (() -> [Suggestion])?
    private lazy var allSuggestions: [Suggestion] = suggestions?() ?? []
    /// What the list under the Link field shows.
    var shownSuggestions: [Suggestion] { isShowingSuggestions ? suggestionPanel.rows : [] }
    private(set) var isShowingSuggestions = false
    private lazy var suggestionPanel: LinkSuggestionPanel = {
        let panel = LinkSuggestionPanel()
        panel.onPick = { [weak self] row in self?.pickSuggestion(at: row) }
        return panel
    }()
    private let openAddress: ((String) -> Void)?
    private let onFinish: (Result?) -> Void
    private var cancelled = false
    private var finished = false
    private var iconEdited = false

    private let iconWell = NSImageView()
    private let titleField = NSTextField()
    private let urlField = NSTextField()

    init(chip: LinkChip, isNew: Bool, suggestions: (() -> [Suggestion])? = nil,
         openAddress: ((String) -> Void)? = nil, onFinish: @escaping (Result?) -> Void) {
        self.chip = chip
        self.isNew = isNew
        self.suggestions = suggestions
        self.openAddress = openAddress
        self.onFinish = onFinish
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func loadView() {
        iconWell.isEditable = true
        iconWell.imageFrameStyle = .grayBezel
        iconWell.imageScaling = .scaleProportionallyUpOrDown
        iconWell.image = chip.icon
        iconWell.target = self
        iconWell.action = #selector(iconDropped(_:))
        iconWell.toolTip = "Drop or paste an image to use as the icon"
        iconWell.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([iconWell.widthAnchor.constraint(equalToConstant: 52),
                                     iconWell.heightAnchor.constraint(equalToConstant: 52)])

        titleField.stringValue = chip.title
        titleField.placeholderString = chip.isNoteLink ? chip.displayTitle : "Title (from the page)"
        urlField.stringValue = chip.url
        urlField.placeholderString = suggestions == nil ? "https://" : "Start typing to search notes…"
        for field in [titleField, urlField] {
            field.delegate = self
            field.lineBreakMode = .byTruncatingTail
            field.cell?.usesSingleLineMode = true
            field.translatesAutoresizingMaskIntoConstraints = false
        }
        titleField.widthAnchor.constraint(equalToConstant: 260).isActive = true

        urlField.widthAnchor.constraint(equalToConstant: 260).isActive = true

        let grid = NSGridView(views: [
            [label("Title"), titleField],
            [label("Link"), urlField],
        ])
        grid.rowSpacing = 8
        grid.columnSpacing = 8
        grid.column(at: 0).xPlacement = .trailing
        grid.rowAlignment = .firstBaseline

        let top = NSStackView(views: [iconWell, grid])
        top.alignment = .centerY
        top.spacing = 12

        let choose = NSButton(title: "Choose Icon…", target: self, action: #selector(chooseIcon(_:)))
        let reset = NSButton(title: "Use Page Icon", target: self, action: #selector(resetIcon(_:)))
        reset.toolTip = "Look up the page’s own icon again"
        let open = NSButton(title: "Open", target: self, action: #selector(openLink(_:)))
        let done = NSButton(title: "Done", target: self, action: #selector(done(_:)))
        done.keyEquivalent = "\r"
        for button in [choose, reset, open, done] { button.controlSize = .small; button.font = .systemFont(ofSize: NSFont.smallSystemFontSize) }
        let spacer = NSView()
        spacer.setContentHuggingPriority(.init(1), for: .horizontal)
        let buttons = NSStackView(views: [choose, reset, spacer, open, done])
        buttons.spacing = 6

        let stack = NSStackView(views: [top, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.edgeInsets = NSEdgeInsets(top: 14, left: 14, bottom: 12, right: 14)
        buttons.translatesAutoresizingMaskIntoConstraints = false
        buttons.widthAnchor.constraint(equalTo: top.widthAnchor).isActive = true
        view = stack
        let size = stack.fittingSize
        stack.frame.size = size
        preferredContentSize = size
    }

    private func label(_ text: String) -> NSTextField {
        let label = NSTextField(labelWithString: text)
        label.textColor = .secondaryLabelColor
        return label
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        // Without an address there's nothing to look up, so that comes first.
        view.window?.makeFirstResponder(chip.url.isEmpty ? urlField : titleField)
    }

    // MARK: Actions

    @objc private func iconDropped(_ sender: Any?) { iconEdited = true }

    @objc private func chooseIcon(_ sender: Any?) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        panel.allowsMultipleSelection = false
        panel.message = "Choose an image for the link’s icon"
        guard let window = view.window else { return }
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url, let image = NSImage(contentsOf: url) else { return }
            self?.iconWell.image = image
            self?.iconEdited = true
        }
    }

    @objc private func resetIcon(_ sender: Any?) {
        iconWell.image = nil
        iconEdited = true
    }

    @objc private func openLink(_ sender: Any?) {
        let address = LinkChip.normalized(urlField.stringValue)
        if let openAddress, NoteLinkTarget(address) != nil { return openAddress(address) }
        if let url = URL(string: address) { NSWorkspace.shared.open(url) }
    }

    /// Links to a note or heading picked from the suggestions. Unless a title was typed, the chip
    /// shows what it links to, and follows it when it changes.
    func choose(_ address: String, title: String) {
        let typed = titleField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        let current = LinkChip.normalized(urlField.stringValue)
        // A title that came along with the old link (the page's, or the heading's) goes.
        if typed == chip.title, !current.isEmpty, current == chip.url { titleField.stringValue = "" }
        urlField.stringValue = address
        titleField.placeholderString = title
        if iconWell.image != nil, !iconEdited, NoteLinkTarget(chip.url) == nil {
            iconWell.image = nil
            iconEdited = true
        }
        view.window?.makeFirstResponder(titleField)
    }

    @objc private func done(_ sender: Any?) { close(cancelling: false) }

    // MARK: Suggestions

    /// Filters the list by what's in the Link field, showing it when anything matches.
    func updateSuggestions() {
        let rows = suggestions == nil ? [] : Suggestion.filter(allSuggestions, by: urlField.stringValue)
        guard !rows.isEmpty else { return hideSuggestions() }
        suggestionPanel.setRows(rows)
        isShowingSuggestions = true
        suggestionPanel.show(below: urlField)
        // A click in the list isn't a click away from the editor.
        presentingPopover?.behavior = .applicationDefined
    }

    private func hideSuggestions() {
        guard isShowingSuggestions else { return }
        isShowingSuggestions = false
        suggestionPanel.hide()
        presentingPopover?.behavior = .transient
    }

    /// Links to the suggestion in that row.
    func pickSuggestion(at row: Int) {
        let rows = shownSuggestions
        guard rows.indices.contains(row) else { return }
        hideSuggestions()
        guard let link = rows[row].choose() else { return NSSound.beep() }
        choose(link.address, title: link.title)
    }

    func controlTextDidChange(_ obj: Notification) {
        if (obj.object as? NSTextField) === urlField { updateSuggestions() }
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        if (obj.object as? NSTextField) === urlField, isShowingSuggestions { hideSuggestions() }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        let listing = control === urlField && isShowingSuggestions
        switch selector {
        case #selector(NSResponder.moveDown(_:)) where listing:
            suggestionPanel.moveSelection(by: 1)
            return true
        case #selector(NSResponder.moveUp(_:)) where listing:
            suggestionPanel.moveSelection(by: -1)
            return true
        case #selector(NSResponder.insertNewline(_:)) where listing && suggestionPanel.selectedRow >= 0:
            pickSuggestion(at: suggestionPanel.selectedRow)
            return true
        case #selector(NSResponder.cancelOperation(_:)) where listing:
            hideSuggestions()
            return true
        case #selector(NSResponder.insertNewline(_:)):
            close(cancelling: false)
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            close(cancelling: true)
            return true
        default:
            return false
        }
    }

    override func cancelOperation(_ sender: Any?) { close(cancelling: true) }

    private func close(cancelling: Bool) {
        cancelled = cancelling
        hideSuggestions()
        if let popover = presentingPopover, popover.isShown {
            popover.performClose(nil)
        } else {
            finish()
        }
    }

    weak var presentingPopover: NSPopover?

    // MARK: NSPopoverDelegate

    func popoverDidClose(_ notification: Notification) { finish() }

    private func finish() {
        hideSuggestions()
        guard !finished else { return }
        finished = true
        if cancelled { return onFinish(nil) }
        onFinish(Result(url: LinkChip.normalized(urlField.stringValue),
                        title: titleField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines),
                        icon: iconWell.image, iconEdited: iconEdited))
    }

    /// Shows the editor for the chip drawn at `rect` in `view`.
    @discardableResult
    static func show(for chip: LinkChip, isNew: Bool, relativeTo rect: NSRect, of view: NSView,
                     suggestions: (() -> [Suggestion])? = nil,
                     openAddress: ((String) -> Void)? = nil,
                     onFinish: @escaping (Result?) -> Void) -> NSPopover {
        let editor = LinkChipEditor(chip: chip, isNew: isNew, suggestions: suggestions,
                                    openAddress: openAddress, onFinish: onFinish)
        let popover = NSPopover()
        popover.behavior = .transient
        popover.contentViewController = editor
        popover.delegate = editor
        editor.presentingPopover = popover
        popover.show(relativeTo: rect, of: view, preferredEdge: .maxY)
        return popover
    }
}
