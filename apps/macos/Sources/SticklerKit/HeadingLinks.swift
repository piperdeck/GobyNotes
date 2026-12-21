import AppKit
import SticklerCore
import SticklerRust

extension NSAttributedString.Key {
    /// Persisted: the paragraph holding it can be linked to, by this id (a String). It covers
    /// the whole paragraph but its newline, so it stays put however the paragraph's text is
    /// edited, and goes only when all of it does.
    static let stAnchor = NSAttributedString.Key("app.stickler.anchor")
}


/// A heading in a note, as links find it.
struct NoteHeading: Equatable {
    /// 1…3.
    var level: Int
    /// What it says, without its `#` marks.
    var text: String
    /// Where its paragraph starts.
    var location: Int
    /// Its anchor, once something links to it.
    var anchor: String?
    /// Its name in a Markdown link, the way GitHub writes them (`#shopping-list`), with `-1`,
    /// `-2`… after the second and later headings of the same name.
    var slug: String
}

/// Where a link to a note goes: `goby://note/<id>`, or a heading in it,
/// `goby://note/<id>#<anchor>`. Links from before the rename (`stickler://note/…`) are read too. The part after the `#` can also be a heading's slug or
/// its text, for links written by hand.
struct NoteLinkTarget: Equatable {
    var note: UUID
    var fragment: String?

    init(note: UUID, fragment: String? = nil) {
        self.note = note
        self.fragment = fragment.flatMap { $0.isEmpty ? nil : $0 }
    }

    init?(_ string: String) {
        let lower = string.lowercased()
        guard let prefix = ["goby://note/", "stickler://note/"].first(where: { lower.hasPrefix($0) }),
              string.count > prefix.count else { return nil }
        var rest = String(string.dropFirst(prefix.count))
        var fragment: String?
        if let hash = rest.firstIndex(of: "#") {
            fragment = String(rest[rest.index(after: hash)...]).removingPercentEncoding
            rest = String(rest[..<hash])
        }
        if rest.hasSuffix("/") { rest.removeLast() }
        guard let id = UUID(uuidString: rest) else { return nil }
        self.init(note: id, fragment: fragment)
    }

    var url: String {
        let base = "goby://note/" + note.uuidString
        guard let fragment else { return base }
        var allowed = CharacterSet.urlFragmentAllowed
        allowed.remove(charactersIn: "#")
        return base + "#" + (fragment.addingPercentEncoding(withAllowedCharacters: allowed) ?? fragment)
    }

    var isHeading: Bool { fragment != nil }
}

/// What a note-link chip needs from the rest of the app: the notes and headings it can point
/// to, and a way to follow it. The notes controller provides it.
protocol NoteLinkProvider: AnyObject {
    /// What a chip with no title of its own shows: the note's title, and the heading's text.
    /// Nil when the note, or the heading, isn't there any more.
    func linkTitle(for target: NoteLinkTarget) -> LinkTitle?
    /// Brings the note forward and shows the heading. False when there's no such note.
    func open(_ target: NoteLinkTarget) -> Bool
    /// Every note a link could go to, open ones first.
    func linkableNotes() -> [LinkableNote]
    /// The heading's anchor in that note, given it one if it has none yet.
    func anchor(for heading: NoteHeading, inNote id: UUID) -> String?
    /// Makes a new note holding `content` (keeping its id), and opens it.
    func makeNote(from content: Note)
}

extension NoteLinkProvider {
    /// What a chip with no title of its own shows, as text.
    func title(for target: NoteLinkTarget) -> String? { linkTitle(for: target)?.text }
}

/// The title of a link to a note, or a heading in one, as it is now.
struct LinkTitle: Equatable {
    var note: String
    /// Nil for a link to the whole note.
    var heading: String?

    /// The note's title, shown before the heading with a faded "#" between them. Nil for a link
    /// to the whole note, or to a heading that's the note's title too.
    var notePart: String? {
        guard let heading, !note.isEmpty,
              note.compare(heading, options: [.caseInsensitive, .diacriticInsensitive]) != .orderedSame else { return nil }
        return note
    }

    /// "Note # Heading", just the heading when it's the note's title too, or the note's title.
    var text: String {
        guard let heading else { return note }
        return notePart.map { $0 + HeadingLinks.separator + heading } ?? heading
    }
}

struct LinkableNote {
    var id: UUID
    var title: String
    var isArchived: Bool
    var headings: [NoteHeading]
}

