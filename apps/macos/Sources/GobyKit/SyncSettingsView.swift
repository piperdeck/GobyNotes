import AppKit
import SwiftUI
import GobySync

/// Settings ▸ Sync: connecting to Goby Server, and the connection once there is one (spec, "On a device").
struct SyncSettingsView: View {
    @ObservedObject var session: SyncSession

    var body: some View {
        SettingsPane {
            if let account = session.account {
                ConnectedSection(session: session, account: account)
            } else {
                ConnectSection(session: session)
            }
        }
    }
}

/// Finding a server and signing in (spec, "Connecting").
private struct ConnectSection: View {
    @ObservedObject var session: SyncSession
    @AppStorage("syncFormAddress") private var address = ""
    @State private var looking = false
    @State private var found: (url: URL, info: ServerAPI.Info)?
    @State private var problem: String?
    @AppStorage("syncFormUsername") private var username = ""
    @State private var password = ""
    /// The password is a temporary one from the admin: the person chooses their own to go on.
    @State private var choosingPassword = false
    @State private var newPassword = ""
    @State private var newPasswordAgain = ""
    @State private var joining = false
    @State private var inviteCode = ""
    @State private var displayName = ""
    @State private var signingIn = false
    @State private var pending: SyncSession.Pending?
    @State private var confirmingHTTP = false

    var body: some View {
        Section {
            LabeledContent("Server") {
                HStack(spacing: 6) {
                    TextField("Server", text: $address, prompt: Text("notes.example.com"))
                        .labelsHidden()
                        .onSubmit(lookUp)
                        .onChange(of: address) { found = nil; problem = nil; choosingPassword = false }
                    Button("Connect", action: lookUp).disabled(address.isEmpty || looking)
                }
            }
            if looking {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text("Looking for server…").foregroundStyle(.secondary)
                }
            }
            if let problem { Text(problem).foregroundStyle(.red) }
        } header: {
            Text("Goby Server")
        } footer: {
            Text("Back up, sync, and share your notes")
                .font(.callout).foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
        }
        if let found {
            Section {
                TextField("Username", text: $username)
                    .onChange(of: username) { choosingPassword = false }
                SecureField(choosingPassword ? "Temporary password" : "Password", text: $password)
                if choosingPassword {
                    SecureField("New password", text: $newPassword)
                    SecureField("New password again", text: $newPasswordAgain)
                    Text("Your password is a temporary one. Choose your own, at least 10 characters, to keep using this account.")
                        .font(.callout).foregroundStyle(.secondary)
                } else {
                    Toggle("Have an invite code?", isOn: $joining)
                }
                if joining {
                    TextField("Invite code", text: $inviteCode)
                    TextField("Your name", text: $displayName, prompt: Text("As others will see it"))
                }
                HStack {
                    Spacer()
                    if signingIn { ProgressView().controlSize(.small) }
                    Button(choosingPassword ? "Change Password and Sign In" : joining ? "Join" : "Sign In") {
                        if found.url.scheme == "http" { confirmingHTTP = true } else { signIn() }
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(username.isEmpty || password.isEmpty || signingIn || (joining && inviteCode.isEmpty)
                        || (choosingPassword && (newPassword.count < 10 || newPassword != newPasswordAgain)))
                }
            } header: {
                Text(found.info.name)
            }
            .alert("This connection isn’t encrypted", isPresented: $confirmingHTTP) {
                Button("Connect Anyway", action: signIn)
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Your password and notes will travel over your network without encryption. Only connect if you trust this network.")
            }
            .alert(firstSyncQuestion, isPresented: Binding(get: { pending != nil }, set: { if !$0 { pending = nil } })) {
                Button("Sync") { begin(replace: false) }
                Button("Replace This Mac’s Notes with the Server’s") { begin(replace: true) }
                Button("Cancel", role: .cancel) {
                    if let pending { session.cancel(pending) }
                }
            } message: {
                Text("Your notes are copied to a backup folder first. Notes on both are merged, never duplicated.")
            }
        }
    }

