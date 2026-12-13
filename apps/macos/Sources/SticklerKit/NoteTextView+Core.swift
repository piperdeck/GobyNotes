import AppKit
import SticklerCore
import SticklerRust

/// The note as the Rust core keeps it while it's open (`OpenNote`, core/src/open_note.rs): every edit to the text storage,
/// its characters and its paragraphs' line styles, folds and Done headers, goes to it from
/// `textStorage(_:didProcessEditing:…)`, and the editor asks it about the note's structure (specs/initiatives/rust-core.md,
/// step 5). In the middle of a batch of edits, which the storage reports only at its end, the editor sends what's
/// pending as a preview first (`syncCore`), so the answers are about the text as it is.
extension NoteTextView {
    /// Passes an edit to the core: the characters it replaced, and the styles of the paragraphs it touched.
    func mirrorEdit(_ mask: NSTextStorageEditActions, range: NSRange, delta: Int) {
        let ns = ownedStorage.string as NSString
        if mask.contains(.editedCharacters) {
            coreNote.edit(location: UInt32(range.location), length: UInt32(range.length - delta), replacement: ns.substring(with: range))
        }
        coreNote.setStyles(styles: paragraphStyles(touching: range))
        isReportingEdit = true
    }

    /// Before asking the core something: in the middle of a batch of edits, what's pending, as a preview.
    func syncCore() {
        let mask = ownedStorage.editedMask
        guard !isReportingEdit, !mask.isEmpty, ownedStorage.editedRange.location != NSNotFound else { return }
        let range = ownedStorage.editedRange, delta = ownedStorage.changeInLength
        let replacement = mask.contains(.editedCharacters) ? (ownedStorage.string as NSString).substring(with: range) : nil
        coreNote.preview(location: UInt32(range.location), length: UInt32(range.length - delta), replacement: replacement,
                         styles: paragraphStyles(touching: range))
    }

    /// The styles and Done headers of the paragraphs `range` touches.
    private func paragraphStyles(touching range: NSRange) -> [ParagraphStyle] {
        let ns = ownedStorage.string as NSString
        let start = min(range.location, ns.length)
        // One character past it too: a paragraph split off by a line break the edit put at a paragraph's end starts there.
        let covered = ns.paragraphRange(for: NSRange(location: start, length: min(range.length + 1, ns.length - start)))
        var styles: [ParagraphStyle] = []
        var location = covered.location
        while location < NSMaxRange(covered) {
            let para = ns.paragraphRange(for: NSRange(location: location, length: 0))
            styles.append(paragraphStyle(at: location, para))
            location = NSMaxRange(para)
        }
        return styles
    }

    /// The style, Done header, numbering and `:end` widget of the paragraph `para` starting at `location`.
    private func paragraphStyle(at location: Int, _ para: NSRange) -> ParagraphStyle {
        let style = ownedStorage.lineStyle(atParagraph: location)?.style
        let done = para.length > 0 && FoldParser.isDoneHeader(LineParser.parse(ownedStorage, paragraphRange: para), in: ownedStorage)
        var ends = false
        if para.length > 0 {
            ownedStorage.enumerateAttribute(.attachment, in: para, options: []) { value, _, stop in
                if let widget = value as? WidgetAttachment, widget.block.kind == .end { ends = true; stop.pointee = true }
            }
        }
        let numbering = style?.style == "numbered"
            ? NumberingOptions(start: (style?.numlist ?? NumlistOptions()).start.rawValue, format: style?.numlist?.format.map(Self.coreFormat))
            : nil
        return ParagraphStyle(location: UInt32(location), style: style?.style ?? "body", level: UInt32(max(0, style?.level ?? 0)),
                              done: done, numbering: numbering, endsLists: ends)
    }

    static func coreFormat(_ f: NumlistFormat) -> NumberFormat {
        NumberFormat(style: f.style.rawValue, punctuation: f.punctuation.rawValue, background: f.background, backgroundColor: f.backgroundColor.map(Int32.init))
    }

    /// Every numbered item, counted, from the core (`NumberedLists.evaluate`).
    func numberedItems() -> [Int: NumberedLists.Item] {
        syncCore()
        let ns = ownedStorage.string as NSString
        let trailing = ownedStorage.lastParagraphStart == ns.length ? paragraphStyle(at: ns.length, NSRange(location: ns.length, length: 0)) : nil
        let defaults = (0..<max(1, Settings.shared.numlistLevels.count)).map { Self.coreFormat(Settings.shared.numlistFormat(forIndent: $0)) }
        var items: [Int: NumberedLists.Item] = [:]
        for i in coreNote.numbering(defaults: defaults, trailing: trailing) {
            let f = i.format
            let format = NumlistFormat(style: NumlistFormat.Style(rawValue: f.style) ?? .numbers, punctuation: NumlistFormat.Punctuation(rawValue: f.punctuation) ?? .period,
                                       background: f.background, backgroundColor: f.backgroundColor.map(Int.init))
            items[Int(i.location)] = NumberedLists.Item(location: Int(i.location), indent: Int(i.indent), number: Int(i.number), head: Int(i.head),
                                                        format: format, label: i.label, canResume: i.canResume, continues: i.continues)
        }
        #if DEBUG
        let (options, ends) = NumberedLists.scan(ownedStorage)
        let swift = NumberedLists.evaluate(ownedStorage, items: options, ends: ends)
        func key(_ d: [Int: NumberedLists.Item]) -> [String] {
            d.values.sorted { $0.location < $1.location }.map { "\($0.location) \($0.indent) \($0.number) \($0.head) \($0.label) \($0.canResume) \($0.continues) \(Self.coreFormat($0.format))" }
        }
        if key(items) != key(swift) { Self.coreMismatches.append("numbered items \(key(items)) where Swift has \(key(swift))\n\(debugParagraphs)") }
        #endif
        return items
    }