enum HeadingLinks {
    /// A new, short anchor id.
    static func newAnchorID() -> String {
        let letters = Array("abcdefghijklmnopqrstuvwxyz0123456789")
        return "h" + String((0..<7).map { _ in letters.randomElement()! })
    }

    // MARK: Finding headings

    /// The headings in `ns` (not counting `#` lines in code blocks). `anchor` gives the
    /// anchor of a paragraph, and `attachmentText` the text to read for a U+FFFC.
    static func headings(_ source: LineSource, code known: [NSRange]? = nil, anchor: (NSRange) -> String?, attachmentText: (Int) -> String) -> [NoteHeading] {
        let ns = source.lineText
        let code = known ?? coreNote(of: source).fencedRanges
        var result: [NoteHeading] = []
        for para in ns.paragraphs() {
            guard !code.contains(where: { NSLocationInRange(para.location, $0) }) else { continue }
            let prefix = LineParser.parse(source, paragraphRange: para)
            let level = HeadingParser.level(ns, prefix)
            guard level > 0 else { continue }
            var text = ""
            var run = prefix.contentStart
            for i in prefix.contentStart..<prefix.contentEnd where ns.character(at: i) == 0xFFFC {
                text += ns.substring(with: NSRange(location: run, length: i - run)) + attachmentText(i)
                run = i + 1
            }
            text += ns.substring(with: NSRange(location: run, length: prefix.contentEnd - run))
            text = text.trimmingCharacters(in: .whitespaces)
            guard !text.isEmpty else { continue }
            result.append(NoteHeading(level: level, text: text, location: para.location,
                                      anchor: anchor(NSRange(location: para.location, length: prefix.contentEnd - para.location)),
                                      slug: ""))
        }
        var seen: [String: Int] = [:]
        for i in result.indices {
            let base = slug(result[i].text)
            let n = seen[base, default: 0]
            seen[base] = n + 1
            result[i].slug = n == 0 ? base : "\(base)-\(n)"
        }
        return result
    }

    /// The headings in the editor's text (or any attributed text holding the editor's
    /// attachments and anchors).
    static func headings(in s: NSAttributedString, code: [NSRange]? = nil) -> [NoteHeading] {
        headings(s, code: code, anchor: { firstAnchor(in: $0, of: s) }, attachmentText: { i in
            objectText(s.attribute(.attachment, at: i, effectiveRange: nil)) ?? ""
        })
    }

    /// The text a heading holding `attachment` reads with: a tag's, a date stamp's or a link chip's; nil for the rest.
    static func objectText(_ attachment: Any?) -> String? {
        switch attachment {
        case let tag as TagAttachment: return tag.text
        case let stamp as StampAttachment: return stamp.block.displayText
        case let link as LinkChipAttachment: return chipText(title: link.chip.title, url: link.chip.url)
        default: return nil
        }
    }

    /// The headings in a saved note.
    static func headings(of note: Note) -> [NoteHeading] {
        let ns = NoteDocument.styledText(of: note)
        var anchors: [Int: String] = [:]
        for anchor in note.anchors where anchors[anchor.location] == nil { anchors[anchor.location] = anchor.id }
        var texts: [Int: String] = [:]
        for link in note.links { texts[link.location] = chipText(title: link.title, url: link.url) }
        for stamp in note.stamps { texts[stamp.location] = stamp.displayText }
        return headings(ns, anchor: { anchors[$0.location] }, attachmentText: { texts[$0] ?? "" })
    }

    /// A chip inside a heading reads as its title. One linking to a note reads as its own title
    /// only, so a heading holding a link to itself can't go round in circles.
    private static func chipText(title: String, url: String) -> String {
        NoteLinkTarget(url) == nil ? LinkChip.displayTitle(title: title, url: url) : title
    }

    /// Between a note's title and a heading in a link's title.
    static let separator = " # "

    /// The heading `fragment` names: by its anchor, else its slug, else its text.
    static func resolve(_ fragment: String, in headings: [NoteHeading]) -> NoteHeading? {
        if let found = headings.first(where: { $0.anchor == fragment }) { return found }
        let lowered = fragment.lowercased()
        if let found = headings.first(where: { $0.slug == lowered }) { return found }
        return headings.first { $0.text.compare(fragment, options: [.caseInsensitive, .diacriticInsensitive]) == .orderedSame }
    }

