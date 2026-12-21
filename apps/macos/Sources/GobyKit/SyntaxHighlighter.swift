import AppKit
import JavaScriptCore
import GobyCore

/// Colors code in fenced blocks whose opening fence names a language (```swift), using
/// highlight.js (Resources/highlight, BSD-3-Clause) run in JavaScriptCore.
final class SyntaxHighlighter {
    static let shared = SyntaxHighlighter()

    /// A run of code and the highlight.js scope it's in (`keyword`, `title.function`…). Runs
    /// nest: an inner run comes after the run it's inside, so coloring them in order leaves
    /// each character the color of the innermost run it's in.
    struct Token: Equatable {
        var range: NSRange
        var scope: String
    }

    private lazy var context: JSContext? = makeContext()
    private var cache: [String: [Token]] = [:]
    private var cacheOrder: [String] = []
    private static let cacheLimit = 64

    /// Where highlight.js is: in the app's resources, or (for the checks, run from the
    /// package) in the source tree's Resources folder.
    private static var scriptURL: URL? {
        if let url = Bundle.main.url(forResource: "highlight", withExtension: "js") { return url }
        let source = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../Resources/highlight/highlight.js").standardizedFileURL
        return FileManager.default.fileExists(atPath: source.path) ? source : nil
    }

    private func makeContext() -> JSContext? {
        guard let url = Self.scriptURL, let script = try? String(contentsOf: url, encoding: .utf8),
              let context = JSContext() else { return nil }
        context.evaluateScript(script)
        // Walks highlight.js's tree of scopes into flat [start, length, scope] runs, counted
        // in UTF-16 units, as NSString counts.
        context.evaluateScript("""
        function gobyTokens(code, language) {
            if (typeof hljs === "undefined" || !hljs.getLanguage(language)) return null;
            const result = hljs.highlight(code, { language: language, ignoreIllegals: true });
            const root = result._emitter && result._emitter.rootNode;
            if (!root) return null;
            const out = [];
            let pos = 0;
            function walk(node) {
                if (typeof node === "string") { pos += node.length; return; }
                const start = pos, index = out.length;
                if (node.scope) out.push([start, 0, node.scope]);
                (node.children || []).forEach(walk);
                if (node.scope) out[index][1] = pos - start;
            }
            walk(root);
            return out;
        }
        function gobyKnows(language) {
            return typeof hljs !== "undefined" && !!hljs.getLanguage(language);
        }
        """)
        guard context.objectForKeyedSubscript("hljs")?.isUndefined == false else { return nil }
        return context
    }

    /// Whether highlight.js knows the language (or alias) named on a fence.
    func knows(_ language: String) -> Bool {
        guard !language.isEmpty, let context else { return false }
        return context.objectForKeyedSubscript("gobyKnows")?.call(withArguments: [language.lowercased()])?.toBool() ?? false
    }

    /// The runs of `code` in `language`, or nil when the language isn't known.
    func tokens(_ code: String, language: String) -> [Token]? {
        let language = language.lowercased()
        let key = language + "\u{0}" + code
        if let cached = cache[key] { return cached }
        guard let context, let value = context.objectForKeyedSubscript("gobyTokens")?.call(withArguments: [code, language]),
              !value.isNull, !value.isUndefined, let rows = value.toArray() else { return nil }
        let tokens: [Token] = rows.compactMap { row in
            guard let row = row as? [Any], row.count == 3,
                  let start = (row[0] as? NSNumber)?.intValue, let length = (row[1] as? NSNumber)?.intValue,
                  let scope = row[2] as? String, length > 0 else { return nil }
            return Token(range: NSRange(location: start, length: length), scope: scope)
        }
        cache[key] = tokens
        cacheOrder.append(key)
        if cacheOrder.count > Self.cacheLimit { cache[cacheOrder.removeFirst()] = nil }
        return tokens
    }

    /// The language named on an opening fence (```swift → "swift"), or nil.
    static func language(ofFence ns: NSString, paragraph: NSRange) -> String? {
        let line = ns.substring(with: paragraph).trimmingCharacters(in: .whitespacesAndNewlines)
        guard let fence = line.range(of: "```") else { return nil }
        let name = line[fence.upperBound...].trimmingCharacters(in: .whitespaces)
        return name.isEmpty ? nil : name
    }

