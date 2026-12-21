import AppKit
import SticklerCore
import SticklerRust

extension NSAttributedString.Key {
    /// Persisted: the checklist item on this paragraph has a copy, with this id, in its group's
    /// Done section. Read at the item's marker; applied to the whole paragraph.
    static let stChecklistID = NSAttributedString.Key("app.stickler.checklistID")
    /// Transient: where the selection's ends were while checklists are tidied, so they can
    /// follow the lines they were on. Never saved, never left in the text.
    static let stSelectionMark = NSAttributedString.Key("app.stickler.selectionMark")
}


// MARK: - Done section header

/// The live state of a Done section's header.
final class DoneBlock: NSObject {
    /// How many checked items the section holds.
    var count = 0
    /// The pointer is over the header, so its menu button shows.
    var isHovered = false

    func duplicate() -> DoneBlock {
        let copy = DoneBlock()
        copy.count = count
        return copy
    }
}

/// The attachment behind a Done section's header line.
final class DoneAttachment: NSTextAttachment, BlockAttachment {
    let block: DoneBlock

    init(_ block: DoneBlock = DoneBlock()) {
        self.block = block
        super.init(data: nil, ofType: nil)
        attachmentCell = DoneCell(block: block)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }
}

/// Draws a Done section's header across its line: "Done" and how many items it holds, and,
/// while the pointer is over the section, a ⋯ menu button straight after them.
/// (Its collapse chevron is drawn in the margin, with the other chevrons.)
final class DoneCell: NSTextAttachmentCell {
    let block: DoneBlock

    init(block: DoneBlock) {
        self.block = block
        super.init(textCell: "")
    }

    required init(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    static func labelFont(for font: NSFont) -> NSFont {
        let size = (font.pointSize * 0.86).rounded()
        return NSFontManager.shared.convert(NSFont(descriptor: font.fontDescriptor, size: size) ?? font, toHaveTrait: .boldFontMask)
    }

    func label(_ font: NSFont) -> NSAttributedString {
        let s = NSMutableAttributedString(string: "Done", attributes: [
            .font: Self.labelFont(for: font), .foregroundColor: NSColor.secondaryLabelColor,
        ])
        if block.count > 0 {
            s.append(NSAttributedString(string: "  \(block.count)", attributes: [
                .font: NSFont(descriptor: font.fontDescriptor, size: (font.pointSize * 0.86).rounded()) ?? font,
                .foregroundColor: NSColor.tertiaryLabelColor,
            ]))
        }
        return s
    }

    func frame(for font: NSFont, lineWidth: CGFloat) -> NSRect {
        let height = ceil(font.ascender - font.descender)
        return NSRect(x: 0, y: font.descender.rounded(), width: max(60, lineWidth - 1), height: height)
    }

    /// The ⋯ button, just after the label, in a cell drawn at `cellFrame`.
    func menuRect(inCell cellFrame: NSRect, font: NSFont) -> NSRect {
        let side = (font.pointSize * 1.3).rounded()
        let x = cellFrame.minX + ceil(label(font).size().width) + (font.pointSize * 0.35).rounded()
        return NSRect(x: x, y: (Self.labelCenterY(inCell: cellFrame, font: font) - side / 2).rounded(), width: side, height: side)
    }

    /// The label's baseline, in a cell drawn at `cellFrame`: the line's own.
    static func baseline(inCell cellFrame: NSRect, font: NSFont) -> CGFloat {
        cellFrame.minY + (cellFrame.height - ceil(font.ascender - font.descender)) / 2 + font.ascender
    }

    /// Halfway up the label's capitals, for lining things up with it.
    static func labelCenterY(inCell cellFrame: NSRect, font: NSFont) -> CGFloat {
        baseline(inCell: cellFrame, font: font) - labelFont(for: font).capHeight / 2
    }

    override func cellFrame(for textContainer: NSTextContainer, proposedLineFragment lineFrag: NSRect,
                            glyphPosition position: NSPoint, characterIndex charIndex: Int) -> NSRect {
        let font = WidgetCell.font(at: charIndex, in: textContainer.layoutManager)
        var available = lineFrag.width
        if let storage = textContainer.layoutManager?.textStorage, charIndex < storage.length,
           let paragraph = storage.attribute(.paragraphStyle, at: charIndex, effectiveRange: nil) as? NSParagraphStyle {
            available -= max(paragraph.headIndent, paragraph.firstLineHeadIndent)
            if paragraph.tailIndent < 0 { available += paragraph.tailIndent }
        }
        return frame(for: font, lineWidth: available)
    }

    override func cellSize() -> NSSize { frame(for: .systemFont(ofSize: NSFont.systemFontSize), lineWidth: 300).size }

    override func cellBaselineOffset() -> NSPoint {
        NSPoint(x: 0, y: frame(for: .systemFont(ofSize: NSFont.systemFontSize), lineWidth: 300).minY)
    }

    override func wantsToTrackMouse() -> Bool { false }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?) {
        draw(cellFrame, font: .systemFont(ofSize: NSFont.systemFontSize))
    }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?, characterIndex charIndex: Int,
                       layoutManager: NSLayoutManager) {
        draw(cellFrame, font: WidgetCell.font(at: charIndex, in: layoutManager))
    }

    private func draw(_ rect: NSRect, font: NSFont) {
        let text = label(font)
        // The label sits on the line's baseline, like the text around it.
        let baseline = Self.baseline(inCell: rect, font: font)
        text.draw(at: NSPoint(x: rect.minX, y: baseline - Self.labelFont(for: font).ascender))
        guard block.isHovered else { return }
        let menu = menuRect(inCell: rect, font: font)
        let dot = max(2, (font.pointSize * 0.16).rounded())
        let gap = dot * 1.6
        NSColor.secondaryLabelColor.setFill()
        for i in -1...1 {
            let x = menu.midX + CGFloat(i) * (dot + gap) - dot / 2
            NSBezierPath(ovalIn: NSRect(x: x, y: menu.midY - dot / 2, width: dot, height: dot)).fill()
        }
    }
}