    private var firstSyncQuestion: String {
        guard let pending else { return "" }
        func notes(_ n: Int) -> String { n == 1 ? "1 note" : "\(n) notes" }
        return "Upload \(notes(pending.upload)) from this Mac and download \(notes(pending.download)) from the server?"
    }

    private func lookUp() {
        looking = true
        problem = nil
        found = nil
        Task {
            defer { looking = false }
            do {
                let server = try await session.lookUp(address)
                // Replaced even when none is saved, so one server's password is never offered to another.
                password = SyncSession.savedPassword(for: server.0, username: username) ?? ""
                found = server
            } catch { problem = error.localizedDescription }
        }
    }

    private func signIn() {
        guard let found else { return }
        signingIn = true
        problem = nil
        Task {
            defer { signingIn = false }
            do {
                if choosingPassword {
                    try await session.replaceTemporaryPassword(server: found.url, username: username, current: password, new: newPassword)
                    password = newPassword
                    newPassword = ""
                    newPasswordAgain = ""
                    choosingPassword = false
                }
                let result = try await session.signIn(server: found.url, info: found.info, username: username, password: password,
                                                      invite: joining ? (inviteCode, displayName.isEmpty ? username : displayName) : nil)
                SyncSession.savePassword(password, for: found.url, username: username)
                password = ""
                // An empty account has nothing to ask about: straight to uploading.
                if result.serverIsEmpty {
                    pending = result
                    begin(replace: false)
                } else {
                    pending = result
                }
            } catch let failure as ServerAPI.Failure where failure.code == "password_change_required" {
                joining = false
                choosingPassword = true
            } catch { problem = error.localizedDescription }
        }
    }

    private func begin(replace: Bool) {
        guard let pending else { return }
        self.pending = nil
        do { try session.begin(pending, replace: replace) } catch {
            problem = "Couldn’t back up your notes first, so nothing was synced: \(error.localizedDescription)"
            session.cancel(pending)
        }
    }
}

/// The connection (spec, "Connected").
private struct ConnectedSection: View {
    @ObservedObject var session: SyncSession
    let account: SyncSession.Account
    @State private var confirmingSignOut = false
    @State private var showingDevices = false
    @State private var changingPassword = false

