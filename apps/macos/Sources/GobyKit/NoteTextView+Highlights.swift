import AppKit
import GobyCore

/// What a highlight menu item applies to: the ranges it was offered for (the selection, or the
/// highlight that was right-clicked), and the color it sets (nil removes the highlight).
final class HighlightChoice: NSObject {
    let ranges: [NSRange]
    let color: HighlightColor?

    init(ranges: [NSRange], color: HighlightColor?) {
        self.ranges = ranges
        self.color = color
    }
}

extension NoteTextView {
    // MARK: Highlight color

    private static let highlightColorKey = "highlightColor"

    /// The color new highlights get: whichever was picked last, yellow to begin with.
    /// Checks swap in their own defaults.
    nonisolated(unsafe) static var highlightDefaults: UserDefaults = .standard

    static var highlightColor: HighlightColor {
        get { highlightDefaults.string(forKey: highlightColorKey).flatMap(HighlightColor.init(rawValue:)) ?? .yellow }
        set { highlightDefaults.set(newValue.rawValue, forKey: highlightColorKey) }
    }

    // MARK: Actions

    /// ⇧⌘H: highlights the selection in the current color, or takes the highlight off if it's
    /// all highlighted already. With nothing selected, it turns highlighting on or off for
    /// whatever is typed next. Code is never highlighted.
    @objc public func toggleHighlight(_ sender: Any?) {
        guard isEditable else { return }
        // In a table, it's the cell being edited, or the selected cells, that change.
        if let table = editingTable { return table.toggleHighlight() }
        // Highlighting turns code off, as bold does.
        if isTurningOn(.stHighlight) { leaveInlineCode() }
        let selected = allSelectedRanges.filter { $0.length > 0 }
        if selected.isEmpty {
            if isCaretInCode { NSSound.beep(); return }
            var attrs = typingAttributes
            attrs[.stHighlight] = attrs[.stHighlight] == nil ? Self.highlightColor.rawValue : nil
            typingAttributes = attrs
            return
        }
        let ranges = selected.flatMap(textOutsideCode)
        if ranges.isEmpty { NSSound.beep(); return }
        let turnOn = !isApplied(.stHighlight, in: ranges)
        applyHighlight(turnOn ? Self.highlightColor : nil, to: ranges)
    }

    /// Sets the highlight color of a menu item's ranges (or of the selection), and makes it the
    /// color new highlights get. With only a caret, it recolors the highlight the caret is in,
    /// or highlights what's typed next.
    @objc public func setHighlightColor(_ sender: Any?) {
        guard isEditable else { return }
        let item = sender as? NSMenuItem
        if let choice = item?.representedObject as? HighlightChoice {
            if let color = choice.color { Self.highlightColor = color }
            applyHighlight(choice.color, to: choice.ranges.flatMap(textOutsideCode))
            return
        }
        guard let raw = item?.representedObject as? String, let color = HighlightColor(rawValue: raw) else { return }
        Self.highlightColor = color
        if let table = editingTable { return table.setHighlight(color) }
        if hasSelection { leaveInlineCode() }
        let ranges = highlightTargets
        if ranges.isEmpty {
            if isCaretInCode { NSSound.beep(); return }
            var attrs = typingAttributes
            attrs[.stHighlight] = color.rawValue
            typingAttributes = attrs
        } else {
            applyHighlight(color, to: ranges)
        }
    }

    /// Takes the highlight off a menu item's ranges, or off the selection (or the highlight the
    /// caret is in).
    @objc public func removeHighlight(_ sender: Any?) {
        guard isEditable else { return }
        if let choice = (sender as? NSMenuItem)?.representedObject as? HighlightChoice {
            applyHighlight(nil, to: choice.ranges)
            return
        }
        if let table = editingTable { return table.setHighlight(nil) }
        let ranges = highlightTargets
        if ranges.isEmpty {
            var attrs = typingAttributes
            attrs[.stHighlight] = nil
            typingAttributes = attrs
        } else {
            applyHighlight(nil, to: ranges)
        }
    }

    /// What the Format menu's highlight colors apply to: the selection outside code, or with
    /// only a caret, the highlight it's in.
    var highlightTargets: [NSRange] {
        let selected = allSelectedRanges.filter { $0.length > 0 }
        if !selected.isEmpty { return selected.flatMap(textOutsideCode) }
        let caret = selectedRange().location
        // In a highlight, or right at its end.
        for index in [caret, caret - 1] {
            if let run = highlightRun(at: index) { return [run] }
        }
        return []
    }

