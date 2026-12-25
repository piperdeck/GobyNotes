import AppKit
import GobyRust
@testable import GobyCore
@testable import GobyKit

/// A note in a window, with checklist widgets (specs/features/checklist-widget.md).
@MainActor
final class ChecklistNote {
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 360, height: 500), styleMask: [.titled], backing: .buffered, defer: false)
    let note = NoteTextView(frame: NSRect(x: 0, y: 0, width: 360, height: 500))

    /// `lines` as they're written in Markdown, the checklist ones made widgets when `widgets`.
    init(_ lines: [String], widgets: Bool = true) {
        let scroll = NSScrollView(frame: window.contentView!.bounds)
        scroll.documentView = note
        window.contentView = scroll
        note.autoChecklistWidgets = true
        note.setContent(NSAttributedString(string: lines.joined(separator: "\n")))
        window.makeFirstResponder(note)
        if widgets {
            note.setSelectedRange(NSRange(location: 0, length: note.ns.length))
            note.toggleChecklistWidget(nil)
        }
    }

    var views: [ChecklistView] { note.checklistViews.values.sorted { $0.at < $1.at } }
    var view: ChecklistView { views[0] }
    var list: NoteTextView { view.list }
    var undo: UndoManager { note.undoManager! }

    /// Every item of the widget, Done or not, as Markdown.
    func items(_ n: Int = 0) -> [String] { lines(NoteDocument.attributedString(views[n].block.items!)) }
    /// What a text view shows.
    func lines(_ s: NSAttributedString) -> [String] { NoteDocument.markedUp(s).string.components(separatedBy: "\n") }
    var listed: [String] { lines(list.ownedStorage) }
    var done: [String] { view.header.isHidden || view.isFolded ? [] : lines(view.done.ownedStorage) }

    func focus(_ n: Int = 0, _ location: Int? = nil) { views[n].focus([NSRange(location: location ?? views[n].list.ns.length, length: 0)]) }

    func key(_ s: String, _ code: UInt16 = 0, _ flags: NSEvent.ModifierFlags = []) throws {
        window.sendEvent(try require(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                                                      windowNumber: window.windowNumber, context: nil, characters: s, charactersIgnoringModifiers: s, isARepeat: false, keyCode: code)))
    }
    func type(_ s: String) throws { for c in s { try key(String(c)) } }
    func returnKey() throws { try key("\r", 36) }
    func backspace() throws { try key("\u{7F}", 51) }
    func arrow(_ c: Int, _ code: UInt16) throws { try key(String(UnicodeScalar(c)!), code, [.function, .numericPad]) }
    func up() throws { try arrow(NSUpArrowFunctionKey, 126) }
    func down() throws { try arrow(NSDownArrowFunctionKey, 125) }
    func left() throws { try arrow(NSLeftArrowFunctionKey, 123) }
    func right() throws { try arrow(NSRightArrowFunctionKey, 124) }

    /// A click where the views choose who gets it. (A window that isn't on screen doesn't hand out clicks.)
    func click(_ target: NSView, _ p: NSPoint) throws {
        func event(_ t: NSEvent.EventType) -> NSEvent? {
            NSEvent.mouseEvent(with: t, location: target.convert(p, to: nil), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                               windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
        }
        let frame = window.contentView!.superview!
        let hit = try require(frame.hitTest(frame.convert(target.convert(p, to: nil), from: nil)))
        expect(hit === target, "\(hit)")
        if hit is NSTextView { NSApp.postEvent(try require(event(.leftMouseUp)), atStart: false) }
        if hit.acceptsFirstResponder { window.makeFirstResponder(hit) }
        hit.mouseDown(with: try require(event(.leftMouseDown)))
    }
    func tick(_ text: NoteTextView, line: Int) throws {
        let starts = LineParser.paragraphStarts(text.ns, covering: NSRange(location: 0, length: text.ns.length))
        let box = try require(text.noteLayoutManager.markerRect(for: text.linePrefix(containing: starts[line])))
        try click(text, NSPoint(x: box.midX, y: box.midY))
    }

    /// The views agree with the core, and the widget's line has room for its view.
    func check(_ line: Int = #line) {
        for view in views {
            expect(view.list.string == view.list.core.whole().text, "line \(line): \(view.list.string.debugDescription) \(view.list.core.whole().text.debugDescription)")
            let room = note.rect(forCharacterAt: view.at)
            expect(abs(room.minY - view.frame.minY) < 1 && room.height >= view.frame.height && room.height < view.frame.height + 5, "line \(line): \(room) \(view.frame)")
        }
        expect(views.count == note.checklistAttachments.count, "line \(line)")
    }
}

