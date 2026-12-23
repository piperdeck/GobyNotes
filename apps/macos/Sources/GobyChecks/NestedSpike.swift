import AppKit
import GobyRust
@testable import GobyCore
@testable import GobyKit

/// Spike (specs/initiatives/checklist-widgets.md, step 2): a NoteTextView inside another, over a widget's character.
@MainActor
final class NestedSpike {
    final class Cell: NSTextAttachmentCell {
        var height: CGFloat = 20
        override func cellFrame(for c: NSTextContainer, proposedLineFragment l: NSRect, glyphPosition: NSPoint, characterIndex: Int) -> NSRect {
            NSRect(x: 0, y: 0, width: max(40, l.width), height: height)
        }
        override func cellSize() -> NSSize { NSSize(width: 40, height: height) }
        override func draw(withFrame f: NSRect, in v: NSView?) {}
        override func draw(withFrame f: NSRect, in v: NSView?, characterIndex: Int, layoutManager: NSLayoutManager) {}
    }

    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 320, height: 400), styleMask: [.titled], backing: .buffered, defer: false)
    let outer = NoteTextView(frame: NSRect(x: 0, y: 0, width: 320, height: 400))
    let inner = NoteTextView(frame: NSRect(x: 0, y: 0, width: 300, height: 20))
    let cell = Cell()
    var steps = 0
    var shown = ""
    var loading = false

    init() throws {
        let scroll = NSScrollView(frame: window.contentView!.bounds)
        scroll.documentView = outer
        window.contentView = scroll
        let id = UUID().uuidString
        let content = #"{"text":"milk\neggs","styles":[{"line":0,"style":"checklist","checked":false},{"line":1,"style":"checklist","checked":false}]}"#
        let file = #"{"id":"\#(id)","formatVersion":2,"text":"above\n\uFFFC\nbelow","tags":[],"widgets":[{"location":6,"kind":"checklist","content":\#(content)}]}"#
        outer.setContent(NoteDocument.attributedString(try NoteStore.decoder.decode(Note.self, from: Data(file.utf8))))
        inner.host = outer
        inner.textContainerInset = .zero
        outer.addSubview(inner)
        reload()
        inner.onCoreEdit = { [weak self] in self?.send() }
    }

    var stored: String { outer.core.whole().objects.first { $0.list == "widgets" }?.json ?? "" }
    var at: Int { Int(outer.core.whole().objects.first { $0.list == "widgets" }!.location) }

    /// The outer note's widget into the inner view (after undo).
    func reload() {
        guard stored != shown else { return place() }
        shown = stored
        let content = (try! JSONSerialization.jsonObject(with: Data(stored.utf8)) as! [String: Any])["content"] as! [String: Any]
        var file: [String: Any] = content
        file["id"] = UUID().uuidString; file["formatVersion"] = 2; file["tags"] = content["tags"] ?? []
        let note = try! NoteStore.decoder.decode(Note.self, from: JSONSerialization.data(withJSONObject: file))
        loading = true
        inner.setContent(NoteDocument.attributedString(note))
        loading = false
        steps = Int(inner.core.undoCount())
        place()
    }

    /// The inner view's edit into the outer note, as a step of its own or part of the last.
    func send() {
        guard !loading else { return }
        let now = Int(inner.core.undoCount())
        let note = try! JSONSerialization.jsonObject(with: Data(NoteTextView.noteJSON(inner.ownedStorage).utf8)) as! [String: Any]
        let content = note.filter { ["text", "styles", "bold", "italic", "tags", "links", "stamps"].contains($0.key) }
        let json: [String: Any] = ["text": "\u{FFFC}", "widgets": [["location": 0, "kind": "checklist", "content": content]]]
        let caret = [TextSpan(location: UInt32(at), length: 0)]
        outer.core.record(location: UInt32(at), length: 1, with: String(decoding: try! JSONSerialization.data(withJSONObject: json), as: UTF8.self),
                          lines: [LineInfo(style: nil, anchor: nil, folded: false)], before: caret, after: caret,
                          how: now > steps ? .step : .joined, cellsBefore: [], cellsAfter: [])
        steps = now
        shown = stored
        place()
    }

    func place() {
        let index = at
        inner.layoutManager!.ensureLayout(for: inner.textContainer!)
        let used = inner.layoutManager!.usedRect(for: inner.textContainer!)
        cell.height = used.maxY.rounded(.up)
        (outer.ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as! NSTextAttachment).attachmentCell = cell
        outer.noteLayoutManager.invalidateLayout(forCharacterRange: NSRange(location: index, length: 1), actualCharacterRange: nil)
        outer.layoutManager!.ensureLayout(for: outer.textContainer!)
        let r = outer.rect(forCharacterAt: index)
        inner.frame = NSRect(x: r.minX, y: r.minY, width: r.width, height: cell.height)
    }

    func key(_ s: String, _ code: UInt16, _ flags: NSEvent.ModifierFlags = []) throws {
        window.sendEvent(try require(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                                                      windowNumber: window.windowNumber, context: nil, characters: s, charactersIgnoringModifiers: s, isARepeat: false, keyCode: code)))
    }

    /// A click through the window, so the views decide who gets it.
    func click(_ view: NoteTextView, _ p: NSPoint) throws {
        func event(_ t: NSEvent.EventType) -> NSEvent? {
            NSEvent.mouseEvent(with: t, location: view.convert(p, to: nil), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                               windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
        }
        NSApp.postEvent(try require(event(.leftMouseUp)), atStart: false)
        // (A window that isn't on screen doesn't hand out clicks: this is how one on screen chooses.)
        let frame = window.contentView!.superview!
        let hit = try require(frame.hitTest(frame.convert(view.convert(p, to: nil), from: nil)))
        expect(hit === view, "\(hit)")
        if hit.acceptsFirstResponder { window.makeFirstResponder(hit) }
        hit.mouseDown(with: try require(event(.leftMouseDown)))
    }
}

