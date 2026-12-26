import AppKit
import GobyCore

/// A note's window. Its close button is faded out while the title bar is hidden, and AppKit
/// takes a fully transparent close button to mean the window can't close, which would
/// disable ⌘W. Notes can always be closed.
final class NoteWindow: NSWindow {
    /// Called on each click or key press in the window.
    var onInteraction: (() -> Void)?
    /// Called when a drag by the title bar starts, and when it ends, with whether the note moved.
    var onDragStart: (() -> Void)?
    var onDragEnd: ((Bool) -> Void)?

    /// Whether a drag should first shut the note down to its strip (a collapsed note that's open).
    var shutsWhenDragged: (() -> Bool)?

    override func performDrag(with event: NSEvent) {
        let start = frame.origin
        guard shutsWhenDragged?() == true else {
            onDragStart?()
            super.performDrag(with: event)
            onDragEnd?(frame.origin != start)
            return
        }
        // An open collapsed note shuts to its strip as soon as it starts to move, and stays
        // shut while it's dragged. The window follows the pointer itself here, since it
        // changes size as the drag starts.
        let down = NSEvent.mouseLocation
        var shut = false
        var anchor = (mouse: down, origin: start)
        while let next = nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            let mouse = NSEvent.mouseLocation
            if next.type == .leftMouseUp { break }
            if !shut {
                guard hypot(mouse.x - down.x, mouse.y - down.y) >= 3 else { continue }
                shut = true
                onDragStart?()
                // The strip keeps the top edge, which is where the pointer is.
                anchor = (down, frame.origin)
            }
            setFrameOrigin(NSPoint(x: anchor.origin.x + mouse.x - anchor.mouse.x, y: anchor.origin.y + mouse.y - anchor.mouse.y))
        }
        onDragEnd?(shut && frame.origin != start)
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .leftMouseDown || event.type == .rightMouseDown || event.type == .keyDown { onInteraction?() }
        super.sendEvent(event)
        // Checklists an edit left out of order are put in order while the event's undo group
        // is still open, so undo takes back both at once.
        (firstResponder as? NoteTextView)?.settleNativeEdits()
    }

    override func performClose(_ sender: Any?) {
        if let delegate, delegate.windowShouldClose?(self) == false { return }
        close()
    }

    override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if item.action == #selector(performClose(_:)) { return true }
        return super.validateMenuItem(item)
    }
}

extension Note {
    /// Takes the text and everything in it (formatting, links, images, widgets, tables…) from
    /// a text view showing the note.
    mutating func takeContent(from textView: NoteTextView) { takeContent(of: textView.savedContent) }

    mutating func takeContent(of content: Note) {
        text = content.text
        bold = content.bold
        italic = content.italic
        strikethrough = content.strikethrough
        highlights = content.highlights
        links = content.links
        images = content.images
        widgets = content.widgets
        tables = content.tables
        stamps = content.stamps
        tagObjects = content.tagObjects
        collapsed = content.collapsed
        styles = content.styles
        // The editor keeps anchors as attributes, without keys it doesn't know, so those come from the ones saved
        // before, by id.
        let anchorExtras = Dictionary(anchors.map { ($0.id, $0.extras) }, uniquingKeysWith: { a, _ in a })
        anchors = content.anchors.map { var a = $0; a.extras = anchorExtras[a.id] ?? a.extras; return a }
        checklist = content.checklist
    }
}
