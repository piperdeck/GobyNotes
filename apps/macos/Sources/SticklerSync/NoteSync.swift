import Automerge
import Foundation
import SticklerCore

/// The note ↔ Automerge document mapping, as `format/SyncFormat.md` describes it: a note is a shared
/// document (its text, formatting, objects and shared keys) and, for each person, a personal document
/// (their color, text size, folds and so on). Keys each device keeps for itself are in neither.
///
/// `apply` writes a note into its documents as the difference from what they hold, and `note` reads
/// one back. Both work on the note's JSON, so keys this version doesn't know go through unchanged.
public enum NoteSync {
    public enum Failure: Error {
        case notANoteDocument(String)
        case unexpectedValue(String)
    }

    /// Range lists, and the mark each one is in the text.
    static let rangeMarks = [("bold", "bold"), ("italic", "italic"), ("strikethrough", "strikethrough"), ("highlights", "highlight")]
    /// Lists of objects with a `location` in the text.
    static let placedLists = ["links", "images", "widgets", "tables", "stamps", "checklist", "anchors", "tags"]
    /// A shared prop every save writes: the document's tags are objects. Without it, a document saved before tags were
    /// objects has its `#tag` text read as tags. (Mapping version 2 won't need it.)
    static let tagsAreObjects = "tagsAreObjects"
    /// Each person's own, in the personal document. `trashedAt` is also shared, when the owner trashes the note.
    static let personalKeys: Set<String> = ["color", "fontSize", "archivedAt", "trashedAt", "closed", "starred", "collapsed"]
    /// Each device's own, in no document.
    static let deviceKeys: Set<String> = ["frame", "pinned", "collapsedToBar"]

    // MARK: Documents

    /// A new note's shared document. Its ID on the server is the note's UUID.
    public static func newSharedDocument() throws -> Document {
        let doc = Document()
        _ = try doc.putObject(obj: .ROOT, key: "text", ty: .Text)
        _ = try doc.putObject(obj: .ROOT, key: "objects", ty: .Map)
        _ = try doc.putObject(obj: .ROOT, key: "props", ty: .Map)
        return doc
    }

    /// A new personal document, for one person and one note.
    public static func newPersonalDocument() throws -> Document {
        let doc = Document()
        _ = try doc.putObject(obj: .ROOT, key: "props", ty: .Map)
        _ = try doc.putObject(obj: .ROOT, key: "collapsed", ty: .List)
        return doc
    }

    /// Whether a personal document has anything in it yet: one the server just made is empty.
    public static func hasPersonalValues(_ personal: Document) -> Bool {
        guard let props = try? root(personal, "props", .Map) else { return false }
        return ((try? personal.length(obj: props)) ?? 0) > 0
    }

    static func root(_ doc: Document, _ key: String, _ type: ObjType) throws -> ObjId {
        guard case let .Object(id, t)? = try doc.get(obj: .ROOT, key: key), t == type else { throw Failure.notANoteDocument(key) }
        return id
    }

    // MARK: Saving, as one change by someone

    /// Who makes a change: each change's commit message says, for Version History
    /// (`format/SyncFormat.md`, "Who made a change").
    public struct Author: Equatable, Sendable {
        /// The account's username.
        public let user: String
        /// The device's ID, as the server lists it.
        public let device: String

        public init(user: String, device: String) {
            self.user = user
            self.device = device
        }

        /// The commit message: `{"device":"…","user":"…"}`.
        public var message: String {
            let data = try! JSONSerialization.data(withJSONObject: ["user": user, "device": device], options: [.sortedKeys, .withoutEscapingSlashes])
            return String(decoding: data, as: UTF8.self)
        }

        /// The author a change's message names; nil for a change without one (older changes, the server's).
        public init?(message: String?) {
            guard let data = message?.data(using: .utf8),
                  let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let user = o["user"] as? String, let device = o["device"] as? String else { return nil }
            self.init(user: user, device: device)
        }
    }

