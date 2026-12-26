import AppKit
import GobyCore

// MARK: - What a count counts

/// Which way a `:count`, `:sum` or `:math` looks, at the top of its options: Up & Down, Up or Down.
final class DirectionPopUp: NSPopUpButton {
    static let choices: [NoteWidget.Direction] = [.both, .up, .down]
    private var onChange: (NoteWidget.Direction) -> Void = { _ in }

    convenience init(_ direction: NoteWidget.Direction, onChange: @escaping (NoteWidget.Direction) -> Void) {
        self.init(frame: .zero, pullsDown: false)
        self.onChange = onChange
        addItems(withTitles: Self.choices.map { $0.arrow + "  " + $0.title })
        selectItem(at: Self.choices.firstIndex(of: direction) ?? 0)
        toolTip = "Which way it looks, to the nearest \(NoteWidget.character)end"
        target = self
        action = #selector(chose(_:))
    }

    @objc private func chose(_ sender: Any?) { onChange(Self.choices[max(0, indexOfSelectedItem)]) }
}

/// The popover for a `:count`: what it counts, picked from a menu, then the options for that
/// mode, then the ones every mode has. Changes apply as they're made; a regex once it's entered.
final class CountOptionsEditor: NSViewController {
    private var options: NoteWidget.CountOptions
    private let onChange: (NoteWidget.CountOptions) -> Void
    private let direction: DirectionPopUp
    private let mode = NSPopUpButton(frame: .zero, pullsDown: false)
    private let whitespace = NSButton(checkboxWithTitle: "Include spaces", target: nil, action: nil)
    private let punctuation = NSButton(checkboxWithTitle: "Include punctuation and symbols", target: nil, action: nil)
    private let blankLines = NSButton(checkboxWithTitle: "Include blank lines", target: nil, action: nil)
    private let pattern = NSTextField()
    private let cheatSheet = NSButton(title: "Regular expression syntax cheat sheet", target: nil, action: nil)
    private let ignoreCase = NSButton(checkboxWithTitle: "Case-insensitive", target: nil, action: nil)
    private let ignoreHeadings = NSButton(checkboxWithTitle: "Ignore headings", target: nil, action: nil)
    private let ignoreCode = NSButton(checkboxWithTitle: "Ignore code", target: nil, action: nil)
    private let ignoreCollapsed = NSButton(checkboxWithTitle: "Ignore collapsed sections", target: nil, action: nil)
    private let ignoreTables = NSButton(checkboxWithTitle: "Ignore tables", target: nil, action: nil)
    private let ignoreChecklistWidgets = NSButton(checkboxWithTitle: "Ignore checklist widgets", target: nil, action: nil)

    static let cheatSheetURL = URL(string: "https://developer.mozilla.org/en-US/docs/Web/JavaScript/Guide/Regular_expressions/Cheatsheet")!

    init(options: NoteWidget.CountOptions, direction: NoteWidget.Direction = .both,
         onChange: @escaping (NoteWidget.CountOptions) -> Void, onDirection: @escaping (NoteWidget.Direction) -> Void = { _ in }) {
        self.options = options
        self.onChange = onChange
        self.direction = DirectionPopUp(direction, onChange: onDirection)
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func loadView() {
        mode.addItems(withTitles: NoteWidget.CountOptions.Mode.allCases.map(\.title))
        for control in [mode, whitespace, punctuation, blankLines, pattern, ignoreCase,
                        ignoreHeadings, ignoreCode, ignoreCollapsed, ignoreTables, ignoreChecklistWidgets] as [NSControl] {
            control.target = self
            control.action = #selector(changed(_:))
        }
        ignoreCode.toolTip = "Leaves out text in backticks and code blocks"
        pattern.placeholderString = "Regular expression"
        pattern.font = .monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
        pattern.cell?.sendsActionOnEndEditing = true
        cheatSheet.isBordered = false
        cheatSheet.attributedTitle = NSAttributedString(string: cheatSheet.title, attributes: [
            .foregroundColor: NSColor.linkColor, .font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize),
        ])
        cheatSheet.target = self
        cheatSheet.action = #selector(openCheatSheet(_:))
        cheatSheet.toolTip = Self.cheatSheetURL.absoluteString

        let top = NSStackView(views: [mode, direction])
        top.spacing = 8
        let views: [NSView] = [top, pattern, cheatSheet, whitespace, punctuation, blankLines, ignoreCase,
                               ignoreHeadings, ignoreCode, ignoreCollapsed, ignoreTables, ignoreChecklistWidgets]
        let (container, stack) = Self.popoverContent(views, spacing: 6)
        stack.setCustomSpacing(12, after: top)
        stack.setCustomSpacing(10, after: cheatSheet)
        NSLayoutConstraint.activate([
            mode.widthAnchor.constraint(greaterThanOrEqualToConstant: 120),
            pattern.widthAnchor.constraint(equalToConstant: 240),
        ])
        view = container
        refresh()
    }

