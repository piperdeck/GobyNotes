import AppKit
import GobyCore

/// The parts of All Notes: active notes (with a window or without), the archive, and the trash.
enum AllNotesSection: Int, CaseIterable {
    case active, archive, trash

    var title: String {
        switch self {
        case .active: return "Active Notes"
        case .archive: return "Archive"
        case .trash: return "Trash"
        }
    }

    var symbol: String {
        switch self {
        case .active: return "note.text"
        case .archive: return "archivebox"
        case .trash: return "trash"
        }
    }

    var state: Note.State {
        switch self {
        case .active: return .active
        case .archive: return .archived
        case .trash: return .trashed
        }
    }

    init(_ state: Note.State) {
        switch state {
        case .windowed, .active: self = .active
        case .archived: self = .archive
        case .trashed: self = .trash
        }
    }
}

/// How All Notes lists notes, and how it orders them and their tags. Remembered between launches.
enum AllNotesLayout: String { case list, grid }

enum AllNotesSort: String, CaseIterable {
    case modified, created, stamped

    var title: String {
        switch self {
        case .modified: return "Date Last Modified"
        case .created: return "Date Created"
        case .stamped: return "Date Stamped"
        }
    }

    /// The date notes are ordered by, newest first. Notes with no date stamp go after those with one.
    func date(of note: Note) -> Date? {
        switch self {
        case .modified: return note.modifiedAt
        case .created: return note.createdAt
        case .stamped: return note.latestStamp
        }
    }
}

enum TagSort: String, CaseIterable {
    case alphabetical, count, recent, manual

    var title: String {
        switch self {
        case .alphabetical: return "Alphabetical"
        case .count: return "Most Notes"
        case .recent: return "Last Used"
        case .manual: return "Manual"
        }
    }
}

/// A tag in the sidebar: how many of the section's notes use it, and when one of them last changed.
struct SidebarTag: Equatable {
    var name: String
    var count: Int
    var lastUsed: Date
    var key: String { TagParser.key(name) }

    /// The tags of `notes`, each spelled as in the most recently changed note that uses it,
    /// in `order` (`manual` gives the order for `.manual`; tags missing from it go last,
    /// alphabetically).
    static func tags(of notes: [Note], sortedBy order: TagSort, manual: [String] = []) -> [SidebarTag] {
        var byKey: [String: SidebarTag] = [:]
        for note in notes.sorted(by: { $0.modifiedAt > $1.modifiedAt }) {
            for key in Set(note.tags.map(TagParser.key)) {
                if byKey[key] != nil {
                    byKey[key]!.count += 1
                } else {
                    let name = note.tags.first { TagParser.key($0) == key }!
                    byKey[key] = SidebarTag(name: name, count: 1, lastUsed: note.modifiedAt)
                }
            }
        }
        let alphabetical = byKey.values.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        switch order {
        case .alphabetical:
            return alphabetical
        case .count:
            return alphabetical.sorted { $0.count > $1.count }
        case .recent:
            return alphabetical.sorted { $0.lastUsed > $1.lastUsed }
        case .manual:
            let rank = Dictionary(manual.enumerated().map { ($1, $0) }, uniquingKeysWith: { a, _ in a })
            return alphabetical.enumerated().sorted { a, b in
                let ra = rank[a.element.key] ?? Int.max, rb = rank[b.element.key] ?? Int.max
                return ra != rb ? ra < rb : a.offset < b.offset
            }.map(\.element)
        }
    }
}

extension NSPasteboard.PasteboardType {
    /// Notes dragged within All Notes, as their ids, one per line.
    static let gobyNotes = NSPasteboard.PasteboardType("app.gobynotes.notes")
    /// A tag dragged to a new place in All Notes' sidebar.
    static let gobyTag = NSPasteboard.PasteboardType("app.gobynotes.tag")
}