    /// A heading's name in a Markdown link, as GitHub makes them: lowercased, punctuation
    /// dropped, spaces turned into hyphens.
    static func slug(_ text: String) -> String {
        var out = ""
        for ch in text.lowercased() {
            if ch == " " {
                out.append("-")
            } else if ch.isLetter || ch.isNumber || ch == "-" || ch == "_" {
                out.append(ch)
            }
        }
        return out
    }

    // MARK: Anchors in attributed text

    private static func firstAnchor(in range: NSRange, of s: NSAttributedString) -> String? {
        var found: String?
        guard range.length > 0 else { return nil }
        s.enumerateAttribute(.stAnchor, in: range, options: []) { value, _, stop in
            if let id = value as? String { found = id; stop.pointee = true }
        }
        return found
    }

    /// The anchors in `s`: each id once, at the start of the first paragraph that has it.
    static func anchors(in s: NSAttributedString) -> [NoteAnchor] {
        let ns = s.string as NSString
        var result: [NoteAnchor] = []
        var used = Set<String>()
        var lastParagraph = -1
        s.enumerateAttribute(.stAnchor, in: NSRange(location: 0, length: s.length), options: []) { value, range, _ in
            guard let id = value as? String else { return }
            let para = ns.paragraphRange(for: NSRange(location: range.location, length: 0))
            guard para.location != lastParagraph, !used.contains(id) else { return }
            lastParagraph = para.location
            used.insert(id)
            result.append(NoteAnchor(location: para.location, id: id))
        }
        return result
    }

    /// Puts saved anchors back on their paragraphs.
    static func apply(_ anchors: [NoteAnchor], to s: NSMutableAttributedString) {
        let ns = s.string as NSString
        for anchor in anchors where anchor.location >= 0 && anchor.location < ns.length {
            let para = ns.paragraphRange(for: NSRange(location: anchor.location, length: 0))
            guard para.location == anchor.location else { continue }
            let content = LineParser.parse(s, paragraphRange: para).contentEnd - para.location
            if content > 0 { s.addAttribute(.stAnchor, value: anchor.id, range: NSRange(location: para.location, length: content)) }
        }
    }

    /// Tidies anchors after an edit: each paragraph with one has a single id over all its text
    /// (and not its newline), and an id is only on the first paragraph to have it, so a heading
    /// split in two keeps its anchor in its first half. Returns whether anything changed.
    @discardableResult
    static func normalize(_ s: NSMutableAttributedString) -> Bool {
        let ns = s.string as NSString
        var paragraphs: [(range: NSRange, id: String)] = []
        s.enumerateAttribute(.stAnchor, in: NSRange(location: 0, length: s.length), options: []) { value, range, _ in
            guard let id = value as? String else { return }
            for para in ns.paragraphs(in: range) {
                if paragraphs.last?.range.location != para.location { paragraphs.append((para, id)) }
            }
        }
        guard !paragraphs.isEmpty else { return false }
        var used = Set<String>()
        var changed = false
        for (para, id) in paragraphs {
            let contentEnd = LineParser.parse(s, paragraphRange: para).contentEnd
            let content = NSRange(location: para.location, length: contentEnd - para.location)
            let keep = !used.contains(id) && content.length > 0
            if keep { used.insert(id) }
            var exact = keep
            if keep {
                var effective = NSRange()
                let value = s.attribute(.stAnchor, at: content.location, longestEffectiveRange: &effective, in: content) as? String
                exact = value == id && effective == content
            }
            let tail = NSRange(location: contentEnd, length: NSMaxRange(para) - contentEnd)
            var tailClean = true
            if tail.length > 0 {
                s.enumerateAttribute(.stAnchor, in: tail, options: []) { value, _, stop in
                    if value != nil { tailClean = false; stop.pointee = true }
                }
            }
            if exact && tailClean { continue }
            changed = true
            s.removeAttribute(.stAnchor, range: para)
            if keep { s.addAttribute(.stAnchor, value: id, range: content) }
        }
        return changed
    }

    /// Drops the anchors in `incoming` that `existing` already has, so pasting a copy of a
    /// heading never takes its links away from the original.
    static func removeDuplicateAnchors(in incoming: NSMutableAttributedString, existing: NSAttributedString) {
        var have = Set<String>()
        existing.enumerateAttribute(.stAnchor, in: NSRange(location: 0, length: existing.length), options: []) { value, _, _ in
            if let id = value as? String { have.insert(id) }
        }
        guard !have.isEmpty else { return }
        incoming.enumerateAttribute(.stAnchor, in: NSRange(location: 0, length: incoming.length), options: []) { value, range, _ in
            if let id = value as? String, have.contains(id) { incoming.removeAttribute(.stAnchor, range: range) }
        }
    }

