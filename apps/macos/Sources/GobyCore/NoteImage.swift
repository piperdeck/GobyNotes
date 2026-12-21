import CoreGraphics
import Foundation

/// An image saved in a note. In the text it is a single attachment character (U+FFFC) at
/// `location`, on a line of its own; the image itself is a file in the `ImageStore`, kept
/// exactly as it was pasted.
public struct NoteImage: Codable, Equatable {
    public enum Alignment: String, Codable, CaseIterable {
        case left, center, right
    }

    /// A color drawn behind the image, for images whose transparency is hard to see on the paper.
    public enum Background: String, Codable, CaseIterable {
        case white, light, gray, dark, black

        public var displayName: String {
            switch self {
            case .white: return "White"
            case .light: return "Light Gray"
            case .gray: return "Gray"
            case .dark: return "Dark Gray"
            case .black: return "Black"
            }
        }
    }

    /// The part of the image that's shown, as fractions of its full width and height measured
    /// from its top-left corner. The file itself is never changed, so a crop can always be
    /// widened again or removed.
    public struct Crop: Codable, Hashable {
        public var x: Double
        public var y: Double
        public var width: Double
        public var height: Double

        /// Keys this version doesn't know, written back as they were.
        public var extras = UnknownKeys()

        enum CodingKeys: String, CodingKey, CaseIterable { case x, y, width, height }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            x = try c.decode(Double.self, forKey: .x)
            y = try c.decode(Double.self, forKey: .y)
            width = try c.decode(Double.self, forKey: .width)
            height = try c.decode(Double.self, forKey: .height)
            extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
        }

        public func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: CodingKeys.self)
            try c.encode(x, forKey: .x)
            try c.encode(y, forKey: .y)
            try c.encode(width, forKey: .width)
            try c.encode(height, forKey: .height)
            try extras.encode(to: encoder)
        }

        public init(x: Double, y: Double, width: Double, height: Double) {
            self.x = x
            self.y = y
            self.width = width
            self.height = height
        }

        public init(_ rect: CGRect) {
            self.init(x: Double(rect.minX), y: Double(rect.minY), width: Double(rect.width), height: Double(rect.height))
        }

        /// `crop` kept inside the unit square: unchanged when it's already in it (clipping it
        /// anyway would round it), clipped otherwise.
        static func clipped(_ crop: CGRect) -> CGRect {
            let unit = CGRect(x: 0, y: 0, width: 1, height: 1)
            return crop.minX >= 0 && crop.minY >= 0 && crop.maxX <= 1 && crop.maxY <= 1 ? crop : crop.intersection(unit)
        }

        /// A crop kept inside the unit square, or nil when it shows (all but a hair of) the whole image.
        public static func normalized(_ crop: CGRect) -> CGRect? {
            let r = clipped(crop)
            guard r.width > 0, r.height > 0 else { return nil }
            let whole: CGFloat = 0.0005
            return r.minX < whole && r.minY < whole && r.maxX > 1 - whole && r.maxY > 1 - whole ? nil : r
        }

        /// As a rect in the unit square, kept inside it; nil when it's empty or not a number.
        public var rect: CGRect? {
            guard [x, y, width, height].allSatisfy(\.isFinite) else { return nil }
            let r = Self.clipped(CGRect(x: x, y: y, width: width, height: height))
            return r.width > 0 && r.height > 0 ? r : nil
        }

        /// The crop as it's loaded: kept inside the unit square, with its unknown keys, or nil
        /// when it's empty or shows the whole image.
        public var loaded: Crop? {
            guard let r = rect.flatMap(Self.normalized) else { return nil }
            var crop = Crop(r)
            crop.extras = extras
            return crop
        }
    }

    public var location: Int
    /// The image's file name in the `ImageStore`.
    public var file: String
    /// The widest the image is drawn, in points. Nil: it fills the width of the note.
    public var maxWidth: Double?
    public var alignment: Alignment
    public var background: Background?
    /// Nil: the whole image is shown.
    public var crop: Crop?
    /// Keys this version doesn't know, written back as they were.
    public var extras = UnknownKeys()

    public init(location: Int, file: String, maxWidth: Double? = nil, alignment: Alignment = .left,
                background: Background? = nil, crop: Crop? = nil) {
        self.location = location
        self.file = file
        self.maxWidth = maxWidth
        self.alignment = alignment
        self.background = background
        self.crop = crop
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        location = try c.decode(Int.self, forKey: .location)
        file = try c.decode(String.self, forKey: .file)
        maxWidth = try c.decodeIfPresent(Double.self, forKey: .maxWidth)
        alignment = (try? c.decodeIfPresent(Alignment.self, forKey: .alignment)) ?? .left
        background = try? c.decodeIfPresent(Background.self, forKey: .background)
        crop = (try? c.decodeIfPresent(Crop.self, forKey: .crop))?.flatMap(\.loaded)
        extras = try UnknownKeys(from: decoder, known: CodingKeys.self)
    }

    enum CodingKeys: String, CodingKey, CaseIterable { case location, file, maxWidth, alignment, background, crop }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(location, forKey: .location)
        try c.encode(file, forKey: .file)
        try c.encodeIfPresent(maxWidth, forKey: .maxWidth)
        try c.encode(alignment, forKey: .alignment)
        try c.encodeIfPresent(background, forKey: .background)
        try c.encodeIfPresent(crop, forKey: .crop)
        try extras.encode(to: encoder)
    }
}