    /// Saves `note` into a repo's documents as one change each, made by `author`: written into forks
    /// that nothing watches, committed there once with the author's message, then merged back, so a
    /// repo syncing as soon as its document changes sees one finished change (`format/SyncFormat.md`,
    /// "Saving"). The forks take each document's own actor, so saving adds no actors to its history.
    public static func save(_ note: Note, to shared: Document, personal: Document, owner: Bool = true, by author: Author, at time: Date = Date()) throws {
        let s = shared.fork(), p = personal.fork()
        s.actor = shared.actor
        p.actor = personal.actor
        try apply(note, to: s, personal: p, owner: owner)
        s.commitWith(message: author.message, timestamp: time)
        p.commitWith(message: author.message, timestamp: time)
        try shared.merge(other: s)
        try personal.merge(other: p)
    }

    // MARK: Note → documents

    /// Writes `note` into its documents, changing only what differs. Nothing is committed: commit (or
    /// save) each document once afterwards, so a save is one change; for a repo's documents, use `save`,
    /// which also says who made it. `owner` says whether this person owns the note, which decides where
    /// `trashedAt` goes.
    public static func apply(_ note: Note, to shared: Document, personal: Document, owner: Bool = true) throws {
        let json = try self.json(note)
        let textId = try root(shared, "text", .Text)
        let text = json["text"]?.string ?? ""
        if try shared.text(obj: textId) != text { try shared.updateText(obj: textId, value: text) }
        let off = Offsets(text, shared.textEncoding)
        let writer = Writer(doc: shared)
        try writer.ranges(json, text: textId, off)
        try writer.objects(json, text: textId, objects: root(shared, "objects", .Map), utf16: Array(text.utf16), off)

        let props = try root(shared, "props", .Map)
        let sharedTrash = try shared.get(obj: props, key: "trashedAt") != nil
        var sharedKeys = json.filter { k, _ in
            k != "text" && !rangeMarks.contains { $0.0 == k } && !placedLists.contains(k) && !personalKeys.contains(k) && !deviceKeys.contains(k)
        }
        sharedKeys[tagsAreObjects] = .bool(true)
        var mine = json.filter { personalKeys.contains($0.key) && $0.key != "collapsed" && $0.key != "trashedAt" }
        if owner {
            sharedKeys["trashedAt"] = json["trashedAt"]
            try writer.map(sharedKeys, into: props)
        } else {
            // Only the owner's trash is everyone's. Someone else's is their own, unless the owner's is showing.
            if !sharedTrash { mine["trashedAt"] = json["trashedAt"] }
            try writer.map(sharedKeys, into: props, keep: ["trashedAt"])
        }
        try Writer(doc: personal).map(mine, into: root(personal, "props", .Map), keep: !owner && sharedTrash ? ["trashedAt"] : [])

        // Folds, as cursors into the shared text: rewritten whenever they change.
        let folds = try root(personal, "collapsed", .List)
        let want = (json["collapsed"]?.array ?? []).compactMap(\.int)
        if try self.folds(personal, shared: shared, textId: textId, text: text) != want {
            for i in (0..<personal.length(obj: folds)).reversed() { try personal.delete(obj: folds, index: i) }
            for (i, at) in want.enumerated() {
                let docAt = off.doc(at)
                let value: ScalarValue = docAt < shared.length(obj: textId)
                    ? .Bytes(Data(try shared.cursor(obj: textId, position: UInt64(docAt)).bytes)) : .String("end")
                try personal.insert(obj: folds, index: UInt64(i), value: value)
            }
        }
    }

    /// Writes a note as mapping version 1 holds it: formatVersion 1, with markers in its text.
    static let encoder: JSONEncoder = {
        let e = JSONEncoder()
        e.outputFormatting = NoteStore.encoder.outputFormatting
        e.dateEncodingStrategy = NoteStore.encoder.dateEncodingStrategy
        e.userInfo[Note.formatVersionKey] = 1
        return e
    }()

    /// The note's JSON, in formatVersion 1 as mapping version 1 expects.
    static func json(_ note: Note) throws -> [String: JSONValue] {
        guard case let .object(o) = try NoteStore.decoder.decode(JSONValue.self, from: encoder.encode(note)) else {
            throw Failure.unexpectedValue("note")
        }
        return o
    }

    // MARK: Documents → note

