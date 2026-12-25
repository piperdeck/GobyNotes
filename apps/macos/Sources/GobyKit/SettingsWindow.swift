import AppKit
import SwiftUI
import UniformTypeIdentifiers
import GobyCore

/// The Settings window (⌘,).
final class SettingsWindowController: NSWindowController {
    static let shared = SettingsWindowController()

    private let tabs = SettingsTabViewController()

    private init() {
        tabs.tabStyle = .toolbar
        // The window's size is animated by hand (see `SettingsTabViewController`).
        tabs.transitionOptions = []
        for (title, symbol, view) in [("General", "gearshape", AnyView(SettingsView(settings: .shared))),
                                      ("Appearance", "paintbrush", AnyView(AppearanceSettingsView(settings: .shared))),
                                      ("Widgets", "square.grid.2x2", AnyView(WidgetSettingsView(settings: .shared))),
                                      ("Export", "square.and.arrow.up", AnyView(ExportSettingsView(settings: .shared))),
                                      ("Sync", "arrow.triangle.2.circlepath", AnyView(MainActor.assumeIsolated { SyncSettingsView(session: .shared) }))] {
            let hosting = NSHostingController<AnyView>(rootView: AnyView(EmptyView()))
            hosting.rootView = AnyView(view.environment(\.settingsPaneResized) { [weak tabs, weak hosting] height in
                if let tabs, let hosting { tabs.contentHeightChanged(height, in: hosting) }
            })
            // Left to size itself, the hosting view would snap the window to each tab's size.
            hosting.sizingOptions = []
            hosting.title = title
            let item = NSTabViewItem(viewController: hosting)
            item.label = title
            item.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)
            tabs.addTabViewItem(item)
        }
        let window = NSWindow(contentViewController: tabs)
        // Like other apps' settings, the window is titled by the tab showing.
        window.title = tabs.tabViewItems[0].label
        // Taller or shorter, by hand; a tab longer than the window scrolls.
        window.styleMask = [.titled, .closable, .resizable]
        window.toolbarStyle = .preference
        window.isReleasedWhenClosed = false
        window.tabbingMode = .disallowed
        super.init(window: window)
        NotificationCenter.default.addObserver(forName: NSWindow.didEndLiveResizeNotification, object: window,
                                               queue: .main) { [tabs] _ in
            // Easing between tabs counts as a live resize too.
            if !tabs.isEasing { tabs.chosenHeight = window.frame.height }
        }
    }

    /// SwiftUI sizes the form only once it's laid out, and the window grows downward from its
    /// top edge when it does. Centering before that left the window hanging off the bottom of
    /// the screen, so size it to the form first, then center it within the visible screen.
    private func placeOnScreen(_ window: NSWindow) {
        guard let controller = tabs.tabViewItems[tabs.selectedTabViewItemIndex].viewController else { return }
        let size = SettingsTabViewController.contentSize(of: controller)
        if size.width > 0, size.height > 0 { window.setContentSize(size) }
        let screen = NSApp.keyWindow?.screen ?? NSScreen.main ?? window.screen
        guard let visible = screen?.visibleFrame else { window.center(); return }
        var frame = window.frame
        frame.size.height = min(frame.height, visible.height, tabs.chosenHeight ?? .infinity)
        frame.origin.x = visible.midX - frame.width / 2
        // A little above center, as NSWindow.center() places windows.
        frame.origin.y = visible.minY + max(0, (visible.height - frame.height) * 2 / 3)
        window.setFrame(frame, display: false)
        if tabs.chosenHeight == nil { tabs.chosenHeight = frame.height }
        SettingsTabViewController.limitResizing(of: window, to: controller)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    /// Shows the tab with this label ("General", "Appearance", "Widgets", "Export" or "Sync").
    func show(tab label: String) {
        if let index = tabs.tabViewItems.firstIndex(where: { $0.label == label }) { tabs.selectedTabViewItemIndex = index }
        show()
    }

    func show() {
        if let window, !window.isVisible { placeOnScreen(window) }
        showWindow(nil)
        window?.makeKeyAndOrderFront(nil)
    }
}

struct SettingsView: View {
    @ObservedObject var settings: Settings

