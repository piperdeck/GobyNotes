import Foundation

/// A web link saved in a note. In the text it is a single attachment character (U+FFFC) at
/// `location`; the editor shows it as a chip with the page's icon and title.
public struct NoteLink: Codable, Equatable {
    public var location: Int
    public var url: String
    public var title: String
    /// PNG data for the chip's icon, if the page has one (or one was chosen by hand).
    public var icon: Data?
    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()

    enum CodingKeys: String, CodingKey, CaseIterable { case location, url, title, icon }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        location = try c.decode(Int.self, forKey: .location)
        url = try c.decode(String.self, forKey: .url)
        title = try c.decode(String.self, forKey: .title)
        icon = try c.decodeIfPresent(Data.self, forKey: .icon)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(location, forKey: .location)
        try c.encode(url, forKey: .url)
        try c.encode(title, forKey: .title)
        try c.encodeIfPresent(icon, forKey: .icon)
        try extras.encode(to: encoder)
    }

    public init(location: Int, url: String, title: String, icon: Data? = nil) {
        self.location = location
        self.url = url
        self.title = title
        self.icon = icon
    }

}
