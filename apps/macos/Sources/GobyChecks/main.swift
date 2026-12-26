import AppKit
@testable import GobyCore
@testable import GobyKit

/// A tiny test runner: `swift run GobyChecks`. (The Command Line Tools' Swift Testing
/// doesn't discover tests, so the suite runs as a plain executable.)

nonisolated(unsafe) var failures: [String] = []
nonisolated(unsafe) var currentCheck = ""

struct RequireError: Error {}

func expect(_ condition: @autoclosure () -> Bool, _ message: @autoclosure () -> String = "", file: StaticString = #fileID, line: UInt = #line) {
    if !condition() {
        let detail = message()
        fail("\(currentCheck) — \(file):\(line)" + (detail.isEmpty ? "" : ": " + detail))
    }
}

/// Records a failure (and, while tracing, prints it straight away, in case a later check crashes).
func fail(_ message: String) {
    failures.append(message)
    if ProcessInfo.processInfo.environment["GOBY_TRACE"] != nil { FileHandle.standardError.write(Data("✗ \(message)\n".utf8)) }
}

func require<T>(_ value: T?, file: StaticString = #fileID, line: UInt = #line) throws -> T {
    guard let value else {
        fail("\(currentCheck) — required value was nil at \(file):\(line)")
        throw RequireError()
    }
    return value
}

MainActor.assumeIsolated {
    _ = NSApplication.shared
    // Images made by checks and snapshots go to a scratch folder, never the real one.
    let imageDir = FileManager.default.temporaryDirectory.appendingPathComponent("goby-checks-images-\(UUID().uuidString)")
    ImageStore.shared = ImageStore(directory: imageDir)
    // As is the stylesheet for PDF and HTML export.
    ExportStyles.stylesheetOverride = FileManager.default.temporaryDirectory
        .appendingPathComponent("goby-checks-css-\(UUID().uuidString)/goby-pdf.css")
    if CommandLine.arguments.dropFirst().first == "snapshot" {
        do {
            try Snapshots.run(directory: CommandLine.arguments.count > 2 ? CommandLine.arguments[2] : "snapshots")
            exit(0)
        } catch {
            print("Snapshot failed: \(error)")
            exit(1)
        }
    }
    if CommandLine.arguments.dropFirst().first == "fixtures" {
        do {
            try FormatConformanceTests.regenerate()
            exit(0)
        } catch {
            print("Regenerating fixtures failed: \(error)")
            exit(1)
        }
    }
    if CommandLine.arguments.dropFirst().first == "server-sync" {
        do { try ServerSyncCheck.run(Array(CommandLine.arguments.dropFirst(2))) } catch {
            print("Server sync failed: \(error)")
            exit(1)
        }
    }
    if CommandLine.arguments.dropFirst().first == "typing-perf" {
        exit(TypingPerf.run() ? 0 : 1)
    }
    if CommandLine.arguments.dropFirst().first == "live" {
        do {
            try Snapshots.runLive(directory: CommandLine.arguments.count > 2 ? CommandLine.arguments[2] : "snapshots")
            exit(0)
        } catch {
            print("Live capture failed: \(error)")
            exit(1)
        }
    }
    let filter = CommandLine.arguments.dropFirst().first
    var ran = 0
    // Most checks were written when widgets started with a colon, which the setting can still choose.
    NoteWidget.character = ":"
    // And for checklists that are ordinary lines (`ChecklistWidgetTests` turns widgets on).
    Settings.shared.autoChecklistWidgets = false
    LinkChipTests.stubLookups()  // Checks never look pages up on the network.
    // For finding every failure while some checks crash: names to skip, one per line, and each name to stderr first.
    let skip = Set((ProcessInfo.processInfo.environment["GOBY_SKIP"] ?? "").split(separator: "\n").map(String.init))
    let trace = ProcessInfo.processInfo.environment["GOBY_TRACE"] != nil
    // And where to carry on from after one crashed: the check after the one named.
    var waiting = ProcessInfo.processInfo.environment["GOBY_AFTER"]
    for (name, body) in allChecks + syncedSettingsChecks + coreHostChecks + appChecks + featureChecks + linkChecks + imageChecks + cropChecks + dragChecks + widgetChecks + pasteChecks + foldChecks + tableChecks + tableFormattingChecks + tableImageChecks + tableLinkChecks + exportChecks + collapseChecks + hrChecks + quoteChecks + tagChecks + mathHelperChecks + highlightChecks + stampChecks + multiCursorChecks + tableMultiCursorChecks + headingLinkChecks + numlistChecks + checklistWidgetChecks + formatChecks + tocChecks + codeAndTypingChecks + auditChecks + tableWidgetChecks + backAndForthChecks + severalCursorsChecks + emptyLineChecks + conformanceChecks + liveEditChecks + textEditChecks + indentationChecks + stickyHeadingChecks + readerLayoutChecks + legacyMigrationChecks + coreChecks where filter.map({ name.contains($0) }) ?? true {
        if let after = waiting { if name == after { waiting = nil }; continue }
        if skip.contains(name) { continue }
        if trace { FileHandle.standardError.write(Data("▶ \(name)\n".utf8)) }
        currentCheck = name
        ran += 1
        do { try body() } catch { if !(error is RequireError) { fail("\(name) threw \(error)") } }
        // The core's mirror of each open note answered as the Swift parsers do (NoteTextView+Core).
        if let first = NoteTextView.coreMismatches.first {
            fail("\(name): the core's open note disagrees (\(NoteTextView.coreMismatches.count)×): \(first)")
            NoteTextView.coreMismatches = []
        }
    }
    if failures.isEmpty {
        print("✓ \(ran) checks passed")
        exit(0)
    }
    print("✗ \(failures.count) failure(s) in \(ran) checks:")
    failures.forEach { print("  • \($0)") }
    exit(1)
}
