import AppKit
import SticklerCore

/// The tags offered while a `#tag` is typed: making a new one named what's typed, then the ones already used, in this
/// note or any other. Only choosing one makes a tag; otherwise what's typed stays text.
struct TagCompletion: Equatable {
    /// The part of the tag typed so far, after the `#`: what a chosen tag replaces.
    var range: NSRange
    var query: String
    var matches: [TagCount]
    /// Whether the first row makes a new tag named `query`.
    var offersCreate: Bool
    var selected: Int

    /// The most offered at once.
    static let maxRows = 8

    /// The name of the tag the row at `index` makes.
    func name(at index: Int) -> String? {
        let i = offersCreate ? index - 1 : index
        if i == -1 { return query }
        return matches.indices.contains(i) ? matches[i].name : nil
    }

    var menuContent: CompletionMenu.Content {
        let create = offersCreate ? [CompletionMenu.Row(title: "Create \u{201C}\(query)\u{201D}", detail: "")] : []
        return CompletionMenu.Content(
            rows: create + matches.map { CompletionMenu.Row(title: "#" + $0.name, detail: $0.count == 1 ? "1 note" : "\($0.count) notes") },
            selected: selected, anchor: range.location - 1)
    }
}

extension NoteTextView {
    /// The tags on offer for what's typed after a `#` just before the caret (outside code), most used first: every
    /// tag, once just the `#` is typed. Only when what follows the caret is whitespace or the end of the line, so a
    /// `#` typed in front of a word (as heading marks are) is just text. Nil if there's nothing to offer.
    func tagCompletionCandidate() -> TagCompletion? {
        let sel = selectedRange()
        guard isEditable, !hasMarkedText(), selectedRanges.count == 1, sel.length == 0 else { return nil }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: sel.location)
        guard sel.location > prefix.contentStart, sel.location <= prefix.contentEnd, !isInCodeBlock(prefix) else { return nil }
        if sel.location < prefix.contentEnd, let after = UnicodeScalar(ns.character(at: sel.location)),
           !CharacterSet.whitespaces.contains(after) { return nil }
        var hash = sel.location
        while hash > prefix.contentStart, TagParser.isNameCharacter(ns.character(at: hash - 1)) { hash -= 1 }
        hash -= 1
        guard hash >= prefix.contentStart,
              TagParser.canStart(ns, at: hash, lineStart: prefix.contentStart) || followsTag(hash),
              !CodeParser.inlineSpans(ns, in: prefix.contentRange).contains(where: { NSLocationInRange(hash, $0) })
        else { return nil }

