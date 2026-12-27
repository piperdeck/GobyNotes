import AppKit

// MARK: - Animated images

/// The frames of an animated image (GIF, animated PNG or WebP) and how long each shows.
/// Frames are decoded as they're first drawn. It loops forever, as browsers do.
final class ImageAnimation {
    private let source: CGImageSource
    /// When each frame ends, from the start of a loop.
    private let ends: [CFTimeInterval]
    /// Frames already decoded. A long animation's frames don't all stay: past the limit, the
    /// ones least used are decoded again when they next show.
    private let frames: NSCache<NSNumber, NSImage> = {
        let cache = NSCache<NSNumber, NSImage>()
        cache.totalCostLimit = 64 << 20  // bytes of decoded pixels
        return cache
    }()

    var frameCount: Int { ends.count }
    var duration: CFTimeInterval { ends.last ?? 0 }
    /// The shortest time any frame shows, which is how often the note checks for a new one.
    let shortestFrame: CFTimeInterval

    init?(url: URL) {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let count = CGImageSourceGetCount(source)
        guard count > 1 else { return nil }
        var ends: [CFTimeInterval] = []
        var total: CFTimeInterval = 0
        var shortest = CFTimeInterval.infinity
        for i in 0..<count {
            let delay = Self.delay(of: source, at: i)
            total += delay
            shortest = min(shortest, delay)
            ends.append(total)
        }
        self.source = source
        self.ends = ends
        shortestFrame = shortest
    }

    /// How long frame `i` shows. Like browsers, very short delays (often 0, meaning "as fast as
    /// possible") are taken as a tenth of a second.
    private static func delay(of source: CGImageSource, at i: Int) -> CFTimeInterval {
        let props = CGImageSourceCopyPropertiesAtIndex(source, i, nil) as? [CFString: Any] ?? [:]
        let keys: [(CFString, CFString, CFString)] = [
            (kCGImagePropertyGIFDictionary, kCGImagePropertyGIFUnclampedDelayTime, kCGImagePropertyGIFDelayTime),
            (kCGImagePropertyPNGDictionary, kCGImagePropertyAPNGUnclampedDelayTime, kCGImagePropertyAPNGDelayTime),
            (kCGImagePropertyWebPDictionary, kCGImagePropertyWebPUnclampedDelayTime, kCGImagePropertyWebPDelayTime),
        ]
        for (dict, unclamped, clamped) in keys {
            guard let d = props[dict] as? [CFString: Any] else { continue }
            let value = (d[unclamped] as? Double).flatMap { $0 > 0 ? $0 : nil } ?? (d[clamped] as? Double) ?? 0
            return value < 0.02 ? 0.1 : value
        }
        return 0.1
    }

    /// The frame showing at `time` (in seconds, from any fixed start).
    func frameIndex(at time: CFTimeInterval) -> Int {
        guard duration > 0 else { return 0 }
        let t = time.truncatingRemainder(dividingBy: duration)
        return ends.firstIndex { t < $0 } ?? (frameCount - 1)
    }

    func frame(_ i: Int, size: NSSize?) -> NSImage? {
        if let frame = frames.object(forKey: i as NSNumber) { return frame }
        guard let cg = CGImageSourceCreateImageAtIndex(source, i, nil) else { return nil }
        let frame = NSImage(cgImage: cg, size: size ?? NSSize(width: cg.width, height: cg.height))
        frames.setObject(frame, forKey: i as NSNumber, cost: cg.bytesPerRow * cg.height)
        return frame
    }
}
