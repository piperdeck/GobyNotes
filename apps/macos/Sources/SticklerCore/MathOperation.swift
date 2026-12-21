import Foundation
import SticklerRust

extension NSAttributedString.Key {
    /// Display-only: a number a math line works with (`false`), or an empty slot for one (`true`).
    public static let stMathTerm = NSAttributedString.Key("app.stickler.mathTerm")
}

/// Something math can do, offered in a list in math areas (type `@`, or ⌘.) and pasted in
/// with an empty slot (`□`) for each number it needs.
public struct MathOperation: Equatable {
    /// What's pasted in, with `□` for each number.
    public var template: String
    public var name: String

    public static let all = matching("")

    /// The operations whose name or keywords start with `query` (any word of them), as the core finds them.
    public static func matching(_ query: String) -> [MathOperation] { mathOperations(query: query).map { .init(template: $0.title, name: $0.detail) } }
}

/// The math operations offered at the caret in a math area.
public struct OperationCompletion: Equatable {
    /// What a chosen operation replaces: the typed `@` and what follows it, or the selection.
    public var range: NSRange
    public var query: String
    public var matches: [MathOperation]
    public var selected: Int
    /// Opened with the keyboard shortcut rather than by typing `@`. The selected text, if
    /// any, goes in the operation's first slot.
    public var explicit = false

    public init(range: NSRange, query: String, matches: [MathOperation], selected: Int, explicit: Bool = false) {
        self.range = range
        self.query = query
        self.matches = matches
        self.selected = selected
        self.explicit = explicit
    }

    public var selectedOperation: MathOperation { matches[selected] }
}

