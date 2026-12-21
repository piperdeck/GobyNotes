import AppKit
import Combine
import SticklerCore

/// App-wide preferences, stored in user defaults. Open notes follow every change at once:
/// observe `Settings.didChange`.
public final class Settings: ObservableObject {
    public static let shared = Settings(defaults: .standard)
    public static let didChange = Notification.Name("SticklerSettingsDidChange")

    private let defaults: UserDefaults

    public init(defaults: UserDefaults) {
        self.defaults = defaults
        defaults.register(defaults: [
            Key.defaultFontSize: Note.defaultFontSize,
            Key.defaultColor: NoteColor.yellow.rawValue,
            Key.defaultFont: NoteFont.sans.rawValue,
            Key.defaultNoteWidth: Double(NoteWindowController.defaultSize.width),
            Key.defaultNoteHeight: Double(NoteWindowController.defaultSize.height),
            Key.autoHideTitleBars: true,
            Key.autoPairs: true,
            Key.disableSpellcheck: false,
            Key.smartChecklists: false,
            Key.codeLineNumbers: true,
            Key.stickyHeadings: true,
            Key.readerLayout: true,
            Key.readerLineLength: 680.0,
            Key.readerContents: true,
        ])
    }

    private enum Key {
        static let sansFamily = "sansFontFamily"
        static let serifFamily = "serifFontFamily"
        static let monoFamily = "monoFontFamily"
        static let codeFamily = "codeFontFamily"
        static let defaultFontSize = "defaultFontSize"
        static let defaultColor = "defaultColor"
        static let defaultFont = "defaultFont"
        static let defaultNoteWidth = "defaultNoteWidth"
        static let defaultNoteHeight = "defaultNoteHeight"
        static let autoHideTitleBars = "autoHideTitleBars"
        static let autoPairs = "autoPairs"
        static let disableSpellcheck = "disableSpellcheck"
        static let smartChecklists = "smartChecklists"
        static let codeLineNumbers = "codeLineNumbers"
        static let stickyHeadings = "stickyHeadings"
        static let readerLayout = "readerLayout"
        static let readerLineLength = "readerLineLength"
        static let contentsHiddenNotes = "contentsHiddenNotes"
        static let readerContents = "readerContents"
        static let autoPairsOff = "autoPairsOff"
        static let widgetAliases = "widgetAliases"
        static let stampFormat = "stampFormat"
        static let stampCustomDateTime = "stampCustomDateTime"
        static let stampCustomDate = "stampCustomDate"
        static let numlistLevels = "numlistLevels"
        static let pdfStylesheetPath = "pdfStylesheetPath"
        static let theme = "theme"
        static let tabKey = "tabKey"
        static let widgetCharacter = "widgetCharacter"
    }

    /// Settings changed underneath (another device's, through sync): everything showing them follows.
    func reload() { changed() }

    private func changed() {
        objectWillChange.send()
        DispatchQueue.main.async { NotificationCenter.default.post(name: Settings.didChange, object: self) }
    }

    private func string(_ key: String) -> String? {
        defaults.string(forKey: key).flatMap { $0.isEmpty ? nil : $0 }
    }

    private func set(_ value: Any?, _ key: String) {
        defaults.set(value, forKey: key)
        changed()
    }

    // MARK: Fonts

    /// Font family for each note family, nil for the system's own face.
    public var sansFamily: String? {
        get { string(Key.sansFamily) }
        set { set(newValue, Key.sansFamily) }
    }

    public var serifFamily: String? {
        get { string(Key.serifFamily) }
        set { set(newValue, Key.serifFamily) }
    }

    public var monoFamily: String? {
        get { string(Key.monoFamily) }
        set { set(newValue, Key.monoFamily) }
    }

    /// Font family for inline code and code blocks, nil for the system's monospaced face.
    public var codeFamily: String? {
        get { string(Key.codeFamily) }
        set { set(newValue, Key.codeFamily) }
    }