// MARK: - Copies of unchecked items

/// A copy, in a Done section, of an unchecked item some of whose items have been checked. It
/// shows the item's text (kept up to date as the item changes) without holding it.
final class CopyBlock: NSObject {
    let id: String
    /// The item's text, with only its bold, italic and highlight flags.
    var source: NSAttributedString

    init(id: String, source: NSAttributedString) {
        self.id = id
        self.source = source
    }

    func duplicate(id newID: String? = nil) -> CopyBlock {
        CopyBlock(id: newID ?? id, source: source)
    }
}

final class CopyAttachment: NSTextAttachment, BlockAttachment {
    let block: CopyBlock

    init(_ block: CopyBlock) {
        self.block = block
        super.init(data: nil, ofType: nil)
        attachmentCell = CopyCell(block: block)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }
}

/// Draws a copy's text, faded like a checked item's, wrapping onto more lines as its item does.
final class CopyCell: NSTextAttachmentCell {
    let block: CopyBlock

    init(block: CopyBlock) {
        self.block = block
        super.init(textCell: "")
    }

    required init(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func display(_ font: NSFont) -> NSAttributedString {
        let out = NSMutableAttributedString(string: block.source.string)
        let all = NSRange(location: 0, length: out.length)
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = .byWordWrapping
        out.addAttributes([.font: font, .foregroundColor: Theme.checkedText, .paragraphStyle: paragraph], range: all)
        block.source.enumerateAttributes(in: NSRange(location: 0, length: block.source.length), options: []) { attrs, range, _ in
            var traits: NSFontTraitMask = []
            if attrs[.stBold] != nil { traits.insert(.boldFontMask) }
            if attrs[.stItalic] != nil { traits.insert(.italicFontMask) }
            if !traits.isEmpty { out.addAttribute(.font, value: NSFontManager.shared.convert(font, toHaveTrait: traits), range: range) }
        }
        return out
    }

    func frame(for font: NSFont, width available: CGFloat) -> NSRect {
        let text = display(font)
        let lineHeight = ceil(font.ascender - font.descender)
        let width = max(4, available)
        let bounds = text.boundingRect(with: NSSize(width: width, height: .greatestFiniteMagnitude),
                                       options: [.usesLineFragmentOrigin, .usesFontLeading])
        let height = max(lineHeight, ceil(bounds.height))
        // The first line sits on the baseline, like the item's own text; any more hang below.
        return NSRect(x: 0, y: (font.descender - (height - lineHeight)).rounded(),
                      width: max(1, min(width, ceil(bounds.width) + 1)), height: height)
    }

    override func cellFrame(for textContainer: NSTextContainer, proposedLineFragment lineFrag: NSRect,
                            glyphPosition position: NSPoint, characterIndex charIndex: Int) -> NSRect {
        let font = WidgetCell.font(at: charIndex, in: textContainer.layoutManager)
        return frame(for: font, width: lineFrag.width - position.x - textContainer.lineFragmentPadding - 1)
    }

    override func cellSize() -> NSSize { frame(for: .systemFont(ofSize: NSFont.systemFontSize), width: 300).size }

    override func cellBaselineOffset() -> NSPoint {
        NSPoint(x: 0, y: frame(for: .systemFont(ofSize: NSFont.systemFontSize), width: 300).minY)
    }

    override func wantsToTrackMouse() -> Bool { false }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?) {
        display(.systemFont(ofSize: NSFont.systemFontSize)).draw(with: cellFrame, options: [.usesLineFragmentOrigin, .usesFontLeading])
    }

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?, characterIndex charIndex: Int,
                       layoutManager: NSLayoutManager) {
        let font = WidgetCell.font(at: charIndex, in: layoutManager)
        display(font).draw(with: cellFrame, options: [.usesLineFragmentOrigin, .usesFontLeading])
    }
}

