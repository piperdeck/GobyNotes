import AppKit
import GobyRust
import GobyCore

extension NoteTextView {
    // MARK: Pasteboard

    public override var writablePasteboardTypes: [NSPasteboard.PasteboardType] {
        [NoteDocument.noteFragmentType, .rtf, .string]
    }

    /// Everything selected, at every cursor, each selected range on a line of its own.
    var selectedFragment: NSAttributedString {
        let joined = NSMutableAttributedString()
        for (i, range) in copyRanges.enumerated() {
            if i > 0 { joined.append(NSAttributedString(string: "\n")) }
            joined.append(styledFragment(range))
        }
        return joined
    }

    /// What's in `range`, each line with its style. A line copied only in part is body text, unless the copy takes
    /// its text from the start to the end of it (or beyond), when it's still a heading, say, when pasted.
    func styledFragment(_ range: NSRange) -> NSAttributedString {
        let out = NSMutableAttributedString(attributedString: ownedStorage.attributedSubstring(from: range))
        let fragment = out.string as NSString
        for para in fragment.paragraphs() {
            let source = para.location + range.location
            let start = ns.paragraphRange(for: NSRange(location: source, length: 0)).location
            let prefix = linePrefix(containing: source)
            let whole = source <= prefix.contentStart && NSMaxRange(range) >= prefix.contentEnd
            out.addAttribute(.stLineStyle, value: whole ? ownedStorage.lineStyle(atParagraph: start) ?? .body : LineStyleValue.body, range: para)
            // A numbered item copied out of a list keeps its number, for other apps (`markdownExport`).
            if whole, let number = numlistItems[start]?.number, para.length > 0 {
                out.addAttribute(.stNumlistNumber, value: number, range: NSRange(location: para.location, length: 1))
            }
        }
        return out
    }

    public override func writeSelection(to pboard: NSPasteboard, type: NSPasteboard.PasteboardType) -> Bool {
        let joined = selectedFragment
        guard joined.length > 0 else { return false }
        // Tags go to other apps as their text; Goby's own format keeps them tags.
        let selection = NoteDocument.expandingTags(joined)
        switch type {
        case NoteDocument.noteFragmentType:
            guard let data = NoteDocument.fragmentData(for: joined) else { return false }
            return pboard.setData(data, forType: type)
        case .string:
            let exported = NoteDocument.markdownExport(NoteDocument.flatteningChips(
                NoteDocument.forOtherApps(NoteDocument.markingHighlights(selection))))
            return pboard.setString(exported.string, forType: .string)
        case .rtf:
            let exported = NoteDocument.markdownExport(NoteDocument.linkingChips(NoteDocument.forOtherApps(selection)))
            guard let data = NoteDocument.rtfData(for: exported, fontSize: style.fontSize) else { return false }
            return pboard.setData(data, forType: .rtf)
        default:
            return false
        }
    }

    /// A lone image copied as part of the text is also put on the pasteboard as itself.
    public override func writeSelection(to pboard: NSPasteboard, types: [NSPasteboard.PasteboardType]) -> Bool {
        guard super.writeSelection(to: pboard, types: types) else { return false }
        if let (_, attachment) = selectedImage {
            writeImage(attachment.block, to: pboard, clearing: false)
        } else if case let fragment = selectedFragment,
                  Self.imageBlocks(in: fragment).count > 1, Self.isOnlyImages(fragment) {
            // Several images: each is an item of its own, as when they're dragged, so other
            // apps get every one.
            let items = Self.dragItems(for: fragment, fontSize: style.fontSize)
            pboard.clearContents()
            pboard.writeObjects(items)
        }
        return true
    }

    public override func paste(_ sender: Any?) {
        if hasExtraCursors {
            if pasteAtCursors(from: .general) { return }
            clearExtraCursors()
        }
        if !pasteImages(from: Self.imagePasteboard) { super.paste(sender) }
    }

    /// Plain Copy, ⇧⌘C: the selection as plain text, without Markdown or rich text: tags, chips, widgets
    /// and stamps spelled out, and line breaks within a line as new lines.
    @objc public func plainCopy(_ sender: Any?) { plainCopy(to: .general) }

