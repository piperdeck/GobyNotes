import AppKit
import GobyCore
import GobySync

/// The settings that follow a person between devices (`format/Settings.md`), read from and written to the Mac's
/// user defaults. A value this Mac doesn't understand means the default here, and isn't written back.
enum SyncedSettings {
    private static func string(_ v: Any?, _ valid: (String) -> Bool) -> Any? { (v as? String).flatMap { valid($0) ? $0 : nil } }
    private static func bool(_ v: Any?) -> Any? { (v as? NSNumber).flatMap { CFGetTypeID($0) == CFBooleanGetTypeID() ? $0.boolValue : nil } }
    private static func strings(_ v: Any?) -> [String: String]? { v as? [String: String] }

    /// Each synced key, its user default, and the value as this Mac understands it (nil: the default).
    private struct Key {
        let name: String
        let defaultsKey: String
        let read: (Any?) -> Any?
        var toDefaults: (Any) -> Any = { $0 }
        var fromDefaults: (Any) -> Any? = { $0 }
    }

    private static let keys: [Key] = [
        Key(name: "defaultColor", defaultsKey: "defaultColor", read: { string($0) { NoteColor(rawValue: $0) != nil } }),
        Key(name: "defaultFont", defaultsKey: "defaultFont", read: { string($0) { NoteFont(rawValue: $0) != nil } }),
        Key(name: "defaultFontSize", defaultsKey: "defaultFontSize",
            read: { ($0 as? NSNumber).flatMap { bool($0) == nil && $0.doubleValue > 0 ? $0.doubleValue : nil } }),
        Key(name: "autoPairs", defaultsKey: "autoPairs", read: bool),
        Key(name: "autoPairsOff", defaultsKey: "autoPairsOff",
            read: { ($0 as? [String]).map { $0.filter { Settings.AutoPair(rawValue: $0) != nil } } }),
        Key(name: "spellChecking", defaultsKey: "disableSpellcheck", read: bool,
            toDefaults: { !($0 as! Bool) }, fromDefaults: { ($0 as? Bool).map(!) }),
        Key(name: "autoChecklistWidgets", defaultsKey: "autoChecklistWidgets", read: bool),
        Key(name: "codeLineNumbers", defaultsKey: "codeLineNumbers", read: bool),
        Key(name: "stickyHeadings", defaultsKey: "stickyHeadings", read: bool),
        Key(name: "widgetAliases", defaultsKey: "widgetAliases", read: strings),
        Key(name: "stampFormat", defaultsKey: "stampFormat", read: { string($0) { StampFormat(rawValue: $0) != nil } }),
        Key(name: "stampCustomDateTime", defaultsKey: "stampCustomDateTime", read: { $0 as? String }),
        Key(name: "stampCustomDate", defaultsKey: "stampCustomDate", read: { $0 as? String }),
        // Kept as JSON data; `Settings.numlistLevels` gives a level it can't read its default.
        Key(name: "numlistLevels", defaultsKey: "numlistLevels", read: { ($0 as? [[String: Any]]).map { Array($0.prefix(3)) } },
            toDefaults: { (try? JSONSerialization.data(withJSONObject: $0)) ?? Data() },
            fromDefaults: { ($0 as? Data).flatMap { try? JSONSerialization.jsonObject(with: $0) } }),
        Key(name: "tagColors", defaultsKey: "TagColors", read: { strings($0)?.filter { TagColor(rawValue: $0.value) != nil } }),
        Key(name: "highlightColor", defaultsKey: "highlightColor", read: { string($0) { HighlightColor(rawValue: $0) != nil } }),
    ]

    /// This Mac's values, every key with one: as the account's settings for a first connection, and to tell what changed.
    static func json(_ defaults: UserDefaults = .standard) -> [String: Any] {
        var json: [String: Any] = [:]
        for key in keys {
            guard let stored = defaults.object(forKey: key.defaultsKey), let value = key.fromDefaults(stored).flatMap(key.read) else { continue }
            json[key.name] = value
        }
        return json
    }

    /// Takes the account's settings: each key this Mac understands, a missing or unknown one back to its default.
    static func apply(_ json: [String: Any], to defaults: UserDefaults = .standard) {
        for key in keys {
            if let value = key.read(json[key.name]) { defaults.set(key.toDefaults(value), forKey: key.defaultsKey) }
            else { defaults.removeObject(forKey: key.defaultsKey) }
        }
    }

    /// The keys whose values differ, `NSNull` for one gone back to its default: what `PUT /api/settings` is sent.
    static func changes(from old: [String: Any], to new: [String: Any]) -> [String: Any] {
        var changes: [String: Any] = [:]
        for key in Set(old.keys).union(new.keys) {
            let a = old[key] as AnyObject?, b = new[key] as AnyObject?
            if a?.isEqual(b) != true, !(a == nil && b == nil) { changes[key] = new[key] ?? NSNull() }
        }
        return changes
    }

    static func string(_ json: [String: Any]) -> String {
        (try? JSONSerialization.data(withJSONObject: json, options: .sortedKeys)).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
    }

    static func parse(_ string: String) -> [String: Any] {
        (try? JSONSerialization.jsonObject(with: Data(string.utf8))) as? [String: Any] ?? [:]
    }
}
