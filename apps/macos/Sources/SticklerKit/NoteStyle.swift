import AppKit
import SticklerCore

extension NSAttributedString.Key {
    /// Display-only: the paragraph's `IndentShift`, as its `raw` value.
    static let stIndentShift = NSAttributedString.Key("app.stickler.indentShift")
}

/// How far right of its tabs a line is drawn, in indent levels, so that a plain line nested
/// under a list item or quote is indented from the item's text rather than its marker (and so
/// is everything under it); with where its thread lines go. Worked out from the line above
/// alone, so a restyle needs only the line before it, and stops at the first line after it
/// that's unchanged.
struct IndentShift: Equatable {
    /// Levels beyond these get no thread lines of their own.
    static let maxLevels = 24

    var indent = 0
    var hasMarker = false
    /// Levels the line is drawn to the right of its tabs.
    var offset = 0
    /// Bit `L-1` set: the thread line at level `L` is one level further right than the one at `L-1`.
    var threads = 0
    /// Bit `L-1` set: the line's parent at level `L` (the line it's nested under that's
    /// indented less than `L`) is a list item or quote.
    var markers = 0

    var raw: Int { offset | (hasMarker ? 1 << 6 : 0) | indent << 7 | threads << 13 | markers << 37 }

    init(raw: Int) {
        offset = raw & 0x3F
        hasMarker = raw & (1 << 6) != 0
        indent = (raw >> 7) & 0x3F
        threads = (raw >> 13) & 0xFFFFFF
        markers = (raw >> 37) & 0xFFFFFF
    }

    /// The line `indent` deep, with a marker or not, straight after `previous`.
    init(indent: Int, hasMarker: Bool, after previous: IndentShift) {
        self.indent = min(indent, 63)
        self.hasMarker = hasMarker
        guard indent > 0 else { return }
        func low(_ n: Int) -> Int { (1 << min(n, Self.maxLevels)) - 1 }
        if previous.indent < indent {
            // Nested under `previous`.
            let parentLevel = previous.indent
            threads = previous.threads & low(parentLevel)
            markers = previous.markers & low(parentLevel)
            let childOffset = previous.offset + (previous.hasMarker ? 1 : 0)
            if parentLevel < Self.maxLevels, childOffset - threads.nonzeroBitCount == 1 { threads |= 1 << parentLevel }
            if previous.hasMarker { markers |= low(indent) & ~low(parentLevel) }
            offset = previous.offset + (previous.hasMarker && !hasMarker ? 1 : 0)
        } else {
            // Nested under the same line `previous` is nested under at this level.
            threads = previous.threads & low(indent)
            markers = previous.markers & low(indent)
            let parentHasMarker = indent <= Self.maxLevels && markers & (1 << (indent - 1)) != 0
            offset = threads.nonzeroBitCount - (parentHasMarker ? 1 : 0) + (parentHasMarker && !hasMarker ? 1 : 0)
        }
    }

    init() {}

    /// How many levels right the thread line at `level` is drawn.
    func threadOffset(level: Int) -> Int { (threads & ((1 << min(level, Self.maxLevels)) - 1)).nonzeroBitCount }

    /// How many levels right the quote bar at `level` is drawn: the line's own, or its parent quote's.
    func quoteOffset(level: Int) -> Int { level >= indent ? offset : max(0, threadOffset(level: level + 1) - 1) }
}

enum Theme {
    /// The note "paper" of a yellow note, the default color.
    static var paper: NSColor { NotePalette.of(.yellow).paper }

