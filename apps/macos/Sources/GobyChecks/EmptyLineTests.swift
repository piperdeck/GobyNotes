import AppKit
@testable import GobyCore
@testable import GobyKit

/// Empty lines of every style: their markers and heights.
@MainActor
struct EmptyLineTests {
    /// Return between two items: the new empty item and the one after it both get their markers drawn.
    func emptyItemBetweenItemsKeepsNextMarker() {
        for start in ["- ", "-["] {
            let e = Editor()
            e.type(start + "A\nB\nC")
            e.view.setSelectedRange(NSRange(location: 1, length: 0))
            e.returnKey()
            expect(e.view.string == "A\n\nB\nC")
            let drawn = drawnMarkers(e)
            expect(drawn.map(\.minY) == drawn.map(\.minY).sorted() && Set(drawn.map(\.minY)).count == 4, "\(start): \(drawn)")
        }
    }

    /// Where `e`'s layout manager draws the markers kept beside the text.
    private func drawnMarkers(_ e: Editor) -> [NSRect] {
        let lm = e.view.noteLayoutManager
        lm.ensureLayout(for: e.view.textContainer!)
        return lm.lineMarkers(in: NSRange(location: 0, length: e.view.string.utf16.count)).map(\.rect)
    }

    /// An empty item between two headings keeps its box where it is once something's typed in it, and its line is as
    /// tall as it will be, however it was made.
    func emptyItemBetweenHeadingsStaysPut() {
        let ways: [(String, (Editor) -> Void)] = [
            ("Return, then -[", { e in
                e.load("# A\n# B"); e.select(3); e.returnKey(); e.type("-[") }),
            ("Return, then - ", { e in
                e.load("## A\n## B"); e.select(4); e.returnKey(); e.type("- ") }),
            ("-[ on an empty line", { e in
                e.load("# A\n\n# B"); e.select(4); e.type("-[") }),
            ("text style", { e in
                e.load("# A\n\n# B"); e.select(4); e.event { e.view.applyTextStyle(.checklist) } }),
            ("Return after an item", { e in
                e.load("# A\n[ ] x\n# B"); e.select(9); e.returnKey() }),
            ("Return after a heading, then text style", { e in
                e.load("### A\n### B"); e.select(5); e.returnKey(); e.event { e.view.applyTextStyle(.checklist) } }),
        ]
        for (name, make) in ways {
          for size in NoteStyle.sizes where size <= 24 {
           for family in [NoteFont.sans, .serif, .mono] {
            let e = Editor()
            e.view.style = NoteStyle(fontSize: size, family: family)
            make(e)
            let lm = e.view.noteLayoutManager
            let line = { e.view.linePrefix(containing: e.view.selectedRange().location) }
            let fragments = {
                lm.ensureLayout(for: e.view.textContainer!)
                return (e.view.string as NSString).paragraphs().map { lm.lineFragmentRect(forGlyphAt: lm.glyphIndexForCharacter(at: $0.location), effectiveRange: nil) }
            }
            let emptyLines = fragments()
            let empty = lm.markerRect(for: line())
            expect(line().contentRange.length == 0 && empty != nil, "\(name): \(e.text)")
            e.type("x")
            let typedLines = fragments()
            expect(empty == lm.markerRect(for: line()), "\(name) \(size) \(family): \(String(describing: empty)) → \(String(describing: lm.markerRect(for: line())))")
            expect(emptyLines == typedLines, "\(name) \(size) \(family): \(emptyLines) → \(typedLines)")
           }
          }
        }
    }

    /// An empty line of any style is laid out as it will be once something's typed in it: every line keeps its place
    /// and height, and its marker stays put, in the middle of a note or at its end, after any kind of line.
    func emptyLinesOfEveryStyleKeepTheirLayout() {
        let neighbours = ["body", "# Heading", "## Heading", "• item", "[ ] task", "> quote"]
        for textStyle in NoteTextView.TextStyle.allCases where textStyle != .codeBlock {
            for above in neighbours {
                for below in neighbours + [""] {
                  for size: CGFloat in [11, 13, 16, 22] {
                    let e = Editor()
                    e.view.style = NoteStyle(fontSize: size)
                    e.load(below.isEmpty ? above + "\n" : above + "\n\n" + below)
                    let lineStart = (e.view.string as NSString).paragraphRange(for: NSRange(location: 0, length: 0)).length
                    e.view.setSelectedRange(NSRange(location: lineStart, length: 0))
                    e.event { e.view.applyTextStyle(textStyle) }
                    let name = "\(size) \(textStyle) after \(above), before \(below.isEmpty ? "the end" : below)"
                    let lm = e.view.noteLayoutManager
                    let line = { e.view.linePrefix(containing: e.view.selectedRange().location) }
                    func layout() -> (lines: [NSRect], marker: NSRect?) {
                        lm.ensureLayout(for: e.view.textContainer!)
                        var lines = (e.view.string as NSString).paragraphs().map {
                            lm.lineFragmentRect(forGlyphAt: lm.glyphIndexForCharacter(at: $0.location), effectiveRange: nil)
                        }
                        if !lm.extraLineFragmentRect.isEmpty { lines.append(lm.extraLineFragmentRect) }
                        return (lines, lm.markerRect(for: line()))
                    }
                    let empty = layout()
                    guard line().contentRange.length == 0 else { expect(false, "\(name): not empty"); continue }
                    expect(textStyle != .numlist || e.view.numlistItems[line().start] != nil, "\(name): not numbered")
                    e.type("x")
                    let typed = layout()
                    // Typing at the end of a note leaves no empty line after it.
                    let compared = below.isEmpty ? Array(empty.lines.prefix(typed.lines.count)) : empty.lines
                    expect(compared == typed.lines, "\(name): lines \(empty.lines) → \(typed.lines)")
                    let hasMarker = [.bullet, .checklist, .numlist].contains(textStyle)
                    expect(!hasMarker || empty.marker == typed.marker, "\(name): marker \(String(describing: empty.marker)) → \(String(describing: typed.marker))")
                  }
                }
            }
        }
    }

