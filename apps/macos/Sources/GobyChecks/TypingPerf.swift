import AppKit
@testable import GobyCore
@testable import GobyKit

/// How long a keystroke takes in a long note: `swift run -c release -Xswiftc -enable-testing GobyChecks typing-perf`.
/// Opens a long note made of the shared fixtures (headings, formatting, lists, quotes, code,
/// collapsed sections, Done sections, and once, widgets, links and images) with prose between them,
/// in a real note window, types into it near the top, the middle and the end, and fails if a
/// keystroke takes longer than `budget`. A keystroke is timed with what it leaves to do: drawing,
/// and laying out the rest of the note (which TextKit would otherwise do between keystrokes).
/// It also fails if a keystroke makes an edit to the text storage wider than `widestEdit`: TextKit
/// lays out again everything an edit spans, so refreshes that rewrite attributes across the note
/// (or batch scattered ones into one edit) make every keystroke slow.
/// Timings only mean something in a release build. `TYPING_PERF_REPETITIONS` sets how many
/// times the fixtures are repeated (60, about 44,000 characters, by default). To profile one case,
/// `TYPING_PERF_ONLY` is its place (2, 50 or 95, `table` or `list`) and `TYPING_PERF_KEYS` how many keys it types.
@MainActor
enum TypingPerf {
    /// Milliseconds a keystroke may take, on average, at each place. (About 5.5 on an M-series
    /// Mac when this was written; 2.5 in a short note.)
    static let budget = 8.0
    /// Characters a keystroke's widest edit may span.
    static let widestEdit = 2000
    static let repetitions = Int(ProcessInfo.processInfo.environment["TYPING_PERF_REPETITIONS"] ?? "") ?? 60
    static let keystrokes = Int(ProcessInfo.processInfo.environment["TYPING_PERF_KEYS"] ?? "") ?? 150
    static let only = ProcessInfo.processInfo.environment["TYPING_PERF_ONLY"]

