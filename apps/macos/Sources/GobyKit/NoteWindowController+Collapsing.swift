import AppKit

extension NoteWindowController {
    // MARK: Collapsing

    /// A collapsed note shows only a slim strip with its title, until the pointer rests on
    /// it ("peeking"), when it opens up to its full size for as long as the pointer stays.
    public var isCollapsed: Bool { note.collapsedToBar }
    /// Whether the note is down to its strip (or on its way there).
    public var isShowingStrip: Bool { isCollapsed && !isPeeking }

    /// How long the pointer rests on a collapsed note before it opens, so passing over one
    /// on the way elsewhere doesn't, and how long it stays open once the pointer has left.
    static let peekOpenDelay: TimeInterval = 0.15
    static let peekCloseDelay: TimeInterval = 0.35

    /// The strip's height: the title bar's.
    var collapsedHeight: CGFloat { chrome.barHeight }

    /// The window's frame at full size, keeping its top edge where it is. A collapsed note
    /// that opened upwards is saved where its strip sits, so it comes back there.
    var expandedFrame: NSRect? {
        guard let frame = window?.frame else { return nil }
        if isCollapsed, let stripTop {
            return NSRect(x: frame.minX, y: stripTop - expandedHeight, width: frame.width, height: expandedHeight)
        }
        guard isShowingStrip || isAnimatingFrame else { return frame }
        return NSRect(x: frame.minX, y: frame.maxY - expandedHeight, width: frame.width, height: expandedHeight)
    }

    /// Collapses the note to its strip, or brings it back to full size for good.
    @objc public func toggleCollapsed(_ sender: Any?) {
        setCollapsed(!isCollapsed, animated: window?.isVisible ?? false)
    }

    public func setCollapsed(_ collapsed: Bool, animated: Bool = true) {
        guard collapsed != isCollapsed else { return }
        if chrome.titleField.isEditing { commitTitleEdit() }
        note.collapsedToBar = collapsed
        peekHeld = false
        cancelPendingPeek()
        if collapsed {
            // Collapsed with the pointer on it, the note stays shut until the pointer leaves.
            peekSuppressed = chrome.isPointerInside
            isPeeking = false
            applyCollapsed(animated: animated)
        } else {
            peekSuppressed = false
            let wasPeeking = isPeeking
            isPeeking = false
            if !wasPeeking { applyExpanded(animated: animated) }
        }
        refreshBar()
        scheduleSave()
    }

    /// Opens a collapsed note up to full size (`peeking`), or shuts it back to its strip.
    func setPeeking(_ peeking: Bool, animated: Bool = true) {
        cancelPendingPeek()
        guard isCollapsed, peeking != isPeeking else { return }
        isPeeking = peeking
        peekHeld = false
        let animated = animated && window?.isVisible == true
        if peeking { applyExpanded(animated: animated) } else { applyCollapsed(animated: animated) }
    }

