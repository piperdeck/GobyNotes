import AppKit
import SticklerCore
import SticklerRust

/// The note as the Rust core keeps it while it's open (`OpenNote`, core/src/open_note.rs): every edit to the text storage,
/// its characters and its paragraphs' line styles, goes to it from `textStorage(_:didProcessEditing:…)`, and the editor
/// asks it about the note's structure (specs/initiatives/rust-core.md, step 5).
extension NoteTextView {
    /// Mismatches between the core's answers and the Swift parsers', in a debug build (the checks fail on any).
    nonisolated(unsafe) static var coreMismatches: [String] = []

    /// Passes an edit to the core: the characters it replaced, and the styles of the paragraphs it touched.
    func mirrorEdit(_ mask: NSTextStorageEditActions, range: NSRange, delta: Int) {
        let ns = ownedStorage.string as NSString
        if mask.contains(.editedCharacters) {
            coreNote.edit(location: UInt32(range.location), length: UInt32(range.length - delta), replacement: ns.substring(with: range))
        }
        var styles: [ParagraphStyle] = []
        func add(_ location: Int) {
            let style = ownedStorage.lineStyle(atParagraph: location)?.style
            styles.append(ParagraphStyle(location: UInt32(location), style: style?.style ?? "body", level: UInt32(max(0, style?.level ?? 0))))
        }
        let covered = ns.paragraphRange(for: NSRange(location: min(range.location, ns.length), length: min(range.length, ns.length - min(range.location, ns.length))))
        var location = covered.location
        while location < NSMaxRange(covered) {
            add(location)
            location = NSMaxRange(ns.paragraphRange(for: NSRange(location: location, length: 0)))
        }
        // The empty last paragraph after a final line break: its style is the trailing one.
        if location == ns.length, ns.length == 0 || LineParser.isNewline(ns.character(at: ns.length - 1)) { add(ns.length) }
        coreNote.setStyles(styles: styles)
    }

    /// Every complete fenced code block in the note, from the core.
    var fencedBlocks: [NSRange] {
        let blocks = coreNote.fencedBlocks().map { NSRange(location: Int($0.location), length: Int($0.length)) }
        #if DEBUG
        let swift = CodeParser.fencedBlocks(ownedStorage)
        if blocks != swift || coreNote.text() != ownedStorage.string {
            Self.coreMismatches.append("fenced blocks \(blocks) where Swift has \(swift)\(coreNote.text() != ownedStorage.string ? ", and the text differs" : "")")
        }
        #endif
        return blocks
    }
}