        let range = NSRange(location: hash + 1, length: sel.location - hash - 1)
        let query = ns.substring(with: range)
        let key = TagParser.key(query)
        // This note's tags come first, so their spelling wins.
        let own = NoteDocument.tagAttachments(in: ownedStorage).map(\.attachment.name)
        let matches = TagCount.counting([own] + otherNotesTags()).filter { TagParser.key($0.name).hasPrefix(key) }
        // A tag needs a letter in its name (`#42` isn't one).
        let offersCreate = query.contains(where: \.isLetter) && !matches.contains { TagParser.key($0.name) == key }
        guard !matches.isEmpty || offersCreate else { return nil }
        // The first tag there is has the focus; making a new one, only when there's none.
        return TagCompletion(range: range, query: query, matches: Array(matches.prefix(TagCompletion.maxRows)),
                             offersCreate: offersCreate, selected: offersCreate && !matches.isEmpty ? 1 : 0)
    }

    /// What the list of tags should become. Only typing opens it (again, after Escape or a click put it away);
    /// moving the caret just keeps it up to date.
    func nextTagCompletion(typing: Bool) -> TagCompletion? {
        guard typing || tagCompletion != nil, var candidate = tagCompletionCandidate() else { return nil }
        // The row chosen with the arrow keys keeps the focus while it's still there.
        if let current = tagCompletion, current.range.location == candidate.range.location {
            if current.offersCreate, current.selected == 0 {
                if candidate.offersCreate { candidate.selected = 0 }
            } else if let name = current.name(at: current.selected),
                      let kept = candidate.matches.firstIndex(where: { TagParser.key($0.name) == TagParser.key(name) }) {
                candidate.selected = kept + (candidate.offersCreate ? 1 : 0)
            }
        }
        return candidate
    }

    /// Whether the character at `index` is a tag.
    func isTag(at index: Int) -> Bool {
        index >= 0 && index < ownedStorage.length && ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) is TagAttachment
    }

    /// Whether the `#` at `hash` comes straight after a tag, as when typing tags back to back.
    func followsTag(_ hash: Int) -> Bool {
        guard hash > 0, hash < ns.length, ns.character(at: hash) == 0x23 else { return false }
        return ownedStorage.attribute(.attachment, at: hash - 1, effectiveRange: nil) is TagAttachment
    }

    /// Replaces the typed tag, `#` and all, with the tag `name`. Tags sit right next to each
    /// other, so one typed straight after another stays there. Undo puts back what was typed.
    func insertTag(_ name: String, replacing range: NSRange) {
        hideCompletionMenu()
        let typed = NSRange(location: range.location - 1, length: range.length + 1)
        asSeparateUndoStep {
            replaceWithTags([(typed, name)], actionName: "Make Tag")
        }
        // Completing never reopens the list for the same tag.
        hideCompletionMenu()
    }

    /// Replaces each range with a tag of that name, as one undoable change, keeping the
    /// selection where it was in the text around them.
    func replaceWithTags(_ edits: [(NSRange, String)], actionName: String) {
        let sorted = edits.sorted { $0.0.location < $1.0.location }
        guard shouldChangeText(inRanges: sorted.map { NSValue(range: $0.0) },
                               replacementStrings: sorted.map { _ in "\u{FFFC}" }) else { return }
        let old = selectedRange()
        ownedStorage.beginEditing()
        for (range, name) in sorted.reversed() {
            ownedStorage.replaceCharacters(in: range, with: TagAttachment.string(name: name, attributes: attributesForInsertion(at: range)))
        }
        ownedStorage.endEditing()
        didChangeText()
        undoManager?.setActionName(actionName)
        let placed = sorted.map { ($0.0, "\u{FFFC}") }
        let start = Self.map(old.location, through: placed)
        let end = Self.map(NSMaxRange(old), through: placed)
        setSelectedRange(NSRange(location: start, length: max(0, end - start)))
    }
}

// MARK: - Finding and changing tags

extension NoteTextView {
    /// The tag drawn under `point` (in view coordinates), with its character index.
    func tag(at point: NSPoint) -> (Int, TagAttachment)? {
        guard let hit = attachment(TagAttachment.self, at: point), hit.rect.contains(point) else { return nil }
        return (hit.index, hit.attachment)
    }

    /// Where each tag with the key `key` is, last first.
    private func tagLocations(_ key: String) -> [(Int, TagAttachment)] {
        var found: [(Int, TagAttachment)] = []
        ownedStorage.enumerateAttribute(.attachment, in: NSRange(location: 0, length: ownedStorage.length),
                                        options: .reverse) { value, range, _ in
            if let tag = value as? TagAttachment, TagParser.key(tag.name) == key { found.append((range.location, tag)) }
        }
        return found
    }

    /// Whether the note has the tag `name` (ignoring case).
    func hasTag(_ name: String) -> Bool { !tagLocations(TagParser.key(name)).isEmpty }

    /// Replaces `range` with `replacement`, telling the note it changed, as part of the undo
    /// step being made.
    private func replaceForTags(_ range: NSRange, with replacement: NSAttributedString) {
        guard shouldChangeText(in: range, replacementString: replacement.string) else { return }
        ownedStorage.replaceCharacters(in: range, with: replacement)
        didChangeText()
    }

    /// Plain attributes for a tag (or line) put in at `location`: no bold, italic and the like.
    private func plainAttributes(at location: Int) -> [NSAttributedString.Key: Any] {
        var attrs = attributesForInsertion(at: NSRange(location: location, length: 0))
        for key in [NSAttributedString.Key.stBold, .stItalic, .stStrikethrough, .stHighlight, .link] { attrs[key] = nil }
        return attrs
    }

    /// Runs `body` as one undo step named `name`.
    private func asTagEdit(_ name: String, _ body: () -> Void) {
        undoManager?.beginUndoGrouping()
        body()
        undoManager?.setActionName(name)
        undoManager?.endUndoGrouping()
    }

