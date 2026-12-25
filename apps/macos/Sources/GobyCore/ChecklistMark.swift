import Foundation

/// What Done sections, from before checklist widgets, saved in a note, each at a location in its text: a section's
/// header (a U+FFFC), or a copy of an item in one (a U+FFFC standing in for the item's text). In formatVersion 1, also
/// an item that has a copy (the start of its paragraph); in 2, the item's id is in its line's style.
public struct ChecklistMark: Codable, Equatable {
    public enum Kind: String, Codable {
        case done, item, copy
    }

    public var location: Int
    public var kind: Kind
    /// The item's id, for an item or a copy of it.
    public var id: String?
    /// A copy's text as it was last seen, for when its item can't be found.
    public var text: String?

    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()

    enum CodingKeys: String, CodingKey, CaseIterable { case location, kind, id, text }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        location = try c.decode(Int.self, forKey: .location)
        kind = try c.decode(Kind.self, forKey: .kind)
        id = try c.decodeIfPresent(String.self, forKey: .id)
        text = try c.decodeIfPresent(String.self, forKey: .text)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(location, forKey: .location)
        try c.encode(kind, forKey: .kind)
        try c.encodeIfPresent(id, forKey: .id)
        try c.encodeIfPresent(text, forKey: .text)
        try extras.encode(to: encoder)
    }

    public init(location: Int, kind: Kind, id: String? = nil, text: String? = nil) {
        self.location = location
        self.kind = kind
        self.id = id
        self.text = text
    }
}
