import Foundation
import SticklerRust
@testable import SticklerSync
import SticklerCore
@testable import SticklerKit

/// The Rust core (`core/`, specs/initiatives/rust-core.md).
let coreChecks: [(String, () throws -> Void)] = [
    ("CoreTests.documentsRoundTripThroughTheCore", {
        let made = noteDocument(text: "a😀b", author: "piper")
        let summary = try noteDocumentSummary(bytes: made)
        expect(summary.text == "a😀b" && summary.utf16Length == 4)
        expect(summary.lastMessage == "piper")
    }),
    ("CoreTests.syncCallsRunOnTheCoresRuntime", {
        // An async call into the core, awaited from Swift: a server that isn't there is "offline".
        expect(serverAddress(typed: "host:8443") == "https://host:8443")
        let done = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var code: String?
        Task.detached {
            do { _ = try await Server(address: "http://127.0.0.1:9", token: nil).info() } catch let SyncFailure.Server(_, c, _) { code = c } catch {}
            done.signal()
        }
        done.wait()
        expect(code == "offline")
    }),
]

/// The Mac's side of the core's sync.
@MainActor let coreHostChecks: [(String, () throws -> Void)] = [
    ("CoreHost.removingStorageLeavesNoEmptyFolders", {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-host-\(UUID().uuidString)")
        let host = CoreHost(store: NoteStore(directory: folder), images: folder, delegate: nil) { _ in }
        host.put(key: "sync/docs/abc/1", data: Data([1]))
        host.put(key: "sync/state.json", data: Data([2]))
        host.remove(key: "sync/docs/abc/1")
        expect((try? FileManager.default.contentsOfDirectory(atPath: folder.appendingPathComponent("sync").path)) == ["state.json"])
        expect(host.loadPrefix(prefix: "sync/").map(\.key) == ["sync/state.json"])
        try? FileManager.default.removeItem(at: folder)
    }),
]

/// The Mac's settings as the synced settings (`format/Settings.md`).
let syncedSettingsChecks: [(String, () throws -> Void)] = [
    ("SyncedSettings.mapToTheSyncedKeys", {
        let defaults = UserDefaults(suiteName: "stickler-synced-settings-check")!
        defaults.removePersistentDomain(forName: "stickler-synced-settings-check")
        defaults.set("mint", forKey: "defaultColor")
        defaults.set(true, forKey: "disableSpellcheck")
        defaults.set(["sum": "total"], forKey: "widgetAliases")
        defaults.set(["work": "red"], forKey: "TagColors")
        let json = SyncedSettings.json(defaults)
        expect(json["defaultColor"] as? String == "mint" && json["spellChecking"] as? Bool == false)
        expect(json["tagColors"] as? [String: String] == ["work": "red"] && json["widgetAliases"] as? [String: String] == ["sum": "total"])
        // A value the Mac doesn't understand, or a missing key, is the default; numbered lists go in as JSON data.
        SyncedSettings.apply(["defaultColor": "ultraviolet", "spellChecking": true, "numlistLevels": [["style": "upperRoman"]]], to: defaults)
        let stored = defaults.persistentDomain(forName: "stickler-synced-settings-check") ?? [:]
        expect(stored["defaultColor"] == nil && defaults.bool(forKey: "disableSpellcheck") == false)
        expect(stored["TagColors"] == nil && defaults.data(forKey: "numlistLevels") != nil)
        let changes = SyncedSettings.changes(from: json, to: SyncedSettings.json(defaults))
        // The default color is the registered one in the app, none here.
        expect((changes["defaultColor"] is NSNull || changes["defaultColor"] as? String == "yellow") && changes["spellChecking"] as? Bool == true && changes["numlistLevels"] != nil)
        expect(SyncedSettings.changes(from: json, to: json).isEmpty)
        defaults.removePersistentDomain(forName: "stickler-synced-settings-check")
    }),
]