    func highlightRun(at index: Int) -> NSRange? { ownedStorage.highlightRun(at: index) }

    func uniformHighlightColor(in ranges: [NSRange]) -> HighlightColor? { ownedStorage.uniformHighlightColor(in: ranges) }

    /// Highlights `ranges` in `color`, or takes their highlight off, as one undoable change.
    func applyHighlight(_ color: HighlightColor?, to ranges: [NSRange]) {
        let ranges = ranges.filter { $0.length > 0 && NSMaxRange($0) <= ownedStorage.length }
        guard !ranges.isEmpty else { return }
        guard shouldChangeText(inRanges: ranges.map { NSValue(range: $0) }, replacementStrings: nil) else { return }
        ownedStorage.beginEditing()
        for range in ranges {
            if let color {
                ownedStorage.addAttribute(.stHighlight, value: color.rawValue, range: range)
            } else {
                ownedStorage.removeAttribute(.stHighlight, range: range)
            }
        }
        ownedStorage.endEditing()
        didChangeText()
        undoManager?.setActionName(color == nil ? "Remove Highlight" : "Highlight")
        noteLayoutManager.invalidateDisplay(forCharacterRange: ranges.reduce(ranges[0]) { NSUnionRange($0, $1) })
    }

    /// The color of the highlighting that's on: in the selection (the first color in it), or
    /// for what's typed next. Nil when highlighting isn't on.
    var activeHighlightColor: HighlightColor? {
        guard isActive(.stHighlight) else { return nil }
        if editingTable != nil { return Self.highlightColor }
        let selected = allSelectedRanges.filter { $0.length > 0 }.flatMap(textOutsideCode)
        if selected.isEmpty { return typingHighlight }
        for range in selected {
            var found: HighlightColor?
            ownedStorage.enumerateAttribute(.stHighlight, in: range, options: []) { value, _, stop in
                if let raw = value as? String, let color = HighlightColor(rawValue: raw) { found = color; stop.pointee = true }
            }
            if let found { return found }
        }
        return Self.highlightColor
    }

    /// The typing color, if highlighting is on for what's typed next.
    var typingHighlight: HighlightColor? {
        (typingAttributes[.stHighlight] as? String).flatMap(HighlightColor.init(rawValue:))
    }

    // MARK: Menus

    /// Validates Highlight and the highlight color items. Nil for any other item.
    func validateHighlightItem(_ item: NSValidatedUserInterfaceItem) -> Bool? {
        switch item.action {
        case #selector(toggleHighlight(_:)):
            (item as? NSMenuItem)?.state = isActive(.stHighlight) ? .on : .off
            return isEditable && canStyleSelection
        case #selector(setHighlightColor(_:)):
            guard let menuItem = item as? NSMenuItem else { return isEditable }
            if let choice = menuItem.representedObject as? HighlightChoice {
                menuItem.state = choice.color != nil && uniformHighlightColor(in: choice.ranges) == choice.color ? .on : .off
                return isEditable
            }
            let targets = highlightTargets
            let current = targets.isEmpty ? typingHighlight : uniformHighlightColor(in: targets)
            menuItem.state = current?.rawValue == menuItem.representedObject as? String ? .on : .off
            return isEditable && canStyleSelection
        case #selector(removeHighlight(_:)):
            if (item as? NSMenuItem)?.representedObject is HighlightChoice { return isEditable }
            let targets = highlightTargets
            let any = targets.isEmpty ? typingHighlight != nil : targets.contains { range in
                var found = false
                ownedStorage.enumerateAttribute(.stHighlight, in: range, options: []) { value, _, stop in
                    if value != nil { found = true; stop.pointee = true }
                }
                return found
            }
            return isEditable && any
        default:
            return nil
        }
    }