// MARK: - Groups

/// Smart checklists: consecutive checklist lines form a group, and checked items move to a
/// Done section at its end. The Done section is ordinary text (a header line, then the checked
/// items), kept in order by `normalized`, which runs after every edit.
enum SmartChecklists {
    /// One line of the text, as smart checklists see it.
    struct Line {
        var range: NSRange
        var prefix: LinePrefix
        var isHeader: Bool
        var copyID: String?
        var inCode: Bool
        var isBlank: Bool

        var indent: Int { prefix.indent }
        var isCheckbox: Bool { prefix.marker?.isCheckbox == true }
    }

    /// A run of checklist lines: lines `lines` of the text, the shallowest at `base`.
    struct Group {
        var lines: Range<Int>
        var base: Int
    }

    static func lines(in s: NSAttributedString, code known: [NSRange]? = nil) -> [Line] {
        let ns = s.string as NSString
        let code = known ?? s.coreNote.fencedRanges
        var lines: [Line] = []
        for para in ns.paragraphs() {
            let prefix = LineParser.parse(s, paragraphRange: para)
            let content = prefix.contentRange
            let first = content.length > 0 ? s.attribute(.attachment, at: content.location, effectiveRange: nil) : nil
            let isHeader = prefix.marker == nil && content.length == 1 && first is DoneAttachment
            let copyID = prefix.marker?.isCheckbox == true ? (first as? CopyAttachment)?.block.id : nil
            let blank = prefix.marker == nil && !isHeader
                && ns.substring(with: content).trimmingCharacters(in: .whitespaces).isEmpty
            lines.append(Line(range: para, prefix: prefix, isHeader: isHeader, copyID: copyID,
                              inCode: code.contains { NSLocationInRange(para.location, $0) }, isBlank: blank))
        }
        return lines
    }

    /// The checklist groups: each starts at a checklist line or a Done header, and takes in the
    /// checklist lines and headers after it that are indented at least as deep, and the lines
    /// nested deeper under them. A blank line, or any other line as shallow, ends it.
    static func groups(_ lines: [Line]) -> [Group] {
        var groups: [Group] = []
        var i = 0
        while i < lines.count {
            let first = lines[i]
            guard !first.inCode, first.isCheckbox || first.isHeader else { i += 1; continue }
            let base = first.indent
            var j = i + 1
            while j < lines.count {
                let line = lines[j]
                if line.inCode || line.isBlank { break }
                if line.isCheckbox || line.isHeader {
                    guard line.indent >= base else { break }
                } else if line.indent <= base {
                    break
                }
                j += 1
            }
            groups.append(Group(lines: i..<j, base: base))
            i = j
        }
        return groups
    }

    /// A Done section: from its header to the end of its group.
    struct DoneSection {
        var header: Int
        var range: NSRange
    }