@MainActor
struct NestedSpikeTests {
    func typingAndReturn() throws {
        let s = try NestedSpike()
        expect(s.window.makeFirstResponder(s.inner))
        s.inner.setSelectedRange(NSRange(location: 4, length: 0))
        let before = s.inner.frame.height, below = s.outer.rect(forCharacterAt: 8).minY
        try s.key("x", 7)
        try s.key("\r", 36)
        try s.key("y", 16)
        expect(s.inner.string == "milkx\ny\neggs", s.inner.string)
        expect(s.stored.contains("milkx\\ny\\neggs"), s.stored)
        expect(s.outer.string == "above\n\u{FFFC}\nbelow", s.outer.string)
        // The note makes room, and what's below moves down by as much.
        expect(s.inner.frame.height > before, "\(before) \(s.inner.frame)")
        expect(abs((s.outer.rect(forCharacterAt: 8).minY - below) - (s.inner.frame.height - before)) < 1)
        // The new line is an item too.
        expect(s.stored.components(separatedBy: "\"checklist\"").count == 5, s.stored)
    }

    func undoIsTheNotes() throws {
        let s = try NestedSpike()
        s.window.makeFirstResponder(s.inner)
        s.inner.setSelectedRange(NSRange(location: 4, length: 0))
        try s.key("x", 7)
        try s.key("z", 6)
        expect(s.inner.undoManager === s.outer.undoManager)
        expect(s.inner.undoManager!.canUndo)
        s.inner.undoManager!.undo()
        s.reload()
        expect(s.inner.string == "milk\neggs", s.inner.string)
        s.inner.undoManager!.redo()
        s.reload()
        expect(s.inner.string == "milkxz\neggs", s.inner.string)
        expect(s.window.firstResponder === s.inner)
    }

    func inputMethods() throws {
        let s = try NestedSpike()
        s.window.makeFirstResponder(s.inner)
        s.inner.setSelectedRange(NSRange(location: 4, length: 0))
        let none = NSRange(location: NSNotFound, length: 0)
        s.inner.setMarkedText("´", selectedRange: NSRange(location: 1, length: 0), replacementRange: none)
        expect(s.inner.hasMarkedText() && !s.stored.contains("´"), s.stored)
        s.inner.insertText("é", replacementRange: none)
        expect(s.inner.string == "milké\neggs" && s.stored.contains("milké"), s.stored)
        s.inner.undoManager!.undo()
        s.reload()
        expect(s.inner.string == "milk\neggs", s.inner.string)
    }

    func clicksFindTheirView() throws {
        let s = try NestedSpike()
        let r = s.inner.rect(forCharacterAt: 2)
        try s.click(s.inner, NSPoint(x: r.midX, y: r.midY))
        expect(s.window.firstResponder === s.inner, "\(String(describing: s.window.firstResponder))")
        // A checkbox ticks.
        let box = try require(s.inner.noteLayoutManager.markerRect(for: s.inner.linePrefix(containing: 6)))
        try s.click(s.inner, NSPoint(x: box.midX, y: box.midY))
        expect(s.stored.contains("\"checked\":true"), s.stored)
        let b = s.outer.rect(forCharacterAt: 9)
        try s.click(s.outer, NSPoint(x: b.midX, y: b.midY))
        expect(s.window.firstResponder === s.outer)
    }

    /// ↓ on the last line and ↑ on the first are noticed where they'd do nothing.
    func arrowsAtTheEdges() throws {
        let s = try NestedSpike()
        s.window.makeFirstResponder(s.inner)
        s.inner.setSelectedRange(NSRange(location: 2, length: 0))
        try s.key("\u{F701}", 125, [.function, .numericPad])
        expect(s.inner.selectedRange().location > 4, "\(s.inner.selectedRange())")
        let last = s.inner.selectedRange()
        try s.key("\u{F701}", 125, [.function, .numericPad])
        let end = s.inner.selectedRange()
        expect(s.window.firstResponder === s.inner && (end == last || end.location == s.inner.string.utf16.count), "\(last) \(end)")
    }

    func picture() throws {
        let s = try NestedSpike()
        s.window.appearance = NSAppearance(named: .aqua)
        s.outer.drawsBackground = true
        s.outer.backgroundColor = .white
        let rep = try require(s.outer.bitmapImageRepForCachingDisplay(in: s.outer.bounds))
        s.outer.cacheDisplay(in: s.outer.bounds, to: rep)
        guard let path = ProcessInfo.processInfo.environment["SPIKE_PNG"] else { return }
        try rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }
}

@MainActor
let nestedSpikeChecks: [(String, () throws -> Void)] = {
    let t = NestedSpikeTests()
    return [("nestedSpike.typingAndReturn", t.typingAndReturn), ("nestedSpike.undoIsTheNotes", t.undoIsTheNotes),
            ("nestedSpike.inputMethods", t.inputMethods), ("nestedSpike.clicksFindTheirView", t.clicksFindTheirView),
            ("nestedSpike.arrowsAtTheEdges", t.arrowsAtTheEdges), ("nestedSpike.picture", t.picture)]
}()
