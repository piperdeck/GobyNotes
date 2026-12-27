import AppKit
import Foundation
import Security
import GobyCore
import GobyRust

/// This Mac's account on a Goby Server, and its connection, through the Rust core's sync (`core/src/session.rs`):
/// signing in and out, and the state Settings ▸ Sync shows (spec, "On a device").
@MainActor public final class SyncSession: ObservableObject {
    public static let shared = SyncSession()

    public struct Account: Codable, Equatable, Sendable {
        public var server: URL
        public var serverName: String
        public var username: String
        public var deviceID: String
        public var deviceName: String
    }

    public enum Status: Equatable, Sendable {
        case connected, connecting, offline
        case failed(String)
    }

    /// A sign-in waiting for the person to say what the first sync should do.
    public struct Pending: Sendable {
        public let account: Account
        let token: String
        public let upload: Int
        public let download: Int
        /// The server account has no notes yet: nothing to ask, just upload.
        public let serverIsEmpty: Bool
    }

    @Published public private(set) var account: Account?
    @Published public private(set) var status: Status = .offline
    @Published public private(set) var lastSynced: Date?
    @Published public private(set) var lastError: String?
    /// The notes on the server, with this person's role in each and its owner, as of the last catch-up.
    @Published public private(set) var notes: [UUID: ServerAPI.NoteEntry] = [:]
    /// Who else is in each note, from `/api/live`.
    @Published public private(set) var peers: [UUID: [Peer]] = [:]
    /// This person's profile, as the server last said it.
    @Published public private(set) var profile: ServerAPI.Profile?
    /// The account as `GET /api/me` last said: the profile, quota and storage used.
    @Published public private(set) var me: ServerAPI.Me?
    /// Notes paused on this Mac (spec, "The sync indicator in a note").
    @Published public private(set) var pausedNotes: Set<UUID> = []
    /// Profile photos fetched so far, by their path.
    @Published public private(set) var photos: [String: Data] = [:]
    private var fetchingPhotos: Set<String> = []

    private var store: NoteStore?
    private var imagesDirectory: URL?
    private weak var delegate: SyncSessionDelegate?
    private var server: Server?
    private var host: CoreHost?
    /// The core's sync, once started.
    private var client: Task<SyncClient?, Never>?
    private var observer: NSObjectProtocol?

    private static let accountKey = "syncAccount"
    nonisolated private static let keychainService = "Goby Server"

    public static var deviceName: String { Host.current().localizedName ?? "Mac" }
    public static var appVersion: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev" }

    /// At launch: picks up where the last run left off, if this Mac is signed in.
    public func configure(store: NoteStore, imagesDirectory: URL, delegate: SyncSessionDelegate) {
        self.store = store
        self.imagesDirectory = imagesDirectory
        self.delegate = delegate
        // The Swift engine's documents (sync mapping 1), which no server reads any more.
        let old = store.directory.appendingPathComponent("Sync", isDirectory: true)
        for name in (try? FileManager.default.contentsOfDirectory(atPath: old.path)) ?? [] where name.hasSuffix(".automerge") {
            try? FileManager.default.removeItem(at: old.appendingPathComponent(name))
        }
        // A scratch library (GOBY_NOTES_DIR, for development) never syncs as the account this Mac's real one does.
        if ProcessInfo.processInfo.environment["GOBY_NOTES_DIR"]?.isEmpty == false { return }
        guard let data = UserDefaults.standard.data(forKey: Self.accountKey),
              let saved = try? JSONDecoder().decode(Account.self, from: data) else { return }
        guard let token = Self.token(for: saved.server) else {
            status = .failed("Signed out. Sign in again to keep syncing.")
            account = saved
            return
        }
        start(saved, token: token)
    }

    // MARK: Signing in

    /// Looks for a server at a typed address (spec, "Connecting", step 3).
    public func lookUp(_ address: String) async throws -> (URL, ServerAPI.Info) {
        let found = try await ServerAPI.failing { try await GobyRust.lookUp(typed: address) }
        guard let url = URL(string: found.address) else { throw ServerAPI.Failure(status: 0, code: "bad_address", message: "That isn't an address.") }
        return (url, found.info)
    }

