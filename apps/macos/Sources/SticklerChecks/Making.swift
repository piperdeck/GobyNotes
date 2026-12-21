import AppKit
@testable import SticklerCore
@testable import SticklerKit

extension NoteDocument {
    // For checks, which write notes as text.

    /// Turns lines that spell a widget (`:sum`, `:count ↑`…, or a Markdown rule like `---`) back
    /// into widgets, e.g. in pasted text. Lines in code blocks stay as they are.
    static func makeWidgets(in s: NSMutableAttributedString) {
        let ns = s.string as NSString
        var found: [(NSRange, NoteWidget.Kind, NoteWidget.Direction)] = []
        let code = s.coreNote.fencedRanges
        for para in ns.paragraphs() {
            let prefix = LineParser.parse(s, paragraphRange: para)
            if prefix.marker == nil, !code.contains(where: { NSLocationInRange(para.location, $0) }),
               let (kind, direction) = NoteWidget.parse(ns.substring(with: prefix.contentRange)),
               kind != .numlist {
                found.append((NSRange(location: para.location, length: prefix.contentEnd - para.location), kind, direction))
            }
        }
        for (range, kind, direction) in found.reversed() {
            let attrs = s.attributes(at: range.location, effectiveRange: nil)
            s.replaceCharacters(in: range, with: WidgetAttachment.string(for: WidgetBlock(kind: kind, direction: direction),
                                                                         attributes: attrs))
        }
    }
}

extension TableContent {
    /// The table a Markdown one is pasted as.
    @MainActor static func parseMarkdown(_ lines: [String]) -> TableContent? {
        let pasted = NSMutableAttributedString(string: lines.joined(separator: "\n"))
        NoteDocument.makeChips(in: pasted)
        NoteDocument.makeStamps(in: pasted)
        return NoteDocument.tables(in: Editor().view.imported(pasted, firstLine: .convert)).first?.content
    }
}
