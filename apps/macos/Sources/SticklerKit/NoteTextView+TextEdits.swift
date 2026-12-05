import AppKit
import SticklerCore

/// Text edits: typing (or deleting, or a correction) inside one line's text, which can't change
/// how the note is put together. What's a list, a heading, a quote or code, what's collapsible
/// and what collapsing hides, Done sections, numbered items and how checklists are ordered all
/// follow from the start of each line, so an edit that leaves its line's start (its `LineShape`)
/// as it was leaves them as they were too. After one, only the edited line is restyled, and only
/// what its text can change is worked out again (see `flushRestyle`), rather than going over
/// the whole note on every keystroke. Anything else is a structural edit, which works everything
/// out again, as every edit used to.
extension NoteTextView {
    /// What decides a line's part in how the note is put together.
    struct LineShape: Equatable {
        var indent: Int
        var marker: Marker?
        var headingMarks: Int?
        var isFence: Bool
        var isEmpty: Bool
        /// Nothing but spaces: a blank line ends a checklist group.
        var isBlank: Bool
    }

    func lineShape(ofParagraphAt location: Int) -> LineShape {
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: location)
        return LineShape(indent: prefix.indent, marker: prefix.marker, headingMarks: HeadingParser.marksRange(ns, prefix)?.length,
                         isFence: CodeParser.isFence(ns, prefix), isEmpty: prefix.isContentEmpty,
                         isBlank: ns.substring(with: prefix.contentRange).trimmingCharacters(in: .whitespaces).isEmpty)
    }

    /// Notes the edit `shouldChangeText` is letting through, if it may be a text edit: one range,
    /// within one line's text, adding or taking away no line breaks or objects (chips, images,
    /// widgets), in a line that isn't a numbered item, code, collapsed or hidden.
    func proposeTextEdit(_ ranges: [NSRange], _ strings: [String]?) {
        proposedTextEdit = nil
        guard ranges.count == 1, let strings, strings.count == 1, !isChangingHistory, !isApplyingChange else { return }
        let range = ranges[0], replacement = strings[0] as NSString
        guard NSMaxRange(range) <= ns.length, !Self.breaksStructure(replacement),
              !Self.breaksStructure(ns.substring(with: range) as NSString) else { return }
        let paragraph = ns.paragraphRange(for: range)
        let prefix = LineParser.parse(ownedStorage, paragraphRange: paragraph)
        guard range.location >= prefix.contentStart, NSMaxRange(range) <= prefix.contentEnd, prefix.marker != .numbered else { return }
        var special = false
        ownedStorage.enumerateAttributes(in: paragraph, options: []) { attrs, _, stop in
            if attrs[.stCodeBlock] != nil || attrs[.stCollapsed] != nil || attrs[.stFolded] != nil { special = true; stop.pointee = true }
        }
        guard !special else { return }
        proposedTextEdit = ProposedTextEdit(range: range, length: replacement.length, paragraph: paragraph,
                                            shape: lineShape(ofParagraphAt: paragraph.location))
    }

    /// Line breaks and objects make or move lines, so text with them in can't be a text edit.
    private static func breaksStructure(_ s: NSString) -> Bool {
        for i in 0..<s.length {
            let c = s.character(at: i)
            if LineParser.isNewline(c) || c == 0xFFFC || c == 0x85 { return true }
        }
        return false
    }

    /// Whether the edit that just happened is the text edit proposed for it, and so whether
    /// it's one (its line's shape is checked once it's been made, in `flushRestyle`).
    func confirmTextEdit(editedRange: NSRange, delta: Int) -> PendingTextEdit? {
        defer { proposedTextEdit = nil }
        guard let proposed = proposedTextEdit, delta == proposed.length - proposed.range.length,
              editedRange.location >= proposed.paragraph.location,
              NSMaxRange(editedRange) <= NSMaxRange(proposed.paragraph) + delta else { return nil }
        return PendingTextEdit(paragraph: proposed.paragraph.location, shape: proposed.shape)
    }

    /// The paragraph a waiting text edit was made in, if its shape is still what it was.
    func settledTextEdit(_ edit: PendingTextEdit?) -> NSRange? {
        guard let edit, edit.paragraph <= ns.length else { return nil }
        let paragraph = ns.paragraphRange(for: NSRange(location: edit.paragraph, length: 0))
        guard paragraph.location == edit.paragraph, lineShape(ofParagraphAt: edit.paragraph) == edit.shape,
              !CodeParser.isFence(ns, LineParser.parse(ownedStorage, paragraphRange: paragraph)) else { return nil }
        return paragraph
    }

    /// The note's Done sections, worked out again only after an edit that can change them.
    var doneSections: [SmartChecklists.DoneSection] {
        if let cached = doneSectionsCache { return cached }
        let found = SmartChecklists.doneSections(in: ownedStorage)
        doneSectionsCache = found
        return found
    }

    /// After a text edit at `location`, what's after it moves along by `delta`.
    func shiftForTextEdit(at location: Int, by delta: Int) {
        doneSectionsCache = doneSectionsCache?.map { section in
            guard section.header >= location else { return section }
            return SmartChecklists.DoneSection(header: section.header + delta,
                                               range: NSRange(location: section.range.location + delta, length: section.range.length))
        }
        headingCache = headingCache?.map { heading in
            var heading = heading
            if heading.location > location { heading.location += delta }
            return heading
        }
    }

    func paragraph(_ paragraph: NSRange, has key: NSAttributedString.Key) -> Bool {
        var found = false
        ownedStorage.enumerateAttribute(key, in: paragraph, options: []) { value, _, stop in
            if value != nil { found = true; stop.pointee = true }
        }
        return found
    }
}

struct ProposedTextEdit {
    var range: NSRange
    /// The replacement's length.
    var length: Int
    var paragraph: NSRange
    var shape: NoteTextView.LineShape
}

struct PendingTextEdit {
    /// Where the edited paragraph starts.
    var paragraph: Int
    var shape: NoteTextView.LineShape
}
