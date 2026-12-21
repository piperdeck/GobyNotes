import AppKit
import GobyCore
import Sparkle

public enum GobyApp {
    private static var delegate: AppDelegate?

    public static func run() {
        // Before AppDelegate makes the controller, which opens the notes.
        LegacyMigration.run()
        let app = NSApplication.shared
        let delegate = AppDelegate()
        self.delegate = delegate
        app.delegate = delegate
        app.setActivationPolicy(.regular)
        app.run()
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    private let notes = NotesController(store: .shared)
    /// Checks GitHub Releases once a day and asks before installing. Not started outside an app bundle (GobyChecks).
    private let updater = SPUStandardUpdaterController(startingUpdater: Bundle.main.bundleIdentifier != nil,
                                                       updaterDelegate: nil, userDriverDelegate: nil)

    func applicationWillFinishLaunching(_ notification: Notification) {
        NSWindow.allowsAutomaticWindowTabbing = false
        NSApp.mainMenu = MainMenu.build()
        Settings.shared.applyTheme()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NoteWidget.character = Settings.shared.widgetCharacter
        WindowLevels.start()
        notes.start()
        NSApp.activate()
    }

    // MARK: Saving — nothing is ever lost on the way out.

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        notes.saveAll()
        return .terminateNow
    }

    func applicationWillTerminate(_ notification: Notification) {
        notes.saveAll()
    }

    func applicationDidResignActive(_ notification: Notification) {
        notes.saveAll()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    /// Clicking the Dock icon brings back All Notes if it isn't showing, note windows or not.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        notes.reopenFromDock()
        return true
    }

