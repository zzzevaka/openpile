import Foundation

/// What other devices get of the notes, folders and attachments, and how their changes come in.
/// `Sync` carries it; here is what has changed and which version wins.
///
/// Every thing is a record: a name ("note-<id>") and a content of texts by key. Triggers note what
/// has changed, whoever changes it, also the command line. The content that the server had last is
/// kept, so it is known which side has changed what.
extension Storage {
    typealias Content = [String: String]

    struct Outgoing {
        var content: Content
        /// What the server needs to know which version this one follows. Nil: it has none.
        var system: String?
        /// The file of an attachment that the server does not have.
        var file: String?
    }

    static let replicaSchema = """
        -- Not sent yet. Without a row of its own: deleted.
        CREATE TABLE IF NOT EXISTS sync_pending (name TEXT PRIMARY KEY, changed_at INTEGER NOT NULL);
        -- As the server had it last.
        CREATE TABLE IF NOT EXISTS sync_base (name TEXT PRIMARY KEY, content TEXT NOT NULL, system TEXT NOT NULL);
        -- Attachments that came before their notes.
        CREATE TABLE IF NOT EXISTS sync_waiting (id TEXT PRIMARY KEY, item_id TEXT NOT NULL, kind TEXT NOT NULL, path TEXT NOT NULL, text TEXT, in_text INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS sync_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);

        """ + [
            ("items", "INSERT", "", "note", "new.id"),
            ("items", "DELETE", "", "note", "old.id"),
            ("items", "UPDATE", "OF place, moved_at, position, own_text, title_user, text_user, title_ai, text_ai, suggested_tags, remind_start, repeat_every, repeat_unit", "note", "new.id"),
            ("item_tags", "INSERT", "", "note", "new.item_id"),
            ("item_tags", "DELETE", "", "note", "old.item_id"),
            ("comments", "INSERT", "", "note", "new.item_id"),
            ("comments", "DELETE", "", "note", "old.item_id"),
            ("attachments", "INSERT", "", "attachment", "new.id"),
            ("attachments", "DELETE", "", "attachment", "old.id"),
            ("attachments", "UPDATE", "OF text, in_text", "attachment", "new.id"),
            ("folders", "INSERT", "", "folder", "new.id"),
            ("folders", "DELETE", "", "folder", "old.id"),
            ("folders", "UPDATE", "OF name, locked", "folder", "new.id"),
        ].map { table, event, columns, kind, id in
            """
            CREATE TRIGGER IF NOT EXISTS sync_\(table)_\(event.lowercased()) AFTER \(event) \(columns) ON \(table) BEGIN
              INSERT INTO sync_pending VALUES ('\(kind)-' || \(id), CAST(unixepoch('subsec') * 1000 AS INTEGER))
              ON CONFLICT(name) DO UPDATE SET changed_at=excluded.changed_at;
            END;

            """
        }.joined()

    // MARK: Out

    /// The records that the server does not have as they are here; `exists`: not deleted.
    func unsent() throws -> [(name: String, exists: Bool)] {
        try read {
            try db.rows("""
                SELECT name, CASE substr(name, 1, instr(name, '-') - 1)
                  WHEN 'note' THEN EXISTS (SELECT 1 FROM items WHERE id = substr(p.name, 6))
                  WHEN 'folder' THEN EXISTS (SELECT 1 FROM folders WHERE id = substr(p.name, 8))
                  ELSE EXISTS (SELECT 1 FROM attachments WHERE id = substr(p.name, 12)) END
                FROM sync_pending p ORDER BY p.rowid
                """) { ($0.text(0)!, $0.int(1) == 1) }
        }
    }

    /// Nil if it has been deleted.
    func outgoing(_ name: String) throws -> Outgoing? {
        try read {
            guard let record = RecordName(name), let mine = try content(record) else { return nil }
            let base = try base(name)
            // Keys of a newer version of the app stay as they are.
            var content = (base?.content ?? [:]).filter { !record.kind.keys.contains($0.key) }.merging(mine) { $1 }
            content[Self.changed] = try changedAt(name).map(String.init)
            let file = record.kind == .attachment && base == nil ? try db.rows("SELECT path FROM attachments WHERE id=?1", record.id) { $0.text(0)! }.first : nil
            return Outgoing(content: content, system: base?.system, file: file)
        }
    }