@MainActor
struct ChecklistWidgetTests {
    func typingInTheList() throws {
        let c = ChecklistNote(["above", "[ ] milk", "[ ] eggs", "below"])
        c.check()
        expect(c.listed == ["[ ] milk", "[ ] eggs"], "\(c.listed)")
        expect(c.note.string == "above\n\u{FFFC}\nbelow", c.note.string)
        c.focus(0, 4)
        let height = c.view.frame.height, below = c.note.rect(forCharacterAt: 8).minY
        try c.type("x")
        try c.returnKey()
        try c.type("yy")
        expect(c.items() == ["[ ] milkx", "[ ] yy", "[ ] eggs"], "\(c.items())")
        expect(c.view.frame.height > height)
        let moved = c.note.rect(forCharacterAt: 8).minY - below
        expect(abs(moved - (c.view.frame.height - height)) < 1, "\(moved) \(height) \(c.view.frame)")
        c.check()
        while c.undo.canUndo, c.items() != ["[ ] milk", "[ ] eggs"] { c.undo.undo() }
        expect(c.listed == ["[ ] milk", "[ ] eggs"] && c.window.firstResponder === c.list, "\(c.listed)")
        while c.undo.canRedo { c.undo.redo() }
        expect(c.listed == ["[ ] milkx", "[ ] yy", "[ ] eggs"], "\(c.listed)")
        c.check()
    }

    func theStyleMakesAWidget() throws {
        let c = ChecklistNote(["above", ""], widgets: false)
        c.note.setSelectedRange(NSRange(location: 6, length: 0))
        try c.type("-[")
        expect(c.views.count == 1, c.note.string)
        guard !c.views.isEmpty else { return }
        expect(c.window.firstResponder === c.list)
        try c.type("tea")
        expect(c.items() == ["[ ] tea"], "\(c.items())")
        c.check()
        // Off, it's an ordinary line.
        let off = ChecklistNote([""], widgets: false)
        off.note.autoChecklistWidgets = false
        try off.type("-[")
        expect(off.views.isEmpty && off.lines(off.note.ownedStorage).first == "[ ] ", "\(off.lines(off.note.ownedStorage))")
    }

    func byItsName() throws {
        let c = ChecklistNote([""], widgets: false)
        try c.type("\(NoteWidget.character)checklist")
        try c.returnKey()
        expect(c.views.count == 1 && c.window.firstResponder === c.views.first?.list, c.note.string)
    }

    func doneIsWorkedOut() throws {
        let c = ChecklistNote(["[ ] trip", "\t[ ] book", "\t[ ] pack", "[ ] eggs", "after"])
        let before = c.view.frame.height
        expect(c.view.header.isHidden && c.view.done.isHidden)
        try c.tick(c.list, line: 1)
        expect(c.listed == ["[ ] trip", "\t[ ] pack", "[ ] eggs"], "\(c.listed)")
        expect(c.view.isFolded && !c.view.header.isHidden && c.view.header.count == 1 && c.view.done.isHidden)
        c.check()
        // Open, it shows the item under its faded parent, which isn't counted.
        try c.click(c.view.header, NSPoint(x: 40, y: 5))
        expect(!c.view.isFolded && c.done.count == 2 && c.done[1] == "\t[x] book", "\(c.done)")
        expect(c.view.frame.height > before, "\(before) \(c.view.frame) \(c.list.frame) \(c.view.done.frame)")
        c.check()
        // Unchecking puts it back where it was.
        try c.tick(c.view.done, line: 1)
        expect(c.items() == ["[ ] trip", "\t[ ] book", "\t[ ] pack", "[ ] eggs"] && c.listed == c.items(), "\(c.listed)")
        expect(c.view.header.isHidden)
        c.undo.undo()
        expect(c.view.header.count == 1)
        // Checking the parent checks the rest.
        try c.tick(c.view.done, line: 0)
        expect(c.listed == ["[ ] eggs"] && c.view.header.count == 3, "\(c.listed) \(c.view.header.count)")
        c.check()
        c.view.uncheckAll(nil)
        expect(c.items().allSatisfy { !$0.contains("[x]") } && c.listed.count == 4)
        c.check()
    }

