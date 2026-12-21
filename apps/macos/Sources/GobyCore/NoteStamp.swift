import Foundation

/// A date stamp saved in a note: a `:now` (a date and time) or a `:today` (a date), sitting
/// inline in the text like a link chip. In the text it is a single attachment character
/// (U+FFFC) at `location`. It never changes by itself: it keeps the moment it was made, until
/// another is picked.
public struct NoteStamp: Codable, Equatable {
    public enum Kind: String, Codable, CaseIterable {
        /// A date and time.
        case now
        /// A date alone.
        case today

        /// What it's typed as, after the colon.
        public var name: String { rawValue }

        public var showsTime: Bool { self == .now }

        public var other: Kind { self == .now ? .today : .now }

        /// Shown beside the name in the list of widgets.
        public var summary: String {
            switch self {
            case .now: return "A date and time stamp"
            case .today: return "A date stamp"
            }
        }

        /// The kind, as a menu shows it.
        public var title: String { self == .now ? "Date and Time" : "Date Only" }
    }

    public var location: Int
    public var kind: Kind
    /// The moment stamped. A `:today` keeps the time it was made too, unshown, so turning it
    /// into a `:now` and back loses nothing.
    public var date: Date

    public init(location: Int, kind: Kind, date: Date) {
        self.location = location
        self.kind = kind
        self.date = date
    }

    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()

    enum CodingKeys: String, CodingKey, CaseIterable { case location, kind, date }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        location = try c.decode(Int.self, forKey: .location)
        kind = try c.decode(Kind.self, forKey: .kind)
        date = try c.decode(Date.self, forKey: .date)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(location, forKey: .location)
        try c.encode(kind, forKey: .kind)
        try c.encode(date, forKey: .date)
        try extras.encode(to: encoder)
    }

}