    // MARK: Export

    /// For a Markdown file: a chip linking to a heading in the same note becomes a link to the
    /// heading's slug (`#shopping-list`), which Markdown viewers follow; one with no title of
    /// its own gets the heading's text as its title.
    static func localizingLinks(_ s: NSAttributedString, noteID: UUID, headings: [NoteHeading]) -> NSAttributedString {
        let out = NSMutableAttributedString(attributedString: s)
        s.enumerateAttribute(.attachment, in: NSRange(location: 0, length: s.length), options: []) { value, range, _ in
            guard let chip = (value as? LinkChipAttachment)?.chip, let target = NoteLinkTarget(chip.url),
                  target.note == noteID, let fragment = target.fragment,
                  let heading = resolve(fragment, in: headings) else { return }
            let title = chip.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? heading.text : chip.title
            out.addAttribute(.attachment, value: LinkChipAttachment(LinkChip(url: "#" + heading.slug, title: title)), range: range)
        }
        return out
    }
}

// MARK: - The menu of headings

extension NoteTextView {
    /// The headings in this note as it stands, worked out again only after an edit.
    var headings: [NoteHeading] {
        if let cached = headingCache { return cached }
        let found = HeadingLinks.headings(in: ownedStorage, code: fencedBlocks)
        headingCache = found
        return found
    }

    /// The anchor of the paragraph starting at `location`, given it one if it has none yet.
    func ensureAnchor(forParagraphAt location: Int) -> String? {
        guard location < ns.length else { return nil }
        let para = ns.paragraphRange(for: NSRange(location: location, length: 0))
        let contentEnd = LineParser.parse(ownedStorage, paragraphRange: para).contentEnd
        guard para.location == location, contentEnd > location else { return nil }
        if let id = ownedStorage.attribute(.stAnchor, at: location, effectiveRange: nil) as? String { return id }
        let id = HeadingLinks.newAnchorID()
        let wasRestyling = isRestyling
        isRestyling = true
        ownedStorage.addAttribute(.stAnchor, value: id, range: NSRange(location: location, length: contentEnd - location))
        isRestyling = wasRestyling
        recordLine(at: location)
        headingCache = nil
        onAnchorChange?()
        return id
    }

    /// Notes the anchor of each line whose text (all of it, not its line break) `ranges` replace, so a heading retyped
    /// whole keeps its links: the anchor goes back on the line once the edit settles, if its style is the same.
    func keepAnchors(_ ranges: [NSRange], _ strings: [String]?) {
        guard let strings, strings.count == ranges.count else { return }
        var shift = 0
        for (range, string) in zip(ranges, strings).sorted(by: { $0.0.location < $1.0.location }) {
            defer { shift += (string as NSString).length - range.length }
            guard range.length > 0, NSMaxRange(range) <= ns.length else { continue }
            let para = ns.paragraphRange(for: NSRange(location: range.location, length: 0))
            let line = LineParser.parse(ownedStorage, paragraphRange: para)
            guard range.location <= line.contentStart, NSMaxRange(range) == line.contentEnd,
                  let id = ownedStorage.attribute(.stAnchor, at: para.location, effectiveRange: nil) as? String else { continue }
            anchorsToKeep.append((range.location + shift, id, ownedStorage.lineStyle(atParagraph: para.location)))
        }
    }

    /// Puts back the anchors `keepAnchors` noted, on lines that kept their style and lost their anchor.
    func restoreKeptAnchors() {
        guard !anchorsToKeep.isEmpty else { return }
        defer { anchorsToKeep = [] }
        let all = NSRange(location: 0, length: ownedStorage.length)
        for kept in anchorsToKeep where kept.location < ns.length {
            var elsewhere = false
            ownedStorage.enumerateAttribute(.stAnchor, in: all, options: []) { value, _, stop in
                if value as? String == kept.id { elsewhere = true; stop.pointee = true }
            }
            let para = ns.paragraphRange(for: NSRange(location: kept.location, length: 0))
            let contentEnd = LineParser.parse(ownedStorage, paragraphRange: para).contentEnd
            guard !elsewhere, contentEnd > para.location, ownedStorage.lineStyle(atParagraph: para.location) == kept.style,
                  ownedStorage.attribute(.stAnchor, at: para.location, effectiveRange: nil) == nil else { continue }
            ownedStorage.addAttribute(.stAnchor, value: kept.id, range: NSRange(location: para.location, length: contentEnd - para.location))
            headingCache = nil
        }
    }

