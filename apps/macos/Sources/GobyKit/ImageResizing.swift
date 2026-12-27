import AppKit
import GobyCore

// MARK: - Resizing

/// Which edges of an image the pointer is on: -1 for the left or top, 1 for the right or
/// bottom, 0 for neither.
struct ImageEdge: Equatable {
    var horizontal: Int
    var vertical: Int

    static let tolerance: CGFloat = 5

    /// The edge of `rect` under `point` (both in a flipped view), if any.
    static func at(_ point: NSPoint, of rect: NSRect, tolerance t: CGFloat = tolerance) -> ImageEdge? {
        guard rect.insetBy(dx: -t, dy: -t).contains(point) else { return nil }
        let h = abs(point.x - rect.minX) <= t ? -1 : abs(point.x - rect.maxX) <= t ? 1 : 0
        let v = abs(point.y - rect.minY) <= t ? -1 : abs(point.y - rect.maxY) <= t ? 1 : 0
        return h == 0 && v == 0 ? nil : ImageEdge(horizontal: h, vertical: v)
    }

    /// The image's new width after dragging this edge by `delta`. A centered image grows on
    /// both sides, so its edges follow the pointer.
    func width(from start: NSSize, delta: NSPoint, alignment: NoteImage.Alignment) -> CGFloat {
        let factor: CGFloat = alignment == .center ? 2 : 1
        var candidates: [CGFloat] = []
        if horizontal != 0 { candidates.append(start.width + CGFloat(horizontal) * delta.x * factor) }
        if vertical != 0, start.height > 0 {
            candidates.append((start.height + CGFloat(vertical) * delta.y) * start.width / start.height)
        }
        return candidates.max() ?? start.width
    }

    var cursor: NSCursor {
        if #available(macOS 15.0, *) {
            let position: NSCursor.FrameResizePosition
            switch (horizontal, vertical) {
            case (-1, -1): position = .topLeft
            case (1, -1): position = .topRight
            case (-1, 1): position = .bottomLeft
            case (1, 1): position = .bottomRight
            case (-1, _): position = .left
            case (1, _): position = .right
            case (_, -1): position = .top
            default: position = .bottom
            }
            return .frameResize(position: position, directions: .all)
        }
        if vertical == 0 { return .resizeLeftRight }
        if horizontal == 0 { return .resizeUpDown }
        return .crosshair
    }
}

// MARK: - Maximum width picker

/// A small popover for typing an image's maximum width. Return or clicking away applies it;
/// Escape cancels.
final class ImageWidthPicker: NSViewController, NSTextFieldDelegate, NSPopoverDelegate {
    private let initial: Int
    private let range: ClosedRange<Int>
    private let label: String
    private let onFinish: (CGFloat?) -> Void
    private let field = NSTextField()
    private let stepper = NSStepper()
    private var cancelled = false
    private var finished = false
    weak var presentingPopover: NSPopover?

    init(width: CGFloat, range: ClosedRange<Int>, title: String = "Maximum width", onFinish: @escaping (CGFloat?) -> Void) {
        initial = Int(width.rounded())
        self.range = range
        self.label = title
        self.onFinish = onFinish
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func loadView() {
        let formatter = NumberFormatter()
        formatter.numberStyle = .none
        formatter.allowsFloats = false
        // No minimum or maximum: with them, typing over the number refused its first digit (as
        // too small), leaving the field empty. The value is kept within range when it's applied.
        field.formatter = formatter
        field.integerValue = initial
        field.alignment = .right
        field.delegate = self
        field.translatesAutoresizingMaskIntoConstraints = false
        field.widthAnchor.constraint(equalToConstant: 64).isActive = true

        stepper.minValue = Double(range.lowerBound)
        stepper.maxValue = Double(range.upperBound)
        stepper.increment = 10
        stepper.valueWraps = false
        stepper.integerValue = initial
        stepper.target = self
        stepper.action = #selector(stepped(_:))

        let caption = NSTextField(labelWithString: label)
        caption.textColor = .secondaryLabelColor
        let unit = NSTextField(labelWithString: "pt")
        unit.textColor = .secondaryLabelColor
        let row = NSStackView(views: [caption, field, stepper, unit])
        row.spacing = 6
        row.edgeInsets = NSEdgeInsets(top: 12, left: 14, bottom: 12, right: 14)
        view = row
        let size = row.fittingSize
        row.frame.size = size
        preferredContentSize = size
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        view.window?.makeFirstResponder(field)
    }

    @objc private func stepped(_ sender: NSStepper) { field.integerValue = sender.integerValue }

    func controlTextDidChange(_ obj: Notification) {
        if let value = Int(field.stringValue) { stepper.integerValue = value }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)): close(cancelling: false); return true
        case #selector(NSResponder.cancelOperation(_:)): close(cancelling: true); return true
        case #selector(NSResponder.moveUp(_:)): step(by: 10); return true
        case #selector(NSResponder.moveDown(_:)): step(by: -10); return true
        default: return false
        }
    }

    private func step(by delta: Int) {
        let value = min(max((Int(field.stringValue) ?? initial) + delta, range.lowerBound), range.upperBound)
        field.integerValue = value
        stepper.integerValue = value
        field.currentEditor()?.selectAll(nil)
    }

    override func cancelOperation(_ sender: Any?) { close(cancelling: true) }

    private func close(cancelling: Bool) {
        cancelled = cancelling
        if let popover = presentingPopover, popover.isShown { popover.performClose(nil) } else { finish() }
    }

    func popoverDidClose(_ notification: Notification) { finish() }

    private func finish() {
        guard !finished else { return }
        finished = true
        guard !cancelled, let value = Int(field.stringValue) else { return onFinish(nil) }
        onFinish(CGFloat(min(max(value, range.lowerBound), range.upperBound)))
    }

    @discardableResult
    static func show(width: CGFloat, range: ClosedRange<Int>, title: String = "Maximum width", relativeTo rect: NSRect, of view: NSView,
                     onFinish: @escaping (CGFloat?) -> Void) -> NSPopover {
        let picker = ImageWidthPicker(width: width, range: range, title: title, onFinish: onFinish)
        let popover = NSPopover()
        popover.behavior = .transient
        popover.contentViewController = picker
        popover.delegate = picker
        picker.presentingPopover = popover
        popover.show(relativeTo: rect, of: view, preferredEdge: .maxY)
        return popover
    }
}
