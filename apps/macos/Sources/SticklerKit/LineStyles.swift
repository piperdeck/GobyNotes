import AppKit
import SticklerCore

/// The editor's text keeps each paragraph's style as `.stLineStyle` on its first character (set over the whole paragraph
/// when it's given one), and an empty last paragraph's as its `trailingLineStyle`. After each edit, `settleLineStyles`
/// keeps that true: text inserted without a style joins the paragraph it went into (or, starting a paragraph of its
/// own, is body text), and a last paragraph left empty keeps the style the last line had. Only inserted characters and
/// the trailing style change, so undoing an edit restores every style it touched.
extension NSAttributedString {
    /// Where the last paragraph starts: the end, when the text is empty or ends in a line break.
    var lastParagraphStart: Int {
        let ns = string as NSString
        return ns.length == 0 || LineParser.isNewline(ns.character(at: ns.length - 1))
            ? ns.length : ns.paragraphRange(for: NSRange(location: ns.length, length: 0)).location
    }
}

extension NSTextStorage {
    /// `last` is the style the last paragraph had before the edit, and is set to the one it has after.
    /// The last line as an edit found it.
    struct LastLine {
        var style: LineStyleValue?
        var isEmpty = true
        /// Where it starts, moved along by the edits waiting to be settled (`moved(by:)`).
        var start = 0

        /// Moved along by an edit that left `range` (in the text after it) changed by `delta` characters. An edit
        /// right where an empty last line starts fills it, so it starts there still.
        func moved(by range: NSRange, delta: Int) -> LastLine {
            var moved = self
            if start > range.location, start >= range.location + range.length - delta { moved.start += delta }
            else if start > range.location { moved.start = range.location }
            return moved
        }
    }

    /// `newlineAtEnd`: the edit put a line break at the very end, starting an empty last line (of body text).
    func settleLineStyles(editedRange: NSRange, charactersEdited: Bool, newlineAtEnd: Bool, last: inout LastLine) {
        let ns = string as NSString
        let range = NSRange(location: min(editedRange.location, ns.length), length: min(editedRange.length, ns.length - min(editedRange.location, ns.length)))
        if charactersEdited, ns.length > 0 {
            // One more character, for the paragraph a line break at the end of the range starts.
            let reach = NSRange(location: range.location, length: min(range.length + 1, ns.length - range.location))
            let paragraphs = Array(ns.paragraphs(in: ns.paragraphRange(for: reach)))
            // A paragraph that an inserted line break started is new: body text, unless what's inserted has a style.
            let new = Set(paragraphs.filter { $0.location > 0 && attribute(.stLineStyle, at: $0.location - 1, effectiveRange: nil) == nil }
                .map(\.location))
            // Of those, ones split off from the line before it: a line that kept some of its text.
            let split = Set(new.filter { start in
                let before = ns.paragraphRange(for: NSRange(location: start - 1, length: 0))
                var kept = false
                enumerateAttribute(.stLineStyle, in: before, options: []) { value, _, stop in
                    if value != nil { kept = true; stop.pointee = true }
                }
                return kept
            })
            for para in paragraphs {
                if split.contains(para.location), para.location >= NSMaxRange(range) {
                    // The rest of a line split off by a line break inserted into it is body text (Return carries
                    // a list on itself).
                    addAttribute(.stLineStyle, value: LineStyleValue.body, range: para)
                    continue
                }
                if let first = attribute(.stLineStyle, at: para.location, effectiveRange: nil) {
                    // What's inserted after a line's start joins it: only its first character counts, but a line
                    // break inserted there is marked as the line's, so the line after it isn't taken for a new one.
                    // (Typed characters are left be: an attribute edit on every keystroke costs TextKit its layout.)
                    let end = NSMaxRange(para) - 1
                    if end > para.location, LineParser.isNewline(ns.character(at: end)),
                       attribute(.stLineStyle, at: end, effectiveRange: nil) == nil {
                        addAttribute(.stLineStyle, value: first, range: NSRange(location: end, length: 1))
                    }
                    continue
                }
                // Typed into an empty last line, it takes that line's style; typed at a line's start, the line's.
                var style = !new.contains(para.location) && last.isEmpty && (para.location == last.start || NSMaxRange(para) == ns.length) ? last.style ?? .body : .body
                if !new.contains(para.location) {
                    enumerateAttribute(.stLineStyle, in: para, options: []) { value, _, stop in
                        if let value = value as? LineStyleValue { style = value; stop.pointee = true }
                    }
                }
                enumerateAttribute(.stLineStyle, in: para, options: []) { value, run, _ in
                    if value == nil { addAttribute(.stLineStyle, value: style, range: run) }
                }
            }
        }
        let lastStart = lastParagraphStart
        if charactersEdited, lastStart == ns.length {
            // A last line made by a line break at the end is body text (Return carries a list on itself); one emptied
            // keeps the style it had.
            if newlineAtEnd { trailingLineStyle = .body } else if !last.isEmpty { trailingLineStyle = last.style ?? .body }
        }
        last = LastLine(style: lineStyle(atParagraph: lastStart), isEmpty: lastStart == ns.length, start: lastStart)
    }
}