    /// The note the documents hold. `personal` is nil before this person has one (a note just shared
    /// with them); `device` is this device's copy of the note, for the keys each device keeps itself.
    public static func note(shared: Document, personal: Document?, device: Note?) throws -> Note {
        let textId = try root(shared, "text", .Text)
        let text = try shared.text(obj: textId)
        let off = Offsets(text, shared.textEncoding)
        let utf16 = Array(text.utf16)
        let reader = Reader(doc: shared)
        var json: [String: JSONValue] = ["text": .string(text)]

        if let personal {
            for (k, v) in try personal.mapEntries(obj: root(personal, "props", .Map)) { json[k] = try Reader(doc: personal).value(v) }
            let folds = try self.folds(personal, shared: shared, textId: textId, text: text)
            if !folds.isEmpty { json["collapsed"] = .array(folds.map { .int($0) }) }
        }
        let props = try root(shared, "props", .Map)
        for (k, v) in try shared.mapEntries(obj: props) { json[k] = try reader.value(v) }
        // Two devices that saved at once both set modifiedAt: the later time wins, whichever value Automerge picked.
        let times = try shared.getAll(obj: props, key: "modifiedAt").compactMap { v -> String? in
            if case let .Scalar(.String(t)) = v { t } else { nil }
        }
        if let latest = times.max() { json["modifiedAt"] = .string(latest) }
        if let device {
            for (k, v) in try self.json(device) where deviceKeys.contains(k) { json[k] = v }
        }

        var ranges: [String: [JSONValue]] = [:]
        for mark in try shared.marks(obj: textId) {
            guard let key = rangeMarks.first(where: { $0.1 == mark.name })?.0 else { continue }
            let at = off.utf16(Int(mark.start)), length = off.utf16(Int(mark.end)) - at
            var range: [JSONValue] = [.int(at), .int(length)]
            switch mark.value {
            case .Boolean(true) where key != "highlights": break
            case let .String(color) where key == "highlights": range.append(.string(color))
            default: continue
            }
            // Touching runs of the same value are one range.
            if case let .array(last)? = ranges[key]?.last, last.count == range.count,
               last[0].int! + last[1].int! == at, last.dropFirst(2) == range.dropFirst(2) {
                ranges[key]!.removeLast()
                range[0] = last[0]
                range[1] = .int(last[1].int! + length)
            }
            ranges[key, default: []].append(.array(range))
        }
        for (key, list) in ranges { json[key] = .array(list) }

        var lists: [String: [(Int, String, JSONValue)]] = [:]
        for o in try placed(shared, textId: textId, utf16: utf16, off) {
            guard let at = o.location else { continue }
            var fields = o.fields
            fields["location"] = .int(at)
            lists[o.list, default: []].append((at, o.key, .object(fields)))
        }
        for (list, items) in lists { json[list] = .array(items.sorted { ($0.0, $0.1) < ($1.0, $1.1) }.map(\.2)) }
        if json.removeValue(forKey: tagsAreObjects) != nil, json["tags"] == nil { json["tags"] = .array([]) }

        return try NoteStore.decoder.decode(Note.self, from: NoteStore.encoder.encode(JSONValue.object(json)))
    }

    /// The UTF-16 starts of the folded paragraphs, sorted.
    static func folds(_ personal: Document, shared: Document, textId: ObjId, text: String) throws -> [Int] {
        let off = Offsets(text, shared.textEncoding)
        let utf16 = Array(text.utf16)
        var out: Set<Int> = []
        for v in try personal.values(obj: root(personal, "collapsed", .List)) {
            switch v {
            case let .Scalar(.Bytes(bytes)):
                // A cursor from another document isn't ours to read.
                guard let at = try? shared.position(obj: textId, cursor: Cursor(bytes: Array(bytes))) else { continue }
                out.insert(paragraphStart(off.utf16(Int(at)), utf16))
            case .Scalar(.String("end")):
                out.insert(paragraphStart(utf16.count, utf16))
            default: continue
            }
        }
        return out.sorted()
    }

    // MARK: Objects