    func optionsInItsMenu() throws {
        let c = ChecklistNote(["[ ] a", "[x] b", "[ ] c", "after"])
        // The button's inside the border, clear of the text.
        let button = c.view.menuButton.frame
        expect(c.view.bounds.contains(button) && button.minX >= c.list.frame.maxX && c.list.frame.minX > 0 && c.list.frame.minY > 0, "\(button) \(c.list.frame) \(c.view.bounds)")
        func choose(_ title: String) throws {
            let item = try require(c.view.optionsMenu.items.first { $0.title == title })
            NSApp.sendAction(try require(item.action), to: item.target, from: item)
        }
        expect(c.view.optionsMenu.items[0].state == .on)
        try choose("Done Section")
        expect(c.listed == ["[ ] a", "[x] b", "[ ] c"] && c.view.header.isHidden && c.view.optionsMenu.items[0].state == .off, "\(c.listed)")
        try c.tick(c.list, line: 0)
        expect(c.listed == ["[x] a", "[x] b", "[ ] c"], "\(c.listed)")
        c.check()
        try choose("Done Section")
        expect(c.listed == ["[ ] c"] && c.view.header.count == 2, "\(c.listed)")
        c.undo.undo()
        expect(c.listed.count == 3 && c.view.header.isHidden)
        c.check()
        try choose("Dissolve Checklist Widget")
        expect(c.views.isEmpty && c.note.string.contains("a\nb\nc\nafter"), c.note.string)
        // Not for someone who can only look.
        let shut = ChecklistNote(["[ ] a", "after"])
        shut.note.isEditable = false
        shut.note.positionTables()
        expect(shut.view.menuButton.isHidden)
    }

    /// Typing keeps what hasn't changed (`isLaidOutToSize`, `refreshWidgets(inLists:)`, the lookups kept until the next
    /// edit): what shows is still what working it all out again gives.
    func shortcutsOnEachKeystroke() throws {
        let c = ChecklistNote(["[ ] a"])
        let s = NSMutableAttributedString(string: "# Top\n")
        s.append(WidgetAttachment.string(for: WidgetBlock(kind: .toc)))
        s.append(NSAttributedString(string: "\n"))
        s.append(WidgetAttachment.string(for: WidgetBlock(kind: .count, direction: .both)))
        s.append(NSAttributedString(string: "\n"))
        s.append(TableAttachment.string(for: TableBlock(TableContent(cells: [["x", "y"]]))))
        s.append(NSAttributedString(string: "\n"))
        s.append(NSAttributedString(attributedString: c.note.ownedStorage))
        s.append(NSAttributedString(string: "\n## Next\n\tunder it\nlast"))
        c.note.setContent(s)
        c.note.toggleFold(atParagraph: c.note.ns.range(of: "Next").location)
        c.note.layoutManager!.ensureLayout(for: c.note.textContainer!)
        c.note.positionTables()
        let count = try require(c.note.widgetAttachments.first { $0.attachment.block.kind == .count })
        let toc = try require(c.note.widgetAttachments.first { $0.attachment.block.kind == .toc }).attachment.block
        func check(_ how: String) {
            expect(c.note.isLaidOutToSize(count.location) && toc.toc.map(\.text) == ["Top", "Next"] && toc.tocCurrent == 0, how)
            let kept = (c.note.foldedRanges, c.note.foldSections.map(\.hidden), c.note.noteAttachments(NSTextAttachment.self).map(\.location), c.note.widgetResults)
            (c.note.foldedRangesCache, c.note.foldSectionsCache, c.note.noteAttachmentsCache) = (nil, nil, nil)
            c.note.refreshWidgets()
            expect(kept.0 == c.note.foldedRanges && kept.1 == c.note.foldSections.map(\.hidden)
                && kept.2 == c.note.noteAttachments(NSTextAttachment.self).map(\.location) && kept.3 == c.note.widgetResults, "\(how) \(kept)")
        }
        expect(!c.note.foldedRanges.isEmpty)
        let before = count.attachment.block.display?.value, width = c.note.noteLayoutManager.attachmentSize(forGlyphAt: count.location).width
        c.focus()
        for k in " one two three four five six" { try c.type(String(k)); check("in the list") }
        expect(count.attachment.block.display?.value != before && c.note.noteLayoutManager.attachmentSize(forGlyphAt: count.location).width > width,
               "\(String(describing: before)) \(String(describing: count.attachment.block.display?.value))")
        let table = try require(c.note.tableViews.values.first)
        table.activate(TableView.Cell(row: 0, column: 0), caret: .end)
        let height = table.frame.height
        for k in " a cell long enough to wrap onto a second line of its column, and a third" { try c.type(String(k)) }
        check("in a cell")
        expect(table.frame.height > height && c.note.isLaidOutToSize(try! require(c.note.tableAttachments.first).location), "\(height) \(table.frame)")
        c.window.makeFirstResponder(c.note)
        c.note.setSelectedRange(NSRange(location: 3, length: 0))
        try c.type("s")
        expect(toc.toc.map(\.text) == ["Tops", "Next"], "\(toc.toc)")
    }