    func plainCopy(to pboard: NSPasteboard) {
        let selection = selectedFragment
        guard selection.length > 0 else { return NSSound.beep() }
        let text = NoteDocument.flatteningChips(NoteDocument.forOtherApps(NoteDocument.expandingTags(selection))).string
        pboard.clearContents()
        pboard.setString(text.replacingOccurrences(of: "\u{2028}", with: "\n"), forType: .string)
    }

    /// Plain Paste, ⇧⌘V: the clipboard's plain text, exactly as it is: no bold or highlighting from it or from
    /// the caret, and no chips, stamps, widgets, tables or tags made from it.
    @objc public func pasteAsIs(_ sender: Any?) { pasteAsIs(from: .general) }

    func pasteAsIs(from pboard: NSPasteboard) {
        guard isEditable, let string = pboard.string(forType: .string) else { return }
        let incoming = NoteDocument.sanitized(NSAttributedString(string: string))
        perform(.paste(text: incoming.string, plain: true), name: "Paste")
    }

    /// Image types come last, so text is preferred when both are there. (They're readable so
    /// images can be dropped in.)
    public override var readablePasteboardTypes: [NSPasteboard.PasteboardType] {
        NoteDocument.readableTypes + ImagePasteboard.dragTypes
    }

    public override func readSelection(from pboard: NSPasteboard, type: NSPasteboard.PasteboardType) -> Bool {
        guard isEditable else { return false }
        // A drop puts the caret where the images go. (A paste of images never gets here.)
        if type != NoteDocument.noteFragmentType, dropImages(from: pboard, at: rangeForUserTextChange.location) { return true }
        guard let incoming = NoteDocument.read(from: pboard, type: type) else { return false }
        // Nothing but images: each goes on a line of its own, as a pasted image does.
        let blocks = Self.imageBlocks(in: incoming)
        if !blocks.isEmpty, Self.isOnlyImages(incoming) {
            insertImages(blocks, actionName: blocks.count == 1 ? "Paste Image" : "Paste Images")
            return true
        }
        if type == .string {
            // Plain text picks up the current bold/italic/strikethrough/highlight, like typing would.
            let range = NSRange(location: 0, length: incoming.length)
            for key in [NSAttributedString.Key.stBold, .stItalic, .stStrikethrough] where typingAttributes[key] != nil {
                incoming.addAttribute(key, value: true, range: range)
            }
            if let highlight = typingAttributes[.stHighlight], !isSelectionInCode {
                incoming.addAttribute(.stHighlight, value: highlight, range: range)
            }
        }
        insertPasted(incoming, isNote: type == NoteDocument.noteFragmentType, isPlain: type == .string)
        return true
    }

    /// Pastes at every cursor: Goby's own text as it is (`isNote`), or another app's, whose Markdown the core reads.
    /// Text of several lines is shared out among several cursors. Undo gives the plain text first, with the formatting
    /// it has already when it came with none of its own (`isPlain`).
    func insertPasted(_ incoming: NSMutableAttributedString, isNote: Bool = false, isPlain: Bool = false) {
        let plain = Self.noteJSON(isPlain ? incoming : NSAttributedString(string: incoming.string))
        if !isNote, !isSelectionInCode {
            // Web addresses become chips. (These know the titles of other notes, and the format stamps are shown in.)
            NoteDocument.makeChips(in: incoming)
            NoteDocument.makeStamps(in: incoming)
        }
        let json = Self.noteJSON(incoming)
        lookingUpNewChips(!isNote) { perform(isNote ? .pasteNote(note: json) : .pasteRich(note: json, plain: plain), name: "Paste") }
        scrollRangeToVisible(selectedRange())
    }

