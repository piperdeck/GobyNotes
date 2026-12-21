import Foundation

/// A paragraph that links point to (a heading, when it was linked to), saved as where it
/// starts in the text and its id.
public struct NoteAnchor: Codable, Equatable {
    public var location: Int
    public var id: String

    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()

    enum CodingKeys: String, CodingKey, CaseIterable { case location, id }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        location = try c.decode(Int.self, forKey: .location)
        id = try c.decode(String.self, forKey: .id)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(location, forKey: .location)
        try c.encode(id, forKey: .id)
        try extras.encode(to: encoder)
    }

    public init(location: Int, id: String) {
        self.location = location
        self.id = id
    }
}