    /// Tidies anchors after an edit, and tells other notes when the headings' text changed,
    /// so chips showing a heading's text can follow it.
    func refreshAnchors() {
        let wasRestyling = isRestyling
        isRestyling = true
        HeadingLinks.normalize(ownedStorage)
        isRestyling = wasRestyling
        let old = headingCache
        headingCache = nil
        let new = headings
        readerContents.update()
        if old.map({ $0.map(\.text) }) != new.map(\.text) || old.map({ $0.map(\.location) }) != new.map(\.location) {
            NotificationCenter.default.post(name: .noteHeadingsDidChange, object: self)
        }
    }

    /// Chips linking to notes or headings are laid out again, since the titles they show, or
    /// whether what they link to is still there, may have changed.
    @objc func refreshNoteLinkChips(_ notification: Notification? = nil) {
        guard ownedStorage.length > 0 else { return }
        // Only chips linking to the note that changed, when it's known which one did: every
        // note is saved after each pause in typing.
        let changed = notification?.userInfo?["id"] as? UUID ?? (notification?.object as? NoteTextView)?.noteID
        var ranges: [NSRange] = []
        ownedStorage.enumerateAttribute(.attachment, in: NSRange(location: 0, length: ownedStorage.length), options: []) { value, range, _ in
            // Those with titles of their own too, since they're greyed out once what they link to is gone.
            guard let chip = (value as? LinkChipAttachment)?.chip, chip.isNoteLink else { return }
            if let changed, NoteLinkTarget(chip.url)?.note != changed { return }
            ranges.append(range)
        }
        for range in ranges {
            noteLayoutManager.invalidateLayout(forCharacterRange: range, actualCharacterRange: nil)
            noteLayoutManager.invalidateDisplay(forCharacterRange: range)
        }
    }

    /// Follows a link to a note or a heading. A heading in this note is scrolled to here.
    func follow(_ target: NoteLinkTarget) {
        if let noteID, target.note == noteID {
            if let fragment = target.fragment, !revealHeading(fragment) { NSSound.beep() }
            return
        }
        guard let provider = Self.noteLinks, provider.open(target) else { NSSound.beep(); return }
    }

    /// Scrolls the heading `fragment` names to the top of the note, expanding any collapsed
    /// section it's in (and its own), puts the caret at its end and flashes it.
    @discardableResult
    func revealHeading(_ fragment: String) -> Bool {
        guard let heading = HeadingLinks.resolve(fragment, in: headings) else { return false }
        revealHeading(at: heading.location)
        return true
    }

    /// Scrolls the heading whose paragraph starts at `location` to the top of the note,
    /// expanding any collapsed section it's in (and its own), puts the caret at its end and
    /// flashes it.
    func revealHeading(at location: Int) {
        guard location < ns.length else { return }
        let para = ns.paragraphRange(for: NSRange(location: location, length: 0))
        revealFolds(containing: [NSRange(location: para.location, length: 0)])
        if isCollapsed(para) { setCollapsed(false, [para]) }
        let prefix = LineParser.parse(ownedStorage, paragraphRange: para)
        let start = prefix.contentStart
        setSelectedRange(NSRange(location: prefix.contentEnd, length: 0))
        if let container = textContainer { noteLayoutManager.ensureLayout(for: container) }
        if let scroll = enclosingScrollView {
            let clip = scroll.contentView
            let top = rect(forCharacterAt: para.location).minY - textContainerInset.height
            var bounds = clip.bounds
            bounds.origin.y = max(0, top)
            clip.setBoundsOrigin(clip.constrainBoundsRect(bounds).origin)
            scroll.reflectScrolledClipView(clip)
        }
        let text = NSRange(location: start, length: max(0, prefix.contentEnd - start))
        if text.length > 0, window?.isVisible == true { showFindIndicator(for: text) }
    }

    // MARK: Copying links