    static let text = NSColor.labelColor
    /// Text of checked items: strongly faded.
    static let checkedText = NSColor(name: "SticklerCheckedText") { appearance in
        isDark(appearance) ? NSColor(white: 1, alpha: 0.30) : NSColor(white: 0, alpha: 0.30)
    }
    static let bullet = NSColor.labelColor
    static let checkboxStroke = NSColor.secondaryLabelColor
    static let checkboxFill = NSColor(name: "SticklerCheckFill") { appearance in
        appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            ? NSColor(white: 0.82, alpha: 1)
            : NSColor(white: 0.22, alpha: 1)
    }
    /// The lines beside indented plain paragraphs.
    static let threadLine = NSColor(name: "SticklerThreadLine") { appearance in
        isDark(appearance) ? NSColor(white: 1, alpha: 0.16) : NSColor(white: 0, alpha: 0.14)
    }
    /// The text of quote lines: a little quieter than the rest.
    static let quoteText = NSColor(name: "SticklerQuoteText") { appearance in
        isDark(appearance) ? NSColor(white: 1, alpha: 0.66) : NSColor(white: 0, alpha: 0.64)
    }
    /// Struck-through text: a little quieter than quote text, though not as faded as checked items.
    static let struckText = NSColor(name: "SticklerStruckText") { appearance in
        isDark(appearance) ? NSColor(white: 1, alpha: 0.58) : NSColor(white: 0, alpha: 0.56)
    }
    /// The bar beside quote lines.
    static let quoteBar = NSColor(name: "SticklerQuoteBar") { appearance in
        isDark(appearance) ? NSColor(white: 1, alpha: 0.30) : NSColor(white: 0, alpha: 0.24)
    }
    /// Backticks and ``` fence lines.
    static let codeDelimiter = NSColor.tertiaryLabelColor
    /// Answers worked out by a math widget: the accent color chosen in System Settings.
    static var mathAnswer: NSColor { .controlAccentColor }
    /// Behind a tag: the accent color chosen in System Settings, lightened so the dark text
    /// on it reads. It's read each time, so a change of accent shows at the next redraw.
    static let tagFill = NSColor(name: "SticklerTagFill") { appearance in
        let accent = NSColor.controlAccentColor.usingColorSpace(.sRGB) ?? .controlAccentColor
        return accent.blended(withFraction: isDark(appearance) ? 0.42 : 0.55, of: .white) ?? accent
    }
    static func isDark(_ appearance: NSAppearance) -> Bool {
        appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
    }
}

/// The colors that depend on a note's paper color, each adapting to light and dark mode.
public struct NotePalette {
    public let color: NoteColor
    public let paper: NSColor
    let titleBar: NSColor
    let codeBackground: NSColor
    /// A tag's text: a deep shade of the note's own color, the same in light and dark mode,
    /// since it sits on the tag's light fill either way.
    let tagText: NSColor

    private static var cache: [NoteColor: NotePalette] = [:]

    public static func of(_ color: NoteColor) -> NotePalette {
        if let cached = cache[color] { return cached }
        let palette = NotePalette(color)
        cache[color] = palette
        return palette
    }

    private init(_ color: NoteColor) {
        self.color = color
        let (light, dark) = NotePalette.hex(color)
        let lightPaper = NotePalette.rgb(light), darkPaper = NotePalette.rgb(dark)
        paper = NSColor(name: "SticklerPaper-\(color.rawValue)") { Theme.isDark($0) ? darkPaper : lightPaper }
        let lightBar = lightPaper.blended(withFraction: 0.05, of: .black) ?? lightPaper
        let darkBar = darkPaper.blended(withFraction: 0.07, of: .white) ?? darkPaper
        titleBar = NSColor(name: "SticklerTitleBar-\(color.rawValue)") { Theme.isDark($0) ? darkBar : lightBar }
        // Yellow paper keeps a warm tint behind code; on the others a plain grey reads better.
        let lightCode = color == .yellow
            ? NSColor(srgbRed: 0.45, green: 0.36, blue: 0.0, alpha: 0.09) : NSColor(white: 0, alpha: 0.065)
        codeBackground = NSColor(name: "SticklerCodeBackground-\(color.rawValue)") {
            Theme.isDark($0) ? NSColor(white: 1, alpha: 0.08) : lightCode
        }
        var h: CGFloat = 0, s: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        (lightPaper.usingColorSpace(.sRGB) ?? lightPaper).getHue(&h, saturation: &s, brightness: &b, alpha: &a)
        tagText = NSColor(hue: h, saturation: min(1, s * 2.4), brightness: 0.28, alpha: 1)
    }

    /// Light and dark paper, in the spirit of Google Keep's palette.
    static func hex(_ color: NoteColor) -> (UInt32, UInt32) {
        switch color {
        case .yellow: return (0xFFF29E, 0x4A4220)
        case .coral: return (0xFAAFA8, 0x77172E)
        case .peach: return (0xF8C5A4, 0x692B17)
        case .mint: return (0xE2F6D3, 0x264D3B)
        case .sage: return (0xB4DDD3, 0x0C625D)
        case .fog: return (0xD4E4ED, 0x256377)
        case .storm: return (0xAECCDC, 0x284255)
        case .dusk: return (0xD3BFDB, 0x472E5B)
        case .blossom: return (0xF6E2DD, 0x6C394F)
        case .clay: return (0xE9E3D4, 0x4B443A)
        case .chalk: return (0xEFEFF1, 0x2D2E30)
        }
    }