    public func family(for font: NoteFont) -> String? {
        switch font {
        case .sans: return sansFamily
        case .serif: return serifFamily
        case .mono: return monoFamily
        }
    }

    // MARK: New notes

    public var defaultFontSize: Double {
        get {
            let size = defaults.double(forKey: Key.defaultFontSize)
            return size > 0 ? size : Note.defaultFontSize
        }
        set { set(newValue, Key.defaultFontSize) }
    }

    public var defaultColor: NoteColor {
        get { string(Key.defaultColor).flatMap(NoteColor.init(rawValue:)) ?? .yellow }
        set { set(newValue.rawValue, Key.defaultColor) }
    }

    public var defaultFont: NoteFont {
        get { string(Key.defaultFont).flatMap(NoteFont.init(rawValue:)) ?? .sans }
        set { set(newValue.rawValue, Key.defaultFont) }
    }

    /// The smallest and largest a new note's width and height can be set to.
    public static let noteWidthRange = Double(NoteWindowController.minContentSize.width)...4000
    public static let noteHeightRange = Double(NoteWindowController.minContentSize.height)...4000

    /// Width of a new note's window, in points, kept within `noteWidthRange`.
    public var defaultNoteWidth: Double {
        get { Self.clamp(defaults.double(forKey: Key.defaultNoteWidth), Self.noteWidthRange,
                         fallback: NoteWindowController.defaultSize.width) }
        set { set(Self.clamp(newValue, Self.noteWidthRange, fallback: NoteWindowController.defaultSize.width),
                  Key.defaultNoteWidth) }
    }

    /// Height of a new note's window, in points, kept within `noteHeightRange`.
    public var defaultNoteHeight: Double {
        get { Self.clamp(defaults.double(forKey: Key.defaultNoteHeight), Self.noteHeightRange,
                         fallback: NoteWindowController.defaultSize.height) }
        set { set(Self.clamp(newValue, Self.noteHeightRange, fallback: NoteWindowController.defaultSize.height),
                  Key.defaultNoteHeight) }
    }

    /// The size a new note's window starts at.
    public var defaultNoteSize: NSSize {
        get { NSSize(width: defaultNoteWidth, height: defaultNoteHeight) }
        set {
            defaults.set(Self.clamp(newValue.width, Self.noteWidthRange, fallback: NoteWindowController.defaultSize.width),
                         forKey: Key.defaultNoteWidth)
            defaults.set(Self.clamp(newValue.height, Self.noteHeightRange, fallback: NoteWindowController.defaultSize.height),
                         forKey: Key.defaultNoteHeight)
            changed()
        }
    }

    /// Whole points within `range`; `fallback` for nothing usable.
    private static func clamp(_ value: Double, _ range: ClosedRange<Double>, fallback: CGFloat) -> Double {
        guard value.isFinite, value > 0 else { return Double(fallback) }
        return min(max(value.rounded(), range.lowerBound), range.upperBound)
    }

    // MARK: Appearance

    /// Light or dark, or whichever the system is set to.
    public enum Theme: String, CaseIterable {
        case system, light, dark

        public var displayName: String {
            switch self {
            case .system: return "Match System"
            case .light: return "Light"
            case .dark: return "Dark"
            }
        }

        var appearance: NSAppearance? {
            switch self {
            case .system: return nil
            case .light: return NSAppearance(named: .aqua)
            case .dark: return NSAppearance(named: .darkAqua)
            }
        }
    }

    /// Whether Stickler is light, dark, or follows the system.
    public var theme: Theme {
        get { string(Key.theme).flatMap(Theme.init(rawValue:)) ?? .system }
        set {
            set(newValue.rawValue, Key.theme)
            applyTheme()
        }
    }

    /// Gives the app the chosen look; every window follows.
    public func applyTheme() {
        NSApp?.appearance = theme.appearance
    }