    func deletingTheLineBeside() throws {
        let c = ChecklistNote(["above", "", "[ ] a", "[ ] b", "after"])
        c.window.makeFirstResponder(c.note)
        c.note.setSelectedRange(NSRange(location: 6, length: 0))
        c.note.deleteForward(nil)
        expect(c.window.firstResponder === c.list && c.list.selectedRange() == NSRange(location: 0, length: 0), "\(c.note.selectedRange()) \(c.list.selectedRange())")
        try c.type("z")
        expect(c.listed == ["[ ] za", "[ ] b"], "\(c.listed)")
        c.check()
        // And the line below, from its start, goes to the end of the last.
        let d = ChecklistNote(["[ ] a", "[ ] b", "", "after"])
        d.window.makeFirstResponder(d.note)
        d.note.setSelectedRange(NSRange(location: d.view.at + 2, length: 0))
        d.note.deleteBackward(nil)
        expect(d.window.firstResponder === d.list && d.list.selectedRange() == NSRange(location: d.list.ns.length, length: 0), "\(d.note.selectedRange()) \(d.list.selectedRange())")
        try d.type("z")
        expect(d.listed == ["[ ] a", "[ ] bz"] && d.note.string.hasSuffix("\nafter"), "\(d.listed) \(d.note.string)")
        d.check()
    }

    func imagesAsItems() throws {
        let file = try require(ImageStore.shared.add(ImageTests.png(width: 120, height: 80), type: .png))
        let c = ChecklistNote(["a", "b", "after"], widgets: false)
        c.note.setSelectedRange(NSRange(location: 1, length: 0))
        c.note.insertImages([ImageBlock(file: file)], actionName: "Paste Image")
        expect(c.note.string.hasPrefix("a\n\u{FFFC}\n"), c.note.string)
        c.note.setSelectedRange(NSRange(location: 0, length: (c.note.string as NSString).range(of: "b").location + 1))
        c.note.toggleChecklist(nil)
        expect(c.views.count == 1 && c.list.images.map(\.file) == [file] && c.view.block.items?.images.count == 1, "\(c.listed) \(c.views.count)")
        c.check()
        // In use, so it isn't cleaned up.
        let saved = try NoteStore.decoder.decode(Note.self, from: Data(NoteTextView.noteJSON(c.note.ownedStorage).utf8))
        expect(saved.imageFiles == [file], "\(saved.imageFiles)")
        // Its checkbox is level with its top.
        let at = try require(c.list.ownedStorage.attachments(ImageAttachment.self).first).location
        let attachment = try require(c.list.ownedStorage.attribute(.attachment, at: at, effectiveRange: nil) as? ImageAttachment)
        let hit = try require(c.list.image(at: NSPoint(x: c.list.rect(forCharacterAt: at).minX + 30, y: c.list.rect(forCharacterAt: at).midY)))
        let box = try require(c.list.noteLayoutManager.markerRect(for: c.list.linePrefix(containing: at)))
        expect(abs(box.minY - hit.rect.minY) <= 1 && box.maxX <= hit.rect.minX, "\(box) \(hit.rect)")
        // Made smaller, the widget takes less room, and it's the note's to undo.
        let height = c.view.frame.height
        c.list.updateImage(at: at, actionName: "Resize Image") { $0.maxWidth = 60 }
        expect(c.view.block.items?.images.first?.maxWidth == 60 && c.view.frame.height < height, "\(c.view.frame.height) \(height)")
        c.check()
        c.undo.undo()
        expect(c.view.block.items?.images.first?.maxWidth == attachment.block.maxWidth.map(Double.init) && c.view.frame.height == height, "\(c.view.frame.height) \(height)")
        // Another goes in at the caret, as an item.
        c.focus(0, c.list.ns.length)
        c.list.insertImages([ImageBlock(file: file)], actionName: "Paste Image")
        expect(c.views.count == 1 && c.list.images.count == 2 && c.note.images.isEmpty, "\(c.listed)")
        try c.type("z")
        expect(c.views.count == 1 && c.listed.last == "[ ] z", "\(c.listed)")
        c.check()
        // Moved to the top by dragging.
        let last = try require(c.list.ownedStorage.attachments(ImageAttachment.self).last).location
        _ = c.list.startDrag(of: NSRange(location: last, length: 1))
        c.list.dropFragment(NSMutableAttributedString(attributedString: c.list.ownedStorage.attributedSubstring(from: NSRange(location: last, length: 1))),
                            from: c.list, at: 0, copying: false)
        expect(c.views.count == 1 && c.list.ownedStorage.attachments(ImageAttachment.self).first?.location == 0 && c.list.images.count == 2, "\(c.listed)")
        c.check()
        // Checked, it shows in Done, level there too.
        try c.tick(c.list, line: 0)
        expect(c.list.images.count == 1 && c.view.header.count == 1)
        c.view.toggleFold()
        expect(c.view.done.images.count == 1)
        c.check()
    }