    /// Signs in (or joins with an invite) and works out what the first sync will do. Nothing changes on
    /// this Mac until `begin(_:replace:)`.
    public func signIn(server url: URL, info: ServerAPI.Info, username: String, password: String,
                       invite: (code: String, displayName: String)? = nil) async throws -> Pending {
        let server = Server(address: url.absoluteString, token: nil)
        let signed = try await ServerAPI.failing {
            if let invite {
                try await server.acceptInvite(code: invite.code, username: username, displayName: invite.displayName, password: password,
                                              deviceName: Self.deviceName, platform: "macOS", appVersion: Self.appVersion)
            } else {
                try await server.signIn(username: username, password: password, deviceName: Self.deviceName,
                                        platform: "macOS", appVersion: Self.appVersion)
            }
        }
        let local = store?.notes.keys.map(\.uuidString) ?? []
        let plan = try await ServerAPI.failing {
            do { return try await server.plan(local: local) } catch {
                // Not signed in after all (a temporary password, say): the new device token goes.
                try? await server.signOut(device: "current")
                throw error
            }
        }
        let account = Account(server: url, serverName: info.name, username: signed.user.username,
                              deviceID: signed.device.id, deviceName: signed.device.name)
        return Pending(account: account, token: signed.token, upload: Int(plan.upload), download: Int(plan.download),
                       serverIsEmpty: plan.serverIsEmpty)
    }

    /// Replaces the temporary password an admin gave with the person's own, after `signIn` failed with
    /// `password_change_required`. The device it signs in to do that is signed out again.
    public func replaceTemporaryPassword(server url: URL, username: String, current: String, new: String) async throws {
        let server = Server(address: url.absoluteString, token: nil)
        try await ServerAPI.failing {
            _ = try await server.signIn(username: username, password: current, deviceName: Self.deviceName,
                                        platform: "macOS", appVersion: Self.appVersion)
            do { try await server.changePassword(current: current, new: new) } catch {
                try? await server.signOut(device: "current")
                throw error
            }
            try? await server.signOut(device: "current")
        }
    }

    /// The person said no to the first sync: the new device token goes.
    public func cancel(_ pending: Pending) {
        let server = Server(address: pending.account.server.absoluteString, token: pending.token)
        Task { try? await server.signOut(device: "current") }
    }

    /// The first sync (spec, "Connecting", steps 6 and 7): backs up the notes, then uploads and downloads.
    /// `replace` starts this Mac afresh with the server's notes.
    public func begin(_ pending: Pending, replace: Bool) throws {
        guard let store else { return }
        try backUp(store.directory)
        if replace { for id in Array(store.notes.keys) { store.delete(id) } }
        Self.setToken(pending.token, for: pending.account.server)
        if let data = try? JSONEncoder().encode(pending.account) { UserDefaults.standard.set(data, forKey: Self.accountKey) }
        start(pending.account, token: pending.token)
    }

    /// Copies the notes folder to `Backups/Notes <date>` beside it.
    private func backUp(_ notes: URL) throws {
        let formatter = DateFormatter()
        formatter.dateFormat = "yyyy-MM-dd HH.mm.ss"
        let backups = notes.deletingLastPathComponent().appendingPathComponent("Backups", isDirectory: true)
        try FileManager.default.createDirectory(at: backups, withIntermediateDirectories: true)
        guard FileManager.default.fileExists(atPath: notes.path) else { return }
        try FileManager.default.copyItem(at: notes, to: backups.appendingPathComponent("Notes \(formatter.string(from: Date()))"))
    }

    // MARK: Connection

    private func start(_ account: Account, token: String) {
        guard let store, let imagesDirectory else { return }
        self.account = account
        let server = Server(address: account.server.absoluteString, token: token)
        let host = CoreHost(store: store, images: imagesDirectory, delegate: delegate) { [weak self] event in
            // (Signed out, or in again, since: what the old connection says is about nothing shown here.)
            DispatchQueue.main.async { MainActor.assumeIsolated { if self?.server === server { self?.received(event) } } }
        }
        self.server = server
        self.host = host
        status = .connecting
        client = Task {
            do {
                let client = try await startSync(host: host, library: store.library, server: server, username: account.username,
                                                 device: account.deviceID)
                let paused = await client.paused()
                // Signed out while it started: `signOut` is waiting for the client, to sign it out.
                guard self.server === server else { return client }
                pausedNotes = Set(paused.compactMap(UUID.init(uuidString:)))
                Task { await refreshAccount() }
                return client
            } catch {
                if self.server === server { status = .failed(error.localizedDescription) }
                return nil
            }
        }
        // Saves made here go up; changes from elsewhere coming into the store don't. (Typing goes up from the core's
        // library by itself.)
        observer = NotificationCenter.default.addObserver(forName: .noteStoreDidChange, object: store, queue: nil) { [weak self] n in
            guard let id = n.userInfo?["id"] as? UUID, n.userInfo?["fromCore"] as? Bool != true else { return }
            MainActor.assumeIsolated { self?.withClient { try? await $0.noteChanged(id: id.uuidString) } }
        }
        store.arrived = { [weak self] note in MainActor.assumeIsolated { self?.delegate?.noteDidArrive(note) } }
    }