    // MARK: Behavior

    /// The title bar hides until the pointer reaches a note's top edge. When off, it always shows.
    public var autoHideTitleBars: Bool {
        get { defaults.bool(forKey: Key.autoHideTitleBars) }
        set { set(newValue, Key.autoHideTitleBars) }
    }

    /// Quotation marks, brackets and backticks close themselves as you type.
    public var autoPairs: Bool {
        get { defaults.bool(forKey: Key.autoPairs) }
        set { set(newValue, Key.autoPairs) }
    }

    /// The pairs that close themselves while `autoPairs` is on, each of which can be turned
    /// off on its own.
    public enum AutoPair: String, CaseIterable {
        case doubleQuotes, singleQuotes, parentheses, brackets, braces, angleBrackets, backticks

        /// The pair as typed: `""`, `()`…
        public var display: String {
            switch self {
            case .doubleQuotes: return "\"\""
            case .singleQuotes: return "''"
            case .parentheses: return "()"
            case .brackets: return "[]"
            case .braces: return "{}"
            case .angleBrackets: return "<>"
            case .backticks: return "``"
            }
        }

        public var displayName: String {
            switch self {
            case .doubleQuotes: return "Double quotation marks"
            case .singleQuotes: return "Single quotation marks"
            case .parentheses: return "Parentheses"
            case .brackets: return "Square brackets"
            case .braces: return "Curly braces"
            case .angleBrackets: return "Angle brackets"
            case .backticks: return "Backticks"
            }
        }

        /// The character typed to open the pair.
        public var opener: unichar { (display as NSString).character(at: 0) }
    }

    /// The pairs turned off one by one (all on unless turned off, so new ones start on).
    public var autoPairsOff: Set<AutoPair> {
        get { Set((defaults.stringArray(forKey: Key.autoPairsOff) ?? []).compactMap(AutoPair.init(rawValue:))) }
        set { set(AutoPair.allCases.filter(newValue.contains).map(\.rawValue), Key.autoPairsOff) }
    }

    /// Whether `pair` closes itself, as long as `autoPairs` is on.
    public func autoPairs(_ pair: AutoPair) -> Bool { !autoPairsOff.contains(pair) }

    public func setAutoPairs(_ pair: AutoPair, _ on: Bool) {
        if on { autoPairsOff.remove(pair) } else { autoPairsOff.insert(pair) }
    }

    /// The characters that open a pair that closes itself: none while `autoPairs` is off.
    public var autoPairOpeners: Set<unichar> {
        autoPairs ? Set(AutoPair.allCases.filter(autoPairs).map(\.opener)) : []
    }

    /// What Tab does in a note.
    public enum TabKey: String, CaseIterable {
        /// ⇥ and ⇧⇥ indent and outdent the lines.
        case indents
        /// ⇥ types a tab character; ⌥⌘→ and ⌥⌘← indent and outdent.
        case typesTab

        public var displayName: String {
            switch self {
            case .indents: return "⇥ / ⇧⇥ indent and outdent"
            case .typesTab: return "⇥ types a tab, ⌥⌘→ / ⌥⌘← indent and outdent"
            }
        }
    }

    public var tabKey: TabKey {
        get { string(Key.tabKey).flatMap(TabKey.init(rawValue:)) ?? .indents }
        set { set(newValue.rawValue, Key.tabKey) }
    }

    /// Code blocks show their line numbers.
    public var codeLineNumbers: Bool {
        get { defaults.bool(forKey: Key.codeLineNumbers) }
        set { set(newValue, Key.codeLineNumbers) }
    }

    /// Headings stick to the top of a note as it scrolls, while their section shows.
    public var stickyHeadings: Bool {
        get { defaults.bool(forKey: Key.stickyHeadings) }
        set { set(newValue, Key.stickyHeadings) }
    }

