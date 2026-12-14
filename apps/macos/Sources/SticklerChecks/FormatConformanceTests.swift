import Foundation
@testable import SticklerCore
import SticklerRust
@testable import SticklerKit

/// The shared note fixtures in `format/fixtures/notes`, which every Stickler app checks: each
/// `<name>.json` loads, saves back as the same bytes (or as `<name>.saved.json`, for old files
/// the format has moved on from), and exports as `<name>.expected.md`.
@MainActor
enum FormatConformanceTests {
    /// `apps/macos/Sources/SticklerChecks/` → `format/fixtures/notes/`.
    static let directory = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .appendingPathComponent("../../../../format/fixtures/notes").standardized

    static var fixtures: [URL] {
        let files = (try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)) ?? []
        return files.filter { $0.pathExtension == "json" && !$0.lastPathComponent.hasSuffix(".saved.json") }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
    }

    static func sibling(_ url: URL, _ suffix: String) -> URL {
        url.deletingPathExtension().appendingPathExtension(suffix)
    }

    /// The Markdown export as the fixtures expect it: stamps in UTC, in the default ISO format.
    static func markdown(_ note: Note) -> String {
        let zone = NSTimeZone.default
        let format = Settings.shared.stampFormat
        NSTimeZone.default = TimeZone(identifier: "UTC")!
        Settings.shared.stampFormat = .iso
        defer { NSTimeZone.default = zone; Settings.shared.stampFormat = format }
        return NoteDocument.markdown(for: note)
    }

    static func everyFixtureLoadsSavesAndExports() throws {
        expect(fixtures.count >= 5)
        for url in fixtures {
            let name = url.lastPathComponent
            guard let note = (try? Data(contentsOf: url)).flatMap(NoteStore.note(fromFile:)) else {
                failures.append("\(currentCheck) — \(name) doesn't load")
                continue
            }
            let saved = FileManager.default.fileExists(atPath: sibling(url, "saved.json").path) ? sibling(url, "saved.json") : url
            if try NoteStore.file(for: note) != Data(contentsOf: saved) {
                failures.append("\(currentCheck) — \(name) doesn't save back as \(saved.lastPathComponent) (`swift run SticklerChecks fixtures` shows how)")
            }
            let md = sibling(url, "expected.md")
            if FileManager.default.fileExists(atPath: md.path), try markdown(note) != String(contentsOf: md, encoding: .utf8) {
                failures.append("\(currentCheck) — \(name) doesn't export as \(md.lastPathComponent)")
            }
        }
    }

    /// Keys a newer app wrote survive editing the note here, on the note and on everything in it.
    static func unknownKeysSurviveEditing() throws {
        let note = try NoteStore.decoder.decode(Note.self, from: Data(contentsOf: directory.appendingPathComponent("unknown.json")))
        expect(!note.extras.values.isEmpty)
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(note))
        e.select(0)
        e.type("Hi ")
        var edited = note
        edited.takeContent(from: e.view)
        // The editor saves widgets in the order they're in the text.
        let widgets = note.widgets.sorted { $0.location < $1.location }
        expect(edited.text.hasPrefix("Hi Future"))
        expect(edited.extras == note.extras)
        expect(edited.links.map(\.location) == note.links.map { $0.location + 3 })
        expect(edited.links.map(\.extras) == note.links.map(\.extras))
        expect(edited.images.map(\.extras) == note.images.map(\.extras))
        expect(edited.stamps.map(\.extras) == note.stamps.map(\.extras))
        expect(edited.widgets.map(\.extras) == widgets.map(\.extras))
        expect(edited.widgets.filter { !$0.extras.values.isEmpty }.count == 1)
        // A numbered item's unknown keys are in its line's styles entry, so read back with its options.
        expect(edited.styles.compactMap { $0.extras.values["futureNumlist"] } == [.int(1)])
        // And on the smaller pieces: widget options, a numbered list's format, an anchor, a Done
        // header and crops.
        expect(edited.widgets.map { $0.sum?.extras } == widgets.map { $0.sum?.extras })
        expect(edited.widgets.map { $0.count?.extras } == widgets.map { $0.count?.extras })
        expect(edited.widgets.map { $0.numlist?.extras } == widgets.map { $0.numlist?.extras })
        expect(edited.widgets.map { $0.numlist?.format?.extras } == widgets.map { $0.numlist?.format?.extras })
        expect(edited.widgets.compactMap { $0.sum?.extras.values["round"] } == [.int(2)])
        expect(edited.anchors.map(\.extras) == note.anchors.map(\.extras) && edited.anchors.count == 1)
        expect(edited.checklist.map(\.extras) == note.checklist.map(\.extras) && edited.checklist.count == 1)
        expect(edited.images.first?.crop?.extras.values["unit"] == .string("fraction"))
        expect(edited.images.first?.crop == note.images.first?.crop)
        let table = try require(edited.tables.first), original = try require(note.tables.first)
        expect(table.extras == original.extras && !table.extras.values.isEmpty)
        expect(table.content == original.content)
        // A cell's own row and column aren't kept as unknown keys of what's in it.
        expect(table.content.allImages.first?.extras.values.keys.sorted() == ["caption"])
        expect(table.content.links[0][1].first?.extras.values.keys.sorted() == ["visited"])
        expect(table.content.widgets[1][1].first?.paste?.extras.values.keys.sorted() == ["clearFirst"])
        expect(table.content.allImages.first?.crop?.extras.values["unit"] == .string("fraction"))
    }

    /// formatVersion 2's line styles survive editing: a style this version doesn't know, unknown keys on a known one, and
    /// a smart checklist item's id all come back on their lines.
    static func lineStylesSurviveEditing() throws {
        let url = directory.appendingPathComponent("styles.json")
        let note = try NoteStore.decoder.decode(Note.self, from: Data(contentsOf: url))
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(note))
        e.select(0)
        e.type("My ")
        var edited = note
        edited.takeContent(from: e.view)
        func styles(_ n: Note) throws -> JSONValue {
            guard case .object(let o) = try JSONDecoder().decode(JSONValue.self, from: NoteStore.encoder.encode(n)) else { return .null }
            return o["styles"] ?? .null
        }
        expect(edited.text.hasPrefix("My Styles"))
        let before = try styles(note), after = try styles(edited)
        expect(after == before)
        expect(edited.styles.contains { !LineStyle.known.contains($0.style) })
    }

    /// A widget of a kind this version doesn't know shows as "Unknown Widget: <its name>", is
    /// saved back exactly as it was after the note is edited, and can still be deleted.
    static func unknownWidgetsAreKept() throws {
        let url = directory.appendingPathComponent("unknown-widget.json")
        let note = try NoteStore.decoder.decode(Note.self, from: Data(contentsOf: url))
        expect(note.widgets.map(\.kind) == [.sum, .unknown])
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(note))
        let graphAt = note.widgets[1].location
        let chip = try require(e.view.textStorage?.attribute(.attachment, at: graphAt, effectiveRange: nil) as? WidgetAttachment)
        expect(WidgetCell(block: chip.block).label(.systemFont(ofSize: 14)).string == "Unknown Widget: graph")
        // Edited, the note saves the widget (and the one in the table) back as it was.
        e.select((e.text as NSString).length)
        e.type("!")
        var edited = note
        edited.takeContent(from: e.view)
        expect(edited.text.hasSuffix("after!"))
        let saved = String(decoding: try NoteStore.file(for: edited), as: UTF8.self)
        let original = try String(contentsOf: url, encoding: .utf8)
        expect(saved == original.replacingOccurrences(of: "after\",", with: "after!\","))
        // Deleted like any other chip.
        e.select(graphAt, 1)
        e.event { e.view.delete(nil) }
        edited.takeContent(from: e.view)
        expect(edited.widgets.map(\.kind) == [.sum])
        // It can't be typed: `:unknown` is just text.
        expect(NoteWidget.parse(":unknown") == nil)
    }

    /// A file whose objects aren't as Stickler writes them is read by the Rust core (`readNoteFile`) as the Mac's own
    /// decoder reads it: the same bytes come back from either. (One the Mac's decoder can't read at all is dropped by the
    /// core on its own, where the Mac drops its whole list, so none is here.)
    static func messyObjectsAreReadAsTheMacReadsThem() throws {
        let messy = #"""
        {"id": "0d0b8e1a-6a54-4b5e-9a39-2a1f6d7c9e02", "formatVersion": 2, "text": "x\n\uFFFC\nend", "tags": [{"location": 0, "name": "t", "odd": 1}],
         "links": [{"location": 0, "url": "https://a.example", "title": "A", "icon": null}],
         "stamps": [{"location": 0, "kind": "today", "date": "2026-01-01T05:00:00-05:00"}],
         "checklist": [{"location": 2, "kind": "done", "id": null}],
         "tables": [{"location": 2, "future": true,
           "cells": [["a\uFFFCb", "\uFFFC"], ["\uFFFC"]],
           "formatting": [[{"bold": [[0, 9]], "italic": []}, {}], [{"italic": [[0, 1]]}]],
           "images": [{"row": 5, "column": 0, "file": "gone.png"}, {"row": 1, "column": 0, "file": "i.png", "background": "purple", "kept": 2}],
           "links": [{"row": 0, "column": 0, "location": 1, "url": "https://b.example", "title": "B"},
                     {"row": 0, "column": 0, "location": 0, "url": "https://c.example", "title": "Not on a U+FFFC"},
                     {"row": 3, "column": 0, "location": 0, "url": "https://d.example", "title": "No such cell"}],
           "widgets": [{"row": 1, "column": 0, "location": 0, "kind": "paste", "direction": "down"},
                       {"row": 0, "column": 1, "location": 0, "kind": "sum", "direction": "up"},
                       {"row": 1, "column": 1, "location": 0, "kind": "paste", "direction": "down"}],
           "stamps": [{"row": 0, "column": 0, "location": 1, "kind": "now", "date": "2026-12-14T10:00:00Z"},
                      {"row": 0, "column": 1, "location": 0, "kind": "now", "date": "2026-12-14T10:00:00+02:00"}],
           "columnWidths": [100, null, 50], "rowHeights": [null], "frozenRows": 9, "frozenColumns": -1}]}
        """#
        let swift = String(decoding: try NoteStore.file(for: NoteStore.decoder.decode(Note.self, from: Data(messy.utf8))), as: UTF8.self)
        let core = try writeNoteFile(note: try require(readNoteFile(file: messy)))
        expect(swift == core)
        if swift != core { print(swift, core, separator: "\n---\n") }
    }

    /// `swift run SticklerChecks fixtures`: writes what the Mac saves each fixture as (to
    /// `<name>.json`, or `<name>.saved.json` where there is one) and its Markdown export.
    /// Review the diff: a change to a `.json` means the Mac didn't keep something.
    static func regenerate() throws {
        for url in fixtures {
            let note = try require(NoteStore.note(fromFile: Data(contentsOf: url)))
            let saved = FileManager.default.fileExists(atPath: sibling(url, "saved.json").path) ? sibling(url, "saved.json") : url
            try NoteStore.file(for: note).write(to: saved)
            try markdown(note).write(to: sibling(url, "expected.md"), atomically: true, encoding: .utf8)
            print("▸ \(url.lastPathComponent)")
        }
    }
}

@MainActor
let conformanceChecks: [(String, () throws -> Void)] = [
    ("FormatConformanceTests.everyFixtureLoadsSavesAndExports", { try FormatConformanceTests.everyFixtureLoadsSavesAndExports() }),
    ("FormatConformanceTests.unknownKeysSurviveEditing", { try FormatConformanceTests.unknownKeysSurviveEditing() }),
    ("FormatConformanceTests.lineStylesSurviveEditing", { try FormatConformanceTests.lineStylesSurviveEditing() }),
    ("FormatConformanceTests.unknownWidgetsAreKept", { try FormatConformanceTests.unknownWidgetsAreKept() }),
    ("FormatConformanceTests.messyObjectsAreReadAsTheMacReadsThem", { try FormatConformanceTests.messyObjectsAreReadAsTheMacReadsThem() }),
]
