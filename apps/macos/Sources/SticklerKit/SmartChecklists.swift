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

    // MARK: Trees of lines

    /// One line of a group and the lines nested under it.
    final class Node {
        var line: NSMutableAttributedString
        var children: [Node] = []

        init(_ line: NSMutableAttributedString) { self.line = line }

        var prefix: LinePrefix {
            LineParser.parse(line, paragraphRange: NSRange(location: 0, length: line.length))
        }
        var indent: Int { prefix.indent }
        var isCheckbox: Bool { prefix.marker?.isCheckbox == true }
        var isChecked: Bool { prefix.marker == .checked }
        var copyBlock: CopyBlock? {
            let p = prefix
            guard p.marker?.isCheckbox == true, p.contentRange.length > 0 else { return nil }
            return (line.attribute(.attachment, at: p.contentStart, effectiveRange: nil) as? CopyAttachment)?.block
        }
        var copyID: String? { copyBlock?.id }
        var isCopy: Bool { copyBlock != nil }
        var isHeader: Bool {
            let p = prefix
            return p.marker == nil && p.contentRange.length == 1
                && line.attribute(.attachment, at: p.contentStart, effectiveRange: nil) is DoneAttachment
        }

        var itemID: String? {
            get { SmartChecklists.itemID(in: line, prefix) }
            set {
                let all = NSRange(location: 0, length: line.length)
                if let newValue { line.addAttribute(.stChecklistID, value: newValue, range: all) }
                else { line.removeAttribute(.stChecklistID, range: all) }
            }
        }

        var all: [Node] { [self] + children.flatMap(\.all) }

        func setChecked(_ checked: Bool) {
            let p = prefix
            guard p.marker?.isCheckbox == true, p.marker != (checked ? .checked : .unchecked) else { return }
            line.addAttribute(.stLineStyle, value: LineStyleValue.marker(checked ? .checked : .unchecked),
                              range: NSRange(location: 0, length: line.length))
        }

        /// Moves the line and everything under it so the line is `indent` deep.
        func reindent(to indent: Int) {
            let delta = indent - self.indent
            guard delta != 0 else { return }
            for node in all { node.setIndent(node.indent + delta) }
        }

        private func setIndent(_ indent: Int) {
            let old = self.indent
            let new = min(max(0, indent), LineParser.maxIndent)
            guard new != old else { return }
            let attrs = SmartChecklists.lineAttributes(line, at: old)
            line.replaceCharacters(in: NSRange(location: 0, length: old),
                                   with: NSAttributedString(string: String(repeating: "\t", count: new), attributes: attrs))
        }
    }

    static func forest(_ lines: [NSMutableAttributedString]) -> [Node] {
        var roots: [Node] = []
        var stack: [Node] = []
        for line in lines {
            let node = Node(line)
            while let top = stack.last, top.indent >= node.indent { stack.removeLast() }
            if let parent = stack.last { parent.children.append(node) } else { roots.append(node) }
            stack.append(node)
        }
        return roots
    }

    /// A copy line of `item`, `indent` deep.
    static func copyLine(of item: Node, id: String, indent: Int) -> NSMutableAttributedString {
        let p = item.prefix
        var attrs = lineAttributes(item.line, at: p.markerLocation)
        attrs[.stLineStyle] = LineStyleValue.marker(.unchecked)
        let s = NSMutableAttributedString(string: String(repeating: "\t", count: indent), attributes: attrs)
        s.append(CopyAttachment.string(for: CopyBlock(id: id, source: copySource(item.line.attributedSubstring(from: p.contentRange))),
                                       attributes: attrs))
        s.append(NSAttributedString(string: "\n", attributes: attrs))
        return s
    }

    /// A copy made into an item of its own again, with the text it last showed.
    static func itemLine(fromCopy node: Node, checked: Bool) -> NSMutableAttributedString {
        let p = node.prefix
        var attrs = lineAttributes(node.line, at: p.markerLocation)
        attrs[.stLineStyle] = LineStyleValue.marker(checked ? .checked : .unchecked)
        let s = NSMutableAttributedString(string: String(repeating: "\t", count: p.indent), attributes: attrs)
        if let source = node.copyBlock?.source {
            let text = NSMutableAttributedString(string: source.string, attributes: attrs)
            source.enumerateAttributes(in: NSRange(location: 0, length: source.length), options: []) { kept, range, _ in
                text.addAttributes(kept, range: range)
            }
            s.append(text)
        }
        s.append(NSAttributedString(string: "\n", attributes: attrs))
        return s
    }

    static func headerLine(indent: Int, attributes attrs: [NSAttributedString.Key: Any]) -> NSMutableAttributedString {
        let s = NSMutableAttributedString(string: String(repeating: "\t", count: indent), attributes: attrs)
        s.append(DoneAttachment.string(for: DoneBlock(), attributes: attrs))
        s.append(NSAttributedString(string: "\n", attributes: attrs))
        // A new Done section starts collapsed.
        s.addAttribute(.stCollapsed, value: true, range: NSRange(location: 0, length: s.length))
        s.addAttribute(.stLineStyle, value: LineStyleValue.body, range: NSRange(location: 0, length: s.length))
        return s
    }

    // MARK: Tidying a group

    /// One group being put in order: its unchecked items (`active`) and its Done section (`done`).
    final class Work {
        var active: [Node]
        var done: [Node]
        var header: NSMutableAttributedString?
        var base: Int
        let template: [NSAttributedString.Key: Any]

        init(lines: [NSMutableAttributedString], base: Int) {
            var activeLines: [NSMutableAttributedString] = []
            var doneLines: [NSMutableAttributedString] = []
            var header: NSMutableAttributedString?
            for line in lines {
                if Node(line).isHeader {
                    // Two Done sections in one group (two groups that have met) become one.
                    if header == nil { header = line }
                } else if header == nil {
                    activeLines.append(line)
                } else {
                    doneLines.append(line)
                }
            }
            self.header = header
            self.base = activeLines.first.map { Node($0).indent } ?? header.map { Node($0).indent } ?? base
            active = SmartChecklists.forest(activeLines)
            done = SmartChecklists.forest(doneLines)
            template = SmartChecklists.lineAttributes(lines[0], at: Node(lines[0]).indent)
        }

        func activeItem(_ id: String) -> Node? { active.flatMap(\.all).first { $0.itemID == id && !$0.isCopy } }

        func append(_ node: Node, under parent: Node?, inDone: Bool) {
            node.reindent(to: parent.map { $0.indent + 1 } ?? base)
            if let parent { parent.children.append(node) } else if inDone { done.append(node) } else { active.append(node) }
        }

        @discardableResult
        static func remove(_ node: Node, from list: inout [Node]) -> Bool {
            if let i = list.firstIndex(where: { $0 === node }) { list.remove(at: i); return true }
            for parent in list where remove(node, from: &parent.children) { return true }
            return false
        }

        func run(checkingCopies: Set<String>) {
            // A copy anywhere but a Done section is just an item.
            for node in active.flatMap(\.all) where node.isCopy {
                node.line = SmartChecklists.itemLine(fromCopy: node, checked: false)
            }
            for id in checkingCopies { checkCopy(id) }
            bringOutUnchecked(&done, path: [])
            // A copy whose item has gone becomes a checked item of its own.
            for node in done.flatMap(\.all) where node.isCopy && activeItem(node.copyID!) == nil {
                node.line = SmartChecklists.itemLine(fromCopy: node, checked: true)
            }
            putAwayChecked(&active, path: [])
            Self.mergeCopies(&done)
            Self.dropEmptyCopies(&done)
            for node in done { node.reindent(to: base) }
            // Items keep an id only while they have a copy.
            let copied = Set(done.flatMap(\.all).compactMap(\.copyID))
            for node in active.flatMap(\.all) where node.itemID.map({ !copied.contains($0) }) ?? false { node.itemID = nil }
            for node in done.flatMap(\.all) where !node.isCopy && node.itemID != nil { node.itemID = nil }
            // Copies show their items as they are now.
            for node in done.flatMap(\.all) {
                guard let block = node.copyBlock, let item = activeItem(block.id) else { continue }
                let source = SmartChecklists.copySource(item.line.attributedSubstring(from: item.prefix.contentRange))
                if !source.isEqual(to: block.source) { block.source = source }
            }
        }

        /// Checking a copy checks its item, which moves to where the copy was, bringing what's
        /// still under it along.
        private func checkCopy(_ id: String) {
            guard let copy = done.flatMap(\.all).first(where: { $0.copyID == id }), let item = activeItem(id) else { return }
            Self.remove(item, from: &active)
            for node in item.all where node.isCheckbox { node.setChecked(true) }
            item.itemID = nil
            item.reindent(to: copy.indent)
            copy.line = item.line
            copy.children += item.children
        }

        /// Unchecked items in the Done section go back to the end of the group, or under the
        /// item they were nested in. A checked item an unchecked one was nested in is unchecked
        /// too, and goes back with it, leaving a copy for what's still checked under it.
        private func bringOutUnchecked(_ list: inout [Node], path: [Node]) {
            var k = 0
            while k < list.count {
                let node = list[k]
                if node.isCheckbox, !node.isChecked, !node.isCopy {
                    list.remove(at: k)
                    let parent = activeCounterpart(of: path)
                    append(node, under: parent, inDone: false)
                } else {
                    if node.isCheckbox { bringOutUnchecked(&node.children, path: path + [node]) }
                    k += 1
                }
            }
        }

        private func activeCounterpart(of path: [Node]) -> Node? {
            var current: Node?
            for node in path {
                if let id = node.copyID, let item = activeItem(id) { current = item; continue }
                if node.isCopy { node.line = SmartChecklists.itemLine(fromCopy: node, checked: true) }
                let item = Node(NSMutableAttributedString(attributedString: node.line))
                item.setChecked(false)
                let id = SmartChecklists.newID()
                item.itemID = id
                append(item, under: current, inDone: false)
                node.line = SmartChecklists.copyLine(of: item, id: id, indent: node.indent)
                current = item
            }
            return current
        }

        /// Checked items whose items are all checked go to the end of the Done section, under
        /// copies of the unchecked items they're nested in.
        private func putAwayChecked(_ list: inout [Node], path: [Node]) {
            var k = 0
            while k < list.count {
                let node = list[k]
                guard node.isCheckbox else { k += 1; continue }
                if node.isChecked, node.all.allSatisfy({ !$0.isCheckbox || $0.isChecked }) {
                    list.remove(at: k)
                    putAway(node, path: path)
                } else {
                    putAwayChecked(&node.children, path: path + [node])
                    k += 1
                }
            }
        }

        private func putAway(_ node: Node, path: [Node]) {
            var parent: Node?
            for item in path {
                let id = item.itemID ?? SmartChecklists.newID()
                item.itemID = id
                let siblings = parent?.children ?? done
                if let copy = siblings.first(where: { $0.copyID == id }) {
                    parent = copy
                } else {
                    let copy = Node(SmartChecklists.copyLine(of: item, id: id, indent: parent.map { $0.indent + 1 } ?? base))
                    append(copy, under: parent, inDone: true)
                    parent = copy
                }
            }
            // An item with a copy already takes over what's under the copy.
            if let id = node.itemID {
                if let copy = done.flatMap(\.all).first(where: { $0.copyID == id }) {
                    Self.remove(copy, from: &done)
                    for child in copy.children { child.reindent(to: node.indent + 1) }
                    node.children = copy.children + node.children
                }
                node.itemID = nil
            }
            append(node, under: parent, inDone: true)
        }

        static func mergeCopies(_ list: inout [Node]) {
            var kept: [Node] = []
            var byID: [String: Node] = [:]
            for node in list {
                if let id = node.copyID, let first = byID[id] {
                    for child in node.children { child.reindent(to: first.indent + 1) }
                    first.children += node.children
                } else {
                    if let id = node.copyID { byID[id] = node }
                    kept.append(node)
                }
            }
            list = kept
            for node in list { mergeCopies(&node.children) }
        }

        static func dropEmptyCopies(_ list: inout [Node]) {
            for node in list { dropEmptyCopies(&node.children) }
            list.removeAll { $0.isCopy && $0.children.isEmpty }
        }

        func assemble() -> NSMutableAttributedString {
            let out = NSMutableAttributedString()
            for node in active.flatMap(\.all) { out.append(node.line) }
            guard !done.isEmpty else { return out }
            let header = self.header ?? SmartChecklists.headerLine(indent: base, attributes: template)
            let headerNode = Node(header)
            headerNode.reindent(to: base)
            if let block = (headerNode.line.attribute(.attachment, at: headerNode.prefix.contentStart, effectiveRange: nil) as? DoneAttachment)?.block {
                block.count = done.flatMap(\.all).filter { $0.isChecked && !$0.isCopy }.count
            }
            out.append(headerNode.line)
            for node in done.flatMap(\.all) { out.append(node.line) }
            return out
        }
    }

    // MARK: Tidying the text

    struct Change {
        /// What to replace, in the text as it was.
        var range: NSRange
        var replacement: NSAttributedString
        /// The selection afterwards.
        var selection: [NSRange]
    }

    /// Puts every checklist group in `s` in order (see `Work`). Nil when it already is.
    static func normalized(_ s: NSAttributedString, selection: [NSRange] = [], checkingCopies: Set<String> = []) -> Change? {
        let found = lines(in: s)
        let groups = groups(found)
        guard !groups.isEmpty else { return nil }
        let work = NSMutableAttributedString(attributedString: s)
        let ends = selection.flatMap { [$0.location, NSMaxRange($0)] }
        for (i, position) in ends.enumerated() where position < work.length {
            let marks = (work.attribute(.stSelectionMark, at: position, effectiveRange: nil) as? [Int] ?? []) + [i]
            work.addAttribute(.stSelectionMark, value: marks, range: NSRange(location: position, length: 1))
        }
        // An item's id is only ever on one line: copies made from a copy of the text get new ones.
        var seen = Set<String>()
        for line in found where line.isCheckbox && line.copyID == nil {
            guard let id = itemID(in: work, line.prefix) else { continue }
            if !seen.insert(id).inserted { work.removeAttribute(.stChecklistID, range: line.range) }
        }
        for group in groups.reversed() {
            let range = NSRange(location: found[group.lines.lowerBound].range.location,
                                length: NSMaxRange(found[group.lines.upperBound - 1].range) - found[group.lines.lowerBound].range.location)
            let hadNewline = LineParser.isNewline((work.string as NSString).character(at: NSMaxRange(range) - 1))
            let lines = group.lines.map { index -> NSMutableAttributedString in
                let line = NSMutableAttributedString(attributedString: work.attributedSubstring(from: found[index].range))
                if !LineParser.isNewline((line.string as NSString).character(at: line.length - 1)) {
                    line.append(NSAttributedString(string: "\n", attributes: lineAttributes(line, at: line.length - 1)))
                }
                return line
            }
            let groupWork = Work(lines: lines, base: group.base)
            groupWork.run(checkingCopies: checkingCopies)
            let rebuilt = groupWork.assemble()
            // At the very end of the note, a Done section keeps a line after it to type on.
            if !hadNewline, groupWork.done.isEmpty, rebuilt.length > 0 {
                rebuilt.deleteCharacters(in: NSRange(location: rebuilt.length - 1, length: 1))
            }
            work.replaceCharacters(in: range, with: rebuilt)
        }
        return change(from: s, to: work, selection: selection)
    }

    /// The smallest replacement that makes `old` into `new` (which carries selection marks),
    /// and where the selection ends up.
    static func change(from old: NSAttributedString, to new: NSMutableAttributedString, selection: [NSRange]) -> Change? {
        let a = old.string as NSString, b = new.string as NSString
        let keys: [NSAttributedString.Key] = [.stChecklistID, .attachment, .stCollapsed, .stBold, .stItalic, .stHighlight, .stAnchor, .stLineStyle]
        func same(_ i: Int, _ j: Int) -> Bool {
            guard a.character(at: i) == b.character(at: j) else { return false }
            let x = old.attributes(at: i, effectiveRange: nil), y = new.attributes(at: j, effectiveRange: nil)
            for key in keys {
                switch (x[key], y[key]) {
                case (nil, nil): continue
                case let (p as NSObject, q as NSObject):
                    if key == .attachment ? p !== q : !p.isEqual(q) { return false }
                default: return false
                }
            }
            return true
        }
        let shorter = min(a.length, b.length)
        var prefix = 0
        while prefix < shorter, same(prefix, prefix) { prefix += 1 }
        if prefix == shorter, a.length == b.length { return nil }
        var suffix = 0
        while suffix < shorter - prefix, same(a.length - 1 - suffix, b.length - 1 - suffix) { suffix += 1 }
        let range = NSRange(location: prefix, length: a.length - suffix - prefix)
        let newRange = NSRange(location: prefix, length: b.length - suffix - prefix)

        // Where each selection end went: with its mark, or mapped around the change.
        var found: [Int: Int] = [:]
        new.enumerateAttribute(.stSelectionMark, in: NSRange(location: 0, length: new.length), options: []) { value, range, _ in
            for mark in value as? [Int] ?? [] { found[mark] = range.location }
        }
        new.removeAttribute(.stSelectionMark, range: NSRange(location: 0, length: new.length))
        let oldDone = doneSections(in: old).map(\.range)
        let newDone = doneSections(in: new)
        var movedAway = false
        func place(_ position: Int, mark: Int) -> Int {
            var mapped: Int
            if position <= prefix { mapped = position }
            else if position >= NSMaxRange(range) { mapped = position + newRange.length - range.length }
            else { mapped = min(position, NSMaxRange(newRange)) }
            guard var placed = found[mark] else { return min(mapped, b.length) }
            // A line that's moved into a Done section leaves the caret where it was.
            if let section = newDone.first(where: { NSLocationInRange(placed, $0.range) && placed > $0.header }),
               !oldDone.contains(where: { NSLocationInRange(position, $0) }) {
                mapped = min(mapped, max(0, section.header - 1))
                placed = mapped
                movedAway = true
            }
            return min(placed, b.length)
        }
        let placed = selection.enumerated().map { i, r -> NSRange in
            movedAway = false
            let start = place(r.location, mark: 2 * i)
            var end = r.length == 0 ? start : max(start, place(NSMaxRange(r), mark: 2 * i + 1))
            // A selection whose text went into a Done section becomes a caret where it was.
            if movedAway { end = start }
            return NSRange(location: start, length: end - start)
        }
        return Change(range: range, replacement: new.attributedSubstring(from: newRange), selection: placed)
    }

    /// `s` with every Done section taken apart again, as with smart checklists off: checked
    /// items go back under the items their copies stood for, or to the end of their group.
    static func dissolved(_ s: NSAttributedString) -> NSAttributedString? {
        let found = lines(in: s)
        let groups = groups(found).filter { $0.lines.contains { found[$0].isHeader } }
        guard !groups.isEmpty else { return nil }
        let work = NSMutableAttributedString(attributedString: s)
        for group in groups.reversed() {
            let range = NSRange(location: found[group.lines.lowerBound].range.location,
                                length: NSMaxRange(found[group.lines.upperBound - 1].range) - found[group.lines.lowerBound].range.location)
            let hadNewline = LineParser.isNewline((work.string as NSString).character(at: NSMaxRange(range) - 1))
            let lines = group.lines.map { index -> NSMutableAttributedString in
                let line = NSMutableAttributedString(attributedString: work.attributedSubstring(from: found[index].range))
                if !LineParser.isNewline((line.string as NSString).character(at: line.length - 1)) {
                    line.append(NSAttributedString(string: "\n", attributes: lineAttributes(line, at: line.length - 1)))
                }
                return line
            }
            let g = Work(lines: lines, base: group.base)
            func mergeBack(_ node: Node, into parent: Node?) {
                if let id = node.copyID, let item = g.activeItem(id) {
                    for child in node.children { mergeBack(child, into: item) }
                } else {
                    if node.isCopy { node.line = itemLine(fromCopy: node, checked: true) }
                    let children = node.children
                    node.children = []
                    g.append(node, under: parent, inDone: false)
                    for child in children { mergeBack(child, into: node) }
                }
            }
            for node in g.done { mergeBack(node, into: nil) }
            g.done = []
            for node in g.active.flatMap(\.all) { node.itemID = nil }
            let rebuilt = g.assemble()
            if !hadNewline, rebuilt.length > 0 { rebuilt.deleteCharacters(in: NSRange(location: rebuilt.length - 1, length: 1)) }
            work.replaceCharacters(in: range, with: rebuilt)
        }
        return work
    }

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