    /// The text style picker's badge, on an untitled note, is as wide as its button once the caret moves to a line
    /// whose style has a longer name.
    func textStyleBadgeFitsItsText() throws {
        let app = AppTests()
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let controller = notes.newNote()
        let window = try require(controller.window)
        window.setContentSize(NSSize(width: 520, height: 300))
        window.contentView?.layoutSubtreeIfNeeded()
        let chrome = controller.chrome, bar = chrome.bar, button = bar.button(.textStyle)
        app.type("plain\n-[task", into: controller.textView)
        controller.setTitleBarVisible(false, animated: false)
        controller.textView.setSelectedRange(NSRange(location: 1, length: 0))
        controller.textView.setSelectedRange(NSRange(location: 8, length: 0))
        expect(button.title == "Checklist" && chrome.isBadgeShowing(for: button))
        let badge = try require(chrome.subviews.compactMap { $0 as? BadgeView }.first { !$0.isHidden && $0.text == "Checklist" })
        expect(button.frame.width >= button.preferredWidth && badge.frame == chrome.convert(button.frame, from: bar),
               "\(button.frame) for \(button.preferredWidth), badge \(badge.frame)")
        expect(chrome.visibleIslandFrames.contains { $0.contains(badge.frame) })
        window.close()
    }

    /// Edit's Indent and Outdent are always there; the ⌥⌘→ and ⌥⌘← items only while Tab types a tab.
    func indentItemsAreEnabledByTheTabSetting() {
        let saved = Settings.shared.tabKey
        defer { Settings.shared.tabKey = saved }
        let e = Editor()
        e.type("line")
        for setting in Settings.TabKey.allCases {
            Settings.shared.tabKey = setting
            for action in [#selector(NoteTextView.indentLines(_:)), #selector(NoteTextView.outdentLines(_:))] {
                let plain = NSMenuItem(title: "", action: action, keyEquivalent: "")
                let arrow = NSMenuItem(title: "", action: action, keyEquivalent: "")
                arrow.tag = MainMenu.arrowIndentTag
                expect(e.view.validateMenuItem(plain), "\(setting) \(action)")
                expect(e.view.validateMenuItem(arrow) == (setting == .typesTab), "\(setting) \(action), arrows")
            }
        }
    }

    /// An empty item's marker is drawn straight away, on the first line of an empty note too.
    func firstLineItemShowsItsMarker() throws {
        for (before, typed) in [("", "-["), ("", "- "), ("", "1. "), ("note\n", "-["), ("note\n", "- ")] {
            let e = Editor()
            e.type(before + typed)
            let lm = e.view.noteLayoutManager
            lm.ensureLayout(for: e.view.textContainer!)
            let box = try require(lm.markerRect(for: e.view.linePrefix(containing: e.view.selectedRange().location)))
                .offsetBy(dx: e.view.textContainerOrigin.x, dy: e.view.textContainerOrigin.y)
            let rep = try require(e.view.bitmapImageRepForCachingDisplay(in: e.view.bounds))
            e.view.cacheDisplay(in: e.view.bounds, to: rep)
            let scale = CGFloat(rep.pixelsWide) / e.view.bounds.width
            let paper = try require(rep.colorAt(x: 1, y: 1))
            var ink = 0
            for x in Int(box.minX * scale)..<Int(box.maxX * scale) {
                for y in Int(box.minY * scale)..<Int(box.maxY * scale) {
                    guard let c = rep.colorAt(x: x, y: y) else { continue }
                    if abs(c.brightnessComponent - paper.brightnessComponent) > 0.2 { ink += 1 }
                }
            }
            expect(ink > 0, "\(before.debugDescription) + \(typed): nothing drawn in \(box)")
        }
    }
}

@MainActor
let emptyLineChecks: [(String, () throws -> Void)] = [
    ("EmptyLineTests.emptyItemBetweenItemsKeepsNextMarker", { EmptyLineTests().emptyItemBetweenItemsKeepsNextMarker() }),
    ("EmptyLineTests.emptyItemBetweenHeadingsStaysPut", { EmptyLineTests().emptyItemBetweenHeadingsStaysPut() }),
    ("EmptyLineTests.firstLineItemShowsItsMarker", { try EmptyLineTests().firstLineItemShowsItsMarker() }),
    ("EmptyLineTests.indentItemsAreEnabledByTheTabSetting", { EmptyLineTests().indentItemsAreEnabledByTheTabSetting() }),
    ("EmptyLineTests.textStyleBadgeFitsItsText", { try EmptyLineTests().textStyleBadgeFitsItsText() }),
    ("EmptyLineTests.emptyLinesOfEveryStyleKeepTheirLayout", { EmptyLineTests().emptyLinesOfEveryStyleKeepTheirLayout() }),
]
