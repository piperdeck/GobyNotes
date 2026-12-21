import AppKit
import GobyCore

/// A stand-in note, opened from Settings ▸ New Notes, that sets the size new notes start at
/// as you resize it. Done (or Return, or Escape) puts it away.
final class NoteSizeWindowController: NSWindowController, NSWindowDelegate {
    static let shared = NoteSizeWindowController()

    private let settings: Settings
    private let sizeLabel = NSTextField(labelWithString: "")
    private var observer: NSObjectProtocol?
    /// Set while the window follows a change made in Settings, so it doesn't write it back.
    private var following = false

    init(settings: Settings = .shared) {
        self.settings = settings
        let window = NoteSizeWindow(contentRect: NSRect(origin: .zero, size: settings.defaultNoteSize),
                                    styleMask: [.titled, .closable, .resizable, .fullSizeContentView],
                                    backing: .buffered, defer: true)
        window.title = "New Note Size"
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        window.isRestorable = false
        window.tabbingMode = .disallowed
        window.contentMinSize = NSSize(width: Settings.noteWidthRange.lowerBound, height: Settings.noteHeightRange.lowerBound)
        window.contentMaxSize = NSSize(width: Settings.noteWidthRange.upperBound, height: Settings.noteHeightRange.upperBound)
        window.animationBehavior = .documentWindow
        super.init(window: window)
        window.delegate = self
        buildContent(in: window)
        observer = NotificationCenter.default.addObserver(forName: Settings.didChange, object: settings, queue: .main) { [weak self] _ in
            self?.followSettings()
        }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    deinit {
        if let observer { NotificationCenter.default.removeObserver(observer) }
    }

    private func buildContent(in window: NSWindow) {
        let content = NoteSizePaper(frame: NSRect(origin: .zero, size: window.contentRect(forFrameRect: window.frame).size))
        content.autoresizingMask = [.width, .height]
        window.contentView = content

        let hint = NSTextField(wrappingLabelWithString: "Drag an edge or corner to set the size of new notes.")
        hint.alignment = .center
        hint.textColor = .secondaryLabelColor
        hint.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        hint.preferredMaxLayoutWidth = 200

        let done = NSButton(title: "Done", target: self, action: #selector(done(_:)))
        done.bezelStyle = .push
        done.keyEquivalent = "\r"
        done.controlSize = .large

        sizeLabel.alignment = .center
        sizeLabel.textColor = .secondaryLabelColor
        sizeLabel.font = .monospacedDigitSystemFont(ofSize: NSFont.smallSystemFontSize, weight: .regular)

        // Done sits in the very center; the hint and the size stay close above and below it.
        for view in [hint, done, sizeLabel] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            content.addSubview(view)
        }
        NSLayoutConstraint.activate([
            done.centerXAnchor.constraint(equalTo: content.centerXAnchor),
            done.centerYAnchor.constraint(equalTo: content.centerYAnchor),
            hint.centerXAnchor.constraint(equalTo: content.centerXAnchor),
            hint.bottomAnchor.constraint(equalTo: done.topAnchor, constant: -10),
            hint.widthAnchor.constraint(lessThanOrEqualTo: content.widthAnchor, constant: -24),
            sizeLabel.centerXAnchor.constraint(equalTo: content.centerXAnchor),
            sizeLabel.topAnchor.constraint(equalTo: done.bottomAnchor, constant: 8),
        ])
        content.hint = hint
        content.sizeLabel = sizeLabel
        updateLabel()
    }

    /// Opens the stand-in at the current default size, centered over `parent`'s screen.
    func show(over parent: NSWindow? = nil) {
        guard let window else { return }
        (window.contentView as? NoteSizePaper)?.color = settings.defaultColor
        if !window.isVisible {
            following = true
            window.setContentSize(settings.defaultNoteSize)
            following = false
            let screen = parent?.screen ?? NSScreen.main
            if let visible = screen?.visibleFrame {
                var frame = window.frame
                frame.origin = NSPoint(x: visible.midX - frame.width / 2, y: visible.midY - frame.height / 2)
                frame.origin.y = min(max(frame.origin.y, visible.minY), visible.maxY - frame.height)
                window.setFrame(frame, display: false)
            } else {
                window.center()
            }
        }
        updateLabel()
        showWindow(nil)
        window.makeKeyAndOrderFront(nil)
    }

    @objc func done(_ sender: Any?) {
        window?.close()
    }

    // MARK: Following the size

    func windowDidResize(_ notification: Notification) {
        updateLabel()
        guard !following, let window else { return }
        let size = window.contentRect(forFrameRect: window.frame).size
        let rounded = NSSize(width: size.width.rounded(), height: size.height.rounded())
        if rounded != settings.defaultNoteSize { settings.defaultNoteSize = rounded }
    }

    /// The size typed into Settings while the stand-in is open resizes it, keeping its top edge.
    private func followSettings() {
        guard let window, window.isVisible, !window.inLiveResize else { return }
        (window.contentView as? NoteSizePaper)?.color = settings.defaultColor
        let wanted = settings.defaultNoteSize
        let current = window.contentRect(forFrameRect: window.frame).size
        guard wanted.width != current.width.rounded() || wanted.height != current.height.rounded() else { return }
        var frame = window.frameRect(forContentRect: NSRect(origin: .zero, size: wanted))
        frame.origin = NSPoint(x: window.frame.minX, y: window.frame.maxY - frame.height)
        following = true
        window.setFrame(frame, display: true, animate: false)
        following = false
        updateLabel()
    }

    private func updateLabel() {
        guard let window else { return }
        let size = window.contentRect(forFrameRect: window.frame).size
        sizeLabel.stringValue = "\(Int(size.width.rounded())) × \(Int(size.height.rounded()))"
    }
}

/// Escape puts the stand-in away, as Done does.
final class NoteSizeWindow: NSWindow {
    override func cancelOperation(_ sender: Any?) {
        performClose(sender)
    }
}

/// Note paper in the default new-note color; the hint hides once the note is too small for it.
final class NoteSizePaper: NSView {
    var color: NoteColor = .yellow { didSet { needsDisplay = true } }
    weak var hint: NSView?
    weak var sizeLabel: NSView?

    override func draw(_ dirtyRect: NSRect) {
        NotePalette.of(color).paper.setFill()
        bounds.fill()
    }

    override func layout() {
        super.layout()
        hint?.isHidden = bounds.height < 150 || bounds.width < 190
        sizeLabel?.isHidden = bounds.height < 100
    }
}