    /// goby://note/<id> opens a note, and goby://note/<id>#<heading> shows a heading in it.
    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls {
            if let target = NoteLinkTarget(url.absoluteString) { notes.open(target.note, heading: target.fragment) }
        }
        NSApp.activate()
    }

    func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool { true }

    func applicationDockMenu(_ sender: NSApplication) -> NSMenu? {
        let menu = NSMenu()
        menu.addItem(withTitle: "New Note", action: #selector(newNote(_:)), keyEquivalent: "").target = self
        menu.addItem(withTitle: "All Notes", action: #selector(showAllNotes(_:)), keyEquivalent: "").target = self
        return menu
    }

    // MARK: Actions

    @objc func newNote(_ sender: Any?) {
        notes.newNote()
        NSApp.activate()
    }

    @objc func showSettings(_ sender: Any?) {
        SettingsWindowController.shared.show()
        NSApp.activate()
    }

    @objc func checkForUpdates(_ sender: Any?) {
        updater.checkForUpdates(sender)
    }

    @objc func showAbout(_ sender: Any?) {
        NSApp.orderFrontStandardAboutPanel(sender)
        // The panel is an NSPanel, which WindowLevels leaves alone, so it'd open behind the floating window in use.
        MainActor.assumeIsolated {
            WindowLevels.aboutPanel = NSApp.keyWindow as? NSPanel
            WindowLevels.updateAll()
        }
    }

    @objc func showAllNotes(_ sender: Any?) {
        notes.showAllNotes()
        NSApp.activate()
    }

    @objc func cycleWindows(_ sender: Any?) { MainActor.assumeIsolated { WindowCycle.advance(reversed: false) } }
    @objc func cycleWindowsBackwards(_ sender: Any?) { MainActor.assumeIsolated { WindowCycle.advance(reversed: true) } }
}

enum MainMenu {
    /// The tag of the hidden ⌥⌘→ / ⌥⌘← Indent and Outdent items.
    static let arrowIndentTag = 7301
    static func build() -> NSMenu {
        let main = NSMenu()
        for menu in [appMenu(), fileMenu(), editMenu(), formatMenu(), noteMenu(), windowMenu()] {
            let item = NSMenuItem()
            item.submenu = menu
            main.addItem(item)
        }
        return main
    }

    private static func item(_ title: String, _ action: Selector?, _ key: String = "",
                             _ modifiers: NSEvent.ModifierFlags = [.command], tag: Int = 0) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.keyEquivalentModifierMask = modifiers
        item.tag = tag
        return item
    }

    private static func appMenu() -> NSMenu {
        let name = "Goby"
        let menu = NSMenu(title: name)
        menu.addItem(item("About \(name)", #selector(AppDelegate.showAbout(_:))))
        menu.addItem(item("Check for Updates…", #selector(AppDelegate.checkForUpdates(_:))))
        menu.addItem(.separator())
        menu.addItem(item("Settings…", #selector(AppDelegate.showSettings(_:)), ","))
        menu.addItem(.separator())
        let services = NSMenuItem(title: "Services", action: nil, keyEquivalent: "")
        services.submenu = NSMenu(title: "Services")
        NSApp.servicesMenu = services.submenu
        menu.addItem(services)
        menu.addItem(.separator())
        menu.addItem(item("Hide \(name)", #selector(NSApplication.hide(_:)), "h"))
        menu.addItem(item("Hide Others", #selector(NSApplication.hideOtherApplications(_:)), "h", [.command, .option]))
        menu.addItem(item("Show All", #selector(NSApplication.unhideAllApplications(_:))))
        menu.addItem(.separator())
        menu.addItem(item("Quit \(name)", #selector(NSApplication.terminate(_:)), "q"))
        return menu
    }

    private static func fileMenu() -> NSMenu {
        let menu = NSMenu(title: "File")
        menu.addItem(item("New Note", #selector(AppDelegate.newNote(_:)), "n"))
        menu.addItem(item("All Notes", #selector(AppDelegate.showAllNotes(_:)), "a", [.command, .shift]))
        menu.addItem(item("Open in Window", #selector(AllNotesWindowController.openSelectedNotes(_:)), "o"))
        menu.addItem(item("Break Out to New Note", #selector(NoteTextView.breakOutToNewNote(_:)), ""))
        menu.addItem(.separator())
        menu.addItem(item("Close", #selector(NSWindow.performClose(_:)), "w"))
        menu.addItem(item("Save", #selector(NoteWindowController.saveNote(_:)), "s"))
        menu.addItem(item("Export…", #selector(NoteWindowController.exportNote(_:)), "e"))
        return menu
    }

    private static func editMenu() -> NSMenu {
        let menu = NSMenu(title: "Edit")
        menu.addItem(item("Undo", Selector(("undo:")), "z"))
        menu.addItem(item("Redo", Selector(("redo:")), "z", [.command, .shift]))
        menu.addItem(.separator())
        menu.addItem(item("Cut", #selector(NSText.cut(_:)), "x"))
        menu.addItem(item("Copy", #selector(NSText.copy(_:)), "c"))
        menu.addItem(item("Plain Copy", #selector(NoteTextView.plainCopy(_:)), "c", [.command, .shift]))
        menu.addItem(item("Paste", #selector(NSText.paste(_:)), "v"))
        menu.addItem(item("Plain Paste", #selector(NoteTextView.pasteAsIs(_:)), "v", [.command, .shift]))
        menu.addItem(item("Paste and Match Style", #selector(NSTextView.pasteAsPlainText(_:)), "v", [.command, .option, .shift]))
        menu.addItem(item("Delete", #selector(NSText.delete(_:))))
        menu.addItem(item("Select All", #selector(NSText.selectAll(_:)), "a"))
        menu.addItem(.separator())

        let find = NSMenu(title: "Find")
        let finder = #selector(NSResponder.performTextFinderAction(_:))
        find.addItem(item("Find…", finder, "f", tag: NSTextFinder.Action.showFindInterface.rawValue))
        find.addItem(item("Find Next", finder, "g", tag: NSTextFinder.Action.nextMatch.rawValue))
        find.addItem(item("Find Previous", finder, "g", [.command, .shift], tag: NSTextFinder.Action.previousMatch.rawValue))
        // (⌘E, usually Use Selection for Find, is Export.)
        find.addItem(item("Use Selection for Find", finder, "e", [.command, .option],
                          tag: NSTextFinder.Action.setSearchString.rawValue))
        let findItem = NSMenuItem(title: "Find", action: nil, keyEquivalent: "")
        findItem.submenu = find
        menu.addItem(findItem)

        let spelling = NSMenu(title: "Spelling and Grammar")
        spelling.addItem(item("Show Spelling and Grammar", #selector(NSText.showGuessPanel(_:)), ":"))
        spelling.addItem(item("Check Document Now", #selector(NSText.checkSpelling(_:)), ";"))
        spelling.addItem(.separator())
        spelling.addItem(item("Check Spelling While Typing", #selector(NSTextView.toggleContinuousSpellChecking(_:))))
        spelling.addItem(item("Correct Spelling Automatically", #selector(NSTextView.toggleAutomaticSpellingCorrection(_:))))
        let spellingItem = NSMenuItem(title: "Spelling and Grammar", action: nil, keyEquivalent: "")
        spellingItem.submenu = spelling
        menu.addItem(spellingItem)
        return menu
    }

    private static func formatMenu() -> NSMenu {
        let menu = NSMenu(title: "Format")
        inlineFormatItems().forEach(menu.addItem)
        menu.addItem(submenu(NoteTextView.highlightColorMenu()))
        menu.addItem(clearFormattingItem())
        menu.addItem(item("Insert Link…", #selector(NoteTextView.insertLink(_:)), "k"))
        menu.addItem(item("Insert Math Operation…", #selector(NoteTextView.showMathOperations(_:)), "."))
        menu.addItem(.separator())
        let styles = NSMenu(title: "Text Style")
        textStyleItems().forEach(styles.addItem)
        menu.addItem(submenu(styles))
        menu.addItem(submenu(fontMenu()))
        menu.addItem(.separator())
        listItems().forEach(menu.addItem)
        menu.addItem(item("Mark as Checked", #selector(NoteTextView.toggleChecked(_:)), "u", [.command, .shift]))
        let withChildren = item("Mark as Checked with Children", #selector(NoteTextView.toggleCheckedWithChildren(_:)),
                                "u", [.command, .shift, .option])
        withChildren.isAlternate = true
        menu.addItem(withChildren)
        menu.addItem(.separator())
        menu.addItem(item("Indent", #selector(NoteTextView.indentLines(_:)), "]"))
        menu.addItem(item("Outdent", #selector(NoteTextView.outdentLines(_:)), "["))
        // ⌥⌘→ and ⌥⌘← indent when Tab is set to type a tab (NoteTextView only enables them then).
        for (key, action) in [(NSRightArrowFunctionKey, #selector(NoteTextView.indentLines(_:))),
                              (NSLeftArrowFunctionKey, #selector(NoteTextView.outdentLines(_:)))] {
            let arrow = item(key == NSRightArrowFunctionKey ? "Indent" : "Outdent", action,
                             String(UnicodeScalar(key)!), [.command, .option], tag: Self.arrowIndentTag)
            arrow.isHidden = true
            arrow.allowsKeyEquivalentWhenHidden = true
            menu.addItem(arrow)
        }
        menu.addItem(item("Move Line Up", #selector(NoteTextView.moveLinesUp(_:)),
                          String(UnicodeScalar(NSUpArrowFunctionKey)!), [.option]))
        menu.addItem(item("Move Line Down", #selector(NoteTextView.moveLinesDown(_:)),
                          String(UnicodeScalar(NSDownArrowFunctionKey)!), [.option]))
        menu.addItem(.separator())
        menu.addItem(item("Bigger", #selector(NoteWindowController.makeTextBigger(_:)), "+"))
        // ⌘= is the same physical key as ⌘+ without Shift.
        let plainEquals = item("Bigger", #selector(NoteWindowController.makeTextBigger(_:)), "=")
        plainEquals.isHidden = true
        plainEquals.allowsKeyEquivalentWhenHidden = true
        menu.addItem(plainEquals)
        menu.addItem(item("Smaller", #selector(NoteWindowController.makeTextSmaller(_:)), "-"))
        menu.addItem(item("Actual Size", #selector(NoteWindowController.makeTextStandardSize(_:)), "0"))
        return menu
    }

    /// Heading levels as shown in menus, with 0 for body text.
    static let headingLevels: [(String, Int)] = [("H1", 1), ("H2", 2), ("H3", 3), ("H4", 4), ("H5", 5), ("H6", 6), ("Body", 0)]

    /// Bold, italic, strikethrough, code and highlight, with their shortcuts. Shared by the Format menu and
    /// the right-click menu's Format submenu, so the two always match.
    static func inlineFormatItems() -> [NSMenuItem] {
        [
            item("Bold", #selector(NoteTextView.toggleBold(_:)), "b"),
            item("Italic", #selector(NoteTextView.toggleItalic(_:)), "i"),
            item("Strikethrough", #selector(NoteTextView.toggleStrikethrough(_:)), "x", [.command, .shift]),
            item("Code", #selector(NoteTextView.toggleCode(_:)), "c", [.command, .option]),
            item("Highlight", #selector(NoteTextView.toggleHighlight(_:)), "h", [.command, .shift]),
        ]
    }

    /// Clear Formatting, ⌘\: takes bold, italic, strikethrough and highlighting off.
    static func clearFormattingItem() -> NSMenuItem {
        item("Clear Formatting", #selector(NoteTextView.clearFormatting(_:)), "\\")
    }

    /// H1 to H6 and Body, with ⌥⌘1 to ⌥⌘6 and ⌥⌘0.
    static func textStyleItems() -> [NSMenuItem] {
        headingLevels.map { title, level in
            item(title, #selector(NoteTextView.setHeading(_:)), "\(level)", [.command, .option], tag: level)
        }
    }

    /// Bulleted List, Numbered List, Checklist and Quote, with their shortcuts.
    static func listItems() -> [NSMenuItem] {
        [
            item("Bulleted List", #selector(NoteTextView.toggleBulletList(_:)), "7", [.command, .shift]),
            item("Numbered List", #selector(NoteTextView.toggleNumberedList(_:)), "8", [.command, .shift]),
            item("Checklist", #selector(NoteTextView.toggleChecklist(_:)), "l", [.command, .shift]),
            item("Quote", #selector(NoteTextView.toggleQuote(_:)), "'"),
        ]
    }

    /// The right-click menu's Format submenu: everything that formats the selection, with
    /// checkmarks for what applies (set as the menu is validated) and the shortcuts shown.
    /// `highlightColors` is its Highlight Color submenu, the Format menu's own one if not given.
    /// With no `target`, the items go to the first responder.
    static func contextFormatMenu(target: AnyObject?, highlightColors: NSMenu? = nil) -> NSMenu {
        let menu = NSMenu(title: "Format")
        inlineFormatItems().forEach(menu.addItem)
        menu.addItem(submenu(highlightColors ?? NoteTextView.highlightColorMenu()))
        menu.addItem(.separator())
        textStyleItems().forEach(menu.addItem)
        menu.addItem(.separator())
        listItems().forEach(menu.addItem)
        menu.items.filter { $0.submenu == nil }.forEach { $0.target = target }
        return menu
    }

    static func fontMenu() -> NSMenu {
        let menu = NSMenu(title: "Font")
        for font in NoteFont.allCases {
            let entry = item(font.displayName, #selector(NoteWindowController.setNoteFont(_:)), "", [])
            entry.representedObject = font.rawValue
            menu.addItem(entry)
        }
        return menu
    }

    static func colorMenu() -> NSMenu {
        let menu = NSMenu(title: "Color")
        for color in NoteColor.allCases {
            let entry = item(color.displayName, #selector(NoteWindowController.setNoteColor(_:)), "", [])
            entry.representedObject = color.rawValue
            entry.showInTitle(NotePalette.swatch(color))
            menu.addItem(entry)
        }
        return menu
    }

    private static func submenu(_ menu: NSMenu) -> NSMenuItem {
        let entry = NSMenuItem(title: menu.title, action: nil, keyEquivalent: "")
        entry.submenu = menu
        return entry
    }

    private static func noteMenu() -> NSMenu {
        let menu = NSMenu(title: "Note")
        menu.addItem(item("Set Title…", #selector(NoteWindowController.editTitle(_:)), "t", [.command, .option]))
        menu.addItem(submenu(colorMenu()))
        menu.addItem(.separator())
        menu.addItem(item("Pin on Top", #selector(NoteWindowController.togglePinned(_:)), "p", [.command, .option]))
        menu.addItem(item("Collapse Note", #selector(NoteWindowController.toggleCollapsed(_:)), "c", [.command, .control]))
        menu.addItem(.separator())
        menu.addItem(item("Star", #selector(AllNotesWindowController.toggleStarred(_:)), "s", [.command, .control]))
        menu.addItem(item("Archive", #selector(NoteWindowController.archiveNote(_:)), "a", [.command, .control]))
        menu.addItem(item("Move to Trash", #selector(NoteWindowController.moveToTrash(_:))))
        return menu
    }

    private static func windowMenu() -> NSMenu {
        let menu = NSMenu(title: "Window")
        menu.addItem(item("Minimize", #selector(NSWindow.performMiniaturize(_:)), "m"))
        menu.addItem(.separator())
        menu.addItem(item("Cycle Through Windows", #selector(AppDelegate.cycleWindows(_:)), "`"))
        let backwards = item("Cycle Backwards", #selector(AppDelegate.cycleWindowsBackwards(_:)), "`", [.command, .shift])
        backwards.isAlternate = true
        menu.addItem(backwards)
        menu.addItem(.separator())
        menu.addItem(item("Bring All to Front", #selector(NSApplication.arrangeInFront(_:))))
        NSApp.windowsMenu = menu
        return menu
    }
}
