import AppKit
import GobyCore

/// The menu bar icon shown while any `:paste` is watching the clipboard. Its menu says how many
/// are, and can bring Goby forward or delete them all. Each time one writes what was copied,
/// a small popover under the icon says so.
@MainActor
final class PasteMenuBar: NSObject, NSMenuDelegate {
    static let shared = PasteMenuBar()

    private struct Watcher {
        weak var view: NoteTextView?
        var count: Int
    }

    private var watchers: [ObjectIdentifier: Watcher] = [:]
    private var item: NSStatusItem?
    private var popover: NSPopover?
    private var popoverClose: Timer?
    private var isMenuOpen = false

    /// How long the "Pasted" popover stays up.
    static let popoverDuration: TimeInterval = 1.6

    /// The note views with `:paste` widgets watching the clipboard.
    var activeViews: [NoteTextView] {
        watchers.values.compactMap { $0.count > 0 ? $0.view : nil }
    }

    /// How many `:paste` widgets are watching the clipboard, across every note.
    var activeCount: Int {
        watchers.values.reduce(0) { $0 + ($1.view == nil ? 0 : $1.count) }
    }

    var isShowingIcon: Bool { item != nil }

    /// Records how many of `view`'s `:paste` widgets are watching (0 when it isn't watching).
    func report(_ view: NoteTextView, count: Int) {
        let id = ObjectIdentifier(view)
        if count > 0 {
            watchers[id] = Watcher(view: view, count: count)
        } else {
            watchers[id] = nil
        }
        update()
    }

    /// Forgets views that have gone away.
    func prune() {
        watchers = watchers.filter { $0.value.view != nil }
        update()
    }

    private func update() {
        if activeCount > 0 {
            guard item == nil else { return }
            let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
            let image = NSImage(systemSymbolName: "list.clipboard", accessibilityDescription: "Paste widgets")
            image?.isTemplate = true
            item.button?.image = image
            item.button?.toolTip = "Goby is watching your clipboard"
            let menu = NSMenu()
            menu.delegate = self
            item.menu = menu
            self.item = item
        } else if let item {
            closePopover()
            NSStatusBar.system.removeStatusItem(item)
            self.item = nil
        }
    }

    static func summary(count: Int) -> String {
        count == 1 ? "There is 1 paste widget watching your clipboard"
                   : "There are \(count) paste widgets watching your clipboard"
    }

    // MARK: Menu

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        let summary = NSMenuItem(title: Self.summary(count: activeCount), action: nil, keyEquivalent: "")
        summary.isEnabled = false
        menu.addItem(summary)
        menu.addItem(.separator())
        let open = NSMenuItem(title: "Open Goby", action: #selector(openGoby(_:)), keyEquivalent: "")
        open.target = self
        menu.addItem(open)
        let delete = NSMenuItem(title: "Delete All Paste Widgets", action: #selector(deleteAll(_:)), keyEquivalent: "")
        delete.target = self
        menu.addItem(delete)
    }

    func menuWillOpen(_ menu: NSMenu) {
        isMenuOpen = true
        closePopover()
    }

    func menuDidClose(_ menu: NSMenu) { isMenuOpen = false }

    /// Brings Goby forward, with the notes holding `:paste` widgets in front.
    @objc func openGoby(_ sender: Any?) {
        NSApp.activate()
        let windows = activeViews.compactMap(\.window)
        for window in windows.dropFirst() { window.orderFront(nil) }
        windows.first?.makeKeyAndOrderFront(nil)
    }

    /// Deletes every `:paste` that's watching the clipboard, as one undoable step in each note.
    @objc func deleteAll(_ sender: Any?) {
        for view in activeViews { view.deletePasteWidgets() }
    }

    // MARK: Popover

    /// Says, under the icon, that something copied was written into a note.
    func didPaste() {
        guard let button = item?.button, !isMenuOpen else { return }
        popoverClose?.invalidate()
        if popover?.isShown != true {
            let popover = NSPopover()
            popover.behavior = .applicationDefined
            popover.animates = true
            popover.contentViewController = PastedMessage()
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
            self.popover = popover
        }
        let close = Timer(timeInterval: Self.popoverDuration, repeats: false) { _ in
            MainActor.assumeIsolated { PasteMenuBar.shared.closePopover() }
        }
        RunLoop.main.add(close, forMode: .common)
        popoverClose = close
    }

    private func closePopover() {
        popoverClose?.invalidate()
        popoverClose = nil
        popover?.performClose(nil)
        popover = nil
    }
}

/// The popover's content: "Pasted from your clipboard".
private final class PastedMessage: NSViewController {
    override func loadView() {
        let label = NSTextField(labelWithString: "Pasted from your clipboard")
        label.font = .systemFont(ofSize: NSFont.systemFontSize, weight: .medium)
        label.translatesAutoresizingMaskIntoConstraints = false
        let container = NSView()
        container.addSubview(label)
        NSLayoutConstraint.activate([
            label.topAnchor.constraint(equalTo: container.topAnchor, constant: 10),
            label.bottomAnchor.constraint(equalTo: container.bottomAnchor, constant: -10),
            label.leadingAnchor.constraint(equalTo: container.leadingAnchor, constant: 14),
            label.trailingAnchor.constraint(equalTo: container.trailingAnchor, constant: -14),
        ])
        view = container
    }
}