    var body: some View {
        ProfileSection(session: session)
        Section {
            LabeledContent("Server", value: "\(account.serverName) (\(account.server.host ?? account.server.absoluteString))")
            LabeledContent("Signed in as", value: account.username)
            DeviceNameField(session: session, account: account)
            LabeledContent("Status") {
                HStack(spacing: 6) {
                    Circle().fill(statusColor).frame(width: 8, height: 8)
                    Text(statusText)
                }
            }
            if let lastSynced = session.lastSynced {
                LabeledContent("Last synced") {
                    TimelineView(.periodic(from: .now, by: 30)) { _ in
                        Text(lastSynced.formatted(.relative(presentation: .named)))
                    }
                }
            }
            if let error = session.lastError { Text(error).foregroundStyle(.secondary) }
            if let me = session.me, let quota = me.quota, quota > 0 {
                LabeledContent("Storage") {
                    VStack(alignment: .trailing, spacing: 3) {
                        ProgressView(value: Double(min(me.used, quota)), total: Double(quota)).frame(width: 160)
                        Text("\(Self.bytes(Int(me.used))) of \(Self.bytes(Int(quota)))").font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            HStack {
                Button("Devices…") { showingDevices = true }
                Button("Change Password…") { changingPassword = true }
                Spacer()
                Button("Sync Now") { session.syncNow() }
                Button("Sign Out…") { confirmingSignOut = true }
            }
        } header: {
            Text("Goby Server")
        } footer: {
            Text("Beta: Your notes are encrypted on their way to the server. Whoever runs the server can read them, so don’t store anything you wouldn’t want them to see.")
                .font(.callout).foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .sheet(isPresented: $showingDevices) { DevicesSheet(session: session) }
        .sheet(isPresented: $changingPassword) { ChangePasswordSheet(session: session) }
        .alert("Sign out of \(account.serverName)?", isPresented: $confirmingSignOut) {
            Button("Sign Out", role: .destructive) { session.signOut() }
            Button("Cancel", role: .cancel) {}
        } message: {
            let shared = session.sharedNoteCount
            Text("Your notes stay on this Mac."
                + (shared > 0 ? " Notes shared with you (\(shared)) will be removed from this Mac." : ""))
        }
        .task { await session.refreshAccount() }
    }

    static func bytes(_ n: Int) -> String { ByteCountFormatter.string(fromByteCount: Int64(n), countStyle: .file) }

    private var statusText: String {
        switch session.status {
        case .connected: "Connected"
        case .connecting: "Connecting…"
        case .offline: "Offline · changes saved here"
        case let .failed(message): message
        }
    }

    private var statusColor: Color {
        switch session.status {
        case .connected: .green
        case .connecting: .yellow
        case .offline: .gray
        case .failed: .red
        }
    }
}

/// Display name, photo and color: what others see on your cursor and in a note's sync indicator.
private struct ProfileSection: View {
    @ObservedObject var session: SyncSession
    @State private var name = ""
    @State private var problem: String?

    /// The colors to pick from: each reads on every note color, with white initials on it.
    static let colors = ["#E5484D", "#F76B15", "#D6A000", "#30A46C", "#12A594", "#0090FF", "#6E56CF", "#D6409F"]

    var body: some View {
        Section("Profile") {
            if let profile = session.profile {
                HStack(spacing: 12) {
                    PersonBadge(session: session, profile: profile, size: 44)
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            Button("Choose Photo…", action: choosePhoto)
                            if profile.photo != nil { Button("Remove Photo") { update { try await session.updateProfile(photo: .some(nil)) } } }
                        }
                        HStack(spacing: 6) {
                            ForEach(Self.colors, id: \.self) { hex in
                                Button { update { try await session.updateProfile(color: hex) } } label: {
                                    Circle().fill(Color(hex: hex)).frame(width: 16, height: 16)
                                        .overlay(Circle().stroke(Color.primary, lineWidth: profile.color.uppercased() == hex ? 2 : 0).padding(-2))
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel("Color \(hex)")
                            }
                        }
                    }
                }
                TextField("Name", text: $name, prompt: Text(profile.username))
                    .onSubmit { commitName() }
                    .onAppear { name = profile.displayName }
                    .onChange(of: profile.displayName) { name = profile.displayName }
                if let problem { Text(problem).foregroundStyle(.red) }
            } else {
                Text("Your profile shows once Goby has reached the server.").foregroundStyle(.secondary)
            }
        }
    }

    private func commitName() {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed != session.profile?.displayName else { return }
        update { try await session.updateProfile(displayName: trimmed) }
    }

    private func update(_ work: @escaping @MainActor () async throws -> Void) {
        problem = nil
        Task { do { try await work() } catch { problem = error.localizedDescription } }
    }

    /// A photo goes up as a square JPEG, 256 points across, well under the server's 1 MB.
    private func choosePhoto() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        guard panel.runModal() == .OK, let url = panel.url, let image = NSImage(contentsOf: url) else { return }
        let side: CGFloat = 256
        let source = image.size, crop = min(source.width, source.height)
        guard crop > 0, let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(side), pixelsHigh: Int(side), bitsPerSample: 8,
                                                   samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                                                   bytesPerRow: 0, bitsPerPixel: 0) else { return }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        image.draw(in: NSRect(x: 0, y: 0, width: side, height: side),
                   from: NSRect(x: (source.width - crop) / 2, y: (source.height - crop) / 2, width: crop, height: crop),
                   operation: .copy, fraction: 1)
        NSGraphicsContext.restoreGraphicsState()
        guard let jpeg = rep.representation(using: .jpeg, properties: [.compressionFactor: 0.85]) else { return }
        update { try await session.updateProfile(photo: jpeg) }
    }
}

/// This Mac's name, as others see it on its cursor and the admin in the device list.
private struct DeviceNameField: View {
    @ObservedObject var session: SyncSession
    let account: SyncSession.Account
    @State private var name = ""
    @State private var problem: String?