// shortcut: while notes are formatVersion 1 in memory, the editor moves the styles it keeps beside its text out of the
// text when it's given content (`styled`) and back in when it saves (`markedUp`). Both go with B1 of
// specs/initiatives/markdown-characters.md, step 3.
extension NoteDocument {
    /// `s` (formatVersion 1's form, or already styled) with each paragraph's style in `.stLineStyle`, and the heading
    /// marks and moved markers taken out of its text. A paragraph already carrying a style keeps it.
    static func styled(_ s: NSAttributedString) -> NSMutableAttributedString {
        let out = NSMutableAttributedString(attributedString: s)
        out.trailingLineStyle = s.trailingLineStyle
        let ns = NSString(string: s.string)
        let code = CodeParser.fencedBlocks(ns)
        for para in Array(ns.paragraphs()).reversed() {
            guard s.lineStyle(atParagraph: para.location) == nil else { continue }
            var value = LineStyleValue.body
            var cut: NSRange?
            if !code.contains(where: { NSLocationInRange(para.location, $0) }) {
                let prefix = LineParser.parse(ns, paragraphRange: para)
                if prefix.heading > 0, let marks = prefix.headingMarks {
                    value = .heading(prefix.heading)
                    cut = marks
                } else if let marker = prefix.marker, LineStyleValue.migratedMarkers.contains(marker) {
                    value = marker == .numbered ? .numbered(from: s.attribute(.attachment, at: prefix.markerLocation, effectiveRange: nil))
                        : .marker(marker)
                    cut = prefix.markerRange
                }
            }
            out.addAttribute(.stLineStyle, value: value, range: para)
            if let cut {
                out.deleteCharacters(in: cut)
                // A last line left empty keeps its style.
                if NSMaxRange(cut) == out.length + cut.length, para.location == out.length { out.trailingLineStyle = value }
            }
        }
        return out
    }

    /// Gives every character of each paragraph of `s` that has a style (from its first character) that style, so line
    /// breaks added between whole lines don't split them off from their lines (`settleLineStyles`).
    static func fillLineStyles(_ s: NSMutableAttributedString) {
        let ns = s.string as NSString
        for para in ns.paragraphs() {
            guard let style = s.attribute(.stLineStyle, at: para.location, effectiveRange: nil) else { continue }
            s.enumerateAttribute(.stLineStyle, in: para, options: []) { value, run, _ in
                if value == nil { s.addAttribute(.stLineStyle, value: style, range: run) }
            }
        }
    }

    /// `s` in formatVersion 1's form: each moved style written into the text as its marker or heading marks, and no
    /// `.stLineStyle`.
    static func markedUp(_ s: NSAttributedString) -> NSMutableAttributedString {
        let out = NSMutableAttributedString(attributedString: s)
        let ns = s.string as NSString
        for (at, text, style) in marks(of: s).reversed() {
            var attrs = at < ns.length ? s.attributes(at: at, effectiveRange: nil) : [:]
            for key in [NSAttributedString.Key.attachment, .stBold, .stItalic, .stStrikethrough, .stHighlight, .link] { attrs[key] = nil }
            out.insert(NSAttributedString(string: text, attributes: attrs), at: at)
            // A numbered item's options go back into its widget.
            if style.stored.marker == .numbered {
                out.addAttribute(.attachment, value: NumlistAttachment(style.numlistBlock), range: NSRange(location: at, length: 1))
            }
        }
        out.removeAttribute(.stLineStyle, range: NSRange(location: 0, length: out.length))
        return out
    }

    /// Where `markedUp` writes each moved style into `s`'s text, in order: past the line's tabs.
    static func marks(of s: NSAttributedString) -> [(at: Int, text: String, style: LineStyleValue)] {
        let ns = s.string as NSString
        var starts = Array(ns.paragraphs()).map(\.location)
        if ns.length == 0 || LineParser.isNewline(ns.character(at: ns.length - 1)) { starts.append(ns.length) }
        return starts.compactMap { start in
            guard let value = s.lineStyle(atParagraph: start) else { return nil }
            let stored = value.stored
            let text: String
            if stored.heading > 0 {
                text = String(repeating: "#", count: stored.heading) + " "
            } else if let marker = stored.marker, LineStyleValue.migratedMarkers.contains(marker) {
                text = marker.text
            } else {
                return nil
            }
            var at = start
            while at < ns.length, ns.character(at: at) == 0x09 { at += 1 }
            return (at, text, value)
        }
    }
}
