import AppKit
import GobyCore

extension NSMenuItem {
    /// Shows `image` (a color swatch, say) before the item's title, as part of the title itself.
    /// macOS can be set to leave images out of menus altogether, and where it is, an item's
    /// `image` never shows; for a swatch that's the whole point of the item, so it goes in the text,
    /// which always shows. The title keeps its text, after an attachment character (see `plainTitle`).
    func showInTitle(_ image: NSImage, font: NSFont = .menuFont(ofSize: 0)) {
        let text = plainTitle
        self.image = nil
        attributedTitle = Self.titleWithImage(image, text: text, font: font)
    }

    /// The title without any image shown in it.
    var plainTitle: String {
        title.replacingOccurrences(of: "\u{FFFC}", with: "")
    }

    static func titleWithImage(_ image: NSImage, text: String, font: NSFont) -> NSAttributedString {
        // The gap after the image is part of the attachment, so the title reads as the text alone.
        let gap: CGFloat = text.isEmpty ? 0 : 6
        let size = image.size
        let padded = NSImage(size: NSSize(width: size.width + gap, height: size.height), flipped: false) { _ in
            image.draw(in: NSRect(origin: .zero, size: size))
            return true
        }
        let attachment = NSTextAttachment()
        attachment.image = padded
        // Centered on the capitals, as a menu centers its images on the text.
        attachment.bounds = NSRect(x: 0, y: ((font.capHeight - size.height) / 2).rounded(),
                                   width: padded.size.width, height: size.height)
        let title = NSMutableAttributedString(attachment: attachment)
        title.append(NSAttributedString(string: text, attributes: [.font: font]))
        title.addAttribute(.font, value: font, range: NSRange(location: 0, length: title.length))
        return title
    }
}

extension NSMenu {
    /// The item with this title, whether or not it shows an image in its title.
    func item(withPlainTitle title: String) -> NSMenuItem? {
        items.first { $0.plainTitle == title }
    }
}