    /// In a wide note, lines stop at `readerLineLength`, with margins either side.
    public var readerLayout: Bool {
        get { defaults.bool(forKey: Key.readerLayout) }
        set { set(newValue, Key.readerLayout) }
    }

    public static let readerLineLengthRange = 400.0...1200

    /// The longest a line gets with Reader Layout on, in points.
    public var readerLineLength: Double {
        get { Self.clamp(defaults.double(forKey: Key.readerLineLength), Self.readerLineLengthRange, fallback: 680) }
        set { set(Self.clamp(newValue, Self.readerLineLengthRange, fallback: 680), Key.readerLineLength) }
    }

    /// With Reader Layout, notes list their headings in the left margin when there's room.
    public var readerContents: Bool {
        get { defaults.bool(forKey: Key.readerContents) }
        set { set(newValue, Key.readerContents) }
    }

    /// Whether the note with `id` hides its headings in the margin (its ⋯ menu). Kept on this
    /// Mac, not in the note, as `pinned` is in spirit, so the sync mapping needn't change.
    public func contentsHidden(for id: UUID) -> Bool {
        defaults.stringArray(forKey: Key.contentsHiddenNotes)?.contains(id.uuidString) ?? false
    }

    public func setContentsHidden(_ hidden: Bool, for id: UUID) {
        var ids = Set(defaults.stringArray(forKey: Key.contentsHiddenNotes) ?? [])
        if hidden { ids.insert(id.uuidString) } else { ids.remove(id.uuidString) }
        set(ids.sorted(), Key.contentsHiddenNotes)
    }

    /// The line length notes keep to, or nil with Reader Layout off.
    public var readerLineLengthIfOn: CGFloat? { readerLayout ? CGFloat(readerLineLength) : nil }

    /// Spelling is checked as you type. (Stored as its opposite, `disableSpellcheck`, which is
    /// how the setting used to be worded, so an earlier choice carries over.)
    public var allowSpellcheck: Bool {
        get { !defaults.bool(forKey: Key.disableSpellcheck) }
        set { set(!newValue, Key.disableSpellcheck) }
    }

    /// Checked items move, with everything under them, to a Done section at the end of their
    /// checklist.
    public var smartChecklists: Bool {
        get { defaults.bool(forKey: Key.smartChecklists) }
        set { set(newValue, Key.smartChecklists) }
    }

    // MARK: Export

    /// Where the stylesheet for PDF and HTML export is (a `~` stands for the home folder).
    /// Empty: `ExportStyles.defaultPath`.
    public var pdfStylesheetPath: String {
        get { string(Key.pdfStylesheetPath) ?? ExportStyles.defaultPath }
        set {
            let trimmed = newValue.trimmingCharacters(in: .whitespacesAndNewlines)
            set(trimmed.isEmpty || trimmed == ExportStyles.defaultPath ? nil : trimmed, Key.pdfStylesheetPath)
        }
    }

    // MARK: Widgets

    /// What's typed to start a widget, a table, a numbered item or a date stamp (`;sum`): one punctuation mark or symbol
    /// that nothing else typed uses. It stays on this Mac.
    public var widgetCharacter: String {
        get { string(Key.widgetCharacter).flatMap { Self.isWidgetCharacter($0) ? $0 : nil } ?? NoteWidget.defaultCharacter }
        set {
            guard Self.isWidgetCharacter(newValue) else { return }
            set(newValue, Key.widgetCharacter)
            NoteWidget.character = newValue
        }
    }

    /// Whether `text` can be the widget character: not a letter, digit or space, nor what starts lists, headings, quotes,
    /// tags or code, or closes itself.
    static func isWidgetCharacter(_ text: String) -> Bool {
        guard text.utf16.count == 1, let c = text.first else { return false }
        return (c.isPunctuation || c.isSymbol) && !"#-*>[]`(){}<\"'“”‘’".contains(c)
    }