    /// Runs `work` with the core's sync once it has started (straight away, usually).
    private func withClient(_ work: @escaping (SyncClient) async -> Void) {
        guard let client else { return }
        Task { if let c = await client.value { await work(c) } }
    }

    private func received(_ event: SyncEvent) {
        switch event {
        case let .status(status, lastSynced, lastError):
            switch status {
            case .connected: self.status = .connected
            case .connecting: self.status = .connecting
            case .offline: self.status = .offline
            case let .failed(message): self.status = .failed(message)
            }
            self.lastSynced = lastSynced.map { Date(timeIntervalSince1970: TimeInterval($0)) }
            self.lastError = lastError
        case let .peers(note, list):
            guard let id = UUID(uuidString: note) else { return }
            peers[id] = list.isEmpty ? nil : list.map(Peer.init)
        case let .profile(profile):
            self.profile = profile
            Task { await refreshAccount() }
        case let .notes(entries):
            notes = Dictionary(entries.compactMap { e in e.uuid.map { ($0, e) } }, uniquingKeysWith: { a, _ in a })
        }
    }

    /// Catches up with the server now (Sync Now, waking, reconnecting).
    public func syncNow() { withClient { await $0.syncNow() } }

    // MARK: Presence

    /// Another device in a note: someone else's, or another of this person's own.
    public struct Peer: Equatable, Sendable {
        public let device: String
        public let deviceName: String
        public let user: ServerAPI.Profile
        public let isMine: Bool
        /// Its cursors and selections, as UTF-16 ranges of the note's saved text.
        public let ranges: [NSRange]

        init(_ peer: GobyRust.Peer) {
            device = peer.device
            deviceName = peer.deviceName
            user = peer.user
            isMine = peer.isMine
            ranges = peer.ranges.map { NSRange(location: Int($0.location), length: Int($0.length)) }
        }
    }

    /// This device is in `note`, with its cursors and selections at `ranges` (UTF-16, in the saved text).
    /// The core sends it at most every 50 ms.
    public func present(in note: UUID, ranges: [NSRange]) {
        let ranges = ranges.map { TextRange(location: UInt32(clamping: $0.location), length: UInt32(clamping: $0.length)) }
        withClient { $0.present(id: note.uuidString, ranges: ranges) }
    }

    /// This device closed `note`.
    public func leave(_ note: UUID) {
        peers[note] = nil
        withClient { await $0.leave(id: note.uuidString) }
    }

    /// Pauses or resumes syncing `note` on this Mac. While paused, others just see this device leave it.
    public func setPaused(_ paused: Bool, note: UUID) {
        guard paused != pausedNotes.contains(note) else { return }
        if paused { pausedNotes.insert(note); peers[note] = nil } else { pausedNotes.remove(note) }
        withClient { client in
            do { try await client.setPaused(id: note.uuidString, paused: paused) } catch { NSLog("Goby: couldn't pause or resume \(note): \(error)") }
        }
    }

    // MARK: Settings

    /// The person changed synced settings here: `changes` is a JSON object of the keys that changed, `null` for one
    /// back to its default (`format/Settings.md`, "Write only what changed").
    public func settingsChanged(_ changes: String) {
        withClient { try? await $0.settingsChanged(changes: changes) }
    }

    // MARK: The account

    /// The API, signed in as this device.
    public var api: ServerAPI? { server.map(ServerAPI.init) }

    public func refreshAccount() async {
        guard let server, let me = try? await ServerAPI(server).me(), self.server === server else { return }
        self.me = me
        profile = me.profile
    }

