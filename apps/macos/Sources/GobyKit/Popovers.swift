import AppKit
import GobyCore

extension NSViewController {
    /// Shows the controller in a popover off the top of `rect` in `view`, which closes when
    /// the user clicks anywhere else.
    func showInPopover(relativeTo rect: NSRect, of view: NSView) {
        let popover = NSPopover()
        popover.behavior = .transient
        popover.contentViewController = self
        popover.show(relativeTo: rect, of: view, preferredEdge: .maxY)
    }

    /// A popover's controls: `views` stacked top to bottom, lined up on their left edges,
    /// inside a padded container. (A stack's own edge insets aren't counted in a popover's
    /// size, so its controls would run into the popover's edges.)
    static func popoverContent(_ views: [NSView], spacing: CGFloat,
                               padding: (vertical: CGFloat, horizontal: CGFloat) = (16, 18)) -> (container: NSView, stack: NSStackView) {
        let stack = NSStackView(views: views)
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = spacing
        stack.translatesAutoresizingMaskIntoConstraints = false
        let container = NSView()
        container.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: container.topAnchor, constant: padding.vertical),
            stack.bottomAnchor.constraint(equalTo: container.bottomAnchor, constant: -padding.vertical),
            stack.leadingAnchor.constraint(equalTo: container.leadingAnchor, constant: padding.horizontal),
            stack.trailingAnchor.constraint(equalTo: container.trailingAnchor, constant: -padding.horizontal),
        ])
        return (container, stack)
    }
}