    /// Other names for each widget (and for tables), as typed in Settings, by the name they
    /// stand for (`sum`, `table`…): several names separated by commas or spaces.
    public var widgetAliasText: [String: String] {
        get { defaults.dictionary(forKey: Key.widgetAliases) as? [String: String] ?? [:] }
        set { set(newValue.filter { !$0.value.trimmingCharacters(in: .whitespaces).isEmpty }, Key.widgetAliases) }
    }

    /// The aliases for each widget name, cleaned up: lowercase letters only, never a widget's
    /// own name, and each used once (the first widget to claim it keeps it).
    var widgetAliases: [String: [String]] {
        let text = widgetAliasText
        guard !text.isEmpty else { return [:] }
        var taken = Set(NoteMacro.builtIn.map(\.name))
        var out: [String: [String]] = [:]
        for macro in NoteMacro.builtIn {
            let words = (text[macro.name] ?? "").lowercased()
                .split(whereSeparator: { $0 == "," || $0.isWhitespace })
                .map { String($0.drop { $0 == ":" || String($0) == NoteWidget.character }) }
                .filter { !$0.isEmpty && $0.allSatisfy(\.isLetter) }
            for word in words where !taken.contains(word) {
                taken.insert(word)
                out[macro.name, default: []].append(word)
            }
        }
        return out
    }

    /// The widget name an alias stands for.
    func widgetName(forAlias alias: String) -> String? {
        let alias = alias.lowercased()
        return widgetAliases.first { $0.value.contains(alias) }?.key
    }

    // MARK: Date stamps

    /// How `:now` and `:today` stamps are written for other apps and in exported files.
    public var stampFormat: StampFormat {
        get { string(Key.stampFormat).flatMap(StampFormat.init(rawValue:)) ?? .iso }
        set { set(newValue.rawValue, Key.stampFormat) }
    }

    /// The date format pattern (`yyyy-MM-dd HH:mm`) for a `:now`, with the custom format.
    public var stampCustomDateTime: String {
        get { string(Key.stampCustomDateTime) ?? StampFormat.defaultCustomDateTime }
        set { set(newValue, Key.stampCustomDateTime) }
    }

    /// The date format pattern (`yyyy-MM-dd`) for a `:today`, with the custom format.
    public var stampCustomDate: String {
        get { string(Key.stampCustomDate) ?? StampFormat.defaultCustomDate }
        set { set(newValue, Key.stampCustomDate) }
    }

    // MARK: Numbered lists

    /// How a new numbered list looks at each of the first three levels of indentation.
    /// Deeper levels take turns with these.
    public var numlistLevels: [NumlistFormat] {
        get {
            let stored = defaults.data(forKey: Key.numlistLevels).flatMap { try? JSONDecoder().decode([NumlistFormat].self, from: $0) } ?? []
            return NumlistFormat.levelDefaults.indices.map { $0 < stored.count ? stored[$0] : NumlistFormat.levelDefaults[$0] }
        }
        set { set(try? JSONEncoder().encode(Array(newValue.prefix(NumlistFormat.levelDefaults.count))), Key.numlistLevels) }
    }

    /// How a numbered list at `indent` levels of indentation looks, unless it's been changed.
    public func numlistFormat(forIndent indent: Int) -> NumlistFormat {
        let levels = numlistLevels
        return levels[max(0, indent) % levels.count]
    }

    // MARK: Font lists

    /// Every installed font family, sorted for menus.
    public static var allFamilies: [String] {
        NSFontManager.shared.availableFontFamilies.filter { !$0.hasPrefix(".") }
            .sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
    }

    /// Installed families whose faces are monospaced.
    public static var monospacedFamilies: [String] {
        let names = NSFontManager.shared.availableFontNames(with: .fixedPitchFontMask) ?? []
        let families = Set(names.compactMap { NSFont(name: $0, size: 12)?.familyName }).filter { !$0.hasPrefix(".") }
        return families.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
    }
}
