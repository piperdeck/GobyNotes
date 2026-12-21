import AppKit
import SwiftUI
@testable import SticklerCore
@testable import SticklerKit

/// `swift run SticklerChecks snapshot <dir>` renders the app's windows to PNGs for a visual check.
@MainActor
enum Snapshots {
    static let sampleText = """
    Weekend plans
    Pick up the cake before noon, then head to the lake.
    [x] Book the cabin
    [ ] Pack the car with everything on the camping list so nothing is forgotten
    [ ] Call Sam
    • Groceries
    \t• Coffee
    \t• Oat milk
    • Remember: tide is at 4pm
    """

    static func sampleNote() -> Note {
        let ns = sampleText as NSString
        var note = Note(version1: Note(text: sampleText))
        note.bold = [Span(ns.range(of: "Weekend plans"))]
        note.italic = [Span(ns.range(of: "before noon")), Span(ns.range(of: "Remember:"))]
        note.strikethrough = [Span(ns.range(of: "Coffee"))]
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 290)
        return note
    }

    /// Quotes, one with a quote nested inside it, beside lists and plain text.
    static func quotesNote() -> Note {
        let text = """
        Reading notes
        > The best time to plant a tree was twenty years ago. The second best time is now.
        > Proverb
        Then a list:
        • Before
        > She wrote:
        \t> nothing is ever finished, only abandoned
        > and moved on.
        After the quote
        """
        let ns = text as NSString
        var note = Note(version1: Note(text: text))
        note.italic = [Span(ns.range(of: "Proverb"))]
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 330)
        return note
    }

    /// Collapsed and open sections, with the pointer over an open one.
    static func foldsNote() -> Note {
        let text = """
        # Trip
        • Packing
        \t[ ] Passport
        \t[ ] Charger
        • Bookings
        \t[x] Flights
        \t[ ] Hotel
        \t\t• Check-in after 3pm
        Notes under a plain line
        \tindented reply
        ## Budget
        Flights 420
        # Later
        Ideas
        """
        let ns = text as NSString
        var note = Note(version1: Note(text: text, collapsed: [ns.range(of: "• Packing").location, ns.range(of: "## Budget").location]))
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 330)
        return note
    }

    /// Inline and fenced code, shown with the title bar up.
    static func codeNote() -> Note {
        var note = Note(version1: Note(text: """
        Deploy notes
        Run `make release` from the repo root, then:
        ```
        git tag v1.2
        git push --tags
        ```
        • Check the `status` page
        Then post in #releases
        """))
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 230)
        return note
    }

    /// Headings, a custom title, a color, a font and pinning.
    static func styledNote(color: NoteColor, font: NoteFont, width: CGFloat) -> Note {
        let text = """
        # Trip
        ## Packing
        • Tent and `stakes`
        [ ] Stove
        ### Later, `maybe`
        Call the ranger station
        """
        let ns = text as NSString
        var note = Note(version1: Note(text: text, pinned: true, color: color, font: font, customTitle: "Lake weekend"))
        note.bold = [Span(ns.range(of: "Tent"))]
        note.italic = [Span(ns.range(of: "ranger"))]
        note.frame = NSRect(x: 200, y: 300, width: width, height: 260)
        return note
    }

    /// `#tags` in plain text, a heading, a list and beside code.
    static func tagsNote(color: NoteColor) -> Note {
        let text = """
        # Garden #projects
        #garden seeds to order before March #to-buy
        • Tomatoes #summer
        Not a tag: `#code`, C#, issue #42, but #this
        """
        var note = Note(version1: Note(text: text, color: color))
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 170)
        return note
    }

    /// Link chips: with and without icons, in a heading, a list, and with a long title.
    static func linksNote() -> Note {
        let c = "\u{FFFC}"
        let id = UUID()
        let text = "## Reading \(c)\nStart with \(c) then the guide.\n• \(c)\n• Later: \(c)\nBack to \(c), not \(c)"
        let icon = NSImage(size: NSSize(width: 64, height: 64), flipped: false) { r in
            NSColor.systemOrange.setFill()
            NSBezierPath(roundedRect: r, xRadius: 14, yRadius: 14).fill()
            ("S" as NSString).draw(at: NSPoint(x: 18, y: 8), withAttributes: [.font: NSFont.boldSystemFont(ofSize: 44),
                                                                             .foregroundColor: NSColor.white])
            return true
        }
        let ns = text as NSString
        var locations: [Int] = []
        var search = NSRange(location: 0, length: ns.length)
        while true {
            let found = ns.range(of: c, range: search)
            guard found.location != NSNotFound else { break }
            locations.append(found.location)
            search = NSRange(location: NSMaxRange(found), length: ns.length - NSMaxRange(found))
        }
        let links = [
            NoteLink(location: locations[0], url: "https://swift.org", title: "Swift", icon: LinkChip.pngData(icon)),
            NoteLink(location: locations[1], url: "https://developer.apple.com/documentation/appkit", title: "AppKit"),
            NoteLink(location: locations[2], url: "https://example.com/a/very/long/path",
                     title: "A remarkably long page title that will not fit on one line of a note", icon: LinkChip.pngData(icon)),
            NoteLink(location: locations[3], url: "https://news.ycombinator.com", title: ""),
            NoteLink(location: locations[4], url: NoteLinkTarget(note: id, fragment: "hreading").url, title: ""),
            NoteLink(location: locations[5], url: NoteLinkTarget(note: id, fragment: "hgone").url, title: ""),
        ]
        var note = Note(id: id, text: text, links: links, anchors: [NoteAnchor(location: 0, id: "hreading")])
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 200)
        return note
    }

    /// Images: one filling the width, a small transparent one centered on a background, and an SVG on the right.
    static func imagesNote() -> Note {
        let photo = NSImage(size: NSSize(width: 600, height: 300), flipped: false) { r in
            NSGradient(colors: [.systemTeal, .systemIndigo])!.draw(in: r, angle: 30)
            NSColor.systemYellow.setFill()
            NSBezierPath(ovalIn: NSRect(x: 420, y: 170, width: 80, height: 80)).fill()
            return true
        }
        let glyph = NSImage(size: NSSize(width: 64, height: 64), flipped: false) { r in
            NSColor.black.setFill()
            NSBezierPath(ovalIn: r.insetBy(dx: 8, dy: 8)).fill()
            return true
        }
        func png(_ image: NSImage) -> Data {
            NSBitmapImageRep(data: image.tiffRepresentation!)!.representation(using: .png, properties: [:])!
        }
        let svg = Data(##"<svg xmlns="http://www.w3.org/2000/svg" width="90" height="60"><rect width="90" height="60" rx="0" fill="#e4572e"/><circle cx="45" cy="30" r="20" fill="#fff"/></svg>"##.utf8)
        let files = [ImageStore.shared.add(png(photo), type: .png)!, ImageStore.shared.add(png(glyph), type: .png)!,
                     ImageStore.shared.add(svg, type: .svg)!]
        let c = "\u{FFFC}"
        let text = "Moodboard\n\(c)\nIcon on white:\n\(c)\n\(c)\nThe end"
        let ns = text as NSString
        var locations: [Int] = []
        for i in 0..<ns.length where ns.character(at: i) == 0xFFFC { locations.append(i) }
        var note = Note(version1: Note(text: text, images: [
            NoteImage(location: locations[0], file: files[0]),
            NoteImage(location: locations[1], file: files[1], maxWidth: 48, alignment: .center, background: .white),
            NoteImage(location: locations[2], file: files[2], maxWidth: 90, alignment: .right),
        ]))
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 420)
        return note
    }

    /// Images in a table's cells: each fills its column, one of them set narrower.
    static func tableImagesNote() -> Note {
        let images = imagesNote()
        var content = TableContent(cells: [["Plant", "Photo"], ["Fern", ""], ["Moss", ""]], columnWidths: [nil, 120])
        content.setImage(TableImage(file: images.images[0].file), row: 1, column: 1)
        content.setImage(TableImage(file: images.images[1].file, background: .white), row: 2, column: 1)
        var note = Note(version1: Note(text: "Garden\n\u{FFFC}\nend", tables: [NoteTable(location: 7, content: content)]))
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 360)
        return note
    }

    /// Date stamps, inline in the text.
    static func stampsNote() -> Note {
        let text = "Standup notes\n• Called Sam at \u{FFFC} about the launch\n[ ] Ship by \u{FFFC}"
        let ns = text as NSString
        let first = ns.range(of: "\u{FFFC}").location
        let second = ns.range(of: "\u{FFFC}", options: .backwards).location
        return Note(version1: Note(text: text, stamps: [NoteStamp(location: first, kind: .now, date: StampTests.sample),
                                         NoteStamp(location: second, kind: .today, date: StampTests.sample.addingTimeInterval(86_400 * 3))],
                    frame: CGRect(x: 200, y: 200, width: 340, height: 180)))
    }

    /// Widgets: two sums that both see one list, a word count, math and an end.
    static func widgetsNote() -> Note {
        let text = """
        # Groceries
        :sum
        Apples 3.20
        Bread 2.50
        Cheese 6.75
        :sum ↑
        :end
        :math
        people := 4
        per head := 14.45 / people =
        tip := 15% * 14.45 =
        (3 + 4) × 2 =
        sqrt(□) + □ =
        :count ↑
        """
        let s = NSMutableAttributedString(string: text)
        NoteDocument.makeWidgets(in: s)
        var note = Note(version1: Note(text: s.string, widgets: NoteDocument.widgets(in: s)))
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 400)
        return note
    }

    /// A table of contents under the note's first heading, so that heading is highlighted.
    static func tocNote() -> Note {
        let text = """
        # Trip planning
        :toc
        Notes for the weekend away.
        ## Getting there
        Train at 9:40.
        ## Where to stay
        ### Backup options
        # Packing
        :sum
        Tent 40
        """
        let s = NSMutableAttributedString(string: text)
        NoteDocument.makeWidgets(in: s)
        var note = Note(version1: Note(text: s.string, widgets: NoteDocument.widgets(in: s)))
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 400)
        return note
    }

    /// Numbered lists: nested levels, a long list whose labels are wider than a marker, and
    /// lists in other looks.
    static func numlistsNote() -> Note {
        let n = Marker.numbered.text
        let text = """
        # Recipe
        \(n)Preheat the oven to 200°C and line a tray with baking paper
        \(n)Mix the dry things
        \t\(n)Flour
        \t\(n)Sugar
        \t\t\(n)Brown, if there is some
        \(n)Bake for 25 minutes
        Steps
        \(n)One
        \(n)Two
        \(n)Three
        \(n)Four
        \(n)Five
        \(n)Six
        \(n)Seven
        \(n)Eight
        Circled
        \(n)Alpha
        \(n)Beta
        \(n)Gamma
        """
        let ns = text as NSString
        var widgets: [NoteWidget] = []
        for i in 0..<ns.length where ns.character(at: i) == 0xFFFC { widgets.append(NoteWidget(location: i, kind: .numlist)) }
        let steps = ns.range(of: "Steps").location, circled = ns.range(of: "Circled").location
        for i in widgets.indices where widgets[i].location > steps {
            let format = widgets[i].location > circled ? NumlistFormat(style: .numbers, punctuation: .circle, background: false)
                : NumlistFormat(style: .upperRoman, punctuation: .parenthesis, background: false)
            widgets[i].numlist = NumlistOptions(format: format)
        }
        var note = Note(version1: Note(text: text, widgets: widgets))
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 520)
        return note
    }

    /// Tables: a small one with a frozen header row, and one wider than the note with a frozen column.
    static func tablesNote() -> Note {
        let text = "# Trip\n\u{FFFC}\nPacking\n\u{FFFC}\nend"
        // The hotel's cell starts with a link chip.
        var hotel = [[NoteLink]](repeating: [], count: 3)
        hotel[0] = [NoteLink(location: 0, url: "https://example.com/seaview", title: "Seaview Hotel")]
        var budget = TableContent(cells: [["Item", "Cost", "Who"], ["Train", "84.50", "Sam"], ["\u{FFFC}, two nights by the sea `B&B`", "310", "Alex"],
                                          ["Dinner", "62", ""]],
                                  links: [[[], [], []], [[], [], []], hotel, [[], [], []]], frozenRows: 1)
        // Bold headers, an italic phrase and some code, to show formatting in cells.
        budget.formatting[0] = [CellFormatting(["bold": [Span(0, 4)]]), CellFormatting(["bold": [Span(0, 4)]]), CellFormatting(["bold": [Span(0, 3)]])]
        budget.formatting[2][0] = CellFormatting(["italic": [Span(3, 21)]])
        budget.formatting[2][1] = CellFormatting(["highlight-yellow": [Span(0, 3)]])
        let wide = TableContent(cells: [["Day", "Morning", "Afternoon", "Evening", "Notes"],
                                        ["Fri", "Leave early", "Check in", "Walk the pier", "Bring the good camera and spare batteries"],
                                        ["Sat", "Market", "Museum", "Concert", "Tickets are in the email from June"]],
                                columnWidths: [nil, nil, nil, nil, 140], frozenColumns: 1)
        var note = Note(version1: Note(text: text, tables: [NoteTable(location: 7, content: budget), NoteTable(location: 17, content: wide)]))
        note.frame = NSRect(x: 200, y: 300, width: 340, height: 420)
        return note
    }

    /// A table whose cells have text styles: headings, checklist items (one over two lines, one empty) and a quote.
    static func tableStylesNote() -> Note {
        func heading(_ level: Int) -> CellStyle { CellStyle(["style": .string("heading"), "level": .int(level)]) }
        let quote = CellStyle(["style": .string("quote")])
        let content = TableContent(cells: [["Trip", "Cost"], ["Book the cabin", "120"], ["Call Sam\(CellText.softBreak)about the car", "any time you like, really any time"], ["", "Later"]],
                                   styles: [[heading(1), heading(3)], [.checklist(checked: true), CellStyle()], [.checklist(checked: false), quote], [.checklist(checked: false), CellStyle()]])
        var note = Note(version1: Note(text: "Plans\n\u{FFFC}\n[ ] in the note\n[x] done in the note", tables: [NoteTable(location: 6, content: content)]))
        note.frame = NSRect(x: 200, y: 300, width: 360, height: 300)
        return note
    }

    /// A table with date stamps in its cells and a `:paste` in one, pointing left, under a
    /// frozen header row.
    static func tableWidgetsNote() -> Note {
        let o = "\u{FFFC}"
        let date = Date(timeIntervalSince1970: 1_795_000_000)
        var content = TableContent(cells: [["Copied", "When"], ["Milk", "\(o) shop"], ["Bread", o], [o, "due \(o)"]], frozenRows: 1)
        content.stamps[1][1] = [NoteStamp(location: 0, kind: .now, date: date)]
        content.stamps[2][1] = [NoteStamp(location: 0, kind: .today, date: date)]
        content.stamps[3][1] = [NoteStamp(location: 4, kind: .today, date: date.addingTimeInterval(86_400 * 3))]
        content.widgets[3][0] = [NoteWidget(location: 0, kind: .paste, direction: .left, paste: .init(overwrite: true))]
        content.formatting[0] = [CellFormatting(["bold": [Span(0, 6)]]), CellFormatting(["bold": [Span(0, 4)]])]
        content.normalize()
        var note = Note(version1: Note(text: "Shopping\n\u{FFFC}\nend", tables: [NoteTable(location: 9, content: content)]))
        note.frame = NSRect(x: 200, y: 300, width: 360, height: 260)
        return note
    }

    /// One line in each highlight color, plus a highlight running over a line break and a chip.
    static func highlightsNote(_ color: NoteColor) -> Note {
        var lines = ["Highlights on \(color.displayName)"]
        lines += HighlightColor.allCases.map { "A \($0.displayName.lowercased()) highlight, and bold too" }
        lines.append("• this one wraps across a line break because it is long enough to wrap")
        lines.append("Edge to edge, margin to margin, this line's highlight fills it")
        lines.append("The last line, highlighted")
        let text = lines.joined(separator: "\n")
        let ns = text as NSString
        var highlights = HighlightColor.allCases.map { c -> Highlight in
            let r = ns.range(of: "\(c.displayName.lowercased()) highlight")
            return Highlight(r.location, r.length, c)
        }
        let wrap = ns.range(of: "wraps across a line break because it is long")
        highlights.append(Highlight(wrap.location, wrap.length, .yellow))
        // Starting and ending at the margins, where the strokes' rounded ends sit outside the text.
        let edge = ns.range(of: "Edge to edge, margin to margin, this line's highlight fills it")
        highlights.append(Highlight(edge.location, edge.length, .green))
        // The note's last line keeps no space below it.
        let last = ns.range(of: "last line, highlighted")
        highlights.append(Highlight(last.location, last.length, .blue))
        var note = Note(version1: Note(text: text, bold: [Span(ns.range(of: "bold"))], highlights: highlights, color: color))
        note.frame = NSRect(x: 200, y: 300, width: 300, height: 300)
        return note
    }

    /// The caret while typing would highlight: plain, bold, italic and bold italic, each after
    /// a word, on the given paper, drawn four times over so the dot's shape can be seen.
    static func highlightCarets(paper color: NoteColor, dark: Bool) -> NSImage {
        let scale: CGFloat = 4
        let size = NSSize(width: 300, height: 34)
        let paper = NotePalette.of(color).paper
        let appearance = NSAppearance(named: dark ? .darkAqua : .aqua)!
        let image = NSImage(size: NSSize(width: size.width * scale, height: size.height * scale), flipped: true) { _ in
            appearance.performAsCurrentDrawingAppearance {
                paper.setFill()
                NSRect(x: 0, y: 0, width: size.width * scale, height: size.height * scale).fill()
                let transform = NSAffineTransform()
                transform.scale(by: scale)
                transform.concat()
                let shapes: [(Bool, Bool, HighlightColor)] = [(false, false, .yellow), (true, false, .green),
                                                               (false, true, .blue), (true, true, .pink)]
                var x: CGFloat = 8
                for (bold, italic, highlight) in shapes {
                    let font = NSFontManager.shared.convert(.systemFont(ofSize: 14),
                                                            toHaveTrait: [bold ? .boldFontMask : [], italic ? .italicFontMask : []])
                    let word = NSAttributedString(string: "Ink", attributes: [.font: font, .foregroundColor: Theme.text])
                    word.draw(at: NSPoint(x: x, y: 4))
                    x += word.size().width + 1
                    let caret = CaretOverlayView.Caret(rect: NSRect(x: x, y: 5, width: 1, height: 17), color: Theme.text,
                                                       bold: bold, italic: italic, highlight: highlight)
                    CaretOverlayView.draw(caret, paper: paper, dark: dark)
                    x += 44
                }
            }
            return true
        }
        return image
    }

    static func run(directory: String) throws {
        let out = URL(fileURLWithPath: directory, isDirectory: true)
        try FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
        let storeDir = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-snap-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: storeDir) }
        let store = NoteStore(directory: storeDir)
        store.load()

        for (name, appearance) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
            let controller = NoteWindowController(note: sampleNote(), store: store)
            controller.window?.appearance = NSAppearance(named: appearance)
            try capture(controller.window!, to: out.appendingPathComponent("note-\(name).png"))

            var big = sampleNote()
            big.fontSize = 20
            let bigController = NoteWindowController(note: big, store: store)
            bigController.window?.appearance = NSAppearance(named: appearance)
            try capture(bigController.window!, to: out.appendingPathComponent("note-large-\(name).png"))

            for color in [NoteColor.yellow, .sage, .dusk, .chalk] {
                let tagged = NoteWindowController(note: tagsNote(color: color), store: store)
                tagged.window?.appearance = NSAppearance(named: appearance)
                try capture(tagged.window!, to: out.appendingPathComponent("note-tags-\(color.rawValue)-\(name).png"))
            }
            let tagMenu = CompletionMenu(content: TagCompletion(
                range: NSRange(location: 1, length: 1), query: "g",
                matches: [TagCount(name: "garden", count: 4), TagCount(name: "groceries", count: 2), TagCount(name: "gifts", count: 1)],
                offersCreate: true, selected: 1).menuContent, textView: NoteTextView(frame: .zero))
            let tagMenuWindow = NSWindow(contentViewController: tagMenu)
            tagMenuWindow.appearance = NSAppearance(named: appearance)
            try capture(tagMenuWindow, to: out.appendingPathComponent("tag-menu-\(name).png"))

            for paper in [NoteColor.yellow, .storm, .chalk] {
                let carets = highlightCarets(paper: paper, dark: name == "dark")
                if let tiff = carets.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff) {
                    try rep.representation(using: .png, properties: [:])?
                        .write(to: out.appendingPathComponent("caret-highlight-\(paper.rawValue)-\(name).png"))
                }
            }
            for paper in [NoteColor.yellow, .coral, .sage, .storm, .dusk, .chalk] {
                let lit = NoteWindowController(note: highlightsNote(paper), store: store)
                lit.window?.appearance = NSAppearance(named: appearance)
                try capture(lit.window!, to: out.appendingPathComponent("note-highlights-\(paper.rawValue)-\(name).png"))
            }

            // As though the note were called Books: a link to its heading, and one to a heading that's gone.
            let links = SnapshotNoteLinks()
            NoteTextView.noteLinks = links
            let linked = NoteWindowController(note: linksNote(), store: store)
            linked.window?.appearance = NSAppearance(named: appearance)
            try capture(linked.window!, to: out.appendingPathComponent("note-links-\(name).png"))
            NoteTextView.noteLinks = nil

            // Reader Layout in a wide note: a column of text, a wide image centred, the contents in the margin.
            var reader = imagesNote()
            let prose = String(repeating: "Reader layout keeps lines to a length that's comfortable to read. ", count: 6)
            reader.text = "# Moodboard\n\(prose)\n## Pictures\n" + reader.text + "\n### Notes\n\(prose)"
            let shift = ("# Moodboard\n\(prose)\n## Pictures\n" as NSString).length
            for i in reader.images.indices { reader.images[i].location += shift }
            reader.images[0].maxWidth = 900
            reader.frame = NSRect(x: 100, y: 100, width: 1300, height: 900)
            let readerController = NoteWindowController(note: reader, store: store)
            readerController.window?.appearance = NSAppearance(named: appearance)
            try capture(readerController.window!, to: out.appendingPathComponent("note-reader-\(name).png"))

            let pictured = NoteWindowController(note: imagesNote(), store: store)
            pictured.window?.appearance = NSAppearance(named: appearance)
            try capture(pictured.window!, to: out.appendingPathComponent("note-images-\(name).png"))

            // A cropped image, then the same image in crop mode with the crop being changed.
            var croppedNote = imagesNote()
            croppedNote.images[0].crop = NoteImage.Crop(x: 0.55, y: 0.3, width: 0.4, height: 0.6)
            croppedNote.images[0].maxWidth = 120
            let cropped = NoteWindowController(note: croppedNote, store: store)
            cropped.window?.appearance = NSAppearance(named: appearance)
            try capture(cropped.window!, to: out.appendingPathComponent("note-image-cropped-\(name).png"))
            if let view = cropped.window?.contentView?.firstDescendant(of: NoteTextView.self),
               let image = view.images.first, let attachment = view.textStorage?.attribute(.attachment, at: image.location, effectiveRange: nil) as? ImageAttachment,
               let session = view.beginCrop(attachment, at: image.location, quick: false) {
                session.crop = NSRect(x: 0.45, y: 0.15, width: 0.5, height: 0.7)
                session.overlay.updateDoneButton()
                try capture(cropped.window!, to: out.appendingPathComponent("note-image-cropping-\(name).png"))
                view.endCrop(commit: false)
            }

            let widgets = NoteWindowController(note: widgetsNote(), store: store)
            widgets.window?.appearance = NSAppearance(named: appearance)
            try capture(widgets.window!, to: out.appendingPathComponent("note-widgets-\(name).png"))

            let toc = NoteWindowController(note: tocNote(), store: store)
            toc.window?.appearance = NSAppearance(named: appearance)
            try capture(toc.window!, to: out.appendingPathComponent("note-toc-\(name).png"))

            let quotes = NoteWindowController(note: quotesNote(), store: store)
            quotes.window?.appearance = NSAppearance(named: appearance)
            try capture(quotes.window!, to: out.appendingPathComponent("note-quotes-\(name).png"))

            let numlists = NoteWindowController(note: numlistsNote(), store: store)
            numlists.window?.appearance = NSAppearance(named: appearance)
            try capture(numlists.window!, to: out.appendingPathComponent("note-numlists-\(name).png"))

            let item = NumberedLists.Item(location: 0, indent: 0, number: 2, head: 0, format: NumlistFormat(), label: "2.",
                                          canResume: true, continues: true)
            let numlistOptions = NumlistOptionsEditor(item: item) { _ in nil }
            let numlistWindow = NSWindow(contentViewController: numlistOptions)
            numlistWindow.appearance = NSAppearance(named: appearance)
            try capture(numlistWindow, to: out.appendingPathComponent("numlist-options-\(name).png"))

            // What the popover's menus offer: each punctuation, with and without a background, then each color.
            let menuRows: [NSView] = [true, false].map { background in
                NSStackView(views: NumlistFormat.Punctuation.allCases.map { mark in
                    let f = NumlistFormat(style: .numbers, punctuation: mark, background: background)
                    return NSImageView(image: NumlistCell.image([f.label(2)], format: f))
                })
            } + [NSStackView(views: NumlistFormat.colorNames.indices.map { i in
                let f = NumlistFormat(style: .lowerLetters, punctuation: i % 2 == 0 ? .period : .square, backgroundColor: i == 0 ? nil : i - 1)
                return NSImageView(image: NumlistCell.image((1...3).map(f.label), format: f))
            })]
            let menus = NSStackView(views: menuRows)
            menus.orientation = .vertical
            menus.alignment = .leading
            menus.edgeInsets = NSEdgeInsets(top: 12, left: 12, bottom: 12, right: 12)
            let menusController = NSViewController()
            menusController.view = menus
            let menusWindow = NSWindow(contentViewController: menusController)
            menusWindow.appearance = NSAppearance(named: appearance)
            try capture(menusWindow, to: out.appendingPathComponent("numlist-menus-\(name).png"))

            let widgetSettings = NSHostingController(rootView: WidgetSettingsView(settings: .shared))
            let widgetSettingsWindow = NSWindow(contentViewController: widgetSettings)
            widgetSettingsWindow.setContentSize(widgetSettings.sizeThatFits(in: NSSize(width: 10_000, height: 10_000)))
            widgetSettingsWindow.appearance = NSAppearance(named: appearance)
            try capture(widgetSettingsWindow, to: out.appendingPathComponent("settings-widgets-\(name).png"))

            let tableWidgets = NoteWindowController(note: tableWidgetsNote(), store: store)
            tableWidgets.window?.appearance = NSAppearance(named: appearance)
            try capture(tableWidgets.window!, to: out.appendingPathComponent("note-table-widgets-\(name).png"))
            if let view = tableWidgets.window?.contentView?.firstDescendant(of: NoteTextView.self) {
                view.tableView(at: 9)?.activate(TableView.Cell(row: 3, column: 1), caret: .end)
            }
            try capture(tableWidgets.window!, to: out.appendingPathComponent("note-table-widgets-editing-\(name).png"))

            let tableStyles = NoteWindowController(note: tableStylesNote(), store: store)
            tableStyles.window?.appearance = NSAppearance(named: appearance)
            try capture(tableStyles.window!, to: out.appendingPathComponent("note-table-styles-\(name).png"))
            if let view = tableStyles.window?.contentView?.firstDescendant(of: NoteTextView.self) {
                view.tableView(at: 6)?.activate(TableView.Cell(row: 2, column: 0), caret: .end)
            }
            try capture(tableStyles.window!, to: out.appendingPathComponent("note-table-styles-editing-\(name).png"))

            // A table `:paste`'s options: overwriting, going back and forth, and once it has started.
            for (state, options) in [("overwrite", NoteWidget.PasteOptions(overwrite: true)),
                                     ("back-and-forth", .init(backAndForth: 3)),
                                     ("back-and-forth-started", .init(backAndForth: 3, crossed: 1))] {
                let editor = PasteOptionsEditor(options: options, inTable: true) { _ in }
                let window = NSWindow(contentViewController: editor)
                window.setContentSize(editor.preferredContentSize)
                window.appearance = NSAppearance(named: appearance)
                try capture(window, to: out.appendingPathComponent("paste-options-\(state)-\(name).png"))
                window.close()
            }

            let tables = NoteWindowController(note: tablesNote(), store: store)
            tables.window?.appearance = NSAppearance(named: appearance)
            try capture(tables.window!, to: out.appendingPathComponent("note-tables-\(name).png"))
            if let view = tables.window?.contentView?.firstDescendant(of: NoteTextView.self) {
                let wide = view.tableView(at: 17)
                wide?.setScrollX(120)
                view.tableView(at: 7)?.activate(TableView.Cell(row: 2, column: 0))
            }
            try capture(tables.window!, to: out.appendingPathComponent("note-tables-scrolled-\(name).png"))
            if let view = tables.window?.contentView?.firstDescendant(of: NoteTextView.self), let clip = view.enclosingScrollView?.contentView {
                // Scrolled so the first table's frozen header row has stuck to the top of the note.
                view.window?.makeFirstResponder(view)
                clip.scroll(to: NSPoint(x: 0, y: 110))
                view.enclosingScrollView?.reflectScrolledClipView(clip)
            }
            try capture(tables.window!, to: out.appendingPathComponent("note-tables-sticky-\(name).png"))

            let tableImages = NoteWindowController(note: tableImagesNote(), store: store)
            tableImages.window?.appearance = NSAppearance(named: appearance)
            if let view = tableImages.window?.contentView?.firstDescendant(of: NoteTextView.self) {
                view.tableView(at: 7)?.activate(TableView.Cell(row: 2, column: 1))
            }
            try capture(tableImages.window!, to: out.appendingPathComponent("note-table-images-\(name).png"))

            let rows = NoteMacro.all.map { CompletionMenu.Row(title: ":" + $0.name, detail: $0.summary) }
            let menu = CompletionMenu(content: CompletionMenu.Content(rows: rows, selected: 1, anchor: 0),
                                      textView: NoteTextView(frame: .zero))
            let menuWindow = NSWindow(contentViewController: menu)
            menuWindow.appearance = NSAppearance(named: appearance)
            try capture(menuWindow, to: out.appendingPathComponent("widget-menu-\(name).png"))

            let operations = MathOperation.all.map { CompletionMenu.Row(title: $0.template, detail: $0.name) }
            let operationMenu = CompletionMenu(content: CompletionMenu.Content(rows: operations, selected: 0, anchor: 0),
                                               textView: NoteTextView(frame: .zero))
            let operationWindow = NSWindow(contentViewController: operationMenu)
            operationWindow.appearance = NSAppearance(named: appearance)
            try capture(operationWindow, to: out.appendingPathComponent("math-operations-\(name).png"))
            // Narrowed by typing, after ⌘.
            let found = MathOperation.matching("sq").map { CompletionMenu.Row(title: $0.template, detail: $0.name) }
            let foundMenu = CompletionMenu(content: CompletionMenu.Content(rows: found, selected: 0, anchor: 0, filter: "sq"),
                                           textView: NoteTextView(frame: .zero))
            let foundWindow = NSWindow(contentViewController: foundMenu)
            foundWindow.appearance = NSAppearance(named: appearance)
            try capture(foundWindow, to: out.appendingPathComponent("math-operations-typed-\(name).png"))

            let counts = CountOptionsEditor(options: .init(mode: .characters)) { _ in }
            let countsWindow = NSWindow(contentViewController: counts)
            countsWindow.appearance = NSAppearance(named: appearance)
            try capture(countsWindow, to: out.appendingPathComponent("count-options-\(name).png"))
            let regex = CountOptionsEditor(options: .init(mode: .regex, pattern: "\\bcats?\\b")) { _ in }
            let regexWindow = NSWindow(contentViewController: regex)
            regexWindow.appearance = NSAppearance(named: appearance)
            try capture(regexWindow, to: out.appendingPathComponent("count-options-regex-\(name).png"))

            let mathOptions = MathOptionsEditor(options: .init(fractions: true)) { _ in }
            let mathWindow = NSWindow(contentViewController: mathOptions)
            mathWindow.appearance = NSAppearance(named: appearance)
            try capture(mathWindow, to: out.appendingPathComponent("math-options-\(name).png"))
            let sumOptions = SumOptionsEditor(options: .init()) { _ in }
            let sumWindow = NSWindow(contentViewController: sumOptions)
            sumWindow.appearance = NSAppearance(named: appearance)
            try capture(sumWindow, to: out.appendingPathComponent("sum-options-\(name).png"))

            let stampEditor = StampEditor(value: .init(kind: .now, date: StampTests.sample)) { _ in }
            let stampWindow = NSWindow(contentViewController: stampEditor)
            stampWindow.appearance = NSAppearance(named: appearance)
            try capture(stampWindow, to: out.appendingPathComponent("stamp-editor-\(name).png"))

            let stamped = NoteWindowController(note: stampsNote(), store: store)
            stamped.window?.appearance = NSAppearance(named: appearance)
            try capture(stamped.window!, to: out.appendingPathComponent("note-stamps-\(name).png"))

            let format = ExportFormatView()
            format.select("text")
            let formatWindow = NSWindow(contentRect: format.frame, styleMask: [.titled], backing: .buffered, defer: false)
            formatWindow.contentView = format
            formatWindow.appearance = NSAppearance(named: appearance)
            try capture(formatWindow, to: out.appendingPathComponent("export-format-\(name).png"))

            let toasted = NoteWindowController(note: styledNote(color: .yellow, font: .sans, width: 300), store: store)
            toasted.window?.appearance = NSAppearance(named: appearance)
            toasted.chrome.showToast("Stickler saves your notes automatically!")
            toasted.chrome.toast?.alphaValue = 1
            try capture(toasted.window!, to: out.appendingPathComponent("note-toast-\(name).png"))

            let chip = LinkChip(url: "https://swift.org", title: "Swift")
            let editor = LinkChipEditor(chip: chip, isNew: false) { _ in }
            let editorWindow = NSWindow(contentViewController: editor)
            editorWindow.appearance = NSAppearance(named: appearance)
            try capture(editorWindow, to: out.appendingPathComponent("link-editor-\(name).png"))

            let headingChip = LinkChip(url: NoteLinkTarget(note: UUID(), fragment: "habc1234").url)
            let headingEditor = LinkChipEditor(chip: headingChip, isNew: false) { _ in }
            let headingWindow = NSWindow(contentViewController: headingEditor)
            headingWindow.appearance = NSAppearance(named: appearance)
            try capture(headingWindow, to: out.appendingPathComponent("link-editor-heading-\(name).png"))

            let panel = LinkSuggestionPanel()
            panel.appearance = NSAppearance(named: appearance)
            panel.setRows([
                LinkSuggestion(note: "Stickler Bugs", isThisNote: true),
                LinkSuggestion(note: "Stickler Bugs", heading: "Bugs", level: 1),
                LinkSuggestion(note: "Stickler Features"),
                LinkSuggestion(note: "Stickler Features", heading: "Tweaks", level: 2),
                LinkSuggestion(note: "Stickler Features", heading: "A rather long heading that has to be cut short somewhere", level: 3),
                LinkSuggestion(note: "#stickler #spec Stickler Android Spec notes", isArchived: true),
            ])
            panel.setFrame(NSRect(x: 0, y: 0, width: 300, height: panel.fittingHeight), display: true)
            panel.layoutIfNeeded()
            try capture(panel, to: out.appendingPathComponent("link-suggestions-\(name).png"))

            let folds = NoteWindowController(note: foldsNote(), store: store)
            folds.window?.appearance = NSAppearance(named: appearance)
            if let view = folds.window?.contentView?.firstDescendant(of: NoteTextView.self) {
                let ns = view.string as NSString
                view.setHoveredFold(ns.paragraphRange(for: ns.range(of: "Bookings")))
            }
            try capture(folds.window!, to: out.appendingPathComponent("note-folds-\(name).png"))

            var collapsedNote = styledNote(color: .mint, font: .sans, width: 280)
            collapsedNote.collapsedToBar = true
            collapsedNote.pinned = false
            collapsedNote.customTitle = ""
            let collapsed = NoteWindowController(note: collapsedNote, store: store)
            collapsed.window?.appearance = NSAppearance(named: appearance)
            try capture(collapsed.window!, to: out.appendingPathComponent("note-collapsed-\(name).png"))
            collapsed.setTitleBarVisible(true, animated: false)
            try capture(collapsed.window!, to: out.appendingPathComponent("note-collapsed-hover-\(name).png"))

            let code = NoteWindowController(note: codeNote(), store: store)
            code.window?.appearance = NSAppearance(named: appearance)
            code.setTitleBarVisible(true, animated: false)
            try capture(code.window!, to: out.appendingPathComponent("note-code-\(name).png"))

            for (suffix, color, font, width, hover) in [("wide", NoteColor.sage, NoteFont.serif, CGFloat(340), true),
                                                        ("narrow", .coral, .sans, 200, true),
                                                        ("resting", .fog, .mono, 280, false)] {
                let styled = NoteWindowController(note: styledNote(color: color, font: font, width: width), store: store)
                styled.window?.appearance = NSAppearance(named: appearance)
                styled.setTitleBarVisible(hover, animated: false)
                try capture(styled.window!, to: out.appendingPathComponent("note-styled-\(suffix)-\(name).png"))
            }
        }

        // Archive with a few notes and an active search.
        var first = sampleNote()
        first.archivedAt = Date()
        store.save(first)
        store.save(Note(version1: Note(text: "Wifi password\nguest network: lakehouse-2024", archivedAt: Date().addingTimeInterval(-86_400))))
        store.save(Note(version1: Note(text: "Book list #reading\n• The Overstory\n• Piranesi\n[x] Return library books",
                        archivedAt: Date().addingTimeInterval(-9 * 86_400))))
        let notes = NotesController(store: store)
        for (name, appearance) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
            let archive = AllNotesWindowController(store: store, notes: notes)
            archive.setSection(.archive)
            archive.window?.appearance = NSAppearance(named: appearance)
            try capture(archive.window!, to: out.appendingPathComponent("archive-\(name).png"))
        }
        print("Snapshots written to \(out.path)")
    }

    /// `swift run SticklerChecks live <dir>` puts real windows on screen (without activating
    /// the app) and captures each one by window ID, so the result includes real window chrome.
    static func runLive(directory: String) throws {
        let out = URL(fileURLWithPath: directory, isDirectory: true)
        try FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
        let storeDir = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-live-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: storeDir) }
        NSApp.setActivationPolicy(.accessory)
        let store = NoteStore(directory: storeDir)
        store.load()
        var first = sampleNote()
        first.archivedAt = Date()
        store.save(first)
        store.save(Note(version1: Note(text: "Wifi password\nguest network: lakehouse-2024", archivedAt: Date().addingTimeInterval(-86_400))))
        store.save(Note(version1: Note(text: "Book list\n• The Overstory\n• Piranesi\n[x] Return library books",
                        archivedAt: Date().addingTimeInterval(-9 * 86_400))))
        let notes = NotesController(store: store)

        let archive = AllNotesWindowController(store: store, notes: notes)
        archive.setSection(.archive)
        archive.window?.orderFront(nil)

        let hovered = NoteWindowController(note: sampleNote(), store: store)
        hovered.window?.orderFront(nil)
        hovered.setTitleBarVisible(true, animated: false)

        let settings = SettingsWindowController.shared
        settings.window?.orderFront(nil)

        // `live <dir> focused` activates the app and focuses the archive, whose toolbar and
        // sidebar only show their real look in the key window.
        if CommandLine.arguments.dropFirst(3).first == "focused" {
            NSApp.setActivationPolicy(.regular)
            NSApp.activate(ignoringOtherApps: true)
            archive.window?.makeKeyAndOrderFront(nil)
        }
        RunLoop.main.run(until: Date().addingTimeInterval(1.5))
        let searching = AllNotesWindowController(store: store, notes: notes)
        searching.setSection(.archive)
        searching.window?.orderFront(nil)
        let field = NSSearchField()
        field.stringValue = "list"
        searching.searchChanged(field)
        archive.window?.makeKeyAndOrderFront(nil)
        RunLoop.main.run(until: Date().addingTimeInterval(1.0))

        func shoot(_ name: String, _ window: NSWindow?) throws {
            guard let window else { return }
            let task = Process()
            task.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
            task.arguments = ["-x", "-l", String(window.windowNumber), out.appendingPathComponent("\(name).png").path]
            try task.run()
            task.waitUntilExit()
        }
        for (name, window) in [("live-archive", archive.window), ("live-archive-search", searching.window),
                               ("live-note-hover", hovered.window), ("live-settings", settings.window)] {
            try shoot(name, window)
        }
        settings.show(tab: "Widgets")
        RunLoop.main.run(until: Date().addingTimeInterval(1.0))
        try shoot("live-settings-widgets", settings.window)
        NoteSizeWindowController.shared.show(over: settings.window)
        RunLoop.main.run(until: Date().addingTimeInterval(0.8))
        try shoot("live-note-size", NoteSizeWindowController.shared.window)
        print("Live captures written to \(out.path)")
    }

    static func capture(_ window: NSWindow, to url: URL) throws {
        window.layoutIfNeeded()
        window.displayIfNeeded()
        guard let view = window.contentView?.superview,
              let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        try rep.representation(using: .png, properties: [:])?.write(to: url)
    }
}

extension NSView {
    func firstDescendant<T: NSView>(of type: T.Type) -> T? {
        for sub in subviews {
            if let match = sub as? T ?? sub.firstDescendant(of: type) { return match }
        }
        return nil
    }
}

/// Titles for the links in the snapshots: "Books # Reading", and nothing for any other heading.
final class SnapshotNoteLinks: NoteLinkProvider {
    func makeNote(from content: Note) {}
    func linkTitle(for target: NoteLinkTarget) -> LinkTitle? {
        target.fragment == "hreading" ? LinkTitle(note: "Books", heading: "Reading") : nil
    }
    func open(_ target: NoteLinkTarget) -> Bool { false }
    func linkableNotes() -> [LinkableNote] { [] }
    func anchor(for heading: NoteHeading, inNote id: UUID) -> String? { nil }
}