    /// Changes the profile (spec, "Connected"): only what's given; `photo` `.some(nil)` removes it.
    public func updateProfile(displayName: String? = nil, color: String? = nil, photo: Data?? = nil) async throws {
        guard let api else { return }
        try await api.updateProfile(displayName: displayName, color: color, photo: photo)
        await refreshAccount()
    }

    public func renameDevice(_ name: String) async throws {
        guard let api, var account else { return }
        try await api.renameDevice(name)
        account.deviceName = name
        self.account = account
        if let data = try? JSONEncoder().encode(account) { UserDefaults.standard.set(data, forKey: Self.accountKey) }
    }

    public func devices() async throws -> [ServerAPI.Device] { try await api?.devices() ?? [] }
    public func signOut(device id: String) async throws { try await api?.signOut(device: id) }
    public func changePassword(current: String, new: String) async throws {
        guard let api, let account else { return }
        try await api.changePassword(current: current, new: new)
        Self.savePassword(new, for: account.server, username: account.username)
    }

    /// A profile's photo, once fetched; asks for it the first time.
    public func photo(of profile: ServerAPI.Profile) -> Data? {
        guard let path = profile.photo else { return nil }
        if let data = photos[path] { return data }
        if let api, fetchingPhotos.insert(path).inserted {
            Task {
                if let data = try? await api.data(at: path) { photos[path] = data }
                // One that didn't come is asked for again the next time it's shown.
                fetchingPhotos.remove(path)
            }
        }
        return nil
    }

    // MARK: Signing out

    /// Notes shared with this person, which signing out removes from this Mac.
    public var sharedNoteCount: Int { notes.values.filter { $0.role != "owner" }.count }

    /// Keeps every note this person owns as a local note, removes the ones shared with them, and
    /// revokes this device's token (spec, "Signing out").
    public func signOut() {
        guard let account else { return }
        if let observer { NotificationCenter.default.removeObserver(observer) }
        observer = nil
        if let client {
            Task { await client.value?.signOut() }
        } else if let token = Self.token(for: account.server) {
            // Signed out elsewhere already, or never started: just the token, in case it still works.
            let server = Server(address: account.server.absoluteString, token: token)
            Task { try? await server.signOut(device: "current") }
        }
        Self.setToken(nil, for: account.server)
        UserDefaults.standard.removeObject(forKey: Self.accountKey)
        client = nil
        server = nil
        host = nil
        notes = [:]
        peers = [:]
        pausedNotes = []
        me = nil
        profile = nil
        self.account = nil
        status = .offline
        lastSynced = nil
        lastError = nil
    }

    // MARK: Keychain

    /// Where the token was kept before the rename to Goby: moved to `keychainService` the first time it's read.
    nonisolated private static let legacyKeychainService = "Stickler Server"

    /// The password that last signed `username` in to `server`, which the sign-in form fills in.
    public static func savedPassword(for server: URL, username: String) -> String? {
        storedToken(for: server, service: passwordService(username))
    }

    public static func savePassword(_ password: String?, for server: URL, username: String) {
        setToken(password, for: server, service: passwordService(username))
    }

    /// Usernames are case-insensitive.
    private static func passwordService(_ username: String) -> String { "Goby Server password (\(username.lowercased()))" }

    private static func query(_ server: URL, service: String = keychainService) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
         kSecAttrAccount as String: server.absoluteString]
    }

    static func token(for server: URL) -> String? {
        if let token = storedToken(for: server) { return token }
        guard let token = storedToken(for: server, service: legacyKeychainService) else { return nil }
        setToken(token, for: server)
        // The old item goes only once the new one reads back.
        if storedToken(for: server) == token { SecItemDelete(query(server, service: legacyKeychainService) as CFDictionary) }
        return token
    }

    private static func storedToken(for server: URL, service: String = keychainService) -> String? {
        var q = query(server, service: service)
        q[kSecReturnData as String] = true
        var result: AnyObject?
        guard SecItemCopyMatching(q as CFDictionary, &result) == errSecSuccess, let data = result as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    static func setToken(_ token: String?, for server: URL, service: String = keychainService) {
        SecItemDelete(query(server, service: service) as CFDictionary)
        guard let token else { return }
        var q = query(server, service: service)
        q[kSecValueData as String] = Data(token.utf8)
        q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
        SecItemAdd(q as CFDictionary, nil)
    }
}
