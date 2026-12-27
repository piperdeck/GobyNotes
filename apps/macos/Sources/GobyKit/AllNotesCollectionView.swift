import AppKit

/// A run of notes in All Notes: under a heading (Active Notes or Archive, in a tag's view),
/// or following on from the run before, after a small gap (unstarred notes, in the grid).
struct NoteGroup {
    var range: Range<Int>
    var title: String?
    var followsOn = false
}

/// The heading over a run of notes.
final class NoteGroupHeader: NSView, NSCollectionViewElement {
    static let identifier = NSUserInterfaceItemIdentifier("NoteGroupHeader")
    let label = NSTextField(labelWithString: "")
    private var leading: NSLayoutConstraint!
    var inset: CGFloat = 20 { didSet { leading.constant = inset } }

    override init(frame: NSRect) {
        super.init(frame: frame)
        label.font = .systemFont(ofSize: 13, weight: .semibold)
        label.textColor = .secondaryLabelColor
        label.translatesAutoresizingMaskIntoConstraints = false
        addSubview(label)
        leading = label.leadingAnchor.constraint(equalTo: leadingAnchor, constant: inset)
        NSLayoutConstraint.activate([leading, label.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -6)])
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }
}

/// The notes. Return opens the selected ones, Delete puts them in the trash, and a right-click
/// offers what can be done with them.
final class AllNotesCollectionView: NSCollectionView {
    weak var controller: AllNotesWindowController?
    /// The item a right-click landed on, while its menu is open.
    private(set) var clickedIndex: IndexPath?

    override func keyDown(with event: NSEvent) {
        let mods = event.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting([.numericPad, .function])
        switch event.keyCode {
        case 36 where mods.isEmpty, 76 where mods.isEmpty:  // Return, Enter
            controller?.openSelectedNotes(nil)
        case 51 where mods.isEmpty || mods == .command, 117 where mods.isEmpty || mods == .command:  // Delete, Forward Delete, ⌘⌫
            controller?.moveToTrash(nil)
        default:
            super.keyDown(with: event)
        }
    }

    override func setFrameSize(_ newSize: NSSize) {
        let widthChanged = newSize.width != frame.width
        super.setFrameSize(newSize)
        // List rows span the width, and grid cards grow to fill their columns.
        if widthChanged { collectionViewLayout?.invalidateLayout() }
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        let point = convert(event.locationInWindow, from: nil)
        guard let path = indexPathForItem(at: point), let controller else { return nil }
        clickedIndex = path
        return controller.contextMenu()
    }

    override func didCloseMenu(_ menu: NSMenu, with event: NSEvent?) {
        super.didCloseMenu(menu, with: event)
        // The menu's action runs before this, so it still sees the clicked note.
        DispatchQueue.main.async { [weak self] in self?.clickedIndex = nil }
    }

    override func mouseDown(with event: NSEvent) {
        super.mouseDown(with: event)
        if event.clickCount == 2 {
            let point = convert(event.locationInWindow, from: nil)
            if indexPathForItem(at: point) != nil { controller?.openSelectedNotes(nil) }
        }
    }
}

/// A scroll view that never scrolls (its content always fits), passing scrolling on to the
/// views around it.
final class FixedScrollView: NSScrollView {
    override func scrollWheel(with event: NSEvent) { nextResponder?.scrollWheel(with: event) }
}
