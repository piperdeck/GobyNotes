import AppKit
import SticklerCore

/// A color given to a tag, shown behind it wherever it appears.
public enum TagColor: String, CaseIterable {
    case red, orange, yellow, green, teal, blue, purple, pink, gray

    public var displayName: String { rawValue.capitalized }

    var base: NSColor {
        switch self {
        case .red: return .systemRed
        case .orange: return .systemOrange
        case .yellow: return .systemYellow
        case .green: return .systemGreen
        case .teal: return .systemTeal
        case .blue: return .systemBlue
        case .purple: return .systemPurple
        case .pink: return .systemPink
        case .gray: return .systemGray
        }
    }

    /// Behind the tag: lightened like the default accent fill, so the dark text on it reads.
    var fill: NSColor {
        let base = base
        return NSColor(name: "SticklerTagFill-\(rawValue)") { appearance in
            var color = base
            appearance.performAsCurrentDrawingAppearance { color = base.usingColorSpace(.sRGB) ?? base }
            return color.blended(withFraction: Theme.isDark(appearance) ? 0.42 : 0.55, of: .white) ?? color
        }
    }

    /// A round swatch of the tag color (or, with none, the accent color it's drawn in by default).
    static func swatch(_ color: TagColor?, diameter: CGFloat = 14) -> NSImage {
        NSImage(size: NSSize(width: diameter, height: diameter), flipped: false) { rect in
            let circle = NSBezierPath(ovalIn: rect.insetBy(dx: 0.75, dy: 0.75))
            (color?.fill ?? Theme.tagFill).setFill()
            circle.fill()
            NSColor.tertiaryLabelColor.setStroke()
            circle.lineWidth = 1
            circle.stroke()
            return true
        }
    }
}

extension Notification.Name {
    /// Posted when a tag's color is set or cleared.
    static let tagColorsDidChange = Notification.Name("SticklerTagColorsDidChange")
}

/// The colors given to tags, by tag (ignoring case). Remembered between launches.
enum TagColors {
    private static let key = "TagColors"
    private static var cached: [String: TagColor]?

    /// Changes each time a color is set, so drawings of tags can tell they're out of date.
    private(set) static var version = 0

    static var all: [String: TagColor] {
        if let cached { return cached }
        let raw = UserDefaults.standard.dictionary(forKey: key) as? [String: String] ?? [:]
        let colors = raw.compactMapValues(TagColor.init(rawValue:))
        cached = colors
        return colors
    }

    static func color(for name: String) -> TagColor? { all[TagParser.key(name)] }

    /// What's drawn behind the tag: its own color, or the accent color.
    static func fill(for name: String) -> NSColor { color(for: name)?.fill ?? Theme.tagFill }

    /// What a tag is drawn in, in the sidebar and the like: its own color, or the accent color.
    static func ink(for name: String) -> NSColor { color(for: name)?.base ?? .controlAccentColor }

    static func set(_ color: TagColor?, for name: String) {
        var colors = all
        colors[TagParser.key(name)] = color
        save(colors)
    }

    /// Moves a tag's color to its new name.
    static func rename(_ old: String, to new: String) {
        var colors = all
        guard let color = colors.removeValue(forKey: TagParser.key(old)) else { return }
        colors[TagParser.key(new)] = color
        save(colors)
    }

    /// The colors changed underneath (another device's, through sync): tags redraw in them.
    static func reload() {
        cached = nil
        save(all)
    }

    private static func save(_ colors: [String: TagColor]) {
        cached = colors
        version += 1
        UserDefaults.standard.set(colors.mapValues(\.rawValue), forKey: key)
        // Every note on screen redraws its tags.
        for window in NSApp.windows {
            window.contentView.map(redrawText)
        }
        NotificationCenter.default.post(name: .tagColorsDidChange, object: nil)
    }

    private static func redrawText(in view: NSView) {
        if view is NSTextView { view.needsDisplay = true }
        view.subviews.forEach(redrawText)
    }

    /// A menu of colors for the tag `name`, the current one ticked: Default, then each color.
    static func menu(for name: String) -> NSMenu {
        let menu = NSMenu(title: "Tag Color")
        let current = color(for: name)
        for color in [nil] + TagColor.allCases.map(Optional.some) {
            let item = NSMenuItem(title: color?.displayName ?? "Default", action: #selector(TagColorPicker.pick(_:)), keyEquivalent: "")
            item.target = TagColorPicker.shared
            item.representedObject = [name, color?.rawValue ?? ""]
            item.state = color == current ? .on : .off
            item.showInTitle(TagColor.swatch(color))
            menu.addItem(item)
            if color == nil { menu.addItem(.separator()) }
        }
        return menu
    }
}

/// Where the tag color menus send their choice.
final class TagColorPicker: NSObject {
    static let shared = TagColorPicker()

    @objc func pick(_ sender: NSMenuItem) {
        guard let pair = sender.representedObject as? [String], pair.count == 2 else { return }
        TagColors.set(TagColor(rawValue: pair[1]), for: pair[0])
    }
}
