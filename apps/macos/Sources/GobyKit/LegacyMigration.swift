import Foundation

/// Carries a Mac's data over from Stickler, as Goby was called before 2026-12-21 (specs/initiatives/rename-to-goby.md).
/// Runs before anything opens the notes. Each step happens only while the new place is empty, so it runs once in effect,
/// and never overwrites anything Goby already has. The sync token moves when it's first read (`SyncSession.token(for:)`).
public enum LegacyMigration {
    static let legacyBundleID = "app.stickler.Stickler"
    static let migratedKey = "migratedFromStickler"
    static let legacyStylesheet = "~/.stickler/stickler-pdf.css"

    public static func run() {
        run(home: FileManager.default.homeDirectoryForCurrentUser, defaults: .standard,
            legacyDefaults: UserDefaults.standard.persistentDomain(forName: legacyBundleID))
    }

    static func run(home: URL, defaults: UserDefaults, legacyDefaults: [String: Any]?) {
        let files = FileManager.default
        // Settings: Stickler's user defaults, once.
        if !defaults.bool(forKey: migratedKey) {
            for (key, value) in legacyDefaults ?? [:] where defaults.object(forKey: key) == nil { defaults.set(value, forKey: key) }
            defaults.set(true, forKey: migratedKey)
        }
        // The notes, images and sync state.
        let support = home.appendingPathComponent("Library/Application Support", isDirectory: true)
        let old = support.appendingPathComponent("Stickler", isDirectory: true), new = support.appendingPathComponent("Goby", isDirectory: true)
        if files.fileExists(atPath: old.path), !files.fileExists(atPath: new.path) {
            do { try files.moveItem(at: old, to: new) } catch { NSLog("Goby: couldn't move \(old.path) to \(new.path): \(error)") }
        }
        // The PDF stylesheet at the old default place (a path the person chose stays as it is).
        let key = "pdfStylesheetPath"
        if defaults.string(forKey: key) == nil || defaults.string(forKey: key) == legacyStylesheet {
            let from = home.appendingPathComponent(".stickler/stickler-pdf.css"), to = home.appendingPathComponent(".goby/goby-pdf.css")
            if files.fileExists(atPath: from.path), !files.fileExists(atPath: to.path) {
                do {
                    try files.createDirectory(at: to.deletingLastPathComponent(), withIntermediateDirectories: true)
                    try files.moveItem(at: from, to: to)
                    try? files.removeItem(at: from.deletingLastPathComponent())  // only goes if it's empty
                } catch { NSLog("Goby: couldn't move the PDF stylesheet: \(error)") }
            }
            if defaults.string(forKey: key) == legacyStylesheet, files.fileExists(atPath: to.path) { defaults.removeObject(forKey: key) }
        }
    }
}