    static func doneSections(in s: NSAttributedString) -> [DoneSection] {
        let lines = lines(in: s)
        return groups(lines).compactMap { group in
            guard let h = group.lines.first(where: { lines[$0].isHeader }) else { return nil }
            let start = lines[h].range.location
            return DoneSection(header: start, range: NSRange(location: start, length: NSMaxRange(lines[group.lines.upperBound - 1].range) - start))
        }
    }

    // MARK: Lines as text

    static let persistedKeys: [NSAttributedString.Key] = [.stBold, .stItalic, .stHighlight]

    /// An item's text as a copy shows it: only bold, italic and highlights, with chips, tags
    /// and date stamps written out.
    static func copySource(_ s: NSAttributedString) -> NSAttributedString {
        let out = NSMutableAttributedString()
        s.enumerateAttributes(in: NSRange(location: 0, length: s.length), options: []) { attrs, range, _ in
            var kept: [NSAttributedString.Key: Any] = [:]
            for key in persistedKeys { if let v = attrs[key] { kept[key] = v } }
            var text = (s.string as NSString).substring(with: range)
            if let attachment = attrs[.attachment] {
                let one: String
                switch attachment {
                case let chip as LinkChipAttachment: one = chip.chip.displayTitle
                case let tag as TagAttachment: one = tag.text
                case let stamp as StampAttachment: one = stamp.block.noteStamp(at: 0).displayText
                default: one = ""
                }
                text = String(repeating: one, count: range.length)
            }
            out.append(NSAttributedString(string: text, attributes: kept))
        }
        return out
    }

    /// The attributes a line made here takes: those of `line`'s marker, less what belongs to
    /// one paragraph or one stretch of text only.
    static func lineAttributes(_ line: NSAttributedString, at index: Int) -> [NSAttributedString.Key: Any] {
        guard line.length > 0 else { return [:] }
        var attrs = line.attributes(at: min(max(0, index), line.length - 1), effectiveRange: nil)
        for key in [NSAttributedString.Key.stChecklistID, .stCollapsed, .stFolded, .stAnchor, .stBold, .stItalic,
                    .stHighlight, .attachment, .stSelectionMark, .stLineMarker, .kern, .stAutoCloser] {
            attrs[key] = nil
        }
        return attrs
    }

    /// The id of the item on the line `prefix`, from the first of its characters (marker or
    /// text, not its line break) that has one: pasting and typing rewrite markers.
    static func itemID(in s: NSAttributedString, _ prefix: LinePrefix) -> String? {
        let range = NSRange(location: prefix.markerLocation, length: max(0, prefix.contentEnd - prefix.markerLocation))
        guard range.length > 0, NSMaxRange(range) <= s.length else { return nil }
        var found: String?
        s.enumerateAttribute(.stChecklistID, in: range, options: []) { value, _, stop in
            if let id = value as? String { found = id; stop.pointee = true }
        }
        return found
    }

    static func newID() -> String { String(UUID().uuidString.prefix(8)).lowercased() }

    // MARK: Saving

    /// The marks to save for `s` (as it's saved, with tags written out).
    static func marks(in s: NSAttributedString) -> [ChecklistMark] {
        var marks: [ChecklistMark] = []
        let all = NSRange(location: 0, length: s.length)
        s.enumerateAttribute(.attachment, in: all, options: []) { value, range, _ in
            if value is DoneAttachment {
                for i in 0..<range.length { marks.append(ChecklistMark(location: range.location + i, kind: .done)) }
            } else if let block = (value as? CopyAttachment)?.block {
                for i in 0..<range.length {
                    marks.append(ChecklistMark(location: range.location + i, kind: .copy, id: block.id, text: block.source.string))
                }
            }
        }
        for line in lines(in: s) where line.isCheckbox && line.copyID == nil {
            if let id = itemID(in: s, line.prefix) { marks.append(ChecklistMark(location: line.range.location, kind: .item, id: id)) }
        }
        return marks.sorted { $0.location < $1.location }
    }