    /// The server has taken it.
    func sent(_ name: String, _ content: Content, system: String) throws {
        try write {
            guard let record = RecordName(name) else { return }
            try setBase(name, content, system)
            // Not if it has changed meanwhile.
            if try self.content(record) == content.only(record.kind.keys) { try settle(name) }
        }
    }

    func sentDeletion(of name: String) throws {
        try write {
            try settle(name)
            try db.run("DELETE FROM sync_base WHERE name=?1", name)
        }
    }

    /// The server has nothing of what is here: everything is to be sent.
    func sendEverything() throws { try write { try queueEverything() } }

    /// What has been changed or deleted here and not been sent yet keeps its time.
    func queueEverything() throws {
        try db.script("""
            DELETE FROM sync_base;
            INSERT OR IGNORE INTO sync_pending SELECT 'folder-' || id, 0 FROM folders;
            INSERT OR IGNORE INTO sync_pending SELECT 'note-' || id, created_at FROM items;
            INSERT OR IGNORE INTO sync_pending SELECT 'attachment-' || id, 0 FROM attachments;
            """)
    }

    /// Before anything is sent or received. If it is another one than before, it gets everything, and nothing that the
    /// old one has said counts.
    func use(server: String) throws {
        guard try state("server") != server else { return }
        try write {
            try db.script("DELETE FROM sync_state")
            try queueEverything()
        }
        try setState("server", server)
    }

    /// The server's copy is gone, with everybody's consent: only new changes are sent.
    func forgetServer() throws { try write { try db.script("DELETE FROM sync_base; DELETE FROM sync_pending;") } }

    func state(_ key: String) throws -> String? { try read { try db.rows("SELECT value FROM sync_state WHERE key=?1", key) { $0.text(0) }.first ?? nil } }

    func setState(_ key: String, _ value: String?) throws {
        _ = try read {
            if let value { try db.run("INSERT OR REPLACE INTO sync_state VALUES (?1, ?2)", key, value) } else { try db.run("DELETE FROM sync_state WHERE key=?1", key) }
        }
    }

    // MARK: In

    /// Whether a file has to come with this record.
    func needsFile(_ name: String) throws -> Bool {
        guard let record = RecordName(name), record.kind == .attachment else { return false }
        return try read { try db.rows("SELECT 1 FROM attachments WHERE id=?1 UNION SELECT 1 FROM sync_waiting WHERE id=?1", record.id) { _ in }.isEmpty }
    }

    /// Takes over what another device has changed. `file`: the name of an attachment's file, which is in
    /// its place already. Returns whether it is in use.
    @discardableResult
    func receive(_ name: String, _ theirs: Content, system: String, file: String? = nil) throws -> Bool {
        try write {
            guard let record = RecordName(name) else { return false }
            let mine = try content(record), changed = try changedAt(name)
            // Deleted here, which the server does not know yet.
            if mine == nil, changed != nil { return false }
            let base = try base(name)?.content ?? [:]
            let later = (changed ?? 0) > (theirs[Self.changed].flatMap { Int($0) } ?? 0)
            let merged = mine.map { Self.merge($0, theirs.only(record.kind.keys), base: base, mineIsLater: later) } ?? theirs.only(record.kind.keys)
            var used = false
            if merged != mine { used = try put(record, merged, file: file) }
            try setBase(name, theirs, system)
            if try self.content(record).map({ $0 == theirs.only(record.kind.keys) }) ?? (record.kind == .attachment) {
                try settle(name)
            } else {
                try db.run("INSERT INTO sync_pending VALUES (?1, ?2) ON CONFLICT(name) DO UPDATE SET changed_at=?2", name, changed ?? Int(Date.now.timeIntervalSince1970 * 1000))
            }
            return used
        }
    }

