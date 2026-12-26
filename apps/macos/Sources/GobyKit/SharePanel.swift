import AppKit
import SwiftUI
import GobySync

/// Share…: who a note is shared with, and (for its owner) sharing it with more people, changing what
/// they can do, Make Owner and taking them off (spec, "Sharing a note").
@MainActor
enum SharePanel {
    private static var panels: [UUID: NSPanel] = [:]

    static func show(note: UUID, title: String) {
        if let panel = panels[note] { return panel.makeKeyAndOrderFront(nil) }
        let panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 380, height: 320), styleMask: [.titled, .closable, .resizable],
                            backing: .buffered, defer: false)
        panel.title = "Share “\(title)”"
        panel.isReleasedWhenClosed = false
        panel.contentView = NSHostingView(rootView: ShareView(session: .shared, note: note))
        panel.center()
        panels[note] = panel
        NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: panel, queue: .main) { _ in
            MainActor.assumeIsolated { _ = panels.removeValue(forKey: note) }
        }
        panel.makeKeyAndOrderFront(nil)
    }
}

struct ShareView: View {
    @ObservedObject var session: SyncSession
    let note: UUID
    @State private var shares: [ServerAPI.Share] = []
    @State private var query = ""
    @State private var suggestions: [ServerAPI.Profile] = []
    @State private var newRole = "editor"
    @State private var problem: String?

    private var isOwner: Bool { session.notes[note]?.role == "owner" }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if session.account == nil {
                Text("Sign in to Goby Server in Settings ▸ Sync to share notes.").foregroundStyle(.secondary)
            } else if session.notes[note] == nil {
                Text("This note hasn’t reached the server yet. Try again once it’s synced.").foregroundStyle(.secondary)
            } else {
                if isOwner { addField }
                List {
                    ForEach(shares, id: \.user.username) { share in row(share) }
                }
                .frame(minHeight: 140)
                if !isOwner { Text("Only the owner can change who this note is shared with.").font(.caption).foregroundStyle(.secondary) }
            }
            if let problem { Text(problem).foregroundStyle(.red) }
        }
        .padding()
        .frame(minWidth: 340, minHeight: 240)
        // Again once the note reaches the server, if it hadn't when the panel opened.
        .task(id: session.notes[note] != nil) { await load() }
    }

    private var addField: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                TextField("Add people", text: $query, prompt: Text("Username or name"))
                    .onChange(of: query) { suggest() }
                Picker("", selection: $newRole) {
                    Text("Can edit").tag("editor")
                    Text("Can view").tag("viewer")
                }
                .labelsHidden()
                .fixedSize()
            }
            ForEach(suggestions.filter { s in !shares.contains { $0.user.username == s.username } }, id: \.username) { profile in
                Button { add(profile.username) } label: {
                    HStack(spacing: 8) {
                        PersonBadge(session: session, profile: profile, size: 20)
                        Text(profile.displayName)
                        Text(profile.username).foregroundStyle(.secondary)
                        Spacer()
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
    }

    @ViewBuilder private func row(_ share: ServerAPI.Share) -> some View {
        HStack(spacing: 8) {
            PersonBadge(session: session, profile: share.user, size: 24)
            VStack(alignment: .leading, spacing: 0) {
                Text(share.user.username == session.account?.username ? "\(share.user.displayName) (you)" : share.user.displayName)
                Text(share.user.username).font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            if share.role == "owner" {
                Text("Owner").foregroundStyle(.secondary)
            } else if isOwner {
                Menu(share.role == "viewer" ? "Can view" : "Can edit") {
                    Button("Can edit") { change(share.user.username, to: "editor") }
                    Button("Can view") { change(share.user.username, to: "viewer") }
                    Divider()
                    Button("Make Owner") { change(share.user.username, to: "owner") }
                    Button("Remove", role: .destructive) { remove(share.user.username) }
                }
                .fixedSize()
            } else {
                Text(share.role == "viewer" ? "Can view" : "Can edit").foregroundStyle(.secondary)
            }
        }
    }

    private func load() async {
        guard let api = session.api, session.notes[note] != nil else { return }
        do { shares = try await api.shares(of: note) } catch { problem = error.localizedDescription }
    }

    private func suggest() {
        let text = query.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty, let api = session.api else { suggestions = []; return }
        Task {
            try? await Task.sleep(for: .milliseconds(200))
            guard text == query.trimmingCharacters(in: .whitespaces) else { return }
            suggestions = (try? await api.users(matching: text)).map { $0.filter { $0.username != session.account?.username } } ?? []
        }
    }

    private func add(_ username: String) {
        query = ""
        suggestions = []
        change(username, to: newRole)
    }

    private func change(_ username: String, to role: String) {
        guard let api = session.api else { return }
        problem = nil
        Task {
            do {
                shares = try await api.share(note, with: username, role: role)
                if role == "owner" { session.syncNow() }  // this person is an editor now
            } catch { problem = error.localizedDescription }
        }
    }

    private func remove(_ username: String) {
        guard let api = session.api else { return }
        problem = nil
        Task {
            do { try await api.unshare(note, from: username); await load() } catch { problem = error.localizedDescription }
        }
    }
}