    static func rgb(_ hex: UInt32) -> NSColor {
        NSColor(srgbRed: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
                blue: CGFloat(hex & 0xFF) / 255, alpha: 1)
    }

    /// A round swatch in a bright, saturated version of the paper color, which stands out in
    /// lists in light and dark mode alike.
    public static func brightSwatch(_ color: NoteColor, diameter: CGFloat = 14) -> NSImage {
        let light = rgb(hex(color).0)
        var h: CGFloat = 0, s: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        (light.usingColorSpace(.sRGB) ?? light).getHue(&h, saturation: &s, brightness: &b, alpha: &a)
        let bright = NSColor(hue: h, saturation: s < 0.05 ? s : min(1, max(0.55, s * 2)), brightness: s < 0.05 ? 0.8 : 0.95, alpha: 1)
        return NSImage(size: NSSize(width: diameter, height: diameter), flipped: false) { rect in
            bright.setFill()
            NSBezierPath(ovalIn: rect.insetBy(dx: 0.5, dy: 0.5)).fill()
            return true
        }
    }

    /// A round swatch of the paper color, for menus and the color button.
    public static func swatch(_ color: NoteColor, diameter: CGFloat = 14) -> NSImage {
        let palette = NotePalette.of(color)
        let image = NSImage(size: NSSize(width: diameter, height: diameter), flipped: false) { rect in
            let circle = NSBezierPath(ovalIn: rect.insetBy(dx: 0.75, dy: 0.75))
            palette.paper.setFill()
            circle.fill()
            NSColor.tertiaryLabelColor.setStroke()
            circle.lineWidth = 1
            circle.stroke()
            return true
        }
        return image
    }
}

extension HighlightColor {
    /// The pen's ink: bright and saturated enough to stand out from every paper color (yellow
    /// on yellow paper included), and laid on thick enough that it keeps its own hue over
    /// colored paper. In dark mode it's a deeper, translucent wash that keeps light text readable.
    var ink: (light: UInt32, dark: UInt32) {
        switch self {
        case .yellow: return (0xFFD21F, 0xD9AE00)
        case .green: return (0x86E07A, 0x43A852)
        case .blue: return (0x8CC8FF, 0x3D84D9)
        case .pink: return (0xFF8FC2, 0xCC4F8A)
        case .purple: return (0xC6A8FF, 0x8C62DB)
        }
    }

    /// How strongly the ink covers the paper.
    static let lightAlpha: CGFloat = 0.85
    static let darkAlpha: CGFloat = 0.6

    /// What's drawn behind highlighted text, adapting to light and dark mode.
    var fill: NSColor {
        let (light, dark) = ink
        let lightInk = NotePalette.rgb(light).withAlphaComponent(Self.lightAlpha)
        let darkInk = NotePalette.rgb(dark).withAlphaComponent(Self.darkAlpha)
        return NSColor(name: "SticklerHighlight-\(rawValue)") { Theme.isDark($0) ? darkInk : lightInk }
    }

    /// The highlight as other apps get it in rich text: a plain background color.
    var richTextColor: NSColor { NotePalette.rgb(ink.light) }

    /// A round swatch of the highlight, for menus.
    public static func swatch(_ color: HighlightColor?, diameter: CGFloat = 14) -> NSImage {
        NSImage(size: NSSize(width: diameter, height: diameter), flipped: false) { rect in
            let circle = NSBezierPath(ovalIn: rect.insetBy(dx: 0.75, dy: 0.75))
            if let color {
                color.fill.setFill()
                circle.fill()
            } else {
                // No highlight: an empty circle with a slash through it.
                let slash = NSBezierPath()
                slash.move(to: NSPoint(x: rect.minX + 3, y: rect.minY + 3))
                slash.line(to: NSPoint(x: rect.maxX - 3, y: rect.maxY - 3))
                slash.lineWidth = 1.25
                NSColor.secondaryLabelColor.setStroke()
                slash.stroke()
            }
            NSColor.tertiaryLabelColor.setStroke()
            circle.lineWidth = 1
            circle.stroke()
            return true
        }
    }
}