    /// Puts a link to `target` on the pasteboard as its address, which pasted into a note
    /// becomes a chip.
    static func copyLink(to target: NoteLinkTarget, pasteboard: NSPasteboard = .general) {
        pasteboard.clearContents()
        pasteboard.setString(target.url, forType: .string)
        pasteboard.setString(target.url, forType: .URL)
    }

    /// The heading whose paragraph holds `index`.
    func heading(at index: Int) -> NoteHeading? {
        guard ns.length > 0 else { return nil }
        let para = ns.paragraphRange(for: NSRange(location: min(index, ns.length - 1), length: 0))
        return headings.first { $0.location == para.location }
    }

    /// The link to the heading whose paragraph holds `index`, giving it an anchor if it has none.
    func linkToHeading(at index: Int) -> NoteLinkTarget? {
        guard let noteID, let heading = heading(at: index),
              let anchor = ensureAnchor(forParagraphAt: heading.location) else { return nil }
        return NoteLinkTarget(note: noteID, fragment: anchor)
    }

    /// Right-clicking a heading offers to copy a link to it.
    func addHeadingLinkItem(to menu: NSMenu, for event: NSEvent) {
        let index = characterIndexForInsertion(at: convert(event.locationInWindow, from: nil))
        guard noteID != nil, heading(at: index) != nil else { return }
        let item = NSMenuItem(title: "Copy Link to This Heading", action: #selector(copyHeadingLink(_:)), keyEquivalent: "")
        item.target = self
        item.representedObject = index
        menu.insertItem(item, at: 0)
        menu.insertItem(.separator(), at: 1)
    }

    @objc func copyHeadingLink(_ sender: NSMenuItem) {
        guard let index = sender.representedObject as? Int, let target = linkToHeading(at: index) else { return NSSound.beep() }
        Self.copyLink(to: target)
    }

    /// Everywhere a link can go: this note and its headings, then other notes (open, then
    /// archived), each followed by its headings.
    func linkTargetOptions() -> [LinkTargetOption] {
        var options: [LinkTargetOption] = []
        if let noteID {
            let title = Self.noteLinks?.title(for: NoteLinkTarget(note: noteID)) ?? "New Note"
            options.append(LinkTargetOption(note: noteID, noteTitle: title, heading: nil, isArchived: false, isThisNote: true))
            options += headings.map { LinkTargetOption(note: noteID, noteTitle: title, heading: $0, isArchived: false, isThisNote: true) }
        }
        for note in (Self.noteLinks?.linkableNotes() ?? []) where note.id != noteID {
            options.append(LinkTargetOption(note: note.id, noteTitle: note.title, heading: nil, isArchived: note.isArchived))
            options += note.headings.map { LinkTargetOption(note: note.id, noteTitle: note.title, heading: $0, isArchived: note.isArchived) }
        }
        return options
    }

    /// The address of a link to `option`, giving its heading an anchor if it has none yet, and
    /// the title a chip with no title of its own shows.
    func link(to option: LinkTargetOption) -> (address: String, title: String)? {
        guard let heading = option.heading else { return (NoteLinkTarget(note: option.note).url, option.title.text) }
        let anchor = option.isThisNote ? ensureAnchor(forParagraphAt: heading.location)
                                       : Self.noteLinks?.anchor(for: heading, inNote: option.note)
        guard let anchor else { return nil }
        return (NoteLinkTarget(note: option.note, fragment: anchor).url, option.title.text)
    }

    /// The link editor's list of places to link to, for filtering as the address is typed.
    func linkSuggestions() -> [LinkChipEditor.Suggestion] {
        linkTargetOptions().map { option in
            LinkChipEditor.Suggestion(note: option.noteTitle, heading: option.heading?.text, level: option.heading?.level ?? 0,
                                      isArchived: option.isArchived, isThisNote: option.isThisNote) { [weak self] in
                self?.link(to: option)
            }
        }
    }
}

/// Somewhere a link can go: a note, or a heading in one.
struct LinkTargetOption {
    var note: UUID
    var noteTitle: String
    var heading: NoteHeading?
    var isArchived: Bool
    /// The note the link is in.
    var isThisNote = false

    /// What a chip linking here shows when it has no title of its own.
    var title: LinkTitle { LinkTitle(note: noteTitle, heading: heading?.text) }
}

extension Notification.Name {
    /// Posted by a note's text view when its headings' text changes.
    static let noteHeadingsDidChange = Notification.Name("SticklerNoteHeadingsDidChange")
}