    /// Looks up the pages of the chips `paste` makes.
    func lookingUpNewChips(_ wanted: Bool = true, _ paste: () -> Void) {
        let chips = { self.ownedStorage.attachments(LinkChipAttachment.self).map(\.attachment.chip) }
        let before = wanted ? Set(chips().map(ObjectIdentifier.init) + tableAttachments.map { ObjectIdentifier($0.1.block) }) : []
        paste()
        guard wanted else { return }
        for chip in chips() where !before.contains(ObjectIdentifier(chip)) { lookUp(chip, title: chip.title.isEmpty, icon: true) }
        for (_, attachment) in tableAttachments where !before.contains(ObjectIdentifier(attachment.block)) {
            positionTables()
            tableView(for: attachment.block)?.lookUpMissing(in: attachment.block.content.allLinks)
        }
    }

    /// `s`, text from another app, as it's pasted: its Markdown made structure.
    func imported(_ s: NSAttributedString, firstLine: FirstLine) -> NSMutableAttributedString {
        guard let note = try? NoteStore.decoder.decode(Note.self, from: Data(core.imported(note: Self.noteJSON(s), firstLine: firstLine).utf8))
        else { return NSMutableAttributedString(attributedString: s) }
        return NoteDocument.attributedString(note)
    }

    // MARK: Context menu

    public override func menu(for event: NSEvent) -> NSMenu? {
        // The image menu is shown here rather than returned, so AppKit doesn't add the text
        // view's AutoFill and Services items to it.
        if let menu = imageMenu(for: event) {
            menu.popUp(positioning: nil, at: convert(event.locationInWindow, from: nil), in: self)
            return nil
        }
        if let menu = stampMenu(for: event) {
            menu.popUp(positioning: nil, at: convert(event.locationInWindow, from: nil), in: self)
            return nil
        }
        // Right-clicking a chip edits it instead.
        if isEditable, let (index, attachment) = chip(at: convert(event.locationInWindow, from: nil)) {
            DispatchQueue.main.async { [weak self] in self?.editChip(attachment, at: index, isNew: false) }
            return nil
        }
        guard let menu = super.menu(for: event) else { return nil }
        addHeadingLinkItem(to: menu, for: event)
        if isEditable, !copyRanges.isEmpty {
            let item = NSMenuItem(title: "Break Out to New Note", action: #selector(breakOutToNewNote(_:)), keyEquivalent: "")
            item.target = self
            menu.insertItem(item, at: 0)
        }
        let format = isEditable ? MainMenu.contextFormatMenu(target: self, highlightColors: contextHighlightColorMenu(for: event)) : nil
        let clear = MainMenu.clearFormattingItem()
        clear.target = self
        Self.putFormatMenu(format, atTopOf: menu, followedBy: [clear])
        return menu
    }

    /// Puts `format` at the top of a text view's right-click menu, in place of AppKit's Font
    /// submenu (which goes even when there's no `format`, as when the text can't be edited).
    /// `extras` go just after it, before the separator.
    static func putFormatMenu(_ format: NSMenu?, atTopOf menu: NSMenu, followedBy extras: [NSMenuItem] = []) {
        let unwanted: Set<Selector> = [
            #selector(NSFontManager.orderFrontFontPanel(_:)),
            #selector(NSTextView.changeLayoutOrientation(_:)),
        ]
        for item in menu.items.reversed() {
            if let submenu = item.submenu, submenu.items.contains(where: { $0.action.map(unwanted.contains) ?? false }) {
                menu.removeItem(item)
            }
        }
        // No doubled separators where the Font submenu was.
        var previous: NSMenuItem?
        for item in menu.items {
            if item.isSeparatorItem, previous == nil || previous!.isSeparatorItem { menu.removeItem(item) } else { previous = item }
        }
        if let last = menu.items.last, last.isSeparatorItem { menu.removeItem(last) }
        guard let format else { return }
        let item = NSMenuItem(title: "Format", action: nil, keyEquivalent: "")
        item.submenu = format
        menu.insertItem(item, at: 0)
        for (i, extra) in extras.enumerated() { menu.insertItem(extra, at: i + 1) }
        if menu.items.count > extras.count + 1 { menu.insertItem(.separator(), at: extras.count + 1) }
    }
}
