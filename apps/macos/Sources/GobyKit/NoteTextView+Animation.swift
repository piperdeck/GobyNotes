import AppKit
import GobyCore

/// Keeps a note's animated images (GIFs, say) moving while it's on screen.
final class ImageAnimator {
    var timer: Timer?

    func stop() {
        timer?.invalidate()
        timer = nil
    }

    deinit { timer?.invalidate() }
}

extension NoteTextView {
    /// The animated images in the note, with where each is in the text.
    var animatedImages: [(Int, ImageBlock)] {
        ownedStorage.attachments(ImageAttachment.self).map { ($0.location, $0.attachment.block) }.filter { $0.1.animation != nil }
    }

    /// Starts the clock if the note holds animated images and is in a window, and stops it otherwise.
    func updateImageAnimation() {
        let shortest = window == nil ? nil : (animatedImages.map(\.1) + tableViews.values.flatMap { $0.animatedImages.map(\.1) })
            .compactMap { $0.animation?.shortestFrame }.min()
        guard let shortest else { return imageAnimator.stop() }
        let interval = max(1.0 / 60, shortest / 2)
        if let timer = imageAnimator.timer, abs(timer.timeInterval - interval) < 0.001 { return }
        imageAnimator.stop()
        let timer = Timer(timeInterval: interval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.advanceImageAnimation() }
        }
        timer.tolerance = interval / 4
        RunLoop.main.add(timer, forMode: .common)
        imageAnimator.timer = timer
    }

    /// Redraws each animated image that's on screen and due a new frame.
    private func advanceImageAnimation() {
        guard let window, window.isVisible, window.occlusionState.contains(.visible),
              let container = textContainer, let layout = layoutManager else { return }
        let images = animatedImages
        let tables = tableViews.values.filter { !$0.isHidden && !$0.animatedImages.isEmpty }
        guard !images.isEmpty || !tables.isEmpty else { return imageAnimator.stop() }
        let now = CACurrentMediaTime()
        for table in tables where table.frame.intersects(visibleRect) { table.advanceImageAnimation(at: now) }
        let visible = visibleRect
        for (location, block) in images where !block.isBeingCropped {
            guard let animation = block.animation, animation.frameIndex(at: now) != block.frameShown else { continue }
            let glyphs = layout.glyphRange(forCharacterRange: NSRange(location: location, length: 1), actualCharacterRange: nil)
            let rect = layout.boundingRect(forGlyphRange: glyphs, in: container)
                .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
            if rect.intersects(visible) { setNeedsDisplay(rect) }
        }
    }
}
