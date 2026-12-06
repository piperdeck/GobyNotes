import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// Headings sticking to the top of the note as it scrolls.
@MainActor
struct StickyHeadingTests {
    private func body(_ n: Int) -> String { (1...n).map { "line \($0)" }.joined(separator: "\n") }

    /// An editor in a short scroll view, so it can scroll.
    private func scrolling(_ text: String) -> (Editor, NSScrollView) {
        let e = Editor()
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 320, height: 200))
        scroll.documentView = e.view
        e.load(text)
        e.view.layoutManager!.ensureLayout(for: e.view.textContainer!)
        e.view.sizeToFit()
        return (e, scroll)
    }

    private func stuck(_ e: Editor, scrolledTo y: CGFloat) -> [StickyHeading] {
        e.view.scroll(NSPoint(x: 0, y: y))
        e.view.stickyHeadingView.refresh()
        return e.view.stickyHeadingView.headings
    }

    private func top(_ e: Editor, of location: Int) -> CGFloat {
        e.view.headingBand(e.view.ns.paragraphRange(for: NSRange(location: location, length: 0)))!.minY
    }

    func headingsStackAndGetPushedUp() {
        let text = "# A\n\(body(20))\n## B\n\(body(20))\n# C\n\(body(20))"
        let (e, _) = scrolling(text)
        let ns = text as NSString
        let b = e.v2(ns.range(of: "## B").location), c = e.v2(ns.range(of: "# C").location)
        expect(stuck(e, scrolledTo: 0).isEmpty)

        // Inside A: A sticks at the top.
        var s = stuck(e, scrolledTo: (top(e, of: 0) + top(e, of: b)) / 2)
        expect(s.map(\.paragraph.location) == [0])
        expect(s.first?.rect.minY == e.view.visibleRect.minY)

        // Inside B: B sticks under A.
        s = stuck(e, scrolledTo: top(e, of: b) + 40)
        expect(s.map(\.paragraph.location) == [0, b])
        if s.count == 2 { expect(s[1].rect.minY == s[0].rect.maxY) }

        // C arriving pushes A and B up out of its way.
        s = stuck(e, scrolledTo: top(e, of: c) - 40)
        expect(s.allSatisfy { $0.rect.maxY <= top(e, of: c) + 0.5 })
        expect(!s.isEmpty && s[0].rect.minY < e.view.visibleRect.minY)

        // Past C's line: only C.
        s = stuck(e, scrolledTo: top(e, of: c) + 40)
        expect(s.map(\.paragraph.location) == [c])

        e.view.stickyHeadingsEnabled = false
        expect(stuck(e, scrolledTo: top(e, of: b) + 40).isEmpty)
    }

    func foldingAStuckHeadingKeepsItInPlace() {
        let text = "# A\n\(body(20))\n## B\n\(body(20))\n## D\n\(body(20))"
        let (e, _) = scrolling(text)
        let b = e.v2((text as NSString).range(of: "## B").location)
        let s = stuck(e, scrolledTo: top(e, of: b) + 60)
        guard let heading = s.first(where: { $0.paragraph.location == b }) else { return expect(false) }
        let shownAt = heading.rect.minY - e.view.visibleRect.minY
        e.view.toggleStickyFold(heading, recursive: false)
        expect(e.view.isCollapsed(heading.paragraph))
        expect(abs(top(e, of: b) - e.view.visibleRect.minY - shownAt) < 0.5)
        // Folded, B has nothing showing under it, so only A is stuck.
        expect(e.view.stickyHeadingView.headings.map(\.paragraph.location) == [0])
    }
}

@MainActor
let stickyHeadingChecks: [(String, () throws -> Void)] = [
    ("StickyHeadingTests.headingsStackAndGetPushedUp", { StickyHeadingTests().headingsStackAndGetPushedUp() }),
    ("StickyHeadingTests.foldingAStuckHeadingKeepsItInPlace", { StickyHeadingTests().foldingAStuckHeadingKeepsItInPlace() }),
]
