import AppKit
import PDFKit
import UniformTypeIdentifiers
@testable import SticklerCore
@testable import SticklerKit

/// Exporting notes as Markdown files, and ⌘S.
@MainActor
struct ExportTests {
    func markdownSpellsOutTheNote() {
        let text = "# Groceries\n• eggs and milk\n[x] bread\n\tplain `code` here\n\u{FFFC}\n:after"
        let link = NoteLink(location: (text as NSString).range(of: "\u{FFFC}").location, url: "https://example.com", title: "Example")
        // "eggs" bold, "and milk" bold-italic, "bread" italic.
        let ns = text as NSString
        let eggs = ns.range(of: "eggs and milk")
        let andMilk = ns.range(of: "and milk")
        let note = Note(version1: Note(text: text, bold: [Span(eggs)], italic: [Span(andMilk), Span(ns.range(of: "bread"))], links: [link]))
        let md = NoteDocument.markdown(for: note)
        expect(md == "# Groceries\n- **eggs *and milk***\n- [x] *bread*\n\tplain `code` here\n[Example](https://example.com)\n:after\n")
    }

    func emphasisKeepsSpacesOutsideTheMarks() {
        let text = "a bold word here"
        let ns = text as NSString
        // " bold " with its spaces, as a double-click and drag might select it.
        let note = Note(version1: Note(text: text, bold: [Span(ns.range(of: " bold word "))]))
        expect(NoteDocument.markdown(for: note) == "a **bold word** here\n")
        let whole = Note(version1: Note(text: "one\ntwo", italic: [Span(0, 7)]))
        expect(NoteDocument.markdown(for: whole) == "*one*\n*two*\n")
    }

    func exportedTablesAndWidgetsAreText() {
        let text = "\u{FFFC}\n\u{FFFC}\nend"
        let note = Note(version1: Note(text: text, widgets: [NoteWidget(location: 0, kind: .sum)],
                        tables: [NoteTable(location: 2, content: TableContent(cells: [["a", "b"], ["1", "2"]]))]))
        expect(NoteDocument.markdown(for: note) == ":sum\n| a | b |\n| --- | --- |\n| 1 | 2 |\nend\n")
    }

    func fileNamesComeFromTitlesWithoutClashing() {
        let a = Note(version1: Note(text: "Shopping\nmilk")), b = Note(version1: Note(text: "Shopping\neggs")), c = Note(version1: Note(text: ""))
        let d = Note(version1: Note(text: "a/b: c")), e = Note(version1: Note(text: "x", customTitle: "Plans"))
        let names = NoteExport.fileNames(for: [a, b, c, d, e], ext: "md", existing: ["plans.md", "Plans 1.md"])
        expect(names == ["Shopping.md", "Shopping 1.md", "\(c.id.uuidString).md", "a-b- c.md", "Plans 2.md"])
        expect(NoteExport.fileNames(for: [a], ext: "", existing: []) == ["Shopping"])
    }