    struct Placed {
        let key: String
        let list: String
        let obj: ObjId
        let fields: [String: JSONValue]
        /// Where the object's mark is, in the document's own count; nil when it's at the end of the text.
        let mark: Int?
        /// Its UTF-16 location in the note; nil when its mark has gone (its character was deleted).
        let location: Int?
    }

    /// Anchors and checklist items mark a paragraph, not a U+FFFC: they belong wherever it starts.
    static func marksParagraph(_ list: String, _ fields: [String: JSONValue]) -> Bool {
        list == "anchors" || (list == "checklist" && fields["kind"] == .string("item"))
    }

    static func paragraphStart(_ at: Int, _ utf16: [UInt16]) -> Int {
        var i = min(at, utf16.count)
        while i > 0 && utf16[i - 1] != 0x0A { i -= 1 }
        return i
    }

    /// Every object in the lists this version knows, with where it is.
    static func placed(_ doc: Document, textId: ObjId, utf16: [UInt16], _ off: Offsets) throws -> [Placed] {
        var marks: [String: Int] = [:]
        for mark in try doc.marks(obj: textId) where mark.name.contains("/") { marks[mark.name] = Int(mark.start) }
        let reader = Reader(doc: doc)
        var out: [Placed] = []
        for (key, value) in try doc.mapEntries(obj: root(doc, "objects", .Map)) {
            let list = String(key.prefix { $0 != "/" })
            guard placedLists.contains(list), case let .Object(obj, .Map) = value else { continue }
            var fields: [String: JSONValue] = [:]
            for (k, v) in try doc.mapEntries(obj: obj) { fields[k] = try reader.value(v) }
            let atEnd = fields.removeValue(forKey: "location") == .string("end")
            let mark = atEnd ? nil : marks[key]
            var location = atEnd ? utf16.count : mark.map { off.utf16($0) }
            if let at = location, marksParagraph(list, fields) { location = paragraphStart(at, utf16) }
            out.append(Placed(key: key, list: list, obj: obj, fields: fields, mark: mark, location: location))
        }
        return out
    }

    // MARK: Writing

    struct Writer {
        let doc: Document

        /// Marks the text so its range marks match the note's range lists.
        func ranges(_ json: [String: JSONValue], text: ObjId, _ off: Offsets) throws {
            let n = Int(doc.length(obj: text))
            let marks = try doc.marks(obj: text)
            for (key, name) in NoteSync.rangeMarks {
                var want = [ScalarValue?](repeating: nil, count: n), have = want
                for case let .array(r) in json[key]?.array ?? [] where r.count >= 2 {
                    guard let at = r[0].int, let length = r[1].int else { continue }
                    let value: ScalarValue = key == "highlights" ? .String(r.count > 2 ? r[2].string ?? "yellow" : "yellow") : .Boolean(true)
                    for i in off.doc(at)..<max(off.doc(at), off.doc(at + length)) { want[i] = value }
                }
                for mark in marks where mark.name == name {
                    for i in Int(mark.start)..<min(Int(mark.end), n) { have[i] = mark.value }
                }
                var i = 0
                while i < n {
                    guard want[i] != have[i] else { i += 1; continue }
                    var j = i + 1
                    while j < n && want[j] == want[i] && want[j] != have[j] { j += 1 }
                    // Typing at the end of a run continues it, as on the Mac. Removing never spreads.
                    try doc.mark(obj: text, start: UInt64(i), end: UInt64(j), expand: want[i] == nil ? .none : .after,
                                 name: name, value: want[i] ?? .Null)
                    i = j
                }
            }
        }