    /// The Format menu's color list: each color, then Remove Highlight. Items go to the first
    /// responder, so they act on whichever note has the keyboard.
    static func highlightColorMenu(title: String = "Highlight Color") -> NSMenu {
        let menu = NSMenu(title: title)
        for color in HighlightColor.allCases {
            let item = NSMenuItem(title: color.displayName, action: #selector(setHighlightColor(_:)), keyEquivalent: "")
            item.representedObject = color.rawValue
            item.showInTitle(HighlightColor.swatch(color))
            menu.addItem(item)
        }
        menu.addItem(.separator())
        let remove = NSMenuItem(title: "Remove Highlight", action: #selector(removeHighlight(_:)), keyEquivalent: "")
        remove.showInTitle(HighlightColor.swatch(nil))
        menu.addItem(remove)
        return menu
    }

    /// The right-click menu's Highlight Color submenu: each color, then Remove Highlight. Over a
    /// selection the click is in, they apply to the selection; over highlighted text, to that whole
    /// highlight, without it being selected; anywhere else, as in the Format menu, to the selection
    /// or what's typed next. The color they're all in is checked.
    func contextHighlightColorMenu(for event: NSEvent) -> NSMenu {
        let menu = Self.highlightColorMenu()
        let ranges = contextHighlightRanges(for: event)
        let removable = ranges.contains { range in
            var found = false
            ownedStorage.enumerateAttribute(.stHighlight, in: range, options: []) { value, _, stop in
                if value != nil { found = true; stop.pointee = true }
            }
            return found
        }
        for item in menu.items where !item.isSeparatorItem {
            item.target = self
            guard !ranges.isEmpty else { continue }
            if item.action == #selector(setHighlightColor(_:)), let raw = item.representedObject as? String {
                item.representedObject = HighlightChoice(ranges: ranges, color: HighlightColor(rawValue: raw))
            } else if item.action == #selector(removeHighlight(_:)), removable {
                item.representedObject = HighlightChoice(ranges: ranges, color: nil)
            }
        }
        return menu
    }

    /// The character drawn under `point` (view coordinates), if there is one.
    func character(at point: NSPoint) -> Int? {
        guard ownedStorage.length > 0, let container = textContainer else { return nil }
        let p = NSPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        var fraction: CGFloat = 0
        let glyph = noteLayoutManager.glyphIndex(for: p, in: container, fractionOfDistanceThroughGlyph: &fraction)
        guard glyph < noteLayoutManager.numberOfGlyphs else { return nil }
        let rect = noteLayoutManager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
        guard rect.insetBy(dx: -1, dy: 0).contains(p) else { return nil }
        let index = noteLayoutManager.characterIndexForGlyph(at: glyph)
        return index < ownedStorage.length ? index : nil
    }

    /// What a right-click's highlight colors apply to: the selection, if the click is in it; the
    /// highlight under the click, if there's no selection there; or nothing in particular (empty).
    func contextHighlightRanges(for event: NSEvent) -> [NSRange] {
        guard isEditable, editingTable == nil else { return [] }
        let point = convert(event.locationInWindow, from: nil)
        let index = character(at: point)
        let selected = allSelectedRanges.filter { $0.length > 0 }
        if !selected.isEmpty, index == nil || selected.contains(where: { NSLocationInRange(index!, $0) }) {
            return selected.flatMap(textOutsideCode)
        } else if let index, let run = highlightRun(at: index) {
            return [run]
        }
        return []
    }
}

// Shared by notes and table cells.
extension NSAttributedString {
    /// The whole stretch of highlighting (in any colors) that the character at `index` is in.
    func highlightRun(at index: Int) -> NSRange? {
        guard index >= 0, index < length, attribute(.stHighlight, at: index, effectiveRange: nil) != nil else { return nil }
        var start = index, end = index + 1
        while start > 0, attribute(.stHighlight, at: start - 1, effectiveRange: nil) != nil { start -= 1 }
        while end < length, attribute(.stHighlight, at: end, effectiveRange: nil) != nil { end += 1 }
        return NSRange(location: start, length: end - start)
    }

    /// The color of every highlighted character in `ranges` (line breaks aside), if they're all
    /// highlighted in one color.
    func uniformHighlightColor(in ranges: [NSRange]) -> HighlightColor? {
        let ns = string as NSString
        var found: HighlightColor?
        for range in ranges where range.length > 0 {
            var mixed = false
            enumerateAttribute(.stHighlight, in: range, options: []) { value, sub, stop in
                if LineParser.isNewline(ns.character(at: sub.location)), sub.length == 1 { return }
                guard let raw = value as? String, let color = HighlightColor(rawValue: raw), found == nil || found == color else {
                    mixed = true
                    stop.pointee = true
                    return
                }
                found = color
            }
            if mixed { return nil }
        }
        return found
    }
}