    func neighborsMerge() throws {
        let c = ChecklistNote(["[ ] a", "between", "[ ] b", "after"])
        expect(c.views.count == 2, "\(c.views.count)")
        c.window.makeFirstResponder(c.note)
        let line = (c.note.string as NSString).range(of: "between")
        c.note.setSelectedRange(line)
        c.note.deleteBackward(nil)
        c.note.deleteBackward(nil)
        expect(c.views.count == 1 && c.listed == ["[ ] a", "[ ] b"], "\(c.views.count) \(c.listed)")
        // The caret's in the list, where they join.
        expect(c.window.firstResponder === c.list)
        try c.type("!")
        expect(c.listed == ["[ ] a!", "[ ] b"], "\(c.listed)")
        c.check()
        c.undo.undo()
        c.undo.undo()
        expect(c.views.count == 2, "\(c.views.count)")
    }

    func deletingDoneItems() throws {
        let c = ChecklistNote(["[x] a", "[x] b", "[x] c", "[ ] d"])
        c.view.toggleFold()
        expect(c.done == ["[x] a", "[x] b", "[x] c"], "\(c.done)")
        let cross = try require(c.view.done.doneItemDeleteRect(forParagraph: 2))
        try c.click(c.view.done, NSPoint(x: cross.midX, y: cross.midY))
        expect(c.items() == ["[x] a", "[x] c", "[ ] d"], "\(c.items())")
        c.view.deleteChecked(nil)
        expect(c.items() == ["[ ] d"])
        c.undo.undo()
        expect(c.items() == ["[x] a", "[x] c", "[ ] d"])
        c.check()
    }

    func allDoneLeavesALineToTypeIn() throws {
        let c = ChecklistNote(["[ ] a", "after"])
        try c.tick(c.list, line: 0)
        expect(c.listed == ["[ ] "] && c.items() == ["[x] a"], "\(c.listed) \(c.items())")
        c.focus()
        try c.type("b")
        expect(c.items().sorted() == ["[ ] b", "[x] a"], "\(c.items())")
        c.check()
    }

    func arrowsGoInAndOut() throws {
        let c = ChecklistNote(["above", "[ ] one", "[ ] two", "below"])
        c.note.setSelectedRange(NSRange(location: 2, length: 0))
        try c.down()
        expect(c.window.firstResponder === c.list && c.list.selectedRange().location <= 3, "\(c.list.selectedRange())")
        try c.down()
        expect(c.window.firstResponder === c.list && c.list.selectedRange().location > 3, "\(c.list.selectedRange()) \(c.note.selectedRange())")
        try c.down()
        expect(c.window.firstResponder === c.note && c.note.selectedRange().location >= 8, "\(c.note.selectedRange())")
        try c.up()
        expect(c.window.firstResponder === c.list && c.list.selectedRange().location > 3)
        c.focus(0, 0)
        try c.left()
        expect(c.window.firstResponder === c.note && c.note.selectedRange().location == 5, "\(c.note.selectedRange())")
        try c.right()
        expect(c.window.firstResponder === c.list && c.list.selectedRange().location == 0)
        c.focus()
        try c.right()
        expect(c.window.firstResponder === c.note && c.note.selectedRange().location == 8, "\(c.note.selectedRange())")
        // Escape selects it all as one thing; Return goes back in.
        c.focus()
        try c.key("\u{1B}", 53)
        expect(c.window.firstResponder === c.note && c.note.selectedRange() == NSRange(location: c.view.at, length: 1) && c.view.isSelectedAsObject)
        try c.returnKey()
        expect(c.window.firstResponder === c.list && !c.view.isSelectedAsObject)
    }

    func leavingAndSplitting() throws {
        let c = ChecklistNote(["[ ] a", "[x] x", "[ ] b", "[ ] c"])
        c.focus(0, 1)
        try c.returnKey()
        try c.returnKey()
        // The empty item in the middle is a line of the note, with the caret on it.
        expect(c.views.count == 2 && c.window.firstResponder === c.note, "\(c.views.count) \(c.note.string.debugDescription)")
        c.check()
        try c.type("between")
        expect(c.note.string.hasPrefix("\u{FFFC}\nbetween\n\u{FFFC}"), c.note.string)
        guard c.views.count == 2 else { return }
        expect((c.items(0) + c.items(1)).sorted() == ["[ ] a", "[ ] b", "[ ] c", "[x] x"], "\(c.items(0)) \(c.items(1))")
        while c.undo.canUndo { c.undo.undo() }
        while c.undo.canRedo { c.undo.redo() }
        c.check()
        // Backspace at the start of an item takes it out.
        c.focus(1, 0)
        try c.backspace()
        expect(c.window.firstResponder === c.note, c.note.string)
        c.check()
    }