/// Fonts and metrics for one note at one font size. Every display attribute in a note
/// is derived from its text plus this style, so changing the size is just a restyle.
public final class NoteStyle {
    public static let sizes: [CGFloat] = [9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 28, 32, 36, 42, 48, 56, 64, 72]

    public let fontSize: CGFloat
    public let family: NoteFont
    let regular: NSFont
    let bold: NSFont
    let italic: NSFont
    let boldItalic: NSFont
    /// Monospaced faces for code, slightly smaller so they sit well beside the regular text.
    private let monoFaces: [NSFont]
    /// Distance from a marker's left edge to the start of the item's text. Also one indent level.
    let markerWidth: CGFloat
    var indentWidth: CGFloat { markerWidth }
    let checkboxDiameter: CGFloat
    let bulletDiameter: CGFloat
    let lineSpacing: CGFloat
    /// Extra space below each paragraph, and below a code block. List items get a little less,
    /// so lists stay together, and the lines inside a code block get none.
    let paragraphSpacing: CGFloat
    /// Plain body paragraphs get a little more, so they read as separate blocks.
    var plainParagraphSpacing: CGFloat { (paragraphSpacing * 1.4).rounded() }
    var listItemSpacing: CGFloat { (paragraphSpacing / 3).rounded() }
    /// Extra space above a heading, on top of the previous paragraph's: most for a title, least for a subheading.
    func headingSpacing(level: Int) -> CGFloat {
        let scale: [Int: CGFloat] = [1: 1.0, 2: 0.7, 3: 0.4, 4: 0.3, 5: 0.2, 6: 0.2]
        return (fontSize * (scale[level] ?? 0)).rounded()
    }
    /// Height of one line of regular text, before line spacing.
    let textLineHeight: CGFloat
    /// Whether code blocks number their lines, as set in Settings.
    let codeLineNumbers: Bool
    /// The face of code blocks' line numbers: smaller than the code itself.
    let lineNumberFont: NSFont
    private var paragraphStyles: [Int: NSParagraphStyle] = [:]
    private var kerns: [Marker: CGFloat] = [:]
    private var headingFonts: [Int: NSFont] = [:]

    public init(fontSize: CGFloat, family: NoteFont = .sans) {
        let size = min(max(fontSize, NoteStyle.sizes.first!), NoteStyle.sizes.last!)
        self.fontSize = size
        self.family = family
        regular = NoteStyle.font(size, family, [])
        bold = NoteStyle.font(size, family, [.bold])
        italic = NoteStyle.font(size, family, [.italic])
        boldItalic = NoteStyle.font(size, family, [.bold, .italic])
        let monoSize = (size * 0.9).rounded()
        let codeFamily = Settings.shared.codeFamily
        monoFaces = [(false, false), (true, false), (false, true), (true, true)].map { isBold, isItalic in
            let traits: NSFontDescriptor.SymbolicTraits = [isBold ? .bold : [], isItalic ? .italic : []]
            if let codeFamily, let face = NoteStyle.face(codeFamily, monoSize, traits) { return face }
            let base = NSFont.monospacedSystemFont(ofSize: monoSize, weight: isBold ? .bold : .regular)
            guard isItalic else { return base }
            return NSFont(descriptor: base.fontDescriptor.withSymbolicTraits(.italic), size: monoSize) ?? base
        }
        checkboxDiameter = (regular.capHeight * 1.45).rounded()
        bulletDiameter = max(4, (regular.capHeight * 0.42).rounded())
        markerWidth = (checkboxDiameter + size * 0.5).rounded()
        lineSpacing = (size * 0.22).rounded()
        paragraphSpacing = (size * 0.35).rounded()
        textLineHeight = NSLayoutManager().defaultLineHeight(for: regular)
        codeLineNumbers = Settings.shared.codeLineNumbers
        lineNumberFont = NSFont.monospacedDigitSystemFont(ofSize: (monoSize * 0.85).rounded(), weight: .regular)
    }

