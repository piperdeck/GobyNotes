import AppKit
import GobyCore
import GobyRust

// A note's structure, from the Rust core (`OpenNote`, core/src/open_note.rs; specs/old/rust-core.md, step 5):
// its fenced code blocks, folds, quote runs and numbered items.
//
// The open note's editor keeps one up to date: every edit to its text storage, its characters and its paragraphs' line
// styles, goes to it from `textStorage(_:didProcessEditing:…)`. In the middle of a batch of edits, which the storage
// reports only at its end, the editor sends what's pending as a preview first (`syncCore`), so the answers are about the
// text as it is. Other text (pasted, exported, a note that isn't open) gets one made for it (`coreNote`).

extension NSAttributedString {
    /// The note as the core sees it, made for this text: for text that isn't an open note's.
    var coreNote: OpenNote {
        var styles = coreParagraphStyles(touching: NSRange(location: 0, length: length))
        if lastParagraphStart == length, styles.last?.location != UInt32(length) {
            styles.append(coreParagraphStyle(at: length, NSRange(location: length, length: 0)))
        }
        return OpenNote(text: string, styles: styles)
    }

    /// The styles, Done headers, numbering and `:end` widgets of the paragraphs `range` touches, and of the one starting
    /// just past it (which a line break at a paragraph's end splits off).
    func coreParagraphStyles(touching range: NSRange) -> [ParagraphStyle] {
        let ns = string as NSString
        let start = min(range.location, ns.length)
        let covered = ns.paragraphRange(for: NSRange(location: start, length: min(range.length + 1, ns.length - start)))
        var styles: [ParagraphStyle] = []
        var location = covered.location
        while location < NSMaxRange(covered) {
            let para = ns.paragraphRange(for: NSRange(location: location, length: 0))
            styles.append(coreParagraphStyle(at: location, para))
            location = NSMaxRange(para)
        }
        return styles
    }

    /// The paragraph `para`, starting at `location`, as the core keeps it. A paragraph with no style of its own
    /// (formatVersion 1's form, as pasted Markdown is) has the one its marker or heading marks spell.
    func coreParagraphStyle(at location: Int, _ para: NSRange) -> ParagraphStyle {
        var name = "body", level = 0
        var numlist: NumlistOptions?
        if let style = lineStyle(atParagraph: location)?.style {
            name = style.style
            level = max(0, style.level ?? 0)
            numlist = style.numlist
        } else if para.length > 0 {
            let prefix = LineParser.parse(self, paragraphRange: para)
            switch prefix.marker {
            case .bullet: name = "bullet"
            case .unchecked, .checked: name = "checklist"
            case .quote: name = "quote"
            case .numbered: name = "numbered"
            case nil: if prefix.heading > 0 { name = "heading"; level = prefix.heading }
            }
        }
        let done = para.length > 0 && FoldParser.isDoneHeader(LineParser.parse(self, paragraphRange: para), in: self)
        var ends = false
        if para.length > 0 {
            enumerateAttribute(.attachment, in: para, options: []) { value, _, stop in
                if let widget = value as? WidgetAttachment, widget.block.kind == .end { ends = true; stop.pointee = true }
            }
        }
        let numbering = name == "numbered"
            ? NumberingOptions(start: (numlist ?? NumlistOptions()).start.rawValue, format: numlist?.format.map(OpenNote.format))
            : nil
        return ParagraphStyle(location: UInt32(location), style: name, level: UInt32(level), done: done, numbering: numbering, endsLists: ends)
    }

    /// The folded paragraphs, where they start: any of whose characters says so.
    var foldedParagraphs: [UInt32] {
        let ns = string as NSString
        var folded: [UInt32] = []
        enumerateAttribute(.stCollapsed, in: NSRange(location: 0, length: length), options: []) { value, range, _ in
            guard value != nil else { return }
            for para in ns.paragraphs(in: range) where folded.last != UInt32(para.location) { folded.append(UInt32(para.location)) }
        }
        return folded
    }
}

/// The note as the core sees it, made for `source`: attributed text with its styles, or a note's lines.
func coreNote(of source: LineSource) -> OpenNote {
    if let s = source as? NSAttributedString { return s.coreNote }
    return GobyCore.coreNote(lines: source)
}

/// A run of consecutive quote lines: its lines, and the shallowest indent among them (the outer quote's level).
struct QuoteRun {
    var lines: [LinePrefix]
    var base: Int
}

extension OpenNote {
    static func range(_ s: TextSpan) -> NSRange { NSRange(location: Int(s.location), length: Int(s.length)) }

    static func format(_ f: NumlistFormat) -> NumberFormat {
        NumberFormat(style: f.style.rawValue, punctuation: f.punctuation.rawValue, background: f.background, backgroundColor: f.backgroundColor.map(Int32.init))
    }

    /// Every complete fenced code block, from its opening ``` line through its closing one.
    var fencedRanges: [NSRange] { fencedBlocks().map(Self.range) }