    private func refresh() {
        mode.selectItem(at: NoteWidget.CountOptions.Mode.allCases.firstIndex(of: options.mode) ?? 0)
        for (box, on) in [(whitespace, options.whitespace), (punctuation, options.punctuation),
                          (blankLines, options.blankLines), (ignoreCase, options.ignoreCase),
                          (ignoreHeadings, options.ignoreHeadings), (ignoreCode, options.ignoreCode),
                          (ignoreCollapsed, options.ignoreCollapsed), (ignoreTables, options.ignoreTables),
                          (ignoreChecklistWidgets, options.ignoreChecklistWidgets)] {
            box.state = on ? .on : .off
        }
        if pattern.currentEditor() == nil { pattern.stringValue = options.pattern }
        let shown: [NoteWidget.CountOptions.Mode: [NSView]] = [
            .characters: [whitespace, punctuation], .lines: [blankLines], .regex: [pattern, cheatSheet, ignoreCase],
        ]
        for view in [whitespace, punctuation, blankLines, pattern, cheatSheet, ignoreCase] as [NSView] {
            view.isHidden = !(shown[options.mode] ?? []).contains(view)
        }
        // Sized to what's showing.
        view.layoutSubtreeIfNeeded()
        preferredContentSize = view.fittingSize
        view.setFrameSize(view.fittingSize)
    }

    @objc private func changed(_ sender: Any?) {
        options.mode = NoteWidget.CountOptions.Mode.allCases[max(0, mode.indexOfSelectedItem)]
        options.whitespace = whitespace.state == .on
        options.punctuation = punctuation.state == .on
        options.blankLines = blankLines.state == .on
        options.pattern = pattern.stringValue
        options.ignoreCase = ignoreCase.state == .on
        options.ignoreHeadings = ignoreHeadings.state == .on
        options.ignoreCode = ignoreCode.state == .on
        options.ignoreCollapsed = ignoreCollapsed.state == .on
        options.ignoreTables = ignoreTables.state == .on
        options.ignoreChecklistWidgets = ignoreChecklistWidgets.state == .on
        refresh()
        onChange(options)
    }

    override func viewWillDisappear() {
        super.viewWillDisappear()
        // A regex typed but not yet entered still counts.
        if pattern.currentEditor() != nil, pattern.stringValue != options.pattern { changed(pattern) }
    }

    @objc private func openCheatSheet(_ sender: Any?) { NSWorkspace.shared.open(Self.cheatSheetURL) }
}

/// The popover for a `:sum`: every number on a line or only the one that ends it, and
/// what to leave out.
final class SumOptionsEditor: NSViewController {
    private var options: NoteWidget.SumOptions
    private let onChange: (NoteWidget.SumOptions) -> Void
    private let direction: DirectionPopUp
    private let endOfLine = NSButton(radioButtonWithTitle: "End of line", target: nil, action: nil)
    private let everything = NSButton(radioButtonWithTitle: "Everything", target: nil, action: nil)
    // Worded as a count's are.
    private let headings = NSButton(checkboxWithTitle: "Ignore headings", target: nil, action: nil)
    private let code = NSButton(checkboxWithTitle: "Ignore code", target: nil, action: nil)
    private let collapsed = NSButton(checkboxWithTitle: "Ignore collapsed sections", target: nil, action: nil)
    private let tables = NSButton(checkboxWithTitle: "Ignore tables", target: nil, action: nil)
    private let checklists = NSButton(checkboxWithTitle: "Ignore checklist widgets", target: nil, action: nil)
    private let quotes = NSButton(checkboxWithTitle: "Ignore quoted text", target: nil, action: nil)