    func selectionsAcrossItemsAreWhole() throws {
        let c = ChecklistNote(["[ ] one", "[ ] two", "[ ] three", "[ ] four"])
        c.focus(0, 1)
        c.list.setSelectedRange(NSRange(location: 1, length: 1))
        expect(c.list.selectedRange() == NSRange(location: 1, length: 1))
        c.list.setSelectedRange(NSRange(location: 1, length: 8))
        expect(c.list.selectedRange().location == 0 && NSMaxRange(c.list.selectedRange()) >= 13, "\(c.list.selectedRange())")
        try c.backspace()
        expect(c.items() == ["[ ] four"] || c.items() == ["[ ] ", "[ ] four"], "\(c.items())")
        c.check()
    }

    func formattingAndDissolving() throws {
        let c = ChecklistNote(["above", "[ ] one", "[x] two", "[ ] three", "below"])
        c.focus()
        c.list.setSelectedRange(NSRange(location: 0, length: 3))
        c.list.toggleBold(nil)
        expect(c.list.isActive(.stBold) && c.view.block.json.contains("\"bold\":[["), c.view.block.json)
        c.undo.undo()
        expect(!c.view.block.json.contains("\"bold\":[["))
        c.view.dissolve(nil)
        expect(c.views.isEmpty && c.lines(c.note.ownedStorage) == ["above", "[ ] one", "[x] two", "[ ] three", "below"], "\(c.lines(c.note.ownedStorage))")
        c.undo.undo()
        expect(c.views.count == 1 && c.items() == ["[ ] one", "[x] two", "[ ] three"])
        c.check()
    }

    func inputMethods() throws {
        let c = ChecklistNote(["[ ] milk", "[ ] eggs"])
        c.focus(0, 4)
        let none = NSRange(location: NSNotFound, length: 0)
        c.list.setMarkedText("´", selectedRange: NSRange(location: 1, length: 0), replacementRange: none)
        expect(c.list.hasMarkedText() && !c.view.block.json.contains("´"))
        c.list.insertText("é", replacementRange: none)
        expect(c.items() == ["[ ] milké", "[ ] eggs"], "\(c.items())")
        c.undo.undo()
        expect(c.items() == ["[ ] milk", "[ ] eggs"] && c.listed == c.items())
        c.check()
    }

    /// A widget's fold is kept with the note, and nothing after the widget is hidden by it.
    func foldsAndSaves() throws {
        let c = ChecklistNote(["[x] a", "[ ] b", "\tdeeper", "after"])
        expect(c.view.isFolded && c.note.collapsedParagraphs == [0], "\(c.note.collapsedParagraphs)")
        expect(c.note.foldedRanges.isEmpty, "\(c.note.foldedRanges)")
        c.view.toggleFold()
        expect(c.note.collapsedParagraphs.isEmpty)
        let data = try NoteStore.encoder.encode(c.note.savedContent)
        let again = ChecklistNote([""], widgets: false)
        again.note.setContent(NoteDocument.attributedString(try NoteStore.decoder.decode(Note.self, from: data)))
        expect(again.views.count == 1 && again.items() == c.items() && !again.view.isFolded, "\(again.views.count)")
        again.check()
    }

    func twoWidgetsAndTypingAbove() throws {
        let c = ChecklistNote(["x", "[ ] a", "mid", "[ ] b"])
        guard c.views.count == 2 else { return fail("\(c.views.count) widgets: \(c.note.string.debugDescription)") }
        c.note.setSelectedRange(NSRange(location: 1, length: 0))
        try c.type("yz")
        c.check()
        c.focus(1)
        try c.type("c")
        expect(c.items(0) == ["[ ] a"] && c.items(1) == ["[ ] bc"], "\(c.items(0)) \(c.items(1))")
        c.focus(0)
        try c.type("d")
        expect(c.items(0) == ["[ ] ad"] && c.items(1) == ["[ ] bc"])
        c.check()
    }

    func sumsAndExport() throws {
        let c = ChecklistNote(["\(NoteWidget.character)sum", "[ ] tea 3", "[x] milk 4", "5"], widgets: false)
        c.note.setSelectedRange(NSRange(location: 0, length: c.note.ns.length))
        c.note.toggleChecklistWidget(nil)
        guard c.views.count == 1 else { return fail(c.note.string.debugDescription) }
        let html = NoteHTML.body(for: c.note.savedContent)
        expect(html.contains("class=\"widget checklist\"") && html.contains("tea 3") && html.contains("milk 4"), html)
        // The ignore options are kept.
        let options = NoteWidget.SumOptions(ignoreChecklistWidgets: true)
        let sum = try JSONDecoder().decode(NoteWidget.SumOptions.self, from: JSONEncoder().encode(options))
        expect(sum == options)
        let counting = NoteWidget.CountOptions(ignoreChecklistWidgets: true)
        let count = try JSONDecoder().decode(NoteWidget.CountOptions.self, from: JSONEncoder().encode(counting))
        expect(count == counting)
    }