    /// Every folded paragraph (of `folded`) with something to hide, and what it hides.
    func foldSections(of folded: [UInt32]) -> [(paragraph: NSRange, hidden: NSRange)] {
        foldSections(folded: folded).map { (paragraph: Self.range($0.paragraph), hidden: Self.range($0.hidden)) }
    }

    /// Every run of consecutive quote lines that touches `range`, whole, each line read from `source`.
    func quoteRuns(touching range: NSRange, in source: LineSource) -> [QuoteRun] {
        quoteRuns(location: UInt32(range.location), length: UInt32(range.length)).map { run in
            QuoteRun(lines: run.lines.map { LineParser.parse(source, paragraphRange: Self.range($0.paragraph)) }, base: Int(run.base))
        }
    }

    /// Every numbered item, counted, by the start of its paragraph, with Settings' formats for items that have none of
    /// their own. `changes` are paragraphs' styles to count with for this once.
    func numberedItems(changes: [ParagraphStyle] = []) -> [Int: NumberedLists.Item] {
        let defaults = (0..<max(1, Settings.shared.numlistLevels.count)).map { Self.format(Settings.shared.numlistFormat(forIndent: $0)) }
        var items: [Int: NumberedLists.Item] = [:]
        for i in numbering(defaults: defaults, changes: changes) {
            let f = i.format
            let format = NumlistFormat(style: NumlistFormat.Style(rawValue: f.style) ?? .numbers,
                                       punctuation: NumlistFormat.Punctuation(rawValue: f.punctuation) ?? .period,
                                       background: f.background, backgroundColor: f.backgroundColor.map(Int.init))
            items[Int(i.location)] = NumberedLists.Item(location: Int(i.location), indent: Int(i.indent), number: Int(i.number), head: Int(i.head),
                                                        format: format, label: i.label, canResume: i.canResume, continues: i.continues)
        }
        return items
    }
}

extension NoteTextView {
    /// Passes an edit to the core: the characters it replaced, and the styles of the paragraphs it touched.
    func mirrorEdit(_ mask: NSTextStorageEditActions, range: NSRange, delta: Int) {
        if mask.contains(.editedCharacters) {
            coreNote.edit(location: UInt32(range.location), length: UInt32(range.length - delta), replacement: ns.substring(with: range))
        }
        coreNote.setStyles(styles: ownedStorage.coreParagraphStyles(touching: range))
        isReportingEdit = true
    }

    /// Before asking the core something: in the middle of a batch of edits, what's pending, as a preview.
    func syncCore() {
        let mask = ownedStorage.editedMask
        guard !isReportingEdit, !mask.isEmpty, ownedStorage.editedRange.location != NSNotFound else { return }
        let range = ownedStorage.editedRange, delta = ownedStorage.changeInLength
        coreNote.preview(location: UInt32(range.location), length: UInt32(range.length - delta),
                         replacement: mask.contains(.editedCharacters) ? ns.substring(with: range) : nil,
                         styles: ownedStorage.coreParagraphStyles(touching: range))
    }

    /// Every numbered item, counted. `changes` are paragraphs' styles to count with for this once.
    func numberedItems(changes: [ParagraphStyle] = []) -> [Int: NumberedLists.Item] {
        syncCore()
        // The empty last line's style is kept apart from the text.
        let trailing = ownedStorage.lastParagraphStart == ns.length
            ? [ownedStorage.coreParagraphStyle(at: ns.length, NSRange(location: ns.length, length: 0))] : []
        return coreNote.numberedItems(changes: trailing + changes)
    }

    /// What folding the paragraph at `para` hides, or nil when nothing's under it.
    func hiddenRange(ofParagraph para: NSRange) -> NSRange? {
        // (Nothing in a checklist widget folds, and its own line hides only its Done.)
        guard host == nil, !isChecklistLine(para) else { return nil }
        syncCore()
        return coreNote.hiddenRange(location: UInt32(para.location)).map(OpenNote.range)
    }

    /// Every folded paragraph with something to hide, and what it hides.
    var foldSections: [(paragraph: NSRange, hidden: NSRange)] {
        if ownedStorage.editedMask.isEmpty, let sections = foldSectionsCache { return sections }
        syncCore()
        let sections = coreNote.foldSections(of: ownedStorage.foldedParagraphs.filter {
            !isChecklistLine(ns.paragraphRange(for: NSRange(location: Int($0), length: 0)))
        })
        foldSectionsCache = ownedStorage.editedMask.isEmpty ? sections : nil
        return sections
    }

    /// Every run of consecutive quote lines that touches `range`, whole.
    func quoteRuns(touching range: NSRange) -> [QuoteRun] {
        syncCore()
        return coreNote.quoteRuns(touching: range, in: ownedStorage)
    }

    /// Mismatches between the core's answers and the Swift parser's, in a debug build (the checks fail on any).
    nonisolated(unsafe) static var coreMismatches: [String] = []

    /// Every complete fenced code block in the note.
    var fencedBlocks: [NSRange] {
        syncCore()
        #if DEBUG
        if coreNote.text() != ownedStorage.string { Self.coreMismatches.append("the core's text differs from the editor's") }
        #endif
        return coreNote.fencedRanges
    }
}