    /// Puts saved marks back into `s`.
    static func apply(_ marks: [ChecklistMark], to s: NSMutableAttributedString) {
        guard !marks.isEmpty else { return }
        let ns = s.string as NSString
        for mark in marks where mark.location >= 0 && mark.location < ns.length {
            switch mark.kind {
            case .done:
                guard ns.character(at: mark.location) == 0xFFFC else { continue }
                s.addAttribute(.attachment, value: DoneAttachment(), range: NSRange(location: mark.location, length: 1))
            case .copy:
                guard ns.character(at: mark.location) == 0xFFFC, let id = mark.id else { continue }
                s.addAttribute(.attachment, value: CopyAttachment(CopyBlock(id: id, source: NSAttributedString(string: mark.text ?? ""))),
                               range: NSRange(location: mark.location, length: 1))
            case .item:
                guard let id = mark.id else { continue }
                let para = ns.paragraphRange(for: NSRange(location: mark.location, length: 0))
                if para.location == mark.location { s.addAttribute(.stChecklistID, value: id, range: para) }
            }
        }
        refreshCopies(in: s)
    }

    /// Brings each copy's text up to date with its item. Returns the copies that changed.
    @discardableResult
    static func refreshCopies(in s: NSAttributedString) -> [Int] {
        var copies: [(Int, CopyBlock)] = []
        s.enumerateAttribute(.attachment, in: NSRange(location: 0, length: s.length), options: []) { value, range, _ in
            if let block = (value as? CopyAttachment)?.block { copies.append((range.location, block)) }
        }
        guard !copies.isEmpty else { return [] }
        var items: [String: NSRange] = [:]
        for line in lines(in: s) where line.isCheckbox && line.copyID == nil {
            if let id = itemID(in: s, line.prefix), items[id] == nil {
                items[id] = line.prefix.contentRange
            }
        }
        var changed: [Int] = []
        for (location, block) in copies {
            guard let range = items[block.id] else { continue }
            let source = copySource(s.attributedSubstring(from: range))
            if !source.isEqual(to: block.source) {
                block.source = source
                changed.append(location)
            }
        }
        return changed
    }

    /// Each copy with fresh ids, so a pasted group's copies never stand for the items they were
    /// copied from. Items and their copies keep belonging together.
    static func renewingIDs(_ s: NSMutableAttributedString) {
        var renamed: [String: String] = [:]
        func renamedID(_ id: String) -> String {
            if let new = renamed[id] { return new }
            let new = newID()
            renamed[id] = new
            return new
        }
        let all = NSRange(location: 0, length: s.length)
        var ids: [(NSRange, String)] = []
        s.enumerateAttribute(.stChecklistID, in: all, options: []) { value, range, _ in
            if let id = value as? String { ids.append((range, id)) }
        }
        for (range, id) in ids { s.addAttribute(.stChecklistID, value: renamedID(id), range: range) }
        var copies: [(NSRange, CopyBlock)] = []
        s.enumerateAttribute(.attachment, in: all, options: []) { value, range, _ in
            if let block = (value as? CopyAttachment)?.block { copies.append((range, block)) }
        }
        for (range, block) in copies {
            s.addAttribute(.attachment, value: CopyAttachment(block.duplicate(id: renamedID(block.id))), range: range)
        }
    }

    /// For other apps: each Done header as the word "Done", and each copy as its item's text.
    static func flattening(_ s: NSAttributedString) -> NSAttributedString {
        var found: [(Int, NSAttributedString)] = []
        s.enumerateAttribute(.attachment, in: NSRange(location: 0, length: s.length), options: []) { value, range, _ in
            if value is DoneAttachment {
                found.append((range.location, NSAttributedString(string: "Done")))
            } else if let block = (value as? CopyAttachment)?.block {
                found.append((range.location, block.source))
            }
        }
        guard !found.isEmpty else { return s }
        let out = NSMutableAttributedString(attributedString: s)
        for (location, text) in found.reversed() {
            var attrs = out.attributes(at: location, effectiveRange: nil)
            attrs[.attachment] = nil
            let piece = NSMutableAttributedString(string: text.string, attributes: attrs)
            text.enumerateAttributes(in: NSRange(location: 0, length: text.length), options: []) { kept, range, _ in
                piece.addAttributes(kept, range: range)
            }
            out.replaceCharacters(in: NSRange(location: location, length: 1), with: piece)
        }
        return out
    }
}