    /// Adds the tag `name` to the note: after the tags on its first line, or on a new first
    /// line of its own if the first line has none. Does nothing if the note has it already.
    @discardableResult
    func addTag(_ name: String) -> Bool {
        guard !hasTag(name) else { return false }
        let first = ns.paragraphRange(for: NSRange(location: 0, length: 0))
        var lastTag: Int?
        ownedStorage.enumerateAttribute(.attachment, in: first, options: []) { value, range, _ in
            if value is TagAttachment { lastTag = range.location }
        }
        asTagEdit("Add Tag") {
            if let lastTag {
                let at = lastTag + 1
                replaceForTags(NSRange(location: at, length: 0), with: TagAttachment.string(name: name, attributes: plainAttributes(at: at)))
            } else {
                let line = NSMutableAttributedString(attributedString: TagAttachment.string(name: name, attributes: plainAttributes(at: 0)))
                var attrs = plainAttributes(at: 0)
                attrs[.attachment] = nil
                line.append(NSAttributedString(string: ownedStorage.length == 0 ? "" : "\n", attributes: attrs))
                // A line of its own, of body text.
                line.addAttribute(.stLineStyle, value: LineStyleValue.body, range: NSRange(location: 0, length: line.length))
                replaceForTags(NSRange(location: 0, length: 0), with: line)
            }
        }
        return true
    }

    /// Renames every tag `old` to `new`. Where the note has `new` already, `old` just goes.
    @discardableResult
    func renameTag(_ old: String, to new: String) -> Bool {
        let key = TagParser.key(old)
        let found = tagLocations(key)
        guard !found.isEmpty else { return false }
        if TagParser.key(new) != key, hasTag(new) { return removeTag(old) }
        asTagEdit("Rename Tag") {
            for (location, tag) in found {
                var attrs = ownedStorage.attributes(at: location, effectiveRange: nil)
                attrs[.attachment] = nil
                replaceForTags(NSRange(location: location, length: 1), with: TagAttachment.string(name: new, extras: tag.extras, attributes: attrs))
            }
        }
        return true
    }

    /// Takes every tag `name` out of the note, with a space beside it so no gap is left, and
    /// the whole line if nothing else was on it.
    @discardableResult
    func removeTag(_ name: String) -> Bool {
        let found = tagLocations(TagParser.key(name))
        guard !found.isEmpty else { return false }
        asTagEdit("Delete Tag") {
            for (location, _) in found {
                guard location < ownedStorage.length else { continue }
                let prefix = LineParser.parse(ownedStorage, paragraphContaining: location)
                var range = NSRange(location: location, length: 1)
                let before = location > prefix.contentStart ? ns.character(at: location - 1) : nil
                let after = NSMaxRange(range) < prefix.contentEnd ? ns.character(at: NSMaxRange(range)) : nil
                if after == 0x20, before == nil || before == 0x20 {
                    range.length += 1
                } else if before == 0x20, after == nil || after == 0x20 {
                    range = NSRange(location: location - 1, length: 2)
                }
                let lineHadText = prefix.contentEnd > prefix.contentStart
                replaceForTags(range, with: NSAttributedString(string: ""))
                // A line left empty goes too.
                let para = ns.paragraphRange(for: NSRange(location: min(range.location, ns.length), length: 0))
                let left = LineParser.parse(ownedStorage, paragraphContaining: min(range.location, max(0, ns.length - 1)))
                let blank = ns.substring(with: NSRange(location: left.contentStart, length: max(0, left.contentEnd - left.contentStart)))
                    .trimmingCharacters(in: .whitespaces).isEmpty
                if lineHadText, blank, para.length > 0, ns.length > 0 {
                    var whole = para
                    // The last line takes the line break before it instead.
                    if NSMaxRange(whole) == ns.length, !ns.substring(with: whole).hasSuffix("\n"), whole.location > 0 {
                        whole = NSRange(location: whole.location - 1, length: whole.length + 1)
                    }
                    replaceForTags(whole, with: NSAttributedString(string: ""))
                }
            }
        }
        return true
    }
}