    /// Deleted on another device, also if it has been changed here. Returns files to remove.
    func receiveDeletion(of name: String) throws -> [String] {
        try write {
            guard let record = RecordName(name) else { return [] }
            var files: [String] = []
            switch record.kind {
            case .note:
                files = try db.rows("SELECT path FROM attachments WHERE item_id=?1", record.id) { $0.text(0)! }
                try db.run("DELETE FROM items WHERE id=?1", record.id)
                try db.run("DELETE FROM items_fts WHERE item_id=?1", record.id)
                try dropUnusedTags()
            case .folder:
                // The other device says where its notes go: to the stack, or to the folder it was merged into.
                // Until then they are shown on the stack.
                try db.run("DELETE FROM folders WHERE id=?1", record.id)
            case .attachment:
                files = try db.rows("SELECT path FROM attachments WHERE id=?1 UNION SELECT path FROM sync_waiting WHERE id=?1", record.id) { $0.text(0)! }
                let item = try db.rows("SELECT item_id FROM attachments WHERE id=?1", record.id) { $0.text(0)! }.first
                try db.run("DELETE FROM attachments WHERE id=?1", record.id)
                try db.run("DELETE FROM sync_waiting WHERE id=?1", record.id)
                if let item { try reindex(item) }
            }
            try settle(name)
            try db.run("DELETE FROM sync_base WHERE name=?1", name)
            return files
        }
    }

    /// What has changed on one side only is taken from there. On both: from the later one, and of tags
    /// what each side has added and removed.
    static func merge(_ mine: Content, _ theirs: Content, base: Content, mineIsLater: Bool) -> Content {
        var merged: Content = [:]
        for key in Set(mine.keys).union(theirs.keys) {
            let (m, t, b) = (mine[key], theirs[key], base[key])
            merged[key] = if m == b { t } else if t == b { m } else if key == "tags" { mergeTags(m, t, b) }
                else if key == "comments" { mergeComments(m, t, b) } else { mineIsLater ? m : t }
        }
        return merged
    }

    private static func mergeTags(_ mine: String?, _ theirs: String?, _ base: String?) -> String? {
        let mine = decodeList(mine), before = Set(decodeList(base).compactMap(TagName.key))
        let mineKeys = Set(mine.compactMap(TagName.key)), theirs = decodeList(theirs), theirKeys = Set(theirs.compactMap(TagName.key))
        let kept = mine.filter { tag in TagName.key(tag).map { theirKeys.contains($0) || !before.contains($0) } ?? false }
        let added = theirs.filter { tag in TagName.key(tag).map { !mineKeys.contains($0) && !before.contains($0) } ?? false }
        return encodeList(kept + added)
    }

    /// Comments are only added and deleted: what either side has added stays, what either has deleted goes.
    private static func mergeComments(_ mine: String?, _ theirs: String?, _ base: String?) -> String? {
        let mine = decodeComments(mine), theirs = decodeComments(theirs), before = Set(decodeComments(base).map(\.id))
        let mineIds = Set(mine.map(\.id)), theirIds = Set(theirs.map(\.id))
        let kept = mine.filter { theirIds.contains($0.id) || !before.contains($0.id) }
        let added = theirs.filter { !mineIds.contains($0.id) && !before.contains($0.id) }
        return encodeComments(kept + added)
    }

    /// As a record has them. `at`: ms UTC.
    private struct SharedComment: Codable {
        var id: String
        var at: Int
        var author: String?
        var text: String
    }

    private static func encodeComments(_ comments: [SharedComment]) -> String? {
        guard !comments.isEmpty else { return nil }
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        return String(decoding: try! encoder.encode(comments.sorted { ($0.at, $0.id) < ($1.at, $1.id) }), as: UTF8.self)
    }

    private static func decodeComments(_ text: String?) -> [SharedComment] {
        text.flatMap { try? JSONDecoder().decode([SharedComment].self, from: Data($0.utf8)) } ?? []
    }

    // MARK: -

    /// When this side changed it, ms UTC.
    private static let changed = "changed"

    private static func encodeList(_ list: [String]) -> String? {
        list.isEmpty ? nil : String(decoding: try! JSONEncoder().encode(list.sorted()), as: UTF8.self)
    }

