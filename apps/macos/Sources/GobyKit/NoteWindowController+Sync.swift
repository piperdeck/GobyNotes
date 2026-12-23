import AppKit
import SwiftUI
import GobyCore
import GobySync

/// A note window and Goby Server: where this Mac's cursors are, others' cursors, and the sync
/// indicator (spec, "The sync indicator in a note" and "Live editing").
extension NoteWindowController {
    /// Tells the others in the note where this Mac's cursor and selection are, as offsets in the note's documents as
    /// they are now, whose version goes with them. A cursor in a table's cell is the table's own character, selected.
    /// Sent at most every 50 ms, and again after each save.
    func reportPresence() {
        guard !isPresenceScheduled else { return }
        isPresenceScheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in
            guard let self else { return }
            self.isPresenceScheduled = false
            // (Once the window has closed, this would put this Mac back in the note.)
            guard self.window?.isVisible == true else { return }
            let ranges = self.presenceRanges, id = self.note.id
            MainActor.assumeIsolated { SyncSession.shared.present(in: id, ranges: ranges) }
        }
    }

    /// Where this Mac's cursors are, for others. A window bound to the library has every edit in the note's documents
    /// as it's made, so they're where the text view has them; otherwise they're in the saved text, which leaves out
    /// typing not yet saved (as Android does), going over the whole text.
    var presenceRanges: [NSRange] {
        let table = textView.tableViews.values.first { $0.active != nil }.flatMap { textView.location(of: $0.block) } ?? textView.editingChecklist?.at
        let ranges = table.map { [NSRange(location: $0, length: 1)] } ?? textView.selectedRanges.map(\.rangeValue)
        guard !textView.isBound else { return ranges }
        let now = textView.string as NSString, saved = note.text as NSString
        return ranges.map { r in
            let a = Self.keptOffset(now, saved, r.location)
            return NSRange(location: a, length: max(0, Self.keptOffset(now, saved, NSMaxRange(r)) - a))
        }
    }

    /// Where `offset` in `old` is in `new`: it stays after the character it followed; one inside the part that
    /// changed goes to its start (Android's `keptOffset`).
    static func keptOffset(_ old: NSString, _ new: NSString, _ offset: Int) -> Int {
        var prefix = 0, suffix = 0
        while prefix < min(old.length, new.length), old.character(at: prefix) == new.character(at: prefix) { prefix += 1 }
        while suffix < min(old.length, new.length) - prefix,
              old.character(at: old.length - 1 - suffix) == new.character(at: new.length - 1 - suffix) { suffix += 1 }
        let at = offset <= prefix ? offset : offset >= old.length - suffix ? offset + new.length - old.length : prefix
        return min(max(at, 0), new.length)
    }

    func leaveNote() {
        let id = note.id
        MainActor.assumeIsolated { SyncSession.shared.leave(id) }
        showPeers([])
    }

    /// Shows others' cursors in the note (and saves sooner while there are any; see `scheduleSave`).
    func showPeers(_ peers: [SyncSession.Peer]) {
        let previous = Dictionary(textView.remoteCursorsView.cursors.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        self.peers = peers
        textView.remoteCursorsView.cursors = peers.map { peer in
            let ranges = peer.ranges
            let old = previous[peer.device]
            return RemoteCursorsView.Cursor(id: peer.device, color: NSColor(hex: peer.user.color),
                                            label: peer.isMine ? peer.deviceName : peer.user.displayName, ranges: ranges,
                                            movedAt: old?.ranges == ranges ? old!.movedAt : Date())
        }
    }

    /// Puts the sync indicator at the bottom right of the note.
    func installSyncIndicator() {
        guard !chrome.subviews.contains(where: { $0 is NSHostingView<NoteSyncIndicator> }) else { return }
        let id = note.id
        let host = MainActor.assumeIsolated { NSHostingView(rootView: NoteSyncIndicator(session: .shared, note: id)) }
        host.translatesAutoresizingMaskIntoConstraints = false
        chrome.addSubview(host)
        NSLayoutConstraint.activate([
            host.trailingAnchor.constraint(equalTo: chrome.trailingAnchor, constant: -6),
            host.bottomAnchor.constraint(equalTo: chrome.bottomAnchor, constant: -4),
        ])
    }
}

/// The indicator at a note's bottom right, shown only in the window in front. Alone in the note, it's a
/// faint icon for the connection that clicking pauses or resumes syncing the note; while others are in
/// the note, it's their badges and a green dot, and clicking lists who's there.
struct NoteSyncIndicator: View {
    @ObservedObject var session: SyncSession
    let note: UUID
    @State private var showingPeople = false
    @State private var hovering = false
    @Environment(\.controlActiveState) private var activeState

    var body: some View {
        if session.account != nil, activeState == .key {
            let peers = session.peers[note] ?? []
            let paused = session.pausedNotes.contains(note)
            if peers.isEmpty || paused {
                Button { session.setPaused(!paused, note: note) } label: {
                    icon(paused: paused)
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .opacity(hovering ? 1 : 0.5)
                        .padding(3)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .onHover { inside in
                    hovering = inside
                    if inside { NSCursor.pointingHand.push() } else { NSCursor.pop() }
                }
                .help(tooltip(paused: paused))
                .accessibilityLabel(tooltip(paused: paused))
            } else {
                Button { showingPeople.toggle() } label: {
                    HStack(spacing: 3) {
                        ForEach(peers, id: \.device) { PersonBadge(session: session, profile: $0.user, size: 14).help(Self.name($0)) }
                        Circle().fill(Color.green).frame(width: 6, height: 6).padding(.leading, 2)
                    }
                    .padding(3)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .popover(isPresented: $showingPeople, arrowEdge: .top) { people(peers).padding(12).frame(minWidth: 200) }
            }
        }
    }

    @ViewBuilder private func icon(paused: Bool) -> some View {
        if paused {
            // There's no paused cloud symbol: a pause mark sits in the cloud, as the checkmark does in checkmark.icloud.
            Image(systemName: "icloud").overlay(Image(systemName: "pause.fill").font(.system(size: 5, weight: .bold)).offset(y: 1))
        } else {
            switch session.status {
            case .connecting: Image(systemName: "arrow.triangle.2.circlepath")
            case .connected: Image(systemName: "checkmark.icloud")
            case .offline, .failed: Image(systemName: "xmark.icloud")
            }
        }
    }

    private func tooltip(paused: Bool) -> String {
        if paused { return "Syncing paused for this note" }
        switch session.status {
        case .connecting: return "Syncing"
        case .connected: return "Connected"
        case .offline: return "Disconnected"
        case let .failed(message): return "Disconnected: \(message)"
        }
    }

    @ViewBuilder private func people(_ peers: [SyncSession.Peer]) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(peers, id: \.device) { peer in
                HStack(spacing: 8) {
                    PersonBadge(session: session, profile: peer.user, size: 22)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(peer.isMine ? "You" : peer.user.displayName)
                        Text(peer.deviceName).font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            Button("Pause Syncing for This Note") {
                showingPeople = false
                session.setPaused(true, note: note)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    static func name(_ peer: SyncSession.Peer) -> String { peer.isMine ? "You, on \(peer.deviceName)" : "\(peer.user.displayName), on \(peer.deviceName)" }
}