    /// Colors the code of the fenced block `block` (its fences included in the range) by its
    /// language, if its opening fence names one highlight.js knows.
    static func highlight(_ storage: NSTextStorage, block: NSRange) {
        let ns = storage.string as NSString
        let opening = ns.paragraphRange(for: NSRange(location: block.location, length: 0))
        guard let language = language(ofFence: ns, paragraph: opening), NSMaxRange(opening) < NSMaxRange(block) else { return }
        let closing = ns.paragraphRange(for: NSRange(location: NSMaxRange(block) - 1, length: 0))
        let codeStart = NSMaxRange(opening)
        let codeEnd = max(codeStart, closing.location)
        guard codeEnd > codeStart,
              let tokens = shared.tokens(ns.substring(with: NSRange(location: codeStart, length: codeEnd - codeStart)),
                                         language: language) else { return }
        for token in tokens {
            guard let color = color(forScope: token.scope) else { continue }
            let range = NSRange(location: codeStart + token.range.location, length: token.range.length)
            guard NSMaxRange(range) <= codeEnd else { continue }
            storage.addAttribute(.foregroundColor, value: color, range: range)
        }
    }

    // MARK: Colors

    /// The color for a highlight.js scope, nil to leave it the code's own color. Something
    /// like Xcode's default theme, deepened a little to read on colored paper.
    static func color(forScope scope: String) -> NSColor? {
        let parts = scope.split(separator: ".").map(String.init)
        guard let base = parts.first else { return nil }
        switch base {
        case "keyword", "selector-tag", "doctag": return Self.keyword
        case "built_in", "type", "class": return Self.type
        case "title":
            return parts.contains("function_") ? Self.function : Self.type
        case "string", "regexp", "char", "symbol", "link", "selector-attr", "selector-pseudo": return Self.string
        case "number", "literal": return Self.number
        case "comment", "quote": return Self.comment
        case "meta", "section": return Self.meta
        case "attr", "attribute", "property", "variable", "template-variable", "params", "selector-id", "selector-class":
            return parts.contains("language_") ? Self.keyword : Self.property
        case "tag", "name": return Self.tag
        case "subst": return nil
        case "addition": return Self.addition
        case "deletion": return Self.deletion
        case "bullet", "operator", "punctuation": return Self.punctuation
        default: return nil
        }
    }

    private static func dynamic(_ name: String, _ light: UInt32, _ dark: UInt32) -> NSColor {
        let l = NotePalette.rgb(light), d = NotePalette.rgb(dark)
        return NSColor(name: "GobySyntax-\(name)") { Theme.isDark($0) ? d : l }
    }

    static let keyword = dynamic("keyword", 0x9B2393, 0xFF7AB2)
    static let type = dynamic("type", 0x0B4F79, 0x5DD8FF)
    static let function = dynamic("function", 0x326D74, 0x67B7A4)
    static let string = dynamic("string", 0xB8180F, 0xFF8170)
    static let number = dynamic("number", 0x1C00CF, 0xD9C97C)
    static let comment = NSColor(name: "GobySyntax-comment") { appearance in
        Theme.isDark(appearance) ? NSColor(white: 1, alpha: 0.45) : NSColor(white: 0, alpha: 0.45)
    }
    static let meta = dynamic("meta", 0x643820, 0xFD8F3F)
    static let property = dynamic("property", 0x0F5E8F, 0x4EB0CC)
    static let tag = dynamic("tag", 0x0B4F79, 0x5DD8FF)
    static let addition = dynamic("addition", 0x1A7F37, 0x7EE787)
    static let deletion = dynamic("deletion", 0xB31D28, 0xFFA198)
    static let punctuation = NSColor(name: "GobySyntax-punctuation") { appearance in
        Theme.isDark(appearance) ? NSColor(white: 1, alpha: 0.7) : NSColor(white: 0, alpha: 0.7)
    }
}