    private static func decodeList(_ text: String?) -> [String] { text.flatMap { try? JSONDecoder().decode([String].self, from: Data($0.utf8)) } ?? [] }

    private func settle(_ name: String) throws { try db.run("DELETE FROM sync_pending WHERE name=?1", name) }

    private func changedAt(_ name: String) throws -> Int? { try db.rows("SELECT changed_at FROM sync_pending WHERE name=?1", name) { $0.int(0)! }.first }

    private func base(_ name: String) throws -> (content: Content, system: String)? {
        try db.rows("SELECT content, system FROM sync_base WHERE name=?1", name) {
            (try JSONDecoder().decode(Content.self, from: Data($0.text(0)!.utf8)), $0.text(1)!)
        }.first
    }

    private func setBase(_ name: String, _ content: Content, _ system: String) throws {
        try db.run("INSERT OR REPLACE INTO sync_base VALUES (?1, ?2, ?3)", name, String(decoding: try JSONEncoder().encode(content), as: UTF8.self), system)
    }

    /// As it is here. Nil if there is none.
    private func content(_ record: RecordName) throws -> Content? {
        let columns = switch record.kind {
        case .note: """
            created_at, place, moved_at, own_text, title_user, text_user, title_ai, text_ai, NULLIF(suggested_tags, '[]'),
            remind_start || '|' || COALESCE(repeat_every, '') || '|' || COALESCE(repeat_unit, ''), position FROM items
            """
        case .folder: "name, NULLIF(locked, 0) FROM folders"
        case .attachment: "item_id, kind, text, NULLIF(in_text, 0), path FROM attachments"
        }
        guard var found = try db.rows("SELECT \(columns) WHERE id=?1", record.id, map: { row in
            Content(uniqueKeysWithValues: record.kind.columns.enumerated().compactMap { i, key in row.text(Int32(i)).map { (key, $0) } })
        }).first else { return nil }
        if record.kind == .note {
            let tags = try db.rows("SELECT t.name FROM item_tags it JOIN tags t ON t.id=it.tag_id WHERE it.item_id=?1", record.id) { $0.text(0)! }
            found["tags"] = Self.encodeList(tags)
            found["comments"] = Self.encodeComments(try db.rows("SELECT id, created_at, author, text FROM comments WHERE item_id=?1", record.id) {
                SharedComment(id: $0.text(0)!, at: $0.int(1)!, author: $0.text(2), text: $0.text(3)!)
            })
        }
        // Every device has its own name for the file.
        if let path = found["type"] { found["type"] = path.split(separator: ".").last.map(String.init) }
        return found
    }