    /// The note family's face, from the family chosen in Settings if there is one, otherwise
    /// the system's sans-serif, serif or monospaced design.
    static func font(_ size: CGFloat, _ family: NoteFont, _ traits: NSFontDescriptor.SymbolicTraits) -> NSFont {
        if let custom = Settings.shared.family(for: family), let face = face(custom, size, traits) { return face }
        let base: NSFont = family == .mono ? .monospacedSystemFont(ofSize: size, weight: .regular) : .systemFont(ofSize: size)
        var descriptor = base.fontDescriptor
        if family == .serif { descriptor = descriptor.withDesign(.serif) ?? descriptor }
        if !traits.isEmpty { descriptor = descriptor.withSymbolicTraits(traits) }
        return NSFont(descriptor: descriptor, size: size) ?? base
    }

    /// A face of an installed font family with the given traits, as near as the family has.
    /// Nil if the family isn't installed.
    static func face(_ family: String, _ size: CGFloat, _ traits: NSFontDescriptor.SymbolicTraits) -> NSFont? {
        let manager = NSFontManager.shared
        guard var font = manager.font(withFamily: family, traits: [], weight: 5, size: size) else { return nil }
        if traits.contains(.bold) { font = manager.convert(font, toHaveTrait: .boldFontMask) }
        if traits.contains(.italic) { font = manager.convert(font, toHaveTrait: .italicFontMask) }
        return font
    }

    /// Size multiplier for each heading level.
    static let headingScale: [Int: CGFloat] = [1: 1.5, 2: 1.25, 3: 1.1, 4: 1.0, 5: 0.9, 6: 0.85]

    /// Headings are always bold, in the note's family, larger than its text.
    func headingFont(level: Int, italic isItalic: Bool) -> NSFont {
        let key = level * 2 + (isItalic ? 1 : 0)
        if let cached = headingFonts[key] { return cached }
        let size = (fontSize * (NoteStyle.headingScale[level] ?? 1)).rounded()
        let font = NoteStyle.font(size, family, isItalic ? [.bold, .italic] : [.bold])
        headingFonts[key] = font
        return font
    }

    public static func nextSize(after size: CGFloat) -> CGFloat {
        sizes.first { $0 > size + 0.01 } ?? sizes.last!
    }

    public static func previousSize(before size: CGFloat) -> CGFloat {
        sizes.last { $0 < size - 0.01 } ?? sizes.first!
    }

    func font(bold isBold: Bool, italic isItalic: Bool) -> NSFont {
        switch (isBold, isItalic) {
        case (true, true): return boldItalic
        case (true, false): return bold
        case (false, true): return italic
        case (false, false): return regular
        }
    }

    func monoFont(bold isBold: Bool, italic isItalic: Bool) -> NSFont {
        monoFaces[(isBold ? 1 : 0) + (isItalic ? 2 : 0)]
    }

    /// Inset of code from the edges of its block's background.
    var codePadding: CGFloat { (fontSize * 0.6).rounded() }

    /// Width of the column of line numbers in a code block, room enough for two digits (a
    /// third reaches into the block's padding), with a gap after them. None while code
    /// blocks aren't numbered.
    var codeGutter: CGFloat { codeLineNumbers ? (lineNumberDigitsWidth + codePadding).rounded() : 0 }

    /// A tab in code: four of its spaces.
    var codeTabWidth: CGFloat {
        (("    " as NSString).size(withAttributes: [.font: monoFont(bold: false, italic: false)]).width).rounded()
    }

    /// Width of two digits of `lineNumberFont`.
    var lineNumberDigitsWidth: CGFloat {
        ("00" as NSString).size(withAttributes: [.font: lineNumberFont]).width
    }

