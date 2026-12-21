import AppKit
@testable import GobyCore
@testable import GobyKit

/// Reader Layout: lines keep to a column in a wide note; images and tables can be wider.
@MainActor
struct ReaderLayoutTests {
    private let length: CGFloat = 500

    private func wide(_ e: Editor, width: CGFloat = 1200) {
        e.view.setFrameSize(NSSize(width: width, height: 400))
        e.view.readerLineLength = length
        e.view.layoutManager!.ensureLayout(for: e.view.textContainer!)
    }

    private func line(_ e: Editor, at index: Int) -> NSRect {
        e.view.noteLayoutManager.lineFragmentRect(forGlyphAt: e.view.noteLayoutManager.glyphIndexForCharacter(at: index), effectiveRange: nil)
    }

    func linesKeepToTheColumn() {
        let e = Editor()
        e.load(String(repeating: "word ", count: 400))
        wide(e)
        let container = e.view.textContainer!.size.width
        let first = line(e, at: 0)
        expect(first.width == length)
        expect(abs(first.midX - container / 2) <= 1)
        // Narrower than the line length: lines fill the note.
        e.view.setFrameSize(NSSize(width: 400, height: 400))
        e.view.layoutManager!.ensureLayout(for: e.view.textContainer!)
        expect(line(e, at: 0).width == e.view.textContainer!.size.width)
        // Off: lines fill the note.
        wide(e)
        e.view.readerLineLength = nil
        e.view.layoutManager!.ensureLayout(for: e.view.textContainer!)
        expect(line(e, at: 0).width == e.view.textContainer!.size.width)
    }

    func imagesWiderThanTheColumnAreCentred() {
        let e = Editor()
        let block = ImageBlock(file: "missing.png", maxWidth: 200, alignment: .left)
        let s = NSMutableAttributedString(string: "text\n")
        s.append(ImageAttachment.string(for: block))
        s.append(NSAttributedString(string: "\nmore"))
        e.view.setContent(s)
        wide(e)
        let image = 5
        let column = line(e, at: 0)
        // Narrower than the column: at the column's left, with the text.
        var shown = block.imageRect(inCell: e.view.rect(forCharacterAt: image))
        expect(abs(shown.minX - (column.minX + e.view.textContainerOrigin.x + ImageBlock.padX)) <= 1)
        // Wider: centred in the note.
        block.maxWidth = 800
        e.view.relayoutImage(at: image)
        e.view.layoutManager!.ensureLayout(for: e.view.textContainer!)
        shown = block.imageRect(inCell: e.view.rect(forCharacterAt: image))
        expect(shown.width == 800)
        expect(abs(shown.midX - e.view.bounds.width / 2) <= 1)
        // Filling the width fills the column.
        expect(e.view.fillWidth == ImageBlock.contentWidth(inCellWidth: length))
        block.maxWidth = e.view.fillWidth
        expect(e.view.imageFillsWidth(block))
        e.view.relayoutImage(at: image)
        e.view.layoutManager!.ensureLayout(for: e.view.textContainer!)
        expect(abs(e.view.rect(forCharacterAt: image).width - length) <= 1)
    }

    func tablesWiderThanTheColumnAreCentred() {
        let e = Editor()
        e.loadWithTable("text\n@table\nmore", cells: [["a", "b"]])
        wide(e)
        e.view.positionTables()
        let textLeft = line(e, at: 0).minX + e.view.textContainerOrigin.x
        expect(abs((e.table?.contentX ?? 0) - textLeft) <= 1)
        e.loadWithTable("text\n@table\nmore", cells: [Array(repeating: String(repeating: "wide ", count: 4), count: 12)]) { content in
            content.columnWidths = Array(repeating: 100, count: 12)
        }
        wide(e)
        e.view.positionTables()
        guard let table = e.table else { return expect(false) }
        let width = table.layout.size.width
        if width < e.view.bounds.width {
            expect(abs(table.contentX + width / 2 - e.view.bounds.width / 2) <= 1)
        }
    }

    func contentsShowInAWideMargin() {
        let e = Editor()
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 1200, height: 400))
        scroll.documentView = e.view
        e.load("# One\ntext\n## Two\ntext")
        wide(e)
        e.view.readerContents.update()
        expect(!e.view.readerContents.isHidden)
        expect(e.view.readerContents.superview === scroll)
        expect(e.view.readerContents.frame.maxX < line(e, at: 0).minX + e.view.textContainerOrigin.x)
        // A hand over a heading's row, not beside the list.
        let contents = e.view.readerContents
        let firstRow = contents.convert(NSPoint(x: 30, y: contents.isFlipped ? 10 : contents.bounds.height - 10), to: e.view)
        expect(e.view.readerContents.isOverRow(firstRow))
        expect(!e.view.readerContents.isOverRow(NSPoint(x: line(e, at: 0).midX, y: firstRow.y)))
        // The current heading is the one the middle of the note is under.
        expect(contents.current == 1)  // a short note: its middle is under Two
        e.load("# One\n" + String(repeating: "text\n", count: 80) + "## Two\n" + String(repeating: "text\n", count: 80))
        e.view.layoutManager!.ensureLayout(for: e.view.textContainer!)
        e.view.sizeToFit()
        e.view.scroll(NSPoint(x: 0, y: 0))
        contents.updateCurrent()
        expect(contents.current == 0)
        let two = (e.text as NSString).range(of: "## Two").location
        e.view.scroll(NSPoint(x: 0, y: e.view.rect(forCharacterAt: two).minY - 100))
        contents.updateCurrent()
        expect(contents.current == 1)
        // Hidden for this note (its ⋯ menu, or Settings for every note).
        e.view.readerContentsHidden = true
        expect(contents.isHidden)
        e.view.readerContentsHidden = false
        expect(!contents.isHidden)
        // Not enough room: hidden.
        e.view.setFrameSize(NSSize(width: 700, height: 400))
        expect(e.view.readerContents.isHidden)
    }
}

extension ReaderLayoutTests {
    func newImagesStartNoWiderThanTheColumn() {
        let file = ImageStore.shared.add(ImageTests.png(width: 1600, height: 100), type: .png)!
        let big = ImageBlock(file: file)
        big.setStartingWidth(lineLength: 500)
        expect(big.maxWidth == ImageBlock.contentWidth(inCellWidth: 500))
        big.setStartingWidth(lineLength: nil)
        expect(big.maxWidth == big.naturalSize.width.rounded())
        let small = ImageBlock(file: ImageStore.shared.add(ImageTests.png(width: 40, height: 40), type: .png)!)
        small.setStartingWidth(lineLength: 500)
        expect(small.maxWidth == small.naturalSize.width.rounded())
    }
}

@MainActor
let readerLayoutChecks: [(String, () throws -> Void)] = [
    ("ReaderLayoutTests.linesKeepToTheColumn", { ReaderLayoutTests().linesKeepToTheColumn() }),
    ("ReaderLayoutTests.imagesWiderThanTheColumnAreCentred", { ReaderLayoutTests().imagesWiderThanTheColumnAreCentred() }),
    ("ReaderLayoutTests.tablesWiderThanTheColumnAreCentred", { ReaderLayoutTests().tablesWiderThanTheColumnAreCentred() }),
    ("ReaderLayoutTests.contentsShowInAWideMargin", { ReaderLayoutTests().contentsShowInAWideMargin() }),
    ("ReaderLayoutTests.newImagesStartNoWiderThanTheColumn", { ReaderLayoutTests().newImagesStartNoWiderThanTheColumn() }),
]
