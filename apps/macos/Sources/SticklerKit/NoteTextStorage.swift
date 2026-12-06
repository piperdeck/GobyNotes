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
    func settleLineStyles(editedRange: NSRange, charactersEdited: Bool, last: inout LineStyleValue?) {
        let ns = string as NSString
        let range = NSRange(location: min(editedRange.location, ns.length), length: min(editedRange.length, ns.length - min(editedRange.location, ns.length)))
        if charactersEdited, ns.length > 0 {
            for para in ns.paragraphs(in: ns.paragraphRange(for: range)) {
                guard attribute(.stLineStyle, at: para.location, effectiveRange: nil) == nil else { continue }
                // Typed into an empty last line, it takes that line's style.
                var style = NSMaxRange(para) == ns.length ? last ?? .body : .body
                enumerateAttribute(.stLineStyle, in: para, options: []) { value, _, stop in
                    if let value = value as? LineStyleValue { style = value; stop.pointee = true }
                }
                enumerateAttribute(.stLineStyle, in: para, options: []) { value, run, _ in
                    if value == nil { addAttribute(.stLineStyle, value: style, range: run) }
                }
            }
        }
        let lastStart = lastParagraphStart
        if charactersEdited, lastStart == ns.length, NSMaxRange(editedRange) >= ns.length {
            // A last paragraph emptied, or made by a line break at the end, keeps the style the last line had.
            trailingLineStyle = last ?? .body
        }
        last = lineStyle(atParagraph: lastStart)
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
                    value = .marker(marker)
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

    /// `s` in formatVersion 1's form: each moved style written into the text as its marker or heading marks, and no
    /// `.stLineStyle`.
    static func markedUp(_ s: NSAttributedString) -> NSMutableAttributedString {
        let out = NSMutableAttributedString(attributedString: s)
        let ns = s.string as NSString
        for (at, text) in marks(of: s).reversed() {
            var attrs = at < ns.length ? s.attributes(at: at, effectiveRange: nil) : [:]
            for key in [NSAttributedString.Key.attachment, .stBold, .stItalic, .stStrikethrough, .stHighlight, .link] { attrs[key] = nil }
            out.insert(NSAttributedString(string: text, attributes: attrs), at: at)
        }
        out.removeAttribute(.stLineStyle, range: NSRange(location: 0, length: out.length))
        return out
    }

    /// Where `markedUp` writes each moved style into `s`'s text, in order: past the line's tabs.
    static func marks(of s: NSAttributedString) -> [(at: Int, text: String)] {
        let ns = s.string as NSString
        var starts = Array(ns.paragraphs()).map(\.location)
        if ns.length == 0 || LineParser.isNewline(ns.character(at: ns.length - 1)) { starts.append(ns.length) }
        return starts.compactMap { start in
            guard let stored = s.lineStyle(atParagraph: start)?.stored else { return nil }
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
            return (at, text)
        }
    }
}