    var body: some View {
        SettingsPane {
            Section("Behavior") {
                Toggle(isOn: $settings.autoHideTitleBars) {
                    Text("Auto-hide title bars")
                    Text("Show a note’s title bar only when the pointer reaches its top edge.")
                }
                Toggle(isOn: $settings.autoPairs) {
                    Text("Automatically close quotation marks and brackets")
                    Text("Quotation marks, brackets and backticks close themselves as you type.")
                }
                if settings.autoPairs {
                    ForEach(Settings.AutoPair.allCases, id: \.self) { pair in
                        Toggle(isOn: Binding(get: { settings.autoPairs(pair) }, set: { settings.setAutoPairs(pair, $0) })) {
                            HStack(spacing: 8) {
                                Text(pair.display).font(.body.monospaced()).frame(minWidth: 22, alignment: .leading)
                                Text(pair.displayName)
                            }
                        }
                        .padding(.leading, 20)
                    }
                }
                Toggle("Allow spell checking", isOn: $settings.allowSpellcheck)
                Toggle(isOn: $settings.autoChecklistWidgets) {
                    Text("Automatically create checklist widgets")
                    Text("Making a line a checklist, or pasting one, makes a checklist widget, which puts checked items away under Done.")
                }
                Toggle("Show line numbers in code blocks", isOn: $settings.codeLineNumbers)
                Toggle(isOn: $settings.stickyHeadings) {
                    Text("Sticky headings")
                    Text("As you scroll, the headings you’re reading under stay at the top of the note.")
                }
                Picker("Indenting", selection: $settings.tabKey) {
                    ForEach(Settings.TabKey.allCases, id: \.self) { Text($0.displayName).tag($0) }
                }
            }
        }
    }
}

/// Settings ▸ Appearance: light or dark, the fonts, and how new notes start out.
struct AppearanceSettingsView: View {
    @ObservedObject var settings: Settings
    private let families = Settings.allFamilies
    private let monoFamilies = Settings.monospacedFamilies

    var body: some View {
        SettingsPane {
            Section {
                Picker("Theme", selection: $settings.theme) {
                    ForEach(Settings.Theme.allCases, id: \.self) { Text($0.displayName).tag($0) }
                }
            }

            Section("Fonts") {
                familyPicker("Sans-Serif", families, \.sansFamily, systemName: "System (SF Pro)")
                familyPicker("Serif", families, \.serifFamily, systemName: "System (New York)")
                familyPicker("Monospaced", monoFamilies, \.monoFamily, systemName: "System (SF Mono)")
                familyPicker("Code", monoFamilies, \.codeFamily, systemName: "System (SF Mono)")
            }

            Section {
                Picker("Font", selection: $settings.defaultFont) {
                    ForEach(NoteFont.allCases, id: \.self) { Text($0.displayName).tag($0) }
                }
                Picker("Text Size", selection: $settings.defaultFontSize) {
                    ForEach(NoteStyle.sizes, id: \.self) { Text("\(Int($0)) pt").tag(Double($0)) }
                }
                LabeledContent {
                    HStack(spacing: 6) {
                        dimensionField("Width", $settings.defaultNoteWidth, Settings.noteWidthRange)
                        Text("×").foregroundStyle(.secondary)
                        dimensionField("Height", $settings.defaultNoteHeight, Settings.noteHeightRange)
                        Button("Size by Dragging…") {
                            NoteSizeWindowController.shared.show(over: NSApp.keyWindow)
                        }
                        .padding(.leading, 4)
                    }
                } label: {
                    Text("Size")
                }
                Picker("Color", selection: $settings.defaultColor) {
                    ForEach(NoteColor.allCases, id: \.self) { color in
                        Label { Text(color.displayName) } icon: { Image(nsImage: NotePalette.swatch(color)) }
                            .tag(color)
                    }
                }
            } header: {
                Text("New Notes")
            }
            Section {
                Toggle(isOn: $settings.readerLayout) {
                    Text("Reader layout")
                    Text("In a wide note, lines stop at a comfortable length, with margins either side and the note’s headings listed in the left one.")
                }
                if settings.readerLayout {
                    LabeledContent("Maximum line length") {
                        HStack(spacing: 8) {
                            Slider(value: $settings.readerLineLength, in: Settings.readerLineLengthRange, step: 20)
                                .frame(minWidth: 160)
                                .accessibilityLabel("Maximum line length")
                            Text("\(Int(settings.readerLineLength)) pt")
                                .monospacedDigit()
                                .foregroundStyle(.secondary)
                                .frame(width: 56, alignment: .trailing)
                        }
                    }
                    Toggle(isOn: $settings.readerContents) {
                        Text("Show table of contents")
                        Text("Lists the note’s headings in the left margin when there’s room. Each note can hide it from its ⋯ menu.")
                    }
                }
            } header: {
                Text("Reader Layout")
            }
        }
    }