    func writesEveryNoteIntoAFolder() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-export-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        try "old".write(to: directory.appendingPathComponent("Todo.txt"), atomically: true, encoding: .utf8)
        let written = try require(waitFor { done in
            NoteExport.write([Note(version1: Note(text: "Todo\n[ ] call")), Note(version1: Note(text: "Todo\n[x] done"))], to: directory, ext: "txt") { done(try? $0.get()) }
        })
        expect(written.map(\.lastPathComponent) == ["Todo 1.txt", "Todo 2.txt"])
        expect((try? String(contentsOf: written[0], encoding: .utf8)) == "Todo\n- [ ] call\n")
        expect((try? String(contentsOf: directory.appendingPathComponent("Todo.txt"), encoding: .utf8)) == "old")
    }

    func formatPickerOffersOtherExtensions() {
        let format = ExportFormatView()
        expect(format.fileExtension == "md")
        format.select("txt")
        expect(format.fileExtension == "txt")
        format.select(".text")
        expect(format.fileExtension == "text")
        expect(format.stylesheetButton.isHidden)
    }

    // MARK: HTML and PDF

    /// Waits (running the main loop) for `start` to hand back a value, for up to `timeout` seconds.
    private func waitFor<T>(timeout: TimeInterval = 30, _ start: (@escaping (T?) -> Void) -> Void) -> T? {
        var result: T?
        var finished = false
        start { result = $0; finished = true }
        let deadline = Date().addingTimeInterval(timeout)
        while !finished, Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) }
        return result
    }

    private func pdf(_ note: Note, css: String = "") -> PDFDocument? {
        let data: Data? = waitFor { done in
            NotePDF.data(for: note, stylesheets: [ExportStyles.base, ExportStyles.defaultUserCSS + css]) { done(try? $0.get()) }
        }
        return data.flatMap(PDFDocument.init(data:))
    }

    func htmlSaysWhatEachPartIs() {
        let text = "# Groceries\n• eggs\n\t[x] milk\n\t[ ] bread\n> said\n\t> nested\nplain <b>&\n```swift\nlet a = 1 < 2\n```\n\u{FFFC}\n## Notes\nsee \u{FFFC} and https://example.com #todo"
        let ns = text as NSString
        let hr = ns.range(of: "\u{FFFC}").location
        let chip = ns.range(of: "\u{FFFC}", options: .backwards).location
        let note = Note(taggedVersion1: Note(text: text, bold: [Span(ns.range(of: "eggs"))], strikethrough: [Span(ns.range(of: "milk"))],
                        highlights: [Highlight(ns.range(of: "said").location, 4, .green)],
                        links: [NoteLink(location: chip, url: "https://apple.com", title: "Apple")],
                        widgets: [NoteWidget(location: hr, kind: .hr)]))
        let html = NoteHTML.body(for: note)
        expect(html.contains("<h1 id=\"groceries\">Groceries</h1>"))
        expect(html.contains("<ul class=\"list\">\n<li class=\"bullet\"><strong>eggs</strong>\n<ul class=\"list\">\n<li class=\"task checked\">"))
        expect(html.contains("<span class=\"task-text\"><s>milk</s></span>"))
        expect(html.contains("<li class=\"task\"><span class=\"checkbox\" aria-hidden=\"true\"></span><span class=\"task-text\">bread</span>"))
        expect(html.contains("<blockquote>\n<p><mark class=\"green\">said</mark></p>\n<blockquote>\n<p>nested</p>\n</blockquote>\n</blockquote>"))
        expect(html.contains("<p>plain &lt;b&gt;&amp;</p>"))
        expect(html.contains("<pre class=\"code-block\" data-language=\"swift\"><code class=\"language-swift\">let a = 1 &lt; 2</code></pre>"))
        expect(html.contains("<hr>"))
        expect(html.contains("<h2 id=\"notes\">Notes</h2>"))
        expect(html.contains("<a class=\"link chip web\" href=\"https://apple.com\">Apple</a>"))
        expect(html.contains("<a class=\"link url\" href=\"https://example.com\">https://example.com</a>"))
        expect(html.contains("<span class=\"tag\">#todo</span>"))
    }

    func htmlNumbersListsAndShowsWidgetsAndTables() {
        let text = "\u{FFFC}\u{2002}one\n\u{FFFC}\u{2002}two\n\t\u{FFFC}\u{2002}inner\n3\n4\n\u{FFFC}\n\u{FFFC}\n`x` done"
        let ns = text as NSString
        var marks: [Int] = []
        var search = NSRange(location: 0, length: ns.length)
        while true {
            let r = ns.range(of: "\u{FFFC}", range: search)
            if r.location == NSNotFound { break }
            marks.append(r.location)
            search = NSRange(location: NSMaxRange(r), length: ns.length - NSMaxRange(r))
        }
        let note = Note(version1: Note(text: text,
                        widgets: marks[0..<3].map { NoteWidget(location: $0, kind: .numlist) } + [NoteWidget(location: marks[3], kind: .sum, direction: .up)],
                        tables: [NoteTable(location: marks[4], content: TableContent(cells: [["a", "b"], ["1", "2"]],
                                                                                      formatting: [[CellFormatting(), CellFormatting()], [CellFormatting(), CellFormatting(["bold": [Span(0, 1)]])]]))]))
        let html = NoteHTML.body(for: note)
        expect(html.contains("<ol class=\"list numbered\">\n<li class=\"numbered-item\" value=\"1\"><span class=\"marker\">1.</span><span class=\"item-text\">one</span></li>"))
        expect(html.contains("<li class=\"numbered-item\" value=\"2\"><span class=\"marker\">2.</span><span class=\"item-text\">two</span>\n<ol class=\"list numbered\">\n<li class=\"numbered-item\" value=\"1\"><span class=\"marker\">a.</span>"))
        expect(html.contains("<div class=\"widget sum\" data-direction=\"up\"><span class=\"label\">Sum</span> <span class=\"value\">7</span></div>"))
        expect(html.contains("<table class=\"table\">\n<thead>\n<tr><th>a</th><th>b</th></tr>\n</thead>\n<tbody>\n<tr><td>1</td><td><strong>2</strong></td></tr>"))
        expect(html.contains("<p><code>x</code> done</p>"))
    }

    func htmlDocumentEmbedsTheStylesheets() {
        let html = NoteHTML.document(for: Note(version1: Note(text: "Hi", color: .mint, font: .serif)), stylesheets: ["/* one */", "/* two */ </style>"])
        expect(html.hasPrefix("<!DOCTYPE html>"))
        expect(html.contains("<style id=\"stickler\">\n/* one */\n</style>"))
        expect(html.contains("<style id=\"user-1\">\n/* two */ <\\/style>\n</style>"))
        expect(html.contains("<title>Hi</title>"))
        expect(html.contains("<article class=\"note\" data-color=\"mint\" data-font=\"serif\">"))
    }

    func stylesheetIsMadeWithTheDefaultsOnce() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-css-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("nested/stickler-pdf.css")
        expect(ExportStyles.userCSS(at: url) == ExportStyles.defaultUserCSS)
        expect(FileManager.default.fileExists(atPath: url.path))
        try "/* mine */".write(to: url, atomically: true, encoding: .utf8)
        try ExportStyles.ensureStylesheet(at: url)
        expect(ExportStyles.userCSS(at: url) == "/* mine */")
    }

    func stylesheetPathIsASetting() {
        let defaults = UserDefaults(suiteName: "stickler-checks-\(UUID().uuidString)")!
        let settings = Settings(defaults: defaults)
        expect(settings.pdfStylesheetPath == "~/.stickler/stickler-pdf.css")
        settings.pdfStylesheetPath = "~/Styles/notes.css"
        expect(settings.pdfStylesheetPath == "~/Styles/notes.css")
        settings.pdfStylesheetPath = "  "
        expect(settings.pdfStylesheetPath == "~/.stickler/stickler-pdf.css")
    }

    func paperSizesFromTheStylesheet() {
        let us = Locale(identifier: "en_US"), uk = Locale(identifier: "en_GB")
        expect(ExportStyles.paperSize(" auto", locale: us) == ExportStyles.letter)
        expect(ExportStyles.paperSize("", locale: uk) == ExportStyles.a4)
        expect(ExportStyles.paperSize("A4", locale: us) == ExportStyles.a4)
        expect(ExportStyles.paperSize("letter landscape", locale: uk) == NSSize(width: 792, height: 612))
        expect(ExportStyles.paperSize("6in 9in", locale: us) == NSSize(width: 432, height: 648))
        expect(ExportStyles.paperSize("landscape", locale: uk) == NSSize(width: ExportStyles.a4.height, height: ExportStyles.a4.width))
        expect(ExportStyles.paperSize("nonsense", locale: uk) == ExportStyles.a4)
    }

    func formatPickerOffersPDFAndHTMLWithTheirStylesheet() {
        let format = ExportFormatView()
        format.select("pdf")
        expect(format.fileExtension == "pdf" && !format.stylesheetButton.isHidden)
        format.select("html")
        expect(format.fileExtension == "html" && !format.stylesheetButton.isHidden)
        format.select("md")
        expect(format.stylesheetButton.isHidden)
    }

    func pdfHasPagesLinksAndThePaperAsked() throws {
        let lines = (1...120).map { "Line \($0) of a long note, long enough to wrap onto a second line on the page." }
        let text = "# Title\nVisit https://example.com today\n" + lines.joined(separator: "\n")
        let doc = try require(pdf(Note(version1: Note(text: text)), css: ":root { --paper-size: a5; }"))
        expect(doc.pageCount > 2)
        let first = try require(doc.page(at: 0))
        let box = first.bounds(for: .mediaBox)
        expect(abs(box.width - 419.53) < 1 && abs(box.height - 595.28) < 1)
        expect(first.string?.contains("Title") == true)
        expect(first.annotations.contains { $0.url?.absoluteString.hasPrefix("https://example.com") == true })
        expect(doc.string?.contains("Line 120 of a long note") == true)
    }

    func imagesAreEmbedded() throws {
        let rep = try require(NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 40, pixelsHigh: 20, bitsPerSample: 8, samplesPerPixel: 4,
                                               hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
        let png = try require(rep.representation(using: .png, properties: [:]))
        let file = try require(ImageStore.shared.add(png, type: .png))
        let note = Note(version1: Note(text: "Photo\n\u{FFFC}\nafter", images: [NoteImage(location: 6, file: file, maxWidth: 120, alignment: .center)]))
        let html = NoteHTML.body(for: note)
        expect(html.contains("<figure class=\"image center\" style=\"--max-width: 120px;\"><img alt=\"\" width=\"40\" height=\"20\" src=\"data:image/png;base64,\(png.base64EncodedString())\"></figure>"))
        // Cropped, it's the part shown.
        let cropped = Note(version1: Note(text: "\u{FFFC}", images: [NoteImage(location: 0, file: file, crop: NoteImage.Crop(x: 0, y: 0, width: 0.5, height: 1))]))
        expect(NoteHTML.body(for: cropped).contains("width=\"20\" height=\"20\" src=\"data:image/png;base64,"))
        let doc = try require(pdf(note))
        expect(doc.string?.contains("after") == true)
    }

    func exportedFilesAreHTMLAndPDF() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-export-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let notes = [Note(version1: Note(text: "One\n• a")), Note(version1: Note(text: "Two"))]
        let pdfs = try require(waitFor { done in NoteExport.write(notes, to: directory, ext: "pdf") { done(try? $0.get()) } })
        expect(pdfs.map(\.lastPathComponent) == ["One.pdf", "Two.pdf"])
        expect(pdfs.allSatisfy { PDFDocument(url: $0)?.pageCount == 1 })
        let pages = try require(waitFor { done in NoteExport.write(notes, to: directory, ext: "html") { done(try? $0.get()) } })
        let page = try String(contentsOf: pages[0], encoding: .utf8)
        expect(page.hasPrefix("<!DOCTYPE html>") && page.contains("<li class=\"bullet\">a</li>") && page.contains("Stickler PDF stylesheet"))
    }

    func saveShowsAToastAndTheMoreMenuExports() {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-export-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let notes = NotesController(store: NoteStore(directory: directory))
        notes.store.load()
        let controller = notes.newNote()
        controller.textView.insertText("Hello", replacementRange: NSRange(location: NSNotFound, length: 0))
        controller.saveNote(nil)
        expect(controller.chrome.toast?.label.stringValue == "Stickler saves your notes automatically!")
        // It also writes the pending edit straight away.
        let fresh = NoteStore(directory: directory)
        fresh.load()
        expect(fresh.note(controller.note.id)?.text == "Hello")
        let titles = controller.moreMenu(hidden: []).items.map(\.title)
        expect(titles.contains("Export…") && titles.contains("Show in Finder"))
        controller.window?.close()
    }

    func deletingTheNoteIsForGood() {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-delete-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let notes = NotesController(store: NoteStore(directory: directory))
        notes.store.load()
        let controller = notes.newNote()
        controller.textView.insertText("Doomed", replacementRange: NSRange(location: NSNotFound, length: 0))
        controller.saveNote(nil)
        let id = controller.note.id
        expect(FileManager.default.fileExists(atPath: notes.store.fileURL(for: id).path))
        let titles = controller.moreMenu(hidden: []).items.map(\.title)
        expect(titles.suffix(2) == ["Archive", "Move to Trash"])
        let trashItem = controller.moreMenu(hidden: []).items.last
        expect(trashItem?.attributedTitle?.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? NSColor == .systemRed)
        // An edit still waiting to be saved mustn't bring it back.
        controller.textView.insertText("!", replacementRange: NSRange(location: NSNotFound, length: 0))
        notes.deletePermanently([id])
        RunLoop.current.run(until: Date().addingTimeInterval(1.5))
        expect(notes.store.note(id) == nil)
        expect(!FileManager.default.fileExists(atPath: notes.store.fileURL(for: id).path))
        expect(controller.window?.isVisible != true)
        let fresh = NoteStore(directory: directory)
        fresh.load()
        expect(fresh.note(id) == nil)
    }
}

