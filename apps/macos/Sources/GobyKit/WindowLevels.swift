import AppKit
import GobyCore

/// Which of Goby's windows float above other apps' windows.
///
/// Pinned notes always float, so leaving Goby changes nothing about them: floating them only once Goby had been left
/// showed the window clicked in another app over them for a frame first, a flicker. So that Goby's other windows still
/// stack with them as in any app, every window used since Goby was last made active floats too (whether Goby manages
/// it or not: Sparkle's, the share panel, About), until Goby is left: nothing drops behind a pinned note while Goby is in
/// use, and windows not used since coming back (All Notes behind another app's window) don't jump forward. Child
/// windows and sheets go with their parents.
enum WindowLevels {
    private static var observers: [NSObjectProtocol] = []

    /// Starts keeping levels up to date as windows gain and lose focus and the app is
    /// entered and left.
    static func start() {
        guard observers.isEmpty else { return }
        let center = NotificationCenter.default
        let names: [Notification.Name] = [NSWindow.didBecomeKeyNotification, NSWindow.didResignKeyNotification,
                                          NSApplication.didBecomeActiveNotification, NSApplication.didResignActiveNotification]
        observers = names.map { center.addObserver(forName: $0, object: nil, queue: .main) { note in
            MainActor.assumeIsolated {
                if note.name == NSApplication.didBecomeActiveNotification { WindowCycle.activated() }
                if note.name == NSApplication.didResignActiveNotification {
                    WindowCycle.left()
                    used.removeAllObjects()
                }
                if note.name == NSWindow.didBecomeKeyNotification, let window = note.object as? NSWindow {
                    WindowCycle.used(window)
                }
                updateAll()
            }
        } }
        observers.append(center.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main) { note in
            MainActor.assumeIsolated {
                if let window = note.object as? NSWindow { WindowCycle.closing(window) }
            }
        })
    }

    @MainActor static func updateAll() {
        for window in NSApp.windows { apply(to: window) }
    }

    static func level(pinned: Bool, inUse: Bool) -> NSWindow.Level {
        pinned || inUse ? .floating : .normal
    }

    /// The windows used (key or main) since Goby was last made active.
    @MainActor private static let used = NSHashTable<NSWindow>.weakObjects()
    /// Windows other than notes floated while in use, to put back at the normal level after.
    @MainActor private static let raised = NSHashTable<NSWindow>.weakObjects()

    @MainActor static func apply(to window: NSWindow?) {
        guard let window, window.parent == nil, window.sheetParent == nil else { return }
        if NSApp.isActive, window.isKeyWindow || window.isMainWindow { used.add(window) }
        let inUse = NSApp.isActive && window.isVisible && used.contains(window)
        let level: NSWindow.Level
        if let note = window.windowController as? NoteWindowController {
            level = Self.level(pinned: note.isPinned, inUse: inUse)
        } else if inUse, window.level == .normal {
            raised.add(window)
            level = .floating
        } else if !inUse, raised.contains(window) {
            raised.remove(window)
            level = .normal
        } else {
            return
        }
        guard window.level != level else { return }
        window.level = level
        // Raised as it's put to use, it goes in front of the floating windows already there.
        if level == .floating, window.isKeyWindow { window.orderFront(nil) }
        // Mission Control and Spaces only manage normal-level windows by default, so a floating
        // window would vanish from Mission Control. Opt it back in.
        if level == .floating, !window.collectionBehavior.contains(.managed) { window.collectionBehavior.insert(.managed) }
    }

    /// Ordinary document-style windows: notes, All Notes, Settings. Menus, panels and
    /// other system windows keep their own levels.
    @MainActor static func manages(_ window: NSWindow) -> Bool {
        if window.windowController is NoteWindowController { return true }
        return !(window is NSPanel) && window.styleMask.contains(.titled)
            && (window.level == .normal || window.level == .floating)
    }
}

/// ⌘` and ⇧⌘`: move to the next or previous window, and which window takes over when the
/// one in use closes.
///
/// Both go by how recently each window was used, not by where it sits front to back: pinned
/// notes float above the rest, so AppKit's own choice would always fall to a pinned note
/// first. ⌘` goes to the window used before this one and sends this one to the back of the
/// line, so pressing it again works through every window in turn (as macOS's own ⌘` does);
/// ⇧⌘` goes the other way.
enum WindowCycle {
    private final class Weak {
        weak var window: NSWindow?
        init(_ window: NSWindow) { self.window = window }
    }