    /// A number field with steppers beside it, for a new note's width or height.
    private func dimensionField(_ title: String, _ value: Binding<Double>, _ range: ClosedRange<Double>) -> some View {
        HStack(spacing: 2) {
            TextField(title, value: value, format: .number.grouping(.never).precision(.fractionLength(0)))
                .labelsHidden()
                .textFieldStyle(.roundedBorder)
                .multilineTextAlignment(.trailing)
                .frame(width: 52)
                .accessibilityLabel(title)
            Stepper(title, value: value, in: range, step: 10)
                .labelsHidden()
                .accessibilityLabel(title)
        }
    }

    private func familyPicker(_ title: String, _ options: [String],
                              _ keyPath: ReferenceWritableKeyPath<Settings, String?>, systemName: String) -> some View {
        let selection = Binding<String>(
            get: { settings[keyPath: keyPath] ?? "" },
            set: { settings[keyPath: keyPath] = $0.isEmpty ? nil : $0 })
        let current = settings[keyPath: keyPath]
        // A family that has since been uninstalled still shows as chosen.
        let list = current.map { options.contains($0) ? options : [$0] + options } ?? options
        return Picker(title, selection: selection) {
            Text(systemName).tag("")
            Divider()
            ForEach(list, id: \.self) { Text($0).tag($0) }
        }
    }
}

/// Settings ▸ Widgets: other names to type for each widget, how numbered lists look, and how
/// date stamps are written.
struct WidgetSettingsView: View {
    @ObservedObject var settings: Settings
    @State private var character = Settings.shared.widgetCharacter

