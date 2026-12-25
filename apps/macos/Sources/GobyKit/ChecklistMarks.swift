import AppKit
import GobyCore

/// A Done section's header, or an item's copy in one, from before checklist widgets. The library makes such sections
/// widgets in every note that can be edited; in one that's only shared to be read, this is what stands for them.
final class ChecklistMarkAttachment: NSTextAttachment, BlockAttachment {
    let block: ChecklistMark

    init(_ block: ChecklistMark) {
        self.block = block
        super.init(data: nil, ofType: nil)
        attachmentCell = ChecklistMarkCell(textCell: text)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// "Done", or the item's text as it was last seen.
    var text: String { block.kind == .done ? "Done" : block.text ?? "" }
}

/// Draws the mark's text, faded like a checked item's, wrapping onto more lines as an item does.
final class ChecklistMarkCell: NSTextAttachmentCell {
    private func display(_ font: NSFont) -> NSAttributedString {
        NSAttributedString(string: stringValue, attributes: [.font: font, .foregroundColor: Theme.checkedText])
    }

    private func frame(for font: NSFont, width available: CGFloat) -> NSRect {
        let lineHeight = ceil(font.ascender - font.descender)
        let width = max(4, available)
        let bounds = display(font).boundingRect(with: NSSize(width: width, height: .greatestFiniteMagnitude),
                                                options: [.usesLineFragmentOrigin, .usesFontLeading])
        let height = max(lineHeight, ceil(bounds.height))
        // The first line sits on the baseline, like text; any more hang below.
        return NSRect(x: 0, y: (font.descender - (height - lineHeight)).rounded(), width: max(1, min(width, ceil(bounds.width) + 1)), height: height)
    }

    override func cellFrame(for textContainer: NSTextContainer, proposedLineFragment lineFrag: NSRect,
                            glyphPosition position: NSPoint, characterIndex charIndex: Int) -> NSRect {
        frame(for: WidgetCell.font(at: charIndex, in: textContainer.layoutManager), width: lineFrag.width - position.x - textContainer.lineFragmentPadding - 1)
    }

    override func wantsToTrackMouse() -> Bool { false }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?, characterIndex charIndex: Int, layoutManager: NSLayoutManager) {
        display(WidgetCell.font(at: charIndex, in: layoutManager)).draw(with: cellFrame, options: [.usesLineFragmentOrigin, .usesFontLeading])
    }
}

extension NoteDocument {
    static func checklistMarks(in s: NSAttributedString) -> [ChecklistMark] {
        s.attachments(ChecklistMarkAttachment.self).map { var mark = $0.attachment.block; mark.location = $0.location; return mark }
    }

    static func apply(_ marks: [ChecklistMark], to s: NSMutableAttributedString) {
        let ns = s.string as NSString
        for mark in marks where mark.kind != .item && mark.location >= 0 && mark.location < ns.length && ns.character(at: mark.location) == 0xFFFC {
            s.addAttribute(.attachment, value: ChecklistMarkAttachment(mark), range: NSRange(location: mark.location, length: 1))
        }
    }

    /// For other apps: each mark as its text.
    static func flatteningChecklistMarks(_ s: NSAttributedString) -> NSAttributedString {
        let found = s.attachments(ChecklistMarkAttachment.self)
        guard !found.isEmpty else { return s }
        let out = NSMutableAttributedString(attributedString: s)
        for (location, mark) in found.reversed() {
            var attrs = out.attributes(at: location, effectiveRange: nil)
            attrs[.attachment] = nil
            out.replaceCharacters(in: NSRange(location: location, length: 1), with: NSAttributedString(string: mark.text, attributes: attrs))
        }
        return out
    }
}
