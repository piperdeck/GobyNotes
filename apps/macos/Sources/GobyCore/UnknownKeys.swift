import Foundation

/// Any JSON value, kept exactly as it was read so it can be written back.
public enum JSONValue: Codable, Hashable {
    case null
    case bool(Bool)
    case int(Int)
    case double(Double)
    case string(String)
    case array([JSONValue])
    case object([String: JSONValue])

    public init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null }
        else if let v = try? c.decode(Bool.self) { self = .bool(v) }
        else if let v = try? c.decode(Int.self) { self = .int(v) }
        else if let v = try? c.decode(Double.self) { self = .double(v) }
        else if let v = try? c.decode(String.self) { self = .string(v) }
        else if let v = try? c.decode([JSONValue].self) { self = .array(v) }
        else { self = .object(try c.decode([String: JSONValue].self)) }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .null: try c.encodeNil()
        case .bool(let v): try c.encode(v)
        case .int(let v): try c.encode(v)
        case .double(let v): try c.encode(v)
        case .string(let v): try c.encode(v)
        case .array(let v): try c.encode(v)
        case .object(let v): try c.encode(v)
        }
    }
}

/// The keys of a saved object that this version doesn't know (written by a newer Goby, or
/// another app), kept so that saving the object writes them back as they were rather than
/// losing them. See "Unknown data" in format/NoteFormat.md.
public struct UnknownKeys: Hashable {
    public var values: [String: JSONValue] = [:]

    public init() {}

    private struct AnyKey: CodingKey {
        var stringValue: String
        var intValue: Int? { nil }
        init(stringValue: String) { self.stringValue = stringValue }
        init?(intValue: Int) { nil }
    }

    /// Every key of the object being decoded that isn't in `known`.
    public init<Key: CodingKey & CaseIterable>(from decoder: Decoder, known: Key.Type, alsoKnown: [String] = []) throws {
        try self.init(from: decoder, known: Key.allCases.map(\.stringValue) + alsoKnown)
    }

    /// Every key of the object being decoded that isn't in `known`.
    public init(from decoder: Decoder, known: [String]) throws {
        let c = try decoder.container(keyedBy: AnyKey.self)
        let skip = Set(known)
        for key in c.allKeys where !skip.contains(key.stringValue) {
            values[key.stringValue] = try c.decode(JSONValue.self, forKey: key)
        }
    }

    /// Writes the keys back, alongside the known ones written to the same encoder.
    public func encode(to encoder: Encoder) throws {
        guard !values.isEmpty else { return }
        var c = encoder.container(keyedBy: AnyKey.self)
        for (key, value) in values { try c.encode(value, forKey: AnyKey(stringValue: key)) }
    }
}