    private func cancelPendingPeek() {
        NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(openIfPointerRests), object: nil)
        NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(shutIfLeft), object: nil)
    }

    func pointerInsideChanged(_ inside: Bool) {
        guard isCollapsed else { return }
        cancelPendingPeek()
        if inside {
            guard !peekSuppressed, !isPeeking else { return }
            perform(#selector(openIfPointerRests), with: nil, afterDelay: Self.peekOpenDelay, inModes: [.common])
        } else {
            peekSuppressed = false
            if isPeeking { perform(#selector(shutIfLeft), with: nil, afterDelay: Self.peekCloseDelay, inModes: [.common]) }
        }
    }

    /// A collapsed note doesn't open while it's dragged about (a pause on the way would
    /// otherwise open it, and the rest of the drag would move the open note).
    func userDragBegan() {
        isBeingDragged = true
        cancelPendingPeek()
        // Open, it shuts to its strip where its title bar is now, under the pointer.
        if isCollapsed, isPeeking {
            stripTop = nil
            setPeeking(false, animated: false)
        }
    }

    /// Put down somewhere new, a note's title bar is where it now sits: a strip stays there,
    /// shut, until the pointer leaves it and comes back.
    func userDragEnded(moved: Bool) {
        isBeingDragged = false
        guard moved else { return }
        stripTop = nil
        if isShowingStrip { peekSuppressed = chrome.isPointerInside }
    }

    @objc private func openIfPointerRests() {
        guard chrome.isPointerInside, !peekSuppressed, !isBeingDragged else { return }
        setPeeking(true)
    }

    @objc private func shutIfLeft() { updatePeekEnd() }

    /// Shuts an open collapsed note once nothing is keeping it open: the pointer has left,
    /// no bar menu or title edit is under way, and it isn't the note being worked in.
    func updatePeekEnd() {
        guard isPeeking, !chrome.isPointerInside, !chrome.holdsBar, !chrome.titleField.isEditing else { return }
        if peekHeld, NSApp.isActive, window?.isKeyWindow == true { return }
        setPeeking(false)
    }

    /// Brings the note forward for a link to it, opening it up if it's collapsed, and shows
    /// the heading the link names, if any. False when there's no such heading.
    @discardableResult
    func reveal(heading fragment: String?) -> Bool {
        if isCollapsed, !isPeeking {
            setPeeking(true, animated: false)
            peekHeld = true
        }
        if !NSApp.isActive { NSApp.activate() }
        window?.makeKeyAndOrderFront(nil)
        window?.makeFirstResponder(textView)
        guard let fragment else { return true }
        return textView.revealHeading(fragment)
    }

    /// A click or key press in an open collapsed note keeps it open while it has focus.
    func peekInteraction() {
        if isPeeking { peekHeld = true }
    }

    /// Shrinks the window to its strip, hiding the text.
    func applyCollapsed(animated: Bool) {
        guard let window else { return }
        let height = collapsedHeight
        let full = window.frame
        if !isAnimatingFrame { expandedHeight = full.height }
        window.contentMinSize = NSSize(width: Self.minContentSize.width, height: height)
        // A note that opened upwards shuts back down to where its strip was: first its top
        // edge comes down to there, then its bottom edge comes up to the strip. Otherwise only
        // the bottom edge moves.
        let top = min(stripTop ?? full.maxY, full.maxY)
        stripTop = nil
        var steps: [NSRect] = []
        if top < full.maxY {
            let stepHeight = max(top - full.minY, height)
            steps.append(NSRect(x: full.minX, y: top - stepHeight, width: full.width, height: stepHeight))
        }
        steps.append(NSRect(x: full.minX, y: top - height, width: full.width, height: height))
        // Typing has nowhere to go while the text is hidden.
        if window.firstResponder === textView { window.makeFirstResponder(nil) }
        animateFrames(steps, animated: animated) { [weak self] in
            guard let self, self.isShowingStrip else { return }
            self.window?.contentMaxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: height)
            self.chrome.isShowingStrip = true
        }
    }

    /// Brings the window back to its full height: its bottom edge goes down, as far as the
    /// bottom of the screen; then, if that isn't room enough, its top edge goes up the rest of
    /// the way (no higher than the top of the screen), and the strip's place is remembered so
    /// it shuts back down to it.
    private func applyExpanded(animated: Bool) {
        guard let window else { return }
        let start = window.frame
        let top = start.maxY
        window.contentMaxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        chrome.isShowingStrip = false
        var steps = [NSRect(x: start.minX, y: top - expandedHeight, width: start.width, height: expandedHeight)]
        if let visible = (window.screen ?? NSScreen.main)?.visibleFrame, top - expandedHeight < visible.minY {
            let bottom = min(max(visible.minY, top - expandedHeight), start.minY)
            let raised = min(visible.minY, max(visible.maxY - expandedHeight, top - expandedHeight))
            if raised > top - expandedHeight {
                if stripTop == nil { stripTop = top }
                steps = [NSRect(x: start.minX, y: bottom, width: start.width, height: top - bottom),
                         NSRect(x: start.minX, y: raised, width: start.width, height: expandedHeight)]
            }
        }
        if window.firstResponder === window { window.makeFirstResponder(textView) }
        animateFrames(steps, animated: animated) { [weak self] in
            guard let self, !self.isShowingStrip else { return }
            self.window?.contentMinSize = Self.minContentSize
        }
    }

    /// Moves the window through `steps` in turn, each edge on its own, taking time in
    /// proportion to how far each step goes.
    private func animateFrames(_ steps: [NSRect], animated: Bool, completion: @escaping () -> Void) {
        guard let window, let target = steps.last else { return }
        isAnimatingFrame = true
        frameAnimation += 1
        let id = frameAnimation
        let done = { [weak self] in
            // A newer animation (opening again before shutting finished) takes over.
            guard let self, id == self.frameAnimation else { return }
            self.isAnimatingFrame = false
            completion()
            // The window moved under the pointer, which doesn't always send entered or exited.
            self.chrome.refreshPointerInside()
            self.scheduleSave()
        }
        guard animated else {
            window.setFrame(target, display: true)
            done()
            return
        }
        var previous = window.frame
        let moves = steps.compactMap { step -> (NSRect, CGFloat)? in
            defer { previous = step }
            let distance = abs(step.minY - previous.minY) + abs(step.maxY - previous.maxY)
            return distance > 0.5 ? (step, distance) : nil
        }
        let total = max(moves.reduce(0) { $0 + $1.1 }, 1)
        let duration: TimeInterval = moves.count > 1 ? 0.24 : 0.16
        func run(_ index: Int) {
            guard id == frameAnimation else { return }
            guard index < moves.count else { return done() }
            let (step, distance) = moves[index]
            NSAnimationContext.runAnimationGroup({ context in
                context.duration = duration * Double(distance / total)
                context.timingFunction = CAMediaTimingFunction(name: moves.count == 1 ? .easeInEaseOut
                                                               : index == 0 ? .easeIn : .easeOut)
                window.animator().setFrame(step, display: true)
            }, completionHandler: { MainActor.assumeIsolated { run(index + 1) } })
        }
        run(0)
    }
}