    /// `shift` moves the whole paragraph that many indent levels right (see `IndentShift`).
    /// `markerRoom`: the line's marker is kept beside its text, so its first line starts a marker's width in, where its
    /// text goes (markers in the text take that room themselves).
    func paragraphStyle(indent: Int, hasMarker: Bool, inCodeBlock: Bool = false, heading: Int = 0,
                        endsCodeBlock: Bool = false, shift: Int = 0, markerRoom: Bool = false) -> NSParagraphStyle {
        let key = ((((indent * 4 + (hasMarker ? 1 : 0) + (inCodeBlock ? 2 : 0)) * 8 + heading) * 2 + (endsCodeBlock ? 1 : 0)) * 64 + shift) * 2
            + (markerRoom ? 1 : 0)
        if let cached = paragraphStyles[key] { return cached }
        let style = NSMutableParagraphStyle()
        style.lineSpacing = lineSpacing
        style.paragraphSpacing = inCodeBlock ? (endsCodeBlock ? paragraphSpacing : 0)
            : hasMarker ? listItemSpacing : heading == 0 ? plainParagraphSpacing : paragraphSpacing
        style.paragraphSpacingBefore = inCodeBlock ? 0 : headingSpacing(level: heading)
        let pad = inCodeBlock ? codePadding : 0
        let gutter = inCodeBlock ? codeGutter : 0
        // Code's tabs are four of its spaces, counted from where its lines start.
        let tabWidth = inCodeBlock ? codeTabWidth : indentWidth
        style.tabStops = (1...24).map { NSTextTab(textAlignment: .left, location: pad + gutter + CGFloat($0) * tabWidth) }
        style.defaultTabInterval = tabWidth
        // Inline code is set in a smaller monospaced face, so a line holding nothing else
        // would otherwise come out shorter than its neighbours.
        if !inCodeBlock && heading == 0 { style.minimumLineHeight = textLineHeight }
        // Tabs then go on to the stops past the shift.
        let shifted = CGFloat(shift) * indentWidth
        // Tabs go on from there to the next stop, one indent (a marker's width) further.
        style.firstLineHeadIndent = pad + gutter + shifted + (markerRoom ? markerWidth : 0)
        style.headIndent = CGFloat(indent) * tabWidth + (hasMarker ? markerWidth : 0) + pad + gutter + shifted
        style.tailIndent = -pad
        style.lineBreakMode = .byWordWrapping
        paragraphStyles[key] = style
        return style
    }

    /// Extra advance after a marker's trailing space so the item text lands exactly at
    /// `markerWidth`. (A numbered item's space takes back its own width instead.)
    func kern(for marker: Marker) -> CGFloat {
        if let k = kerns[marker] { return k }
        let k: CGFloat
        if marker == .numbered {
            k = -("\u{2002}" as NSString).size(withAttributes: [.font: regular]).width
        } else {
            k = markerWidth - (marker.text as NSString).size(withAttributes: [.font: regular]).width
        }
        kerns[marker] = k
        return k
    }

    var defaultAttributes: [NSAttributedString.Key: Any] {
        [.font: regular, .foregroundColor: Theme.text, .paragraphStyle: paragraphStyle(indent: 0, hasMarker: false)]
    }
}

/// Derives every display attribute from the text, the persisted bold/italic/strikethrough/highlight flags, and a `NoteStyle`.
/// Anything else (pasted colors, fonts, links…) is stripped, which is what keeps notes plain.
/// Link chips' attachments are kept: they are part of the text.
enum NoteStyler {
    /// Attributes that survive a restyle. Underline is kept only so input-method marked text renders.
    static let preservedKeys: [NSAttributedString.Key] = [
        .stBold, .stItalic, .stHighlight, .stStrikethrough, .stAutoCloser, .stCollapsed, .stFolded, .stAnchor, .stChecklistID, .stLineData, .stLineStyle, .attachment, .underlineStyle, .underlineColor, .markedClauseSegment, .textAlternatives,
    ]

    static func restyleAll(_ storage: NSTextStorage, style: NoteStyle) {
        restyle(storage, range: NSRange(location: 0, length: storage.length), style: style)
    }

    /// Paragraphs whose fenced-code status no longer matches the text, e.g. everything after
    /// a newly typed or deleted ``` line. Nil when nothing changed.
    static func codeBlockChanges(_ storage: NSTextStorage, blocks: [NSRange]) -> NSRange? {
        let ns = storage.string as NSString
        var changed: NSRange?
        var loc = 0
        var b = 0
        while loc < ns.length {
            let para = ns.paragraphRange(for: NSRange(location: loc, length: 0))
            while b < blocks.count, NSMaxRange(blocks[b]) <= para.location { b += 1 }
            let shouldBe = b < blocks.count && blocks[b].location <= para.location
            let isNow = storage.attribute(.stCodeBlock, at: para.location, effectiveRange: nil) != nil
            if shouldBe != isNow { changed = changed.map { NSUnionRange($0, para) } ?? para }
            loc = NSMaxRange(para)
        }
        return changed
    }