    /// What lists of notes show and look through has the widgets' items in it, done or not, and so does a window's title.
    func titlesSearchAndTags() throws {
        let c = ChecklistNote(["[x] tea", "[ ] oat milk", "after"])
        var note = NoteDocument.content(of: c.note.ownedStorage)
        expect(note.title == "tea" && note.previewLines == ["tea", "oat milk", "after"], "\(note.title) \(note.previewLines)")
        expect(note.matches(["oat", "after"]) && note.matches(["tea"]) && !note.matches(["coffee"]))

        c.focus()
        try c.type(" #shop")
        c.list.insertTag("shop")
        note = NoteDocument.content(of: c.note.ownedStorage)
        expect(note.tags == ["shop"] && note.matches(["#sho"]) && note.previewLines.contains("oat milk #shop"), "\(note.tags) \(note.previewLines)")

        let store = noteStore(FileManager.default.temporaryDirectory.appendingPathComponent("goby-list-title-\(UUID().uuidString)"))
        store.load()
        store.save(note)
        let controller = NoteWindowController(note: note, store: store)
        defer { controller.close() }
        expect(controller.liveTitle == "tea", controller.liveTitle)
        let view = try require(controller.textView.checklistViews.values.first)
        controller.textView.perform(.toggleChecklistItem(at: UInt32(view.at), line: 0))
        view.focus([NSRange(location: view.list.linePrefix(containing: 0).contentStart, length: 0)])
        view.list.insertText("green ", replacementRange: NSRange(location: NSNotFound, length: 0))
        expect(controller.liveTitle == "green tea" && controller.window?.title == "green tea", "\(controller.liveTitle) \(controller.window?.title ?? "")")
    }

    /// Renaming or deleting a tag reaches items in lists, Done or not, and undo brings it back.
    func renamingAndDeletingTags() throws {
        let c = ChecklistNote([""], widgets: false)
        c.note.setContent(NoteDocument.attributedString(try note(["milk \u{FFFC} oat", "tea \u{FFFC}", "\u{FFFC}", "\tnested \u{FFFC}"], done: 1, tag: "old")))
        let before = c.items(), tags = { c.view.block.noteWidget(at: 0).listTags }
        expect(c.note.hasTag("OLD") && !c.note.hasTag("new"))
        expect(c.note.renameTag("old", to: "new"))
        c.check()
        expect(NoteDocument.content(of: c.note.ownedStorage).tags == ["new"] && c.items() == before && tags() == ["new", "new", "new", "new"], "\(c.items()) \(tags())")
        expect(c.view.block.json.contains("\"later\""), "keys it doesn't know are kept: \(c.view.block.json)")
        c.undo.undo()
        expect(c.items() == before && tags() == ["old", "old", "old", "old"], c.view.block.json)
        c.check()
        expect(c.note.removeTag("old") && !c.note.hasTag("old"))
        // An item that was only the tag stays, as what's nested under it does.
        expect(c.items() == ["[ ] milk oat", "[x] tea", "[ ] ", "\t[ ] nested"], "\(c.items())")
        c.check()
        c.focus()
        try c.type("!")
        expect(c.items().last == "\t[ ] nested!", "\(c.items())")
    }

    /// A note that's one checklist widget with `lines`, a `tag` at each U+FFFC, and a key from a newer Goby.
    private func note(_ lines: [String], done: Int, tag: String) throws -> Note {
        let text = lines.joined(separator: "\n")
        let tags = text.utf16.enumerated().filter { $0.element == 0xFFFC }.map { ["location": $0.offset, "name": tag] as [String: Any] }
        let styles = lines.indices.map { ["line": $0, "style": "checklist", "checked": $0 == done] as [String: Any] }
        let content: [String: Any] = ["text": text, "tags": tags, "styles": styles, "later": 1]
        let json: [String: Any] = ["id": UUID().uuidString, "formatVersion": 2, "text": "\u{FFFC}", "tags": [Any](),
                                   "widgets": [["location": 0, "kind": "checklist", "direction": "down", "content": content]]]
        return try NoteStore.decoder.decode(Note.self, from: JSONSerialization.data(withJSONObject: json))
    }