        /// Matches the note's objects to the document's by list and location, then adds, updates and
        /// removes. An object that stayed put (or moved with its text) keeps its key.
        func objects(_ json: [String: JSONValue], text: ObjId, objects: ObjId, utf16: [UInt16], _ off: Offsets) throws {
            var pool: [String: [Placed]] = [:]
            var gone: [Placed] = []
            for o in try NoteSync.placed(doc, textId: text, utf16: utf16, off) {
                if let at = o.location { pool["\(o.list) \(at)", default: []].append(o) } else { gone.append(o) }
            }
            for list in NoteSync.placedLists {
                for case var .object(fields) in json[list]?.array ?? [] {
                    guard let at = fields.removeValue(forKey: "location")?.int else { continue }
                    let atEnd = at >= utf16.count
                    if atEnd { fields["location"] = .string("end") }
                    let markAt = atEnd ? nil : off.doc(at)
                    let key: String, obj: ObjId, oldMark: Int?
                    if let match = pool["\(list) \(at)"]?.popLast() {
                        (key, obj, oldMark) = (match.key, match.obj, match.mark)
                    } else {
                        key = "\(list)/\(NoteSync.newKey())"
                        obj = try doc.putObject(obj: objects, key: key, ty: .Map)
                        oldMark = nil
                    }
                    try map(fields, into: obj, cells: list == "tables")
                    if oldMark != markAt {
                        if let m = oldMark { try unmark(text, m, key) }
                        if let m = markAt { try doc.mark(obj: text, start: UInt64(m), end: UInt64(m + 1), expand: .none, name: key, value: .Boolean(true)) }
                    }
                }
            }
            for o in gone + pool.values.joined() {
                try doc.delete(obj: objects, key: o.key)
                if let m = o.mark { try unmark(text, m, o.key) }
            }
        }

        func unmark(_ text: ObjId, _ at: Int, _ name: String) throws {
            try doc.mark(obj: text, start: UInt64(at), end: UInt64(at + 1), expand: .none, name: name, value: .Null)
        }

        /// Makes the map at `obj` hold `values`, key by key, so concurrent changes to other keys merge.
        /// Keys in `keep` are left alone when `values` doesn't have them. With `cells`, a `cells` grid is
        /// kept as lists of texts.
        func map(_ values: [String: JSONValue], into obj: ObjId, keep: Set<String> = [], cells: Bool = false) throws {
            for (k, _) in try doc.mapEntries(obj: obj) where values[k] == nil && !keep.contains(k) {
                try doc.delete(obj: obj, key: k)
            }
            let reader = Reader(doc: doc)
            for (k, v) in values {
                let current = try doc.get(obj: obj, key: k)
                switch (v, current) {
                case let (.array(rows), _) where cells && k == "cells":
                    let list: ObjId
                    if case let .Object(id, .List)? = current { list = id } else { list = try doc.putObject(obj: obj, key: k, ty: .List) }
                    try self.cells(rows.map { $0.array?.map { $0.string ?? "" } ?? [] }, in: list)
                case let (.object(m), .Object(id, .Map)?):
                    try map(m, into: id)
                default:
                    if try current.map(reader.value) != v { try put(v, key: k, in: obj) }
                }
            }
        }

        /// A table's cells, each its own text: rows and columns are added and removed as list changes,
        /// and each cell's text as a text change, so typing in different cells merges.
        func cells(_ rows: [[String]], in list: ObjId) throws {
            func strings(_ row: ObjId) throws -> [String] {
                try doc.values(obj: row).map { v in
                    guard case let .Object(t, .Text) = v else { throw Failure.unexpectedValue("cell") }
                    return try doc.text(obj: t)
                }
            }
            func row(_ i: Int) throws -> ObjId {
                guard case let .Object(r, .List)? = try doc.get(obj: list, index: UInt64(i)) else { throw Failure.unexpectedValue("row") }
                return r
            }
            func newCell(_ row: ObjId, _ j: Int, _ s: String) throws {
                let t = try doc.insertObject(obj: row, index: UInt64(j), ty: .Text)
                try doc.spliceText(obj: t, start: 0, delete: 0, value: s)
            }
            let n = Int(doc.length(obj: list))
            if n != rows.count {
                let old = try (0..<n).map { try strings(row($0)) }
                try apply(rows.difference(from: old), to: list) { i, cells in
                    let r = try doc.insertObject(obj: list, index: UInt64(i), ty: .List)
                    for (j, s) in cells.enumerated() { try newCell(r, j, s) }
                }
            }
            for (i, cells) in rows.enumerated() {
                let r = try row(i)
                let old = try strings(r)
                if old.count != cells.count { try apply(cells.difference(from: old), to: r) { j, s in try newCell(r, j, s) } }
                for (j, s) in cells.enumerated() {
                    guard case let .Object(t, .Text)? = try doc.get(obj: r, index: UInt64(j)) else { throw Failure.unexpectedValue("cell") }
                    if try doc.text(obj: t) != s { try doc.updateText(obj: t, value: s) }
                }
            }
        }