    /// Windows most recently used first.
    @MainActor private static var recent: [Weak] = []

    /// `windows` sorted by `recent` (most recent first); ones never used keep their order,
    /// after the rest.
    static func ordered<W: AnyObject>(_ windows: [W], byRecency recent: [W]) -> [W] {
        let rank = { (w: W) in recent.firstIndex { $0 === w } ?? Int.max }
        return windows.enumerated().sorted { a, b in
            let (ra, rb) = (rank(a.element), rank(b.element))
            return ra != rb ? ra < rb : a.offset < b.offset
        }.map(\.element)
    }

    /// Where ⌘` (or ⇧⌘`, `reversed`) goes from `current`, with `windows` most recent first.
    static func target<W: AnyObject>(from current: W?, in windows: [W], reversed: Bool = false) -> W? {
        let others = windows.filter { $0 !== current }
        return reversed ? others.last : others.first
    }

    /// The line after leaving `current` with ⌘`: it goes to the back.
    static func rotated<W: AnyObject>(_ line: [W], leaving current: W) -> [W] {
        line.filter { $0 !== current } + (line.contains { $0 === current } ? [current] : [])
    }

    /// Notes, All Notes and Settings, if they're on screen, most recently used first.
    @MainActor static var candidates: [NSWindow] {
        let open = NSApp.windows
            .filter { $0.isVisible && !$0.isMiniaturized && $0.canBecomeKey && WindowLevels.manages($0) }
            .sorted { $0.windowNumber < $1.windowNumber }
        return ordered(open, byRecency: recent.compactMap(\.window))
    }

    /// The window used last that's still on screen.
    @MainActor static var mostRecent: NSWindow? {
        recent.lazy.compactMap(\.window).first { $0.isVisible && !$0.isMiniaturized }
    }

    /// Moves `window` to the front of the line, as it becomes key.
    @MainActor static func used(_ window: NSWindow) {
        guard WindowLevels.manages(window) else { return }
        recent.removeAll { $0.window == nil || $0.window === window }
        recent.insert(Weak(window), at: 0)
    }

    @MainActor static func advance(reversed: Bool) {
        let current = NSApp.keyWindow
        let line = candidates
        guard let target = target(from: current, in: line, reversed: reversed) else { return }
        // Going forward, the window left goes to the back of the line (behind windows never
        // used too), so the next ⌘` moves on rather than bouncing back to it.
        if !reversed, let current, WindowLevels.manages(current) {
            recent = rotated(line, leaving: current).map(Weak.init)
        }
        target.makeKeyAndOrderFront(nil)
    }

    /// When the window in use closes, the one used before it takes over (rather than whichever
    /// is frontmost, which would be a pinned note).
    @MainActor static func closing(_ window: NSWindow) {
        recent.removeAll { $0.window == nil || $0.window === window }
        guard NSApp.isActive, window.isKeyWindow,
              let next = candidates.first(where: { $0 !== window }) else { return }
        next.makeKeyAndOrderFront(nil)
        // AppKit may still hand the focus to the frontmost window (a pinned note) as this one
        // goes, so make sure once the close is done.
        DispatchQueue.main.async {
            guard NSApp.isActive, next.isVisible, NSApp.keyWindow !== next,
                  NSApp.keyWindow.map(WindowLevels.manages) ?? true else { return }
            next.makeKeyAndOrderFront(nil)
        }
    }

    /// The window in use when Goby was last left.
    @MainActor private static var usedOnLeaving: Weak?

    @MainActor static func left() {
        usedOnLeaving = mostRecent.map(Weak.init)
    }

    /// Coming back to Goby without clicking a window (from the Dock or ⌘⇥), AppKit focuses
    /// the frontmost window, which is a pinned note whenever there is one. Go back to the
    /// window used last instead.
    @MainActor static func activated() {
        guard NSEvent.pressedMouseButtons == 0, let last = usedOnLeaving?.window else { return }
        // The focus may only settle once activating is done.
        DispatchQueue.main.async {
            guard NSApp.isActive, last.isVisible, let key = NSApp.keyWindow, key !== last,
                  (key.windowController as? NoteWindowController)?.isPinned == true else { return }
            last.makeKeyAndOrderFront(nil)
        }
    }
}
