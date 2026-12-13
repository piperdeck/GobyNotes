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
            let style = ownedStorage.lineStyle(atParagraph: location)?.style
            let done = FoldParser.isDoneHeader(LineParser.parse(ownedStorage, paragraphRange: para), in: ownedStorage)
            styles.append(ParagraphStyle(location: UInt32(location), style: style?.style ?? "body", level: UInt32(max(0, style?.level ?? 0)), done: done))
            location = NSMaxRange(para)
        }
        return styles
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