    static func restyle(_ storage: NSTextStorage, range: NSRange, style: NoteStyle, blocks known: [NSRange]? = nil) {
        let ns = storage.string as NSString
        guard ns.length > 0 else { return }
        let blocks = known ?? CodeParser.fencedBlocks(ns)
        let start = min(range.location, ns.length)
        let length = min(range.length, ns.length - start)
        var full = ns.paragraphRange(for: NSRange(location: start, length: length))
        // A change on one line of highlighted code can recolor the lines after it (an
        // unclosed string), so the whole block is restyled.
        let highlighted = blocks.filter { block in
            NSIntersectionRange(block, full).length > 0 || NSLocationInRange(full.location, block)
        }.filter { block in
            let fence = ns.paragraphRange(for: NSRange(location: block.location, length: 0))
            return SyntaxHighlighter.language(ofFence: ns, paragraph: fence).map(SyntaxHighlighter.shared.knows) ?? false
        }
        for block in highlighted { full = NSUnionRange(full, block) }
        var previous = full.location > 0 ? storedShift(storage, at: full.location - 1) : IndentShift()
        func shift(of para: NSRange, inCodeBlock: Bool) -> IndentShift {
            let prefix = LineParser.parse(storage, paragraphRange: para)
            return IndentShift(indent: prefix.indent, hasMarker: !inCodeBlock && prefix.marker != nil, after: previous)
        }
        for para in ns.paragraphs(in: full) {
            let block = blocks.first { NSLocationInRange(para.location, $0) }
            previous = shift(of: para, inCodeBlock: block != nil)
            styleParagraph(storage, ns: ns, paragraph: para, style: style, inCodeBlock: block != nil,
                           endsCodeBlock: block.map { NSMaxRange(para) >= NSMaxRange($0) } ?? false, shift: previous)
        }
        // The lines after, as far as their shift changed (which is only as far as what's
        // nested under the restyled lines).
        var location = NSMaxRange(full)
        while location < ns.length {
            let para = ns.paragraphRange(for: NSRange(location: location, length: 0))
            let block = blocks.first { NSLocationInRange(para.location, $0) }
            let next = shift(of: para, inCodeBlock: block != nil)
            guard next != storedShift(storage, at: para.location) else { break }
            previous = next
            if block != nil {
                // Code isn't shifted; restyling it would lose its highlighting.
                storage.addAttribute(.stIndentShift, value: next.raw, range: para)
            } else {
                styleParagraph(storage, ns: ns, paragraph: para, style: style, inCodeBlock: false, endsCodeBlock: false, shift: next)
            }
            location = NSMaxRange(para)
        }
        for block in highlighted { SyntaxHighlighter.highlight(storage, block: block) }
    }

    static func storedShift(_ storage: NSTextStorage, at location: Int) -> IndentShift {
        (storage.attribute(.stIndentShift, at: location, effectiveRange: nil) as? Int).map(IndentShift.init(raw:)) ?? IndentShift()
    }

    /// What code is never formatted with.
    static let clearedInCode: [NSAttributedString.Key] = [.stBold, .stItalic, .stStrikethrough, .stHighlight]