    /// In a note's window, with its library: the setting makes one, the title bar styles its text, and it's saved.
    func inANotesWindow() throws {
        let app = AppTests()
        Settings.shared.autoChecklistWidgets = true
        defer { Settings.shared.autoChecklistWidgets = false; app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        defer { controller.window?.close() }
        let note = controller.textView
        app.type("-[", into: note)
        let view = try require(note.editingChecklist)
        app.type("milk\neggs", into: view.list)
        view.list.setSelectedRange(NSRange(location: 0, length: 4))
        controller.chrome.bar.refreshFormatting()
        note.focused.toggleBold(nil)
        expect(controller.textStyleMenu().items.map(\.title) == ["Body", "Bullet", "Checklist"], "\(controller.textStyleMenu().items.map(\.title))")
        view.list.place([NSRange(location: 0, length: 0)])
        view.list.toggleChecked(nil)
        app.wait(1)
        let saved = try require(notes.store.library.note(id: controller.note.id.uuidString))
        expect(saved.contains("milk") && saved.contains("\"checklist\"") && saved.contains("\"checked\":true"), saved)
        expect(view.list.string == "eggs" && view.header.count == 1, view.list.string)
        // A change from elsewhere goes into the list, with the caret where it was.
        view.focus([NSRange(location: 4, length: 0)])
        let elsewhere = try notes.store.library.open(id: controller.note.id.uuidString, settings: NoteTextView.blankSettings)
        let list = try require(elsewhere.checklistEditor(at: UInt32(view.at)))
        _ = elsewhere.inputAtChecklist(list: list, input: .type(text: "fresh ", kinds: nil), cursors: [TextSpan(location: 0, length: 0)])
        let other = try NoteStore.decoder.decode(Note.self, from: Data(try require(notes.store.library.note(id: controller.note.id.uuidString)).utf8))
        controller.receive(other)
        app.wait(0.5)
        expect(view.list.string == "fresh eggs" && view.list.selectedRange().location == 10, "\(view.list.string) \(view.list.selectedRange())")
        expect(controller.window?.firstResponder === view.list)
    }

    /// A picture of one, to look at: CHECKLIST_PNG=path.
    func picture() throws {
        guard let path = ProcessInfo.processInfo.environment["CHECKLIST_PNG"] else { return }
        let c = ChecklistNote(["Packing for the trip", "[ ] Clothes", "\t[x] Socks", "\t[ ] Shirts, enough to last the whole week and one to spare", "\tthe blue one too", "[x] Passport", "[ ] Charger", "And after it"])
        c.window.appearance = NSAppearance(named: .aqua)
        let file = try require(ImageStore.shared.add(ImageTests.png(width: 200, height: 90, color: .systemTeal), type: .png))
        c.focus()
        c.list.insertImages([ImageBlock(file: file)], actionName: "Paste Image")
        c.view.toggleFold()
        c.view.header.isHovered = true
        c.note.drawsBackground = true
        c.note.backgroundColor = .white
        let rep = try require(c.note.bitmapImageRepForCachingDisplay(in: c.note.bounds))
        c.note.cacheDisplay(in: c.note.bounds, to: rep)
        try rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }
}

@MainActor
let checklistWidgetChecks: [(String, () throws -> Void)] = {
    let t = ChecklistWidgetTests()
    return [("typingInTheList", t.typingInTheList), ("theStyleMakesAWidget", t.theStyleMakesAWidget), ("byItsName", t.byItsName),
            ("doneIsWorkedOut", t.doneIsWorkedOut), ("optionsInItsMenu", t.optionsInItsMenu), ("neighborsMerge", t.neighborsMerge), ("imagesAsItems", t.imagesAsItems), ("shortcutsOnEachKeystroke", t.shortcutsOnEachKeystroke), ("deletingTheLineBeside", t.deletingTheLineBeside), ("deletingDoneItems", t.deletingDoneItems), ("allDoneLeavesALineToTypeIn", t.allDoneLeavesALineToTypeIn),
            ("arrowsGoInAndOut", t.arrowsGoInAndOut), ("leavingAndSplitting", t.leavingAndSplitting),
            ("selectionsAcrossItemsAreWhole", t.selectionsAcrossItemsAreWhole), ("formattingAndDissolving", t.formattingAndDissolving),
            ("inputMethods", t.inputMethods), ("foldsAndSaves", t.foldsAndSaves), ("twoWidgetsAndTypingAbove", t.twoWidgetsAndTypingAbove),
            ("sumsAndExport", t.sumsAndExport), ("titlesSearchAndTags", t.titlesSearchAndTags), ("renamingAndDeletingTags", t.renamingAndDeletingTags), ("inANotesWindow", t.inANotesWindow), ("picture", t.picture)].map { ("ChecklistWidgetTests.\($0.0)", $0.1) }
}()
