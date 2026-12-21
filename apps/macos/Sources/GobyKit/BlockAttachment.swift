import AppKit
import GobyCore

/// An attachment standing for one of a note's objects (a link chip, an image, a table, a
/// widget…): a single U+FFFC character whose cell draws its `block`.
protocol BlockAttachment: NSTextAttachment {
    associatedtype Block
    var block: Block { get }
    init(_ block: Block)
}

extension BlockAttachment {
    /// One character standing for `block`, with `attributes`.
    static func string(for block: Block, attributes: [NSAttributedString.Key: Any] = [:]) -> NSMutableAttributedString {
        var attrs = attributes
        attrs[.attachment] = Self(block)
        return NSMutableAttributedString(string: "\u{FFFC}", attributes: attrs)
    }
}

extension NSAttributedString {
    /// Each attachment of type `A` in `range` (all of the string by default), with its location,
    /// in order.
    func attachments<A: NSTextAttachment>(_: A.Type, in range: NSRange? = nil) -> [(location: Int, attachment: A)] {
        var found: [(location: Int, attachment: A)] = []
        enumerateAttribute(.attachment, in: range ?? NSRange(location: 0, length: length), options: []) { value, run, _ in
            guard let attachment = value as? A else { return }
            for i in 0..<run.length { found.append((run.location + i, attachment)) }
        }
        return found
    }

    /// Where the first attachment `matching` is, if there is one.
    func location<A: NSTextAttachment>(of _: A.Type, where matching: (A) -> Bool) -> Int? {
        var found: Int?
        enumerateAttribute(.attachment, in: NSRange(location: 0, length: length), options: []) { value, run, stop in
            if let attachment = value as? A, matching(attachment) { found = run.location; stop.pointee = true }
        }
        return found
    }

    /// Whether the string holds images or tables, which sit on lines of their own.
    var holdsLineObjects: Bool {
        location(of: NSTextAttachment.self) { $0 is ImageAttachment || $0 is TableAttachment } != nil
    }

    /// Where `attachment` is, if it's in the string.
    func location(of attachment: NSTextAttachment) -> Int? {
        location(of: NSTextAttachment.self) { $0 === attachment }
    }
}