    var body: some View {
        SettingsPane {
            Section {
                TextField(text: $character, prompt: Text(NoteWidget.defaultCharacter)) {
                    Text("Widget character")
                    Text("Typed before a widget's name, like \(settings.widgetCharacter)sum")
                }
                .onChange(of: character) { _, typed in
                    // The last character typed takes the old one's place.
                    let new = typed.last.map(String.init) ?? ""
                    if Settings.isWidgetCharacter(new) { settings.widgetCharacter = new }
                    if !typed.isEmpty, character != settings.widgetCharacter { character = settings.widgetCharacter }
                }
            }

            Section {
                ForEach(NoteMacro.builtIn.map(\.name), id: \.self) { name in
                    TextField(text: binding(for: name), prompt: Text("none")) {
                        Text(settings.widgetCharacter + name).font(.body.monospaced())
                        Text(NoteMacro.named(name)?.summary ?? "")
                    }
                }
            } header: {
                Text("Aliases")
            } footer: {
                Text("Other names to type after \(settings.widgetCharacter), like \(settings.widgetCharacter)total for \(settings.widgetCharacter)sum. Separate several with commas.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
            }

            Section {
                ForEach(NumlistFormat.levelDefaults.indices, id: \.self) { level in
                    let format = settings.numlistLevels[level]
                    LabeledContent {
                        HStack(spacing: 10) {
                            Picker("Style", selection: numlistBinding(level, \.style)) {
                                ForEach(NumlistFormat.Style.allCases, id: \.self) { style in
                                    let f = with(format) { $0.style = style }
                                    Image(nsImage: NumlistCell.image((1...3).map(f.label), format: f))
                                        .accessibilityLabel(style.example).tag(style)
                                }
                            }
                            .labelsHidden()
                            .fixedSize()
                            Picker("Punctuation", selection: numlistBinding(level, \.punctuation)) {
                                ForEach(NumlistFormat.Punctuation.allCases, id: \.self) { mark in
                                    let f = with(format) { $0.punctuation = mark }
                                    Image(nsImage: NumlistCell.image([f.label(1)], format: f))
                                        .accessibilityLabel(mark.example(NumlistFormat.counter(1, format.style))).tag(mark)
                                }
                            }
                            .labelsHidden()
                            .fixedSize()
                            Toggle("Background", isOn: numlistBinding(level, \.background))
                            Picker("Background Color", selection: numlistBinding(level, \.backgroundColor)) {
                                ForEach(NumlistFormat.colorNames.indices, id: \.self) { i in
                                    let color: Int? = i == 0 ? nil : i - 1
                                    // Swatches alone, so a level's settings fit on one row.
                                    Image(nsImage: NumlistCell.swatch(with(format) { $0.backgroundColor = color }))
                                        .accessibilityLabel(NumlistFormat.colorNames[i])
                                        .tag(color)
                                }
                            }
                            .labelsHidden()
                            .fixedSize()
                            .disabled(!format.background)
                        }
                    } label: {
                        Text("Level \(level + 1)")
                    }
                }
            } header: {
                Text("Numbered Lists")
            } footer: {
                Text("How a \(settings.widgetCharacter)numlist looks at each level of indentation. Deeper levels take turns with these. "
                    + "A list whose look you’ve changed by clicking one of its numbers keeps it.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
            }

            StampFormatSection(settings: settings)
        }
    }

    private func with(_ format: NumlistFormat, _ change: (inout NumlistFormat) -> Void) -> NumlistFormat {
        var f = format
        change(&f)
        return f
    }

    private func numlistBinding<T>(_ level: Int, _ keyPath: WritableKeyPath<NumlistFormat, T>) -> Binding<T> {
        Binding(get: { settings.numlistLevels[level][keyPath: keyPath] },
                set: {
                    var levels = settings.numlistLevels
                    levels[level][keyPath: keyPath] = $0
                    settings.numlistLevels = levels
                })
    }

    private func binding(for name: String) -> Binding<String> {
        Binding(get: { settings.widgetAliasText[name] ?? "" },
                set: { settings.widgetAliasText[name] = $0 })
    }
}

/// Settings ▸ Widgets ▸ Date Stamps: how `:now` and `:today` are written for other apps.
struct StampFormatSection: View {
    @ObservedObject var settings: Settings
    /// The example every format is shown with.
    private let sample = Date()

    var body: some View {
        Section {
            Picker("Format", selection: $settings.stampFormat) {
                ForEach(StampFormat.allCases, id: \.self) { format in
                    if format == .custom {
                        Divider()
                        Text(format.title).tag(format)
                    } else {
                        Text("\(format.title)  ·  \(example(format, .now))").tag(format)
                    }
                }
            }
            if settings.stampFormat == .custom {
                TextField(text: $settings.stampCustomDateTime, prompt: Text(StampFormat.defaultCustomDateTime)) {
                    Text(settings.widgetCharacter + "now").font(.body.monospaced())
                }
                TextField(text: $settings.stampCustomDate, prompt: Text(StampFormat.defaultCustomDate)) {
                    Text(settings.widgetCharacter + "today").font(.body.monospaced())
                }
            }
            LabeledContent("Example") {
                Text("[\(example(settings.stampFormat, .now))]  [\(example(settings.stampFormat, .today))]")
                    .font(.body.monospaced())
                    .textSelection(.enabled)
            }
        } header: {
            Text("Date Stamps")
        } footer: {
            Text("How \(settings.widgetCharacter)now and \(settings.widgetCharacter)today are written, between square brackets, when copied to other apps or exported. "
                + "Pasting one back makes the stamp again."
                + (settings.stampFormat == .custom ? " Patterns use Unicode date symbols, like yyyy-MM-dd HH:mm." : ""))
                .font(.callout)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func example(_ format: StampFormat, _ kind: NoteStamp.Kind) -> String {
        format.string(from: sample, kind: kind)
    }
}

/// Switching tabs eases the window to the new tab's size, keeping its top edge where it is
/// (and the window on screen), while the new tab fades in, rather than snapping. A tab taller
/// than the window doesn't make it grow: it's no taller than it opened, or than it was last
/// made by hand, and the tab scrolls.
final class SettingsTabViewController: NSTabViewController {
    static let resizeDuration: TimeInterval = 0.22

    /// The window's height as it opened or was last made by hand.
    var chosenHeight: CGFloat?
    private(set) var isEasing = false

    override func tabView(_ tabView: NSTabView, didSelect item: NSTabViewItem?) {
        super.tabView(tabView, didSelect: item)
        guard let controller = item?.viewController, let window = controller.view.window else { return }
        let view = controller.view
        let target = Self.frame(fitting: controller, in: window, atMost: chosenHeight)
        // The window can't be moved past its limits, even by hand; set them for the new tab once it's there.
        window.contentMaxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        window.contentMinSize = .zero
        let limit = { Self.limitResizing(of: window, to: controller) }
        guard target != window.frame else { return limit() }
        guard window.isVisible else { window.setFrame(target, display: false); return limit() }
        view.alphaValue = 0
        isEasing = true
        NSAnimationContext.runAnimationGroup({ context in
            context.duration = Self.resizeDuration
            context.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            window.animator().setFrame(target, display: true)
        }, completionHandler: { [weak self] in
            self?.isEasing = false
            limit()
            NSAnimationContext.runAnimationGroup { context in
                context.duration = 0.12
                view.animator().alphaValue = 1
            }
        })
    }

    /// The window frame that fits `view`'s content, no taller than `height`, with the top
    /// edge kept and the whole window on its screen.
    static func frame(fitting controller: NSViewController, in window: NSWindow, atMost height: CGFloat? = nil) -> NSRect {
        let size = contentSize(of: controller)
        guard size.width > 0, size.height > 0 else { return window.frame }
        var frame = window.frameRect(forContentRect: NSRect(origin: .zero, size: size))
        if let height { frame.size.height = min(frame.height, height) }
        frame.origin = NSPoint(x: window.frame.minX, y: window.frame.maxY - frame.height)
        if let visible = window.screen?.visibleFrame {
            frame.size.height = min(frame.height, visible.height)
            if frame.minY < visible.minY { frame.origin.y = visible.minY }
            if frame.maxY > visible.maxY { frame.origin.y = visible.maxY - frame.height }
        }
        return frame
    }

    /// By hand the window keeps its width, and goes no taller than the tab's form.
    static func limitResizing(of window: NSWindow, to controller: NSViewController) {
        let size = contentSize(of: controller)
        guard size.width > 0, size.height > 0 else { return }
        window.contentMinSize = NSSize(width: size.width, height: min(size.height, 160))
        window.contentMaxSize = size
    }

    /// Each tab's form height as last laid out, which knows its state (a fresh measurement doesn't).
    private static var laidOutHeights: [ObjectIdentifier: CGFloat] = [:]

    /// A tab's form changed height: the window fits it again, as tall as the screen allows.
    func contentHeightChanged(_ height: CGFloat, in controller: NSViewController) {
        let previous = Self.laidOutHeights.updateValue(height, forKey: ObjectIdentifier(controller))
        guard previous.map({ abs($0 - height) > 0.5 }) ?? true else { return }
        fit(controller, again: true)
    }

    private func fit(_ controller: NSViewController, again: Bool) {
        guard !isEasing, tabViewItems[selectedTabViewItemIndex].viewController === controller,
              let window = controller.view.window, window.isVisible, !window.inLiveResize else { return }
        window.contentMaxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        let target = Self.frame(fitting: controller, in: window)
        if target != window.frame {
            NSAnimationContext.runAnimationGroup({ context in
                context.duration = Self.resizeDuration
                window.animator().setFrame(target, display: true)
            }, completionHandler: { [weak self, weak controller] in
                // The form may have changed height again while the window eased (Connect clears the sign-in form, then
                // shows it again as the server answers): that change was dropped, so the window fits it now.
                if again, let self, let controller { MainActor.assumeIsolated { self.fit(controller, again: false) } }
            })
            chosenHeight = max(chosenHeight ?? 0, target.height)
        }
        Self.limitResizing(of: window, to: controller)
    }

    /// The size a tab's form wants to be.
    static func contentSize(of controller: NSViewController) -> NSSize {
        if let hosting = controller as? NSHostingController<AnyView> {
            // Measured without its scroll view, which would take whatever height it's offered.
            let measuring = NSHostingController(rootView: hosting.rootView.environment(\.settingsPaneMeasuring, true))
            var size = measuring.sizeThatFits(in: NSSize(width: 10_000, height: 10_000))
            if let height = laidOutHeights[ObjectIdentifier(controller)] { size.height = height }
            return size
        }
        controller.view.layoutSubtreeIfNeeded()
        return controller.view.fittingSize
    }
}

/// The Export tab: the stylesheet for PDF and HTML export.
struct ExportSettingsView: View {
    @ObservedObject var settings: Settings

    var body: some View {
        SettingsPane {
            Section {
                LabeledContent("Stylesheet") {
                    HStack(spacing: 6) {
                        TextField("Stylesheet", text: $settings.pdfStylesheetPath, prompt: Text(ExportStyles.defaultPath))
                            .labelsHidden()
                            .truncationMode(.head)
                        Button("Choose…") { chooseStylesheet() }
                        Button("Show in Finder") { ExportStyles.revealStylesheet() }
                    }
                }
            } header: {
                Text("PDF and HTML Export")
            } footer: {
                Text("Exported PDFs and HTML pages are styled by this CSS file. If it isn’t there, Goby makes it, "
                    + "with a style for every part of a note to start from.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    /// Picks the stylesheet for PDF and HTML export: a CSS file, or a folder to make one in.
    private func chooseStylesheet() {
        let panel = NSOpenPanel()
        panel.title = "Choose a Stylesheet"
        panel.message = "Choose a CSS file, or a folder for Goby to make goby-pdf.css in."
        panel.prompt = "Choose"
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.allowedContentTypes = [UTType(filenameExtension: "css") ?? .plainText, .folder]
        panel.directoryURL = ExportStyles.stylesheetURL.deletingLastPathComponent()
        guard panel.runModal() == .OK, var url = panel.url else { return }
        if (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true {
            url.appendPathComponent("goby-pdf.css")
        }
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        var path = url.path
        if path.hasPrefix(home + "/") { path = "~" + path.dropFirst(home.count) }
        settings.pdfStylesheetPath = path
    }
}

/// A settings tab's form, at its full height, scrolling when the window is too short for it
/// (the window is never taller than the screen).
struct SettingsPane<Content: View>: View {
    @ViewBuilder var content: Content
    @Environment(\.settingsPaneMeasuring) private var measuring
    @Environment(\.settingsPaneResized) private var resized

    var body: some View {
        if measuring {
            form
        } else {
            ScrollView(.vertical) {
                // A tab whose form grows or shrinks as it's used (Sync, as you sign in) refits the window.
                form.onGeometryChange(for: CGFloat.self) { $0.size.height } action: { resized($0) }
            }
            .scrollBounceBehavior(.basedOnSize)
        }
    }

    private var form: some View {
        Form { content }
            .formStyle(.grouped)
            .scrollDisabled(true)
            .frame(width: 460)
            .fixedSize(horizontal: false, vertical: true)
    }
}

private struct SettingsPaneMeasuringKey: EnvironmentKey {
    static let defaultValue = false
}

private struct SettingsPaneResizedKey: EnvironmentKey {
    static let defaultValue: (CGFloat) -> Void = { _ in }
}

extension EnvironmentValues {
    /// Set while the window measures a tab, so its pane is measured at its form's full height.
    var settingsPaneMeasuring: Bool {
        get { self[SettingsPaneMeasuringKey.self] }
        set { self[SettingsPaneMeasuringKey.self] = newValue }
    }

    /// Told the height of a pane's form as it's laid out.
    var settingsPaneResized: (CGFloat) -> Void {
        get { self[SettingsPaneResizedKey.self] }
        set { self[SettingsPaneResizedKey.self] = newValue }
    }
}