    private static func styleParagraph(_ storage: NSTextStorage, ns: NSString, paragraph para: NSRange,
                                       style: NoteStyle, inCodeBlock: Bool, endsCodeBlock: Bool, shift: IndentShift) {
        var prefix = LineParser.parse(storage, paragraphRange: para)
        if inCodeBlock { prefix = prefix.droppingQuote }
        let heading = inCodeBlock ? 0 : HeadingParser.level(ns, prefix)
        let paragraphStyle = style.paragraphStyle(indent: prefix.indent, hasMarker: prefix.marker != nil,
                                                  inCodeBlock: inCodeBlock, heading: heading,
                                                  endsCodeBlock: endsCodeBlock, shift: inCodeBlock ? 0 : shift.offset,
                                                  markerRoom: prefix.marker != nil && prefix.markerLength == 0)
        let isFence = inCodeBlock && CodeParser.isFence(ns, prefix)
        // A copy of an unchecked item in a Done section is as faded as the checked items there.
        let isCopy = !inCodeBlock && prefix.marker?.isCheckbox == true && prefix.contentRange.length > 0
            && storage.attribute(.attachment, at: prefix.contentStart, effectiveRange: nil) is CopyAttachment
        let color = isFence ? Theme.codeDelimiter
            : prefix.marker == .checked || isCopy ? Theme.checkedText : prefix.isQuote ? Theme.quoteText : Theme.text

        var runs: [(NSRange, [NSAttributedString.Key: Any])] = []
        storage.enumerateAttributes(in: para, options: []) { attrs, run, _ in
            var next: [NSAttributedString.Key: Any] = [:]
            for key in preservedKeys { if let v = attrs[key] { next[key] = v } }
            let isBold = attrs[.stBold] != nil, isItalic = attrs[.stItalic] != nil
            // Code is never bold or italic, whatever its flags say.
            if inCodeBlock {
                next[.font] = style.monoFont(bold: false, italic: false)
            } else if heading > 0 {
                next[.font] = style.headingFont(level: heading, italic: isItalic)
            } else {
                next[.font] = style.font(bold: isBold, italic: isItalic)
            }
            // Struck-through text is quieter, except on a checked line, which is quieter still.
            let struck = attrs[.stStrikethrough] != nil && !inCodeBlock && prefix.marker != .checked
            next[.foregroundColor] = struck ? Theme.struckText : color
            next[.paragraphStyle] = paragraphStyle
            if attrs[.stStrikethrough] != nil && !inCodeBlock { next[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
            if inCodeBlock { next[.stCodeBlock] = true }
            next[.stIndentShift] = shift.raw
            runs.append((run, next))
        }
        for (run, attrs) in runs {
            storage.setAttributes(attrs, range: run)
        }
        // Code never carries bold, italic, strikethrough or highlighting, so none comes back
        // when its backticks go.
        if inCodeBlock {
            for key in clearedInCode { storage.removeAttribute(key, range: para) }
        }

        if !inCodeBlock {
            let codeSpans = CodeParser.inlineSpans(ns, in: prefix.contentRange)
            for span in codeSpans {
                for key in clearedInCode { storage.removeAttribute(key, range: span) }
                storage.addAttribute(.stInlineCode, value: true, range: span)
                storage.removeAttribute(.strikethroughStyle, range: span)
                storage.addAttribute(.font, value: style.monoFont(bold: false, italic: false), range: span)
                var ticks = span.location
                while ticks < NSMaxRange(span), ns.character(at: ticks) == 0x60 { ticks += 1 }
                let tickCount = ticks - span.location
                storage.addAttribute(.foregroundColor, value: Theme.codeDelimiter,
                                     range: NSRange(location: span.location, length: tickCount))
                storage.addAttribute(.foregroundColor, value: Theme.codeDelimiter,
                                     range: NSRange(location: NSMaxRange(span) - tickCount, length: tickCount))
            }
        }

        if let marker = prefix.marker, prefix.markerLength == 0, marker != .quote {
            // A marker kept beside the text is drawn in the room before its text, from its first character (or, on an
            // empty last line holding only tabs, after the last of them).
            let after = prefix.contentStart >= NSMaxRange(para)
            let at = after ? prefix.contentStart - 1 : prefix.contentStart
            if at >= para.location {
                storage.addAttribute(.stLineMarker, value: marker.rawValue | (prefix.indent << 4) | (isCopy ? NoteLayoutManager.fadedMarker : 0)
                                     | (after ? NoteLayoutManager.markerAfter : 0), range: NSRange(location: at, length: 1))
            }
        }
        guard prefix.length > 0 else { return }
        // Code's leading tabs are code, in its font, so the line keeps its height.
        storage.addAttributes([.font: inCodeBlock ? style.monoFont(bold: false, italic: false) : style.regular, .foregroundColor: Theme.text],
                              range: NSRange(location: prefix.start, length: prefix.length))
        storage.removeAttribute(.strikethroughStyle, range: NSRange(location: prefix.start, length: prefix.length))
        if prefix.markerLength == 0 {
            // A marker kept beside the text has no characters to style (see above).
        } else if prefix.marker == .numbered {
            // The item's attachment draws its own label and sets how far in its text starts;
            // the en space after it takes up no room.
            storage.addAttribute(.kern, value: style.kern(for: .numbered),
                                 range: NSRange(location: prefix.markerLocation + 1, length: 1))
        } else if let marker = prefix.marker {
            let glyphs = NSRange(location: prefix.markerLocation, length: marker.length - 1)
            storage.addAttributes([.foregroundColor: NSColor.clear,
                                   .stMarker: marker.rawValue | (prefix.indent << 4) | (isCopy ? NoteLayoutManager.fadedMarker : 0)],
                                  range: glyphs)
            storage.addAttribute(.kern, value: style.kern(for: marker),
                                 range: NSRange(location: NSMaxRange(glyphs), length: 1))
        }
    }
}
