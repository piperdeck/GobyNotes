import Foundation
@testable import GobyKit

/// A Mac's data from before the rename to Goby carries over: settings, the notes folder and the PDF stylesheet.
let legacyMigrationChecks: [(String, () throws -> Void)] = [
    ("legacyMigration.movesStickler'sData", {
        let files = FileManager.default
        let home = files.temporaryDirectory.appendingPathComponent("goby-migration-\(UUID().uuidString)", isDirectory: true)
        defer { try? files.removeItem(at: home) }
        let suite = "goby-migration-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let oldNotes = home.appendingPathComponent("Library/Application Support/Stickler/Notes", isDirectory: true)
        try files.createDirectory(at: oldNotes, withIntermediateDirectories: true)
        try Data("{}".utf8).write(to: oldNotes.appendingPathComponent("a.json"))
        try files.createDirectory(at: home.appendingPathComponent(".stickler"), withIntermediateDirectories: true)
        try Data("p {}".utf8).write(to: home.appendingPathComponent(".stickler/stickler-pdf.css"))
        defaults.set("kept", forKey: "theme")

        LegacyMigration.run(home: home, defaults: defaults, legacyDefaults: ["fontSize": 15, "theme": "old"])
        expect(defaults.integer(forKey: "fontSize") == 15)
        expect(defaults.string(forKey: "theme") == "kept")  // never overwrites what Goby has
        expect(files.fileExists(atPath: home.appendingPathComponent("Library/Application Support/Goby/Notes/a.json").path))
        expect(!files.fileExists(atPath: oldNotes.path))
        expect(files.fileExists(atPath: home.appendingPathComponent(".goby/goby-pdf.css").path))
        expect(!files.fileExists(atPath: home.appendingPathComponent(".stickler").path))

        // Once only: settings changed since aren't brought back.
        defaults.removeObject(forKey: "fontSize")
        LegacyMigration.run(home: home, defaults: defaults, legacyDefaults: ["fontSize": 15])
        expect(defaults.object(forKey: "fontSize") == nil)
    }),
    ("legacyMigration.leavesAChosenStylesheet", {
        let files = FileManager.default
        let home = files.temporaryDirectory.appendingPathComponent("goby-migration-\(UUID().uuidString)", isDirectory: true)
        defer { try? files.removeItem(at: home) }
        let suite = "goby-migration-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        try files.createDirectory(at: home.appendingPathComponent(".stickler"), withIntermediateDirectories: true)
        try Data("p {}".utf8).write(to: home.appendingPathComponent(".stickler/stickler-pdf.css"))
        defaults.set("~/styles/mine.css", forKey: "pdfStylesheetPath")
        LegacyMigration.run(home: home, defaults: defaults, legacyDefaults: nil)
        expect(defaults.string(forKey: "pdfStylesheetPath") == "~/styles/mine.css")
        expect(files.fileExists(atPath: home.appendingPathComponent(".stickler/stickler-pdf.css").path))
    }),
]