    init(options: NoteWidget.SumOptions, direction: NoteWidget.Direction = .both,
         onChange: @escaping (NoteWidget.SumOptions) -> Void, onDirection: @escaping (NoteWidget.Direction) -> Void = { _ in }) {
        self.options = options
        self.onChange = onChange
        self.direction = DirectionPopUp(direction, onChange: onDirection)
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    private func detail(_ text: String) -> NSTextField {
        let label = NSTextField(wrappingLabelWithString: text)
        label.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        label.textColor = .secondaryLabelColor
        label.preferredMaxLayoutWidth = 240
        return label
    }

    override func loadView() {
        for control in [endOfLine, everything, headings, code, collapsed, tables, checklists, quotes] {
            control.target = self
            control.action = #selector(changed(_:))
        }
        code.toolTip = "Leaves out numbers in backticks and code blocks"
        quotes.toolTip = "Leaves out numbers in double quotation marks"
        let endDetail = detail("Only a number that ends its line")
        let everythingDetail = detail("Every number anywhere in a line")
        let modes = NSStackView(views: [endOfLine, endDetail, everything, everythingDetail])
        modes.orientation = .vertical
        modes.alignment = .leading
        modes.spacing = 3
        modes.setCustomSpacing(10, after: endDetail)
        let ignores = NSStackView(views: [headings, code, collapsed, tables, checklists, quotes])
        ignores.orientation = .vertical
        ignores.alignment = .leading
        ignores.spacing = 6
        let (container, _) = Self.popoverContent([direction, modes, ignores], spacing: 14)
        for label in [endDetail, everythingDetail] {
            label.leadingAnchor.constraint(equalTo: modes.leadingAnchor, constant: 20).isActive = true
        }
        view = container
        refresh()
        container.layoutSubtreeIfNeeded()
        preferredContentSize = container.fittingSize
        container.setFrameSize(container.fittingSize)
    }

    private func refresh() {
        endOfLine.state = options.endOfLine ? .on : .off
        everything.state = options.endOfLine ? .off : .on
        for (box, on) in [(headings, options.ignoreHeadings), (code, options.ignoreCode), (collapsed, options.ignoreCollapsed),
                          (tables, options.ignoreTables), (checklists, options.ignoreChecklistWidgets), (quotes, options.ignoreQuotes)] {
            box.state = on ? .on : .off
        }
    }

    @objc private func changed(_ sender: Any?) {
        if sender as? NSButton === endOfLine { options.endOfLine = true }
        if sender as? NSButton === everything { options.endOfLine = false }
        options.ignoreHeadings = headings.state == .on
        options.ignoreCode = code.state == .on
        options.ignoreCollapsed = collapsed.state == .on
        options.ignoreTables = tables.state == .on
        options.ignoreChecklistWidgets = checklists.state == .on
        options.ignoreQuotes = quotes.state == .on
        refresh()
        onChange(options)
    }
}

/// The popover for a `:math`: which way it looks, whether answers that are fractions show as
/// one (and how), and whether headings are worked out.
final class MathOptionsEditor: NSViewController {
    private var options: NoteWidget.MathOptions
    private let onChange: (NoteWidget.MathOptions) -> Void
    private let direction: DirectionPopUp
    private let fractions = NSButton(checkboxWithTitle: "Show fractions", target: nil, action: nil)
    private let improper = NSButton(checkboxWithTitle: "Show as improper fraction", target: nil, action: nil)
    private let headings = NSButton(checkboxWithTitle: "Ignore headings", target: nil, action: nil)

    init(options: NoteWidget.MathOptions, direction: NoteWidget.Direction = .both,
         onChange: @escaping (NoteWidget.MathOptions) -> Void, onDirection: @escaping (NoteWidget.Direction) -> Void = { _ in }) {
        self.options = options
        self.onChange = onChange
        self.direction = DirectionPopUp(direction, onChange: onDirection)
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func loadView() {
        for control in [fractions, improper, headings] {
            control.target = self
            control.action = #selector(changed(_:))
        }
        let detail = NSTextField(wrappingLabelWithString: "Answers that are fractions show as one too, after the decimal: 3.25 (3 + 1/4)")
        detail.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        detail.textColor = .secondaryLabelColor
        detail.preferredMaxLayoutWidth = 220
        let (container, stack) = Self.popoverContent([direction, fractions, detail, improper, headings], spacing: 6)
        stack.setCustomSpacing(12, after: direction)
        stack.setCustomSpacing(12, after: improper)
        NSLayoutConstraint.activate([
            detail.widthAnchor.constraint(equalToConstant: 220),
            detail.leadingAnchor.constraint(equalTo: stack.leadingAnchor, constant: 20),
            improper.leadingAnchor.constraint(equalTo: stack.leadingAnchor, constant: 20),
        ])
        view = container
        refresh()
        container.layoutSubtreeIfNeeded()
        preferredContentSize = container.fittingSize
        container.setFrameSize(container.fittingSize)
    }

    private func refresh() {
        fractions.state = options.fractions ? .on : .off
        improper.state = options.improper ? .on : .off
        improper.isEnabled = options.fractions
        headings.state = options.ignoreHeadings ? .on : .off
    }

    @objc private func changed(_ sender: Any?) {
        options.fractions = fractions.state == .on
        options.improper = improper.state == .on
        options.ignoreHeadings = headings.state == .on
        refresh()
        onChange(options)
    }
}