    var body: some View {
        TextField("This Mac", text: $name)
            .onAppear { name = account.deviceName }
            .onSubmit {
                let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !trimmed.isEmpty, trimmed != account.deviceName else { name = account.deviceName; return }
                problem = nil
                Task { do { try await session.renameDevice(trimmed) } catch { problem = error.localizedDescription } }
            }
        if let problem { Text(problem).foregroundStyle(.red) }
    }
}

/// Devices…: this account's other devices, each of which can be signed out.
private struct DevicesSheet: View {
    @ObservedObject var session: SyncSession
    @Environment(\.dismiss) private var dismiss
    @State private var devices: [ServerAPI.Device] = []
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Devices").font(.headline)
            List(devices, id: \.id) { device in
                HStack {
                    Image(systemName: Self.symbol(device.platform)).frame(width: 20)
                    VStack(alignment: .leading) {
                        Text(device.name + (device.current == true ? " (this Mac)" : ""))
                        Text(details(device)).font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if device.current != true {
                        Button("Sign Out") {
                            Task {
                                do { try await session.signOut(device: device.id); await load() } catch { problem = error.localizedDescription }
                            }
                        }
                    }
                }
            }
            .frame(minHeight: 180)
            if let problem { Text(problem).foregroundStyle(.red) }
            HStack { Spacer(); Button("Done") { dismiss() }.keyboardShortcut(.defaultAction) }
        }
        .padding()
        .frame(width: 440)
        .task { await load() }
    }

    private func load() async {
        do { devices = try await session.devices() } catch { problem = error.localizedDescription }
    }

    private func details(_ device: ServerAPI.Device) -> String {
        var parts = [device.platform]
        if let version = device.appVersion { parts.append("Goby \(version)") }
        if device.current == true {
            parts.append("online now")
        } else if let seen = device.lastSeen.flatMap(Self.date) {
            parts.append("last online \(seen.formatted(.relative(presentation: .named)))")
        }
        return parts.joined(separator: " · ")
    }

    static func date(_ text: String) -> Date? {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f.date(from: text) ?? ISO8601DateFormatter().date(from: text)
    }

    static func symbol(_ platform: String) -> String {
        switch platform.lowercased() {
        case "macos": "laptopcomputer"
        case "android": "candybarphone"
        default: "desktopcomputer"
        }
    }
}

/// Change Password…
private struct ChangePasswordSheet: View {
    @ObservedObject var session: SyncSession
    @Environment(\.dismiss) private var dismiss
    @State private var current = ""
    @State private var new = ""
    @State private var again = ""
    @State private var working = false
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Change Password").font(.headline)
            Form {
                SecureField("Current password", text: $current)
                SecureField("New password", text: $new)
                SecureField("New password again", text: $again)
            }
            if !new.isEmpty, new.count < 10 { Text("A password is at least 10 characters.").font(.caption).foregroundStyle(.secondary) }
            if let problem { Text(problem).foregroundStyle(.red) }
            HStack {
                Spacer()
                if working { ProgressView().controlSize(.small) }
                Button("Cancel", role: .cancel) { dismiss() }
                Button("Change Password") {
                    working = true
                    problem = nil
                    Task {
                        defer { working = false }
                        do { try await session.changePassword(current: current, new: new); dismiss() } catch { problem = error.localizedDescription }
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(current.isEmpty || new.count < 10 || new != again || working)
            }
        }
        .padding()
        .frame(width: 380)
    }
}
