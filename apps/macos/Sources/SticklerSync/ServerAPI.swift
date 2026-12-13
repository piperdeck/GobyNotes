import Foundation
import SticklerRust

/// Stickler Server's HTTP API (`format/SyncFormat.md`, "Protocol"), as the Rust core speaks it (`core/src/api.rs`),
/// with the Mac's names, and its failures in words to show.
public final class ServerAPI: @unchecked Sendable {
    public typealias Info = SticklerRust.Info
    public typealias Profile = SticklerRust.Profile
    public typealias Me = SticklerRust.Me
    public typealias Device = SticklerRust.Device
    public typealias Share = SticklerRust.Share
    public typealias NoteEntry = SticklerRust.NoteEntry

    /// An error the server answered with, or a failure to reach it, in words to show.
    public struct Failure: Error, LocalizedError, Sendable {
        public let status: Int
        public let code: String
        public let message: String
        public var errorDescription: String? { message }

        public init(status: Int, code: String, message: String) { self.status = status; self.code = code; self.message = message }

        init(_ failure: SyncFailure) {
            switch failure {
            case let .Server(status, code, detail): self.init(status: Int(status), code: code, message: detail)
            case let .Other(detail): self.init(status: 0, code: "other", message: detail)
            }
        }
    }

    /// Runs a call into the core, with its failure as a `Failure`.
    static func failing<T>(_ call: () async throws -> T) async throws -> T {
        do { return try await call() } catch let failure as SyncFailure { throw Failure(failure) }
    }

    let server: Server
    public init(_ server: Server) { self.server = server }
    public var base: URL { URL(string: server.address())! }

    /// The server's address as typed: `notes.example.com`, `host:8443`, `https://host/stickler` or an IP address. With
    /// no scheme it's `https://`. Nil when it isn't an address at all.
    public static func address(_ typed: String) -> URL? { serverAddress(typed: typed).flatMap(URL.init(string:)) }

    public func me() async throws -> Me { try await Self.failing { try await server.me() } }
    public func devices() async throws -> [Device] { try await Self.failing { try await server.devices() } }
    public func renameDevice(_ name: String) async throws { try await Self.failing { try await server.renameDevice(name: name) } }
    public func signOut(device id: String = "current") async throws { try await Self.failing { try await server.signOut(device: id) } }
    public func changePassword(current: String, new: String) async throws {
        try await Self.failing { try await server.changePassword(current: current, new: new) }
    }
    /// Changes the profile: only what's given. `photo` is PNG or JPEG data, or `.some(nil)` to remove it.
    public func updateProfile(displayName: String? = nil, color: String? = nil, photo: Data?? = nil) async throws {
        try await Self.failing {
            try await server.updateProfile(displayName: displayName, color: color, photo: photo ?? nil, removePhoto: photo == .some(nil))
        }
    }
    public func users(matching query: String) async throws -> [Profile] { try await Self.failing { try await server.users(query: query) } }
    public func shares(of id: UUID) async throws -> [Share] { try await Self.failing { try await server.shares(note: id.uuidString) } }
    /// Shares a note, changes someone's role in it (`editor`, `viewer`), or makes them its owner (`owner`).
    public func share(_ id: UUID, with username: String, role: String) async throws -> [Share] {
        try await Self.failing { try await server.share(note: id.uuidString, username: username, role: role) }
    }
    public func unshare(_ id: UUID, from username: String) async throws {
        try await Self.failing { try await server.unshare(note: id.uuidString, username: username) }
    }
    /// Something at a path the server gave (a profile's `photo`).
    public func data(at path: String) async throws -> Data { try await Self.failing { try await server.data(path: path) } }
}

extension SticklerRust.NoteEntry {
    public var uuid: UUID? { UUID(uuidString: id) }
}

extension SticklerRust.Me {
    public var username: String { profile.username }
    public var displayName: String { profile.displayName }
}
