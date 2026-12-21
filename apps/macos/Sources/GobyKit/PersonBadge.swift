import AppKit
import SwiftUI
import GobySync

/// Someone's badge: their photo, or their initials on their color (spec, "Connected").
struct PersonBadge: View {
    @ObservedObject var session: SyncSession
    let profile: ServerAPI.Profile
    var size: CGFloat = 18

    var body: some View {
        ZStack {
            Circle().fill(Color(hex: profile.color))
            if let data = session.photo(of: profile), let image = NSImage(data: data) {
                Image(nsImage: image).resizable().scaledToFill().clipShape(Circle())
            } else {
                Text(Self.initials(profile.displayName.isEmpty ? profile.username : profile.displayName))
                    .font(.system(size: size * 0.42, weight: .semibold))
                    .foregroundStyle(.white)
            }
        }
        .frame(width: size, height: size)
        .accessibilityLabel(profile.displayName)
    }

    static func initials(_ name: String) -> String {
        let words = name.split(whereSeparator: { $0.isWhitespace })
        return String((words.count > 1 ? [words.first!, words.last!] : words.prefix(1)).compactMap(\.first)).uppercased()
    }
}

extension Color {
    /// `#RRGGBB`, as profiles give colors; gray when it isn't one.
    init(hex: String) { self.init(nsColor: NSColor(hex: hex)) }
}

extension NSColor {
    convenience init(hex: String) {
        let digits = hex.hasPrefix("#") ? String(hex.dropFirst()) : hex
        guard digits.count == 6, let value = UInt32(digits, radix: 16) else { self.init(white: 0.5, alpha: 1); return }
        self.init(srgbRed: CGFloat(value >> 16 & 0xFF) / 255, green: CGFloat(value >> 8 & 0xFF) / 255, blue: CGFloat(value & 0xFF) / 255, alpha: 1)
    }
}