        func apply<T>(_ diff: CollectionDifference<T>, to list: ObjId, insert: (Int, T) throws -> Void) throws {
            for case let .remove(i, _, _) in diff.removals.reversed() { try doc.delete(obj: list, index: UInt64(i)) }
            for case let .insert(i, e, _) in diff.insertions { try insert(i, e) }
        }

        func put(_ v: JSONValue, key: String, in obj: ObjId) throws {
            if let s = v.scalar { return try doc.put(obj: obj, key: key, value: s) }
            let child = try doc.putObject(obj: obj, key: key, ty: v.array != nil ? .List : .Map)
            try fill(child, v)
        }

        func fill(_ obj: ObjId, _ v: JSONValue) throws {
            switch v {
            case let .array(a):
                for (i, e) in a.enumerated() {
                    if let s = e.scalar { try doc.insert(obj: obj, index: UInt64(i), value: s); continue }
                    try fill(doc.insertObject(obj: obj, index: UInt64(i), ty: e.array != nil ? .List : .Map), e)
                }
            case let .object(m):
                for (k, e) in m { try put(e, key: k, in: obj) }
            default: break
            }
        }
    }

    static func newKey() -> String {
        String(UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(16)).lowercased()
    }

    // MARK: Reading

    struct Reader {
        let doc: Document

        func value(_ v: Value) throws -> JSONValue {
            switch v {
            case let .Scalar(s):
                switch s {
                case let .String(x): return .string(x)
                case let .Int(x): return .int(Int(x))
                case let .Uint(x): return .int(Int(x))
                case let .F64(x): return .double(x)
                case let .Boolean(x): return .bool(x)
                case .Null: return .null
                default: throw Failure.unexpectedValue("\(s)")
                }
            case let .Object(id, .List): return .array(try doc.values(obj: id).map(value))
            case let .Object(id, .Map):
                var m: [String: JSONValue] = [:]
                for (k, e) in try doc.mapEntries(obj: id) { m[k] = try value(e) }
                return .object(m)
            case let .Object(id, .Text): return .string(try doc.text(obj: id))
            }
        }
    }
}

/// UTF-16 offsets (the note format's) ↔ the document's own indexes, which count however its text
/// encoding says: unicode scalars for any document loaded from bytes or made by `automerge-repo-swift`.
struct Offsets {
    private var toDoc = [0], toUTF16 = [0]

    init(_ text: String, _ encoding: TextEncoding) {
        var u = 0, d = 0
        func step(_ du: Int, _ dd: Int) {
            toDoc += repeatElement(d, count: du - 1)
            toUTF16 += repeatElement(u, count: dd - 1)
            u += du
            d += dd
            toDoc.append(d)
            toUTF16.append(u)
        }
        switch encoding {
        case .unicodeScalar: text.unicodeScalars.forEach { step($0.utf16.count, 1) }
        case .utf16: text.unicodeScalars.forEach { step($0.utf16.count, $0.utf16.count) }
        case .utf8: text.unicodeScalars.forEach { step($0.utf16.count, $0.utf8.count) }
        case .graphemeCluster: text.forEach { step($0.utf16.count, 1) }
        }
    }

    func doc(_ utf16: Int) -> Int { toDoc[min(max(utf16, 0), toDoc.count - 1)] }
    func utf16(_ doc: Int) -> Int { toUTF16[min(max(doc, 0), toUTF16.count - 1)] }
}

extension JSONValue {
    var string: String? { if case let .string(s) = self { s } else { nil } }
    var int: Int? { if case let .int(i) = self { i } else { nil } }
    var array: [JSONValue]? { if case let .array(a) = self { a } else { nil } }

    var scalar: ScalarValue? {
        switch self {
        case .null: .Null
        case let .bool(b): .Boolean(b)
        case let .int(i): .Int(Int64(i))
        case let .double(d): .F64(d)
        case let .string(s): .String(s)
        case .array, .object: nil
        }
    }
}