    /// Mismatches between the core's answers and the Swift parsers', in a debug build (the checks fail on any).
    nonisolated(unsafe) static var coreMismatches: [String] = []

    /// What folding the paragraph at `para` hides, or nil when nothing's under it, from the core (`FoldParser.hiddenRange`).
    func hiddenRange(ofParagraph para: NSRange) -> NSRange? {
        syncCore()
        let hidden = coreNote.hiddenRange(location: UInt32(para.location)).map { NSRange(location: Int($0.location), length: Int($0.length)) }
        #if DEBUG
        let swift = FoldParser.hiddenRange(ofParagraph: para, in: ownedStorage)
        if hidden != swift { Self.coreMismatches.append("hidden range of \(para): \(String(describing: hidden)) where Swift has \(String(describing: swift))\n\(debugParagraphs)") }
        #endif
        return hidden
    }

    /// Every folded paragraph with something to hide, and what it hides, from the core (`FoldParser.sections`).
    var foldSections: [(paragraph: NSRange, hidden: NSRange)] {
        syncCore()
        let range = { (s: TextSpan) in NSRange(location: Int(s.location), length: Int(s.length)) }
        // The folded paragraphs: any of whose characters says so, as `FoldParser.sections` reads them.
        let ns = ownedStorage.string as NSString
        var folded: [UInt32] = []
        ownedStorage.enumerateAttribute(.stCollapsed, in: NSRange(location: 0, length: ownedStorage.length), options: []) { value, range, _ in
            guard value != nil else { return }
            for para in ns.paragraphs(in: range) where folded.last != UInt32(para.location) { folded.append(UInt32(para.location)) }
        }
        let sections = coreNote.foldSections(folded: folded).map { (paragraph: range($0.paragraph), hidden: range($0.hidden)) }
        #if DEBUG
        let swift = FoldParser.sections(in: ownedStorage)
        if sections.map(\.paragraph) != swift.map(\.paragraph) || sections.map(\.hidden) != swift.map(\.hidden) {
            Self.coreMismatches.append("fold sections \(sections) where Swift has \(swift)\n\(debugParagraphs)")
        }
        #endif
        return sections
    }

    /// Each paragraph as the storage has it, for mismatch reports: its text, style, folded, Done header, in code.
    var debugParagraphs: String {
        let ns = ownedStorage.string as NSString
        return ns.paragraphs().map { p in
            var folded = false
            ownedStorage.enumerateAttribute(.stCollapsed, in: p, options: []) { v, _, stop in if v != nil { folded = true; stop.pointee = true } }
            let code = ownedStorage.attribute(.stCodeBlock, at: p.location, effectiveRange: nil) != nil
            let style = ownedStorage.lineStyle(atParagraph: p.location)?.style
            return "    \(p) \(ns.substring(with: p).debugDescription) \(style?.style ?? "-")\(style?.level.map { "\($0)" } ?? "")\(folded ? " folded" : "")\(FoldParser.isDoneHeader(LineParser.parse(ownedStorage, paragraphRange: p), in: ownedStorage) ? " done" : "")\(code ? " code" : "")"
        }.joined(separator: "\n") + "\n    core styles \(coreNote.debugStyles())" + "\n    core text \(coreNote.text() == ownedStorage.string ? "same" : "differs: \(coreNote.text().debugDescription)")"
    }

    /// A run of consecutive quote lines, as `QuoteParser.Run` has it.
    struct QuoteRun {
        var lines: [LinePrefix]
        var base: Int
    }

    /// Every run of consecutive quote lines that touches `range`, whole, from the core (`QuoteParser.runs`).
    func quoteRuns(touching range: NSRange) -> [QuoteRun] {
        syncCore()
        let runs = coreNote.quoteRuns(location: UInt32(range.location), length: UInt32(range.length)).map { run in
            QuoteRun(lines: run.lines.map { LineParser.parse(ownedStorage, paragraphRange: NSRange(location: Int($0.paragraph.location), length: Int($0.paragraph.length))) },
                     base: Int(run.base))
        }
        #if DEBUG
        let storage = ownedStorage
        let swift = QuoteParser.runs(storage, touching: range, isCode: { storage.attribute(.stCodeBlock, at: $0, effectiveRange: nil) != nil })
        if runs.map({ $0.lines.map(\.paragraphRange) }) != swift.map({ $0.lines.map(\.paragraphRange) }) || runs.map(\.base) != swift.map(\.base) {
            Self.coreMismatches.append("quote runs touching \(range): \(runs.map { ($0.lines.map(\.paragraphRange), $0.base) }) where Swift has \(swift.map { ($0.lines.map(\.paragraphRange), $0.base) })\n\(debugParagraphs)")
        }
        #endif
        return runs
    }

    /// Every complete fenced code block in the note, from the core.
    var fencedBlocks: [NSRange] {
        syncCore()
        let blocks = coreNote.fencedBlocks().map { NSRange(location: Int($0.location), length: Int($0.length)) }
        #if DEBUG
        let swift = CodeParser.fencedBlocks(ownedStorage)
        if blocks != swift || coreNote.text() != ownedStorage.string {
            Self.coreMismatches.append("fenced blocks \(blocks) where Swift has \(swift)\(coreNote.text() != ownedStorage.string ? ", and the text differs: core \(coreNote.text().debugDescription), storage \(ownedStorage.string.debugDescription), pending \(ownedStorage.editedMask.rawValue) \(ownedStorage.editedRange) \(ownedStorage.changeInLength)" : "")")
        }
        #endif
        return blocks
    }
}