@MainActor
let exportChecks: [(String, () throws -> Void)] = [
    ("ExportTests.markdownSpellsOutTheNote", { ExportTests().markdownSpellsOutTheNote() }),
    ("ExportTests.emphasisKeepsSpacesOutsideTheMarks", { ExportTests().emphasisKeepsSpacesOutsideTheMarks() }),
    ("ExportTests.exportedTablesAndWidgetsAreText", { ExportTests().exportedTablesAndWidgetsAreText() }),
    ("ExportTests.fileNamesComeFromTitlesWithoutClashing", { ExportTests().fileNamesComeFromTitlesWithoutClashing() }),
    ("ExportTests.writesEveryNoteIntoAFolder", { try ExportTests().writesEveryNoteIntoAFolder() }),
    ("ExportTests.formatPickerOffersOtherExtensions", { ExportTests().formatPickerOffersOtherExtensions() }),
    ("ExportTests.saveShowsAToastAndTheMoreMenuExports", { ExportTests().saveShowsAToastAndTheMoreMenuExports() }),
    ("ExportTests.deletingTheNoteIsForGood", { ExportTests().deletingTheNoteIsForGood() }),
    ("ExportTests.htmlSaysWhatEachPartIs", { ExportTests().htmlSaysWhatEachPartIs() }),
    ("ExportTests.htmlNumbersListsAndShowsWidgetsAndTables", { ExportTests().htmlNumbersListsAndShowsWidgetsAndTables() }),
    ("ExportTests.htmlDocumentEmbedsTheStylesheets", { ExportTests().htmlDocumentEmbedsTheStylesheets() }),
    ("ExportTests.stylesheetIsMadeWithTheDefaultsOnce", { try ExportTests().stylesheetIsMadeWithTheDefaultsOnce() }),
    ("ExportTests.stylesheetPathIsASetting", { ExportTests().stylesheetPathIsASetting() }),
    ("ExportTests.paperSizesFromTheStylesheet", { ExportTests().paperSizesFromTheStylesheet() }),
    ("ExportTests.formatPickerOffersPDFAndHTMLWithTheirStylesheet", { ExportTests().formatPickerOffersPDFAndHTMLWithTheirStylesheet() }),
    ("ExportTests.pdfHasPagesLinksAndThePaperAsked", { try ExportTests().pdfHasPagesLinksAndThePaperAsked() }),
    ("ExportTests.imagesAreEmbedded", { try ExportTests().imagesAreEmbedded() }),
    ("ExportTests.exportedFilesAreHTMLAndPDF", { try ExportTests().exportedFilesAreHTMLAndPDF() }),
]