    private func put(_ record: RecordName, _ content: Content, file: String?) throws -> Bool {
        let id = record.id
        switch record.kind {
        case .note:
            let reminder = content["reminder"]?.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
            let repeating = reminder?.count == 3 && Int(reminder![1]) != nil
            // Its card is made where the note was.
            try db.run("""
                INSERT INTO items(id, created_at, job, job_status, queued_at) VALUES (?1, ?2, ?3, 'completed', ?2) ON CONFLICT(id) DO NOTHING
                """, id, content["created"].flatMap { Int($0) } ?? 0, Self.newId())
            try db.run("""
                UPDATE items SET place=?2, moved_at=?3, own_text=?4, title_user=?5, text_user=?6, title_ai=?7, text_ai=?8, suggested_tags=?9,
                  remind_start=?10, repeat_every=?11, repeat_unit=?12, position=?13 WHERE id=?1
                """, id, content["place"] ?? "stack", content["moved"].flatMap { Int($0) }, content["words"], content["title"], content["text"], content["titleAI"],
                content["textAI"], content["suggested"] ?? "[]", reminder?[0], repeating ? Int(reminder![1]) : nil, repeating ? reminder![2] : nil,
                content["position"].flatMap { Int($0) })
            try db.run("DELETE FROM item_tags WHERE item_id=?1", id)
            for tag in Self.decodeList(content["tags"]) {
                guard let key = TagName.key(tag) else { continue }
                try db.run("INSERT OR IGNORE INTO tags(id, name, norm) VALUES (?1, ?2, ?3)", Self.newId(), tag, key)
                try db.run("INSERT OR IGNORE INTO item_tags(item_id, tag_id) SELECT ?1, id FROM tags WHERE norm=?2", id, key)
            }
            try dropUnusedTags()
            try db.run("DELETE FROM comments WHERE item_id=?1", id)
            for comment in Self.decodeComments(content["comments"]) {
                try db.run("INSERT OR REPLACE INTO comments(id, item_id, created_at, author, text) VALUES (?1, ?2, ?3, ?4, ?5)",
                           comment.id, id, comment.at, comment.author, comment.text)
            }
            for waiting in try db.rows("SELECT id FROM sync_waiting WHERE item_id=?1 ORDER BY rowid", id, map: { $0.text(0)! }) {
                try db.run("INSERT INTO attachments(id, item_id, kind, path, text, in_text) SELECT id, item_id, kind, path, text, in_text FROM sync_waiting WHERE id=?1", waiting)
                try db.run("DELETE FROM sync_waiting WHERE id=?1", waiting)
                try settle("attachment-\(waiting)")
            }
            try reindex(id)
        case .folder:
            guard let name = content["name"], let key = TagName.key(name) else { return false }
            var locked = content["locked"] == "1"
            // The same name on two devices: one folder, the one with the smaller id on both. Locked if either was.
            if let twin = try db.rows("SELECT id, locked FROM folders WHERE norm=?1 AND id<>?2", key, id, map: { ($0.text(0)!, $0.int(1) == 1) }).first {
                let (kept, dropped) = twin.0 < id ? (twin.0, id) : (id, twin.0)
                locked = locked || twin.1
                try db.run("DELETE FROM folders WHERE id=?1", dropped)
                try db.run("UPDATE items SET place=?1 WHERE place=?2", kept, dropped)
                if dropped == id {
                    if locked { try db.run("UPDATE folders SET locked=1 WHERE id=?1", kept) }
                    return false
                }
            }
            try db.run("INSERT INTO folders(id, name, norm, locked) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(id) DO UPDATE SET name=?2, norm=?3, locked=?4",
                       id, name, key, locked)
        case .attachment:
            let inText = content["inText"] == "1", text = content["text"]
            try db.run("UPDATE sync_waiting SET text=?1, in_text=?2 WHERE id=?3", text, inText, id)
            if let item = try db.rows("SELECT item_id FROM attachments WHERE id=?1", id, map: { $0.text(0)! }).first {
                try db.run("UPDATE attachments SET text=?1, in_text=?2 WHERE id=?3", text, inText, id)
                try reindex(item)
            } else if let file, let item = content["note"], let kind = content["kind"] {
                let there = try !db.rows("SELECT 1 FROM items WHERE id=?1", item) { _ in }.isEmpty
                try db.run("INSERT INTO \(there ? "attachments" : "sync_waiting")(id, item_id, kind, path, text, in_text) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", id, item, kind, file, text, inText)
                if there { try reindex(item) }
                return true
            }
        }
        return false
    }
}

/// "note-<id>"
private struct RecordName {
    enum Kind: String {
        case note, folder, attachment

        /// What the columns in `Storage.content` are called.
        var columns: [String] {
            switch self {
            case .note: ["created", "place", "moved", "words", "title", "text", "titleAI", "textAI", "suggested", "reminder", "position"]
            case .folder: ["name", "locked"]
            case .attachment: ["note", "kind", "text", "inText", "type"]
            }
        }

        var keys: Set<String> { Set(columns + (self == .note ? ["tags", "comments"] : [])) }
    }

    var kind: Kind
    var id: String

    init?(_ name: String) {
        let parts = name.split(separator: "-", maxSplits: 1)
        guard parts.count == 2, let kind = Kind(rawValue: String(parts[0])) else { return nil }
        (self.kind, id) = (kind, String(parts[1]))
    }
}

private extension Storage.Content {
    func only(_ keys: Set<String>) -> Storage.Content { filter { keys.contains($0.key) } }
}