    static func run() -> Bool {
        #if DEBUG
        print("typing-perf: this is a debug build, so these timings mean little. Use: swift run -c release -Xswiftc -enable-testing GobyChecks typing-perf")
        #endif
        NSApp.setActivationPolicy(.regular)
        let storeDir = FileManager.default.temporaryDirectory.appendingPathComponent("goby-typing-perf-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: storeDir) }
        let store = noteStore(storeDir)
        store.load()
        // In the library first, as every note a window opens is, so its edits go into the note's documents.
        let note = longNote()
        // TYPING_PERF_NOTE=<file> writes the long note there, for timing the core alone.
        if let path = ProcessInfo.processInfo.environment["TYPING_PERF_NOTE"] { try? NoteStore.file(for: note).write(to: URL(fileURLWithPath: path)) }
        store.save(note)
        let controller = NoteWindowController(note: note, store: store)
        let window = controller.window!
        window.makeKeyAndOrderFront(nil)
        let view = controller.textView
        window.makeFirstResponder(view)
        print("typing-perf: \(view.string.utf16.count) characters, \(view.string.components(separatedBy: "\n").count) lines")

        var ok = true
        for fraction in [0.02, 0.5, 0.95] where only == nil || only == "\(Int(fraction * 100))" {
            // The prose line nearest that far into the note, typed into after its first word.
            let ns = view.string as NSString
            let from = Int(Double(ns.length) * fraction)
            var target = ns.range(of: proseMarker, range: NSRange(location: from, length: ns.length - from))
            if target.location == NSNotFound { target = ns.range(of: proseMarker, options: .backwards) }
            view.setSelectedRange(NSRange(location: NSMaxRange(target), length: 0))
            view.scrollRangeToVisible(view.selectedRange())
            settle(window)
            let start = view.string.utf16.count
            var widest = 0
            let watcher = NotificationCenter.default.addObserver(forName: NSTextStorage.didProcessEditingNotification,
                                                                 object: view.textStorage, queue: nil) { note in
                MainActor.assumeIsolated { widest = max(widest, (note.object as! NSTextStorage).editedRange.length) }
            }
            defer { NotificationCenter.default.removeObserver(watcher) }
            var total: TimeInterval = 0
            for i in 0..<keystrokes {
                // Each keystroke's own pool, as the app's event loop gives each event.
                autoreleasepool {
                    let t = Date()
                    key(i % 2 == 0 ? "a" : "e", in: window)
                    window.displayIfNeeded()
                    view.layoutManager!.ensureLayout(for: view.textContainer!)
                    total += Date().timeIntervalSince(t)
                    settle(window)
                }
            }
            let ms = total * 1000 / Double(keystrokes)
            let typed = view.string.utf16.count - start
            let fine = ms <= budget && typed == keystrokes && widest <= widestEdit
            ok = ok && fine
            print(String(format: "%@ %3.0f%% into the note: %.2f ms per keystroke (budget %.1f), widest edit %d characters (most %d)%@",
                         fine ? "✓" : "✗", fraction * 100, ms, budget, widest, widestEdit,
                         typed == keystrokes ? "" : ", but \(typed) of \(keystrokes) characters went in"))
        }
        // In a table's cell, whose every edit is one to the table as a whole.
        if only == nil || only == "table", let table = view.tableViews.values.first {
            table.activate(TableView.Cell(row: 0, column: 0), caret: .end)
            settle(window)
            let start = table.editor.string.utf16.count
            var total: TimeInterval = 0
            for i in 0..<keystrokes {
                autoreleasepool {
                    let t = Date()
                    key(i % 2 == 0 ? "a" : "e", in: window)
                    window.displayIfNeeded()
                    view.layoutManager!.ensureLayout(for: view.textContainer!)
                    total += Date().timeIntervalSince(t)
                    settle(window)
                }
            }
            let ms = total * 1000 / Double(keystrokes)
            let fine = ms <= budget && table.editor.string.utf16.count - start == keystrokes
            ok = ok && fine
            print(String(format: "%@ in a table's cell: %.2f ms per keystroke (budget %.1f)", fine ? "✓" : "✗", ms, budget))
        }
        // In a checklist widget of 200 items, whose every edit is one to the widget as a whole.
        guard only == nil || only == "list" else { controller.close(); return ok }
        view.setSelectedRange(NSRange(location: 0, length: 0))
        window.makeFirstResponder(view)
        view.perform(.type(text: "\n", kinds: []))
        let items = (0..<200).map { "- [ ] Item \($0), of an ordinary length" }.joined(separator: "\n")
        let auto = view.autoChecklistWidgets
        view.autoChecklistWidgets = true
        view.perform(.paste(text: items, plain: false), at: [NSRange(location: 0, length: 0)])
        view.autoChecklistWidgets = auto
        if let list = view.checklistViews.values.first(where: { $0.at == 0 }) {
            list.focus([NSRange(location: 4, length: 0)])
            settle(window)
            let start = list.list.string.utf16.count
            var total: TimeInterval = 0
            for i in 0..<keystrokes {
                autoreleasepool {
                    let t = Date()
                    key(i % 2 == 0 ? "a" : "e", in: window)
                    window.displayIfNeeded()
                    view.layoutManager!.ensureLayout(for: view.textContainer!)
                    total += Date().timeIntervalSince(t)
                    settle(window)
                }
            }
            let ms = total * 1000 / Double(keystrokes)
            let fine = ms <= budget && list.list.string.utf16.count - start == keystrokes
            ok = ok && fine
            print(String(format: "%@ in a checklist widget of 200 items: %.2f ms per keystroke (budget %.1f)", fine ? "✓" : "✗", ms, budget))
        } else {
            ok = false
            print("✗ no checklist widget was made")
        }
        controller.close()
        return ok
    }

    static let proseMarker = "Typing goes here"

    /// The fixtures again and again, each with its own objects and checklist ids, with lines of
    /// prose between them.
    static func longNote() -> Note {
        func fixture(_ name: String) -> Note? {
            (try? Data(contentsOf: FormatConformanceTests.directory.appendingPathComponent("\(name).json"))).flatMap { try? NoteStore.decoder.decode(Note.self, from: $0) }
        }
        let notes = ["text", "checklist"].compactMap(fixture)
        let all = NSMutableAttributedString()
        // Widgets (a sum, math, a count, a table of contents, numbered lists, chips, an image) once,
        // as a long note has a few: each one looks over its part of the note on every keystroke.
        if let objects = fixture("objects") { all.append(NoteDocument.attributedString(objects)); all.append(NSAttributedString(string: "\n")) }
        all.append(TableAttachment.string(for: TableBlock(TableContent(cells: (0..<10).map { r in (0..<4).map { "Cell \(r), \($0)" } })), attributes: [:]))
        all.append(NSAttributedString(string: "\n"))
        let prose = "\(proseMarker), in a line of ordinary prose that runs on long enough to wrap onto a second line in a note of the usual width.\n"
        for _ in 0..<repetitions {
            // Under a heading of its own: otherwise it'd be under the collapsed section in the
            // fixtures before it, hidden.
            all.append(NSAttributedString(string: "# More notes\n"))
            for _ in 0..<3 { all.append(NSAttributedString(string: prose)) }
            for note in notes {
                let part = NoteDocument.attributedString(note)
                SmartChecklists.renewingIDs(part)
                all.append(part)
                if part.string.last != "\n" { all.append(NSAttributedString(string: "\n")) }
            }
        }
        let view = NoteTextView(frame: NSRect(x: 0, y: 0, width: 400, height: 400))
        view.setContent(all)
        var note = view.savedContent
        note.frame = CGRect(x: 200, y: 120, width: 640, height: 760)
        return note
    }

    static func key(_ ch: String, in window: NSWindow) {
        for type in [NSEvent.EventType.keyDown, .keyUp] {
            let event = NSEvent.keyEvent(with: type, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                                         windowNumber: window.windowNumber, context: nil, characters: ch,
                                         charactersIgnoringModifiers: ch, isARepeat: false, keyCode: 0)!
            window.sendEvent(event)
        }
    }

    /// Lets what a keystroke queued for later (on the main queue, after a delay) run.
    static func settle(_ window: NSWindow) {
        RunLoop.main.run(until: Date().addingTimeInterval(0.002))
        window.displayIfNeeded()
    }
}
