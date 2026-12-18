import Foundation

/// The notes, their attachments and tags, the search, and the queue of cards to make. The only
/// code that knows SQL, with `Replica`. Safe on any thread.
final class Storage: @unchecked Sendable {
    let db: Database
    private let lock = NSLock()

    private static let version = 2
    private static let schema = """
        -- Time: ms UTC. Files: names in the app's folder for attachments.
        CREATE TABLE items (
          id             TEXT PRIMARY KEY,
          created_at     INTEGER NOT NULL,
          place          TEXT NOT NULL DEFAULT 'stack', -- stack, archive or the id of a folder
          moved_at       INTEGER,            -- there
          position       INTEGER,            -- set by dragging, see `rank`; NULL: where its time puts it
          own_text       TEXT,               -- typed or dictated by the user
          title_user     TEXT,               -- edits by the user, never written by the model
          text_user      TEXT,
          title_ai       TEXT,
          text_ai        TEXT,
          suggested_tags TEXT NOT NULL DEFAULT '[]',

          -- Making the card. `job` changes when it is started anew: an answer for an older one is dropped.
          job            TEXT NOT NULL,
          job_status     TEXT NOT NULL,
          job_error      TEXT,
          attempts       INTEGER NOT NULL DEFAULT 0,
          queued_at      INTEGER NOT NULL,
          retry_at       INTEGER,

          remind_start   TEXT,               -- "2026-12-13T09:00", wall-clock time
          repeat_every   INTEGER,            -- NULL: one time
          repeat_unit    TEXT
        );
        CREATE INDEX items_created ON items(place, created_at DESC);
        CREATE INDEX items_queue ON items(job_status, queued_at);

        CREATE TABLE attachments (
          id         TEXT PRIMARY KEY,
          item_id    TEXT NOT NULL REFERENCES items(id) ON DELETE CASCADE,
          kind       TEXT NOT NULL,          -- image, audio
          path       TEXT NOT NULL,
          text       TEXT,                   -- read in the picture or heard in the recording; NULL: not yet
          in_text    INTEGER NOT NULL DEFAULT 0 -- what was heard is part of own_text already
        );
        CREATE INDEX attachments_item ON attachments(item_id);

        CREATE TABLE tags (
          id   TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          norm TEXT NOT NULL UNIQUE
        );

        CREATE TABLE item_tags (
          item_id TEXT NOT NULL REFERENCES items(id) ON DELETE CASCADE,
          tag_id  TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
          PRIMARY KEY (item_id, tag_id)
        );

        -- Search, kept up to date by `reindex`.
        CREATE VIRTUAL TABLE items_fts USING fts5(item_id UNINDEXED, title, text, body, tags, tokenize = 'trigram');
        """

    init(_ file: URL) throws {
        db = try Database(file)
        try db.transaction {
            switch try db.rows("PRAGMA user_version", map: { $0.int(0) ?? 0 })[0] {
            case 0: try db.script(Self.schema)
            // The trigger is made again below, for the new column too.
            case 1: try db.script("ALTER TABLE items ADD COLUMN position INTEGER; DROP TRIGGER IF EXISTS sync_items_update;")
            default: return
            }
            try db.script("PRAGMA user_version=\(Self.version)")
        }
        try db.transaction {
            try db.script("""
                CREATE TABLE IF NOT EXISTS folders (id TEXT PRIMARY KEY, name TEXT NOT NULL, norm TEXT NOT NULL UNIQUE, locked INTEGER NOT NULL DEFAULT 0);
                -- author NULL: the user
                CREATE TABLE IF NOT EXISTS comments (id TEXT PRIMARY KEY, item_id TEXT NOT NULL REFERENCES items(id) ON DELETE CASCADE,
                  created_at INTEGER NOT NULL, author TEXT, text TEXT NOT NULL);
                CREATE INDEX IF NOT EXISTS comments_item ON comments(item_id, created_at);
                """)
            // Folders of before they could be locked; the trigger is made again below, for that column too.
            if try db.rows("SELECT 1 FROM pragma_table_info('folders') WHERE name='locked'", map: { _ in }).isEmpty {
                try db.script("ALTER TABLE folders ADD COLUMN locked INTEGER NOT NULL DEFAULT 0; DROP TRIGGER IF EXISTS sync_folders_update;")
            }
            let first = try db.rows("SELECT 1 FROM sqlite_master WHERE name='sync_pending'", map: { _ in }).isEmpty
            try db.script(Self.replicaSchema)
            if first { try queueEverything() }
        }
    }

    func read<T>(_ body: () throws -> T) throws -> T { try lock.withLock(body) }
    func write<T>(_ body: () throws -> T) throws -> T { try lock.withLock { try db.transaction(body) } }
    static func newId() -> String { UUID().uuidString.lowercased() }

    /// Runs a statement about one row; throws if there is none.
    private func change(_ sql: String, _ arguments: Any?...) throws {
        if try db.run(sql, arguments: arguments) == 0 { throw CoreError.notFound }
    }

    /// Changes whenever another process has written something.
    func dataVersion() throws -> Int { try read { try db.rows("PRAGMA data_version") { $0.int(0) ?? 0 }[0] } }

    // MARK: Notes

    /// A file that is in its place already.
    struct NewFile {
        var kind: AttachmentKind
        var path: String
        /// What was heard in a recording, if it is part of the note's text already.
        var text: String?
    }

    /// `at`: when it was made, which can be earlier, as by the share sheet while the app was
    /// closed. "Remind me in an hour" counts from that moment.
    @discardableResult
    func create(_ text: String?, files: [NewFile] = [], in place: Place = .stack, at: Date = .now) throws -> String {
        let text = text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if text.isEmpty, files.isEmpty { throw CoreError.emptyNote }
        return try write {
            let id = Self.newId(), place = try existing(place)
            try db.run("INSERT INTO items(id, created_at, place, own_text, job, job_status, queued_at) VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6)",
                       id, at, place.key, text.isEmpty ? nil : text, Self.newId(), Date.now)
            for file in files { try insert(file, into: id) }
            // A new note is on top, also of one that has just been dragged there.
            if let top = try ranks(in: place).first, top.id != id { try setPosition(id, top.rank + Self.step) }
            try reindex(id)
            return id
        }
    }

    /// `hidingLocked`: one in a locked folder, or in one that this device does not know yet, is not found.
    func item(_ id: String, hidingLocked: Bool = false) throws -> Item {
        try read {
            guard let item = try load(where: "i.id=?1" + (hidingLocked ? " AND \(Self.notLocked)" : ""), [id]).first else { throw CoreError.notFound }
            return item
        }
    }

    /// Notes that are on the stack, in the archive or in a folder that is not locked. Not those in a folder that has not
    /// come from another device yet: it may be a locked one.
    private static let notLocked = "(i.place IN ('stack', 'archive') OR i.place IN (SELECT id FROM folders WHERE locked=0))"

    /// Newest first, unless the user has put them in another order; in the archive what has been put there last. `query` searches titles, texts
    /// and tags, `tag` is a tag name. `hidingLocked`: not the notes of locked folders.
    func items(in place: Place, query: String = "", tag: String? = nil, limit: Int = 500, hidingLocked: Bool = false) throws -> [Item] {
        var filter = Self.isIn(place) + (hidingLocked ? " AND \(Self.notLocked)" : ""), arguments: [Any?] = [place.key]
        func add(_ condition: String, _ argument: String) {
            arguments.append(argument)
            filter += " AND i.id IN (\(condition.replacing("?", with: "?\(arguments.count)")))"
        }
        if let tag {
            guard let key = TagName.key(tag) else { throw CoreError.badTag }
            add("SELECT it.item_id FROM item_tags it JOIN tags t ON t.id=it.tag_id WHERE t.norm=?", key)
        }
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        if query.count >= 3 {
            // Trigrams: quoted as a phrase, with its quotes escaped.
            add("SELECT item_id FROM items_fts WHERE items_fts MATCH ?", "\"\(query.replacing("\"", with: "\"\""))\"")
        } else if !query.isEmpty {
            add("SELECT item_id FROM items_fts WHERE instr(lower_u(title || ' ' || text || ' ' || body || ' ' || tags), ?) > 0", query.lowercased())
        }
        let order = place == .archive ? "i.moved_at DESC, i.rowid DESC" : Self.order
        return try read { try load(where: "\(filter) ORDER BY \(order) LIMIT \(limit)", arguments) }
    }

    private static func isIn(_ place: Place) -> String {
        // On the stack also what is in a folder that another device has and this one not yet.
        place == .stack ? "(i.place=?1 OR i.place<>'archive' AND i.place NOT IN (SELECT id FROM folders))" : "i.place=?1"
    }

    func move(_ id: String, to place: Place) throws {
        try write { try change("UPDATE items SET place=?1, moved_at=?2 WHERE id=?3", try existing(place).key, Date.now, id) }
    }

    // MARK: The order

    /// The higher, the nearer to the top: the time when the note was made, or the position between two
    /// others that the user has given it. Only the dragged note changes, so devices do not get in each
    /// other's way. In ms / 2^20, which leaves room between two notes, and whole, to be the same everywhere.
    private static let rank = "COALESCE(i.position, i.created_at << 20)"
    /// The same position on two devices at once: the newer note is above on both.
    private static let order = "\(rank) DESC, i.created_at DESC, i.rowid DESC"
    /// One second.
    private static let step = 1000 << 20

    private func ranks(in place: Place) throws -> [(id: String, rank: Int)] {
        try db.rows("SELECT i.id, \(Self.rank) FROM items i WHERE \(Self.isIn(place)) ORDER BY \(Self.order)", place.key) { ($0.text(0)!, $0.int(1)!) }
    }

    private func setPosition(_ id: String, _ position: Int) throws { try db.run("UPDATE items SET position=?1 WHERE id=?2", position, id) }

    /// Puts a note right below another one of the same place; nil: on top.
    func move(_ id: String, below upper: String?) throws {
        try write {
            let place = try load(id).place
            guard place != .archive, id != upper else { return }
            var notes = try ranks(in: try existing(place)).filter { $0.id != id }
            let index = try upper.map { upper in
                guard let found = notes.firstIndex(where: { $0.id == upper }) else { throw CoreError.notFound }
                return found + 1
            } ?? 0
            guard !notes.isEmpty else { return }
            if index > 0, index < notes.count, notes[index - 1].rank - notes[index].rank < 2 {
                // No room between them any more: all of them anew, a second apart.
                for i in notes.indices {
                    notes[i].rank = notes[0].rank - i * Self.step
                    try setPosition(notes[i].id, notes[i].rank)
                }
            }
            let position = if index == 0 { notes[0].rank + Self.step }
                else if index == notes.count { notes[index - 1].rank - Self.step }
                else { notes[index].rank + (notes[index - 1].rank - notes[index].rank) / 2 }
            try setPosition(id, position)
        }
    }

    /// Returns the files of the note, for the caller to remove.
    func delete(_ id: String) throws -> [String] {
        try write {
            let files = try db.rows("SELECT path FROM attachments WHERE item_id=?1 ORDER BY rowid", id) { $0.text(0)! }
            try change("DELETE FROM items WHERE id=?1", id)
            try db.run("DELETE FROM items_fts WHERE item_id=?1", id)
            try dropUnusedTags()
            return files
        }
    }

    enum Field: String { case title = "title_user", text = "text_user" }

    func set(_ field: Field, of id: String, to value: String) throws {
        try write {
            if try load(id).textSource != .model, field == .text {
                // Still the user's own words: an edit of the original, not another text next to it.
                try setOwnText(id, value)
            }
            try db.run("UPDATE items SET \(field.rawValue)=?1 WHERE id=?2", value, id)
            try reindex(id)
        }
    }

    // MARK: Folders

    /// `hidingLocked`: not the locked ones.
    func folders(hidingLocked: Bool = false) throws -> [Folder] {
        try read { try db.rows("SELECT id, name, locked FROM folders" + (hidingLocked ? " WHERE locked=0" : "")) { Folder(id: $0.text(0)!, name: $0.text(1)!, locked: $0.int(2) == 1) } }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Creates a folder, or renames the one with this id.
    @discardableResult
    func setFolder(_ id: String? = nil, name: String) throws -> Folder {
        // The same rules as for a tag: neither empty nor there twice.
        guard let key = TagName.key(name) else { throw CoreError.badFolder }
        let folder = Folder(id: id ?? Self.newId(), name: TagName.clean(name))
        try write {
            if try !db.rows("SELECT 1 FROM folders WHERE norm=?1 AND id<>?2", key, folder.id, map: { _ in }).isEmpty { throw CoreError.badFolder }
            try db.run("INSERT INTO folders(id, name, norm) VALUES (?1, ?2, ?3) ON CONFLICT(id) DO UPDATE SET name=?2, norm=?3", folder.id, folder.name, key)
        }
        return folder
    }

    func lockFolder(_ id: String, _ locked: Bool) throws {
        try write { try change("UPDATE folders SET locked=?1 WHERE id=?2", locked, id) }
    }

    /// Its notes go back to the stack.
    func deleteFolder(_ id: String) throws {
        try write {
            try change("DELETE FROM folders WHERE id=?1", id)
            try db.run("UPDATE items SET place='stack' WHERE place=?1", id)
        }
    }

    /// The stack in place of a folder that has been deleted meanwhile: its notes would never be seen.
    private func existing(_ place: Place) throws -> Place {
        guard case .folder(let id) = place else { return place }
        return try db.rows("SELECT 1 FROM folders WHERE id=?1", id) { _ in }.isEmpty ? .stack : place
    }

    // MARK: Attachments

    /// The card is made again, with what is in the file.
    @discardableResult
    func attach(_ file: NewFile, to id: String) throws -> String {
        try write {
            try restart(id)
            let attachment = try insert(file, into: id)
            try reindex(id)
            return attachment
        }
    }

    /// Returns its file, for the caller to remove. The card stays as it is.
    func detach(_ attachment: String) throws -> String {
        try write {
            let (item, kind, path) = try find(attachment)
            if kind == .audio {
                // What was said is the user's text and stays without the recording.
                let text = try db.rows("SELECT own_text FROM items WHERE id=?1", item) { $0.text(0) }[0]
                let words = Words.own(text, try attachments(of: [item])[item] ?? [])
                if !words.isEmpty { try setOwnText(item, words) }
            }
            try db.run("DELETE FROM attachments WHERE id=?1", attachment)
            try reindex(item)
            return path
        }
    }

    /// What was read in a picture or heard in a recording. Kept at once, so it is there even if no
    /// card can be made, and need not be done again.
    func setText(of attachment: String, to text: String) throws {
        try write {
            let (item, _, _) = try find(attachment)
            try db.run("UPDATE attachments SET text=?1 WHERE id=?2", text, attachment)
            try reindex(item)
        }
    }

    // MARK: Tags

    func addTag(_ name: String, to id: String) throws {
        guard let key = TagName.key(name) else { throw CoreError.badTag }
        try write {
            _ = try load(id)
            try db.run("INSERT OR IGNORE INTO tags(id, name, norm) VALUES (?1, ?2, ?3)", Self.newId(), TagName.clean(name), key)
            try db.run("INSERT OR IGNORE INTO item_tags(item_id, tag_id) SELECT ?1, id FROM tags WHERE norm=?2", id, key)
            try reindex(id)
        }
    }

    func removeTag(_ tag: String, from id: String) throws {
        try write {
            try db.run("DELETE FROM item_tags WHERE item_id=?1 AND tag_id=?2", id, tag)
            try dropUnusedTags()
            try reindex(id)
        }
    }

    // MARK: Comments

    /// `author`: nil for the user. Returns its id.
    @discardableResult
    func addComment(_ text: String, author: String? = nil, to id: String, at: Date = .now) throws -> String {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let author = author?.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.isEmpty { throw CoreError.emptyComment }
        return try write {
            _ = try load(id)
            let comment = Self.newId()
            try db.run("INSERT INTO comments(id, item_id, created_at, author, text) VALUES (?1, ?2, ?3, ?4, ?5)",
                       comment, id, at, author?.isEmpty == false ? author : nil, text)
            return comment
        }
    }

    func deleteComment(_ id: String) throws {
        try write { try change("DELETE FROM comments WHERE id=?1", id) }
    }

    /// Those in use, wherever the notes are, the most used first. `hidingLocked`: not counting the notes of locked folders.
    func tags(hidingLocked: Bool = false) throws -> [(name: String, notes: Int)] {
        try read {
            try db.rows("""
                SELECT t.name, COUNT(*) FROM tags t JOIN item_tags it ON it.tag_id=t.id JOIN items i ON i.id=it.item_id
                WHERE ?1 = 0 OR i.place NOT IN (SELECT id FROM folders WHERE locked=1)
                GROUP BY t.id ORDER BY COUNT(*) DESC, t.name
                """, hidingLocked) { ($0.text(0)!, $0.int(1)!) }
        }
    }

    // MARK: Reminders

    /// Sets or replaces the reminder of a note.
    func remind(_ id: String, at start: String, repeating: Repeat? = nil) throws {
        guard let reminder = Reminder(start, repeating) else { throw CoreError.badTime }
        if reminder.nextAt == nil { throw CoreError.passed }
        try read {
            try change("UPDATE items SET remind_start=?1, repeat_every=?2, repeat_unit=?3 WHERE id=?4",
                       start, repeating?.every, repeating?.unit.rawValue, id)
        }
    }

    /// Sets the reminder that the user's words ask for, unless there is one already.
    /// Returns whether it has been set.
    func remind(_ id: String, as spoken: Spoken) throws -> Bool {
        // Read now: the user may have set one by hand while the model was busy.
        let item = try item(id)
        guard item.reminder == nil, let (start, repeating) = spoken.resolve(said: item.createdAt, in: .current) else { return false }
        do {
            try remind(id, at: start.text, repeating: repeating)
        } catch let error as CoreError where error == .passed {
            // "In 5 minutes", but the queue took longer: better late than never. Not for an old
            // note whose card is made again.
            guard spoken.when == .delay, start.moment(in: .current) > .now.addingTimeInterval(-3600) else { throw CoreError.passed }
            try remind(id, at: LocalTime(.now.addingTimeInterval(60), in: .current).text, repeating: repeating)
        }
        return true
    }

    func removeReminder(of id: String) throws {
        try read { try change("UPDATE items SET remind_start=NULL, repeat_every=NULL, repeat_unit=NULL WHERE id=?1", id) }
    }

    /// Notes with a reminder still to come; the archive does not remind.
    func itemsToRemind() throws -> [Item] {
        try read { try load(where: "i.place<>'archive' AND i.remind_start IS NOT NULL", []) }.filter { $0.reminder?.nextAt != nil }
    }

    // MARK: The queue

    /// At the start: what was running when the app was closed waits again.
    func recover() throws { _ = try read { try db.run("UPDATE items SET job_status='pending' WHERE job_status='running'") } }

    /// Takes the note that has waited longest and marks it running. `now`: retries up to then are due.
    func claim(now: Date = .now) throws -> Job? {
        try write {
            while let job = try next(now) {
                // It has had all its runs and none has ended, not even with an error: the app was ended
                // each time, probably for the memory that the model takes. Once more, and it might never stay open.
                if job.attempts >= Job.longest {
                    try db.run("UPDATE items SET job_status='failed', job_error='interrupted' WHERE id=?1", job.item)
                    continue
                }
                try db.run("UPDATE items SET job_status='running', attempts=attempts+1, job_error=NULL, retry_at=NULL WHERE id=?1", job.item)
                return job
            }
            return nil
        }
    }

    private func next(_ now: Date) throws -> Job? {
        let sql = """
            SELECT job, id, attempts, own_text FROM items
            WHERE job_status='pending' AND (retry_at IS NULL OR retry_at <= ?1) ORDER BY queued_at, rowid LIMIT 1
            """
        var job = try db.rows(sql, now) { Job(id: $0.text(0)!, item: $0.text(1)!, attempts: $0.int(2)!, text: $0.text(3), attachments: []) }.first
        if let id = job?.item { job?.attachments = try attachments(of: [id])[id] ?? [] }
        return job
    }

    /// Throws if the note is gone or its card is being made anew.
    func complete(_ job: Job, _ card: Card) throws {
        try write {
            let tags = String(decoding: try JSONEncoder().encode(card.tags), as: UTF8.self)
            try change("UPDATE items SET job_status='completed', title_ai=?1, text_ai=?2, suggested_tags=?3 WHERE job=?4 AND job_status='running'",
                       card.title, card.description, tags, job.id)
            try reindex(job.item)
        }
    }

    /// `retry`: it runs again after a while, unless it has had all its runs.
    func fail(_ job: Job, _ error: String, retry: Bool) throws {
        let again = retry && job.canRetry
        _ = try read {
            try db.run("UPDATE items SET job_status=?1, job_error=?2, retry_at=?3 WHERE job=?4 AND job_status='running'",
                       again ? "pending" : "failed", error, again ? Date.now.addingTimeInterval(10) : nil, job.id)
        }
    }

    /// Queues failed notes with this error again, when its cause has gone.
    func requeue(_ error: String) throws {
        _ = try read { try db.run("UPDATE items SET job_status='pending', attempts=0, job_error=NULL WHERE job_status='failed' AND job_error=?1", error) }
    }

    /// Makes the card of a note again. The old one stays until the new one is there.
    func redo(_ id: String) throws { try read { try restart(id) } }

    /// When the next delayed retry is due, if one is waiting.
    func nextRetry() throws -> Date? { try read { try db.rows("SELECT MIN(retry_at) FROM items WHERE job_status='pending'") { $0.date(0) }[0] } }

    // MARK: -

    private func restart(_ id: String) throws {
        try change("UPDATE items SET job=?1, job_status='pending', job_error=NULL, attempts=0, queued_at=?2, retry_at=NULL WHERE id=?3",
                   Self.newId(), Date.now, id)
    }

    @discardableResult
    private func insert(_ file: NewFile, into item: String) throws -> String {
        let id = Self.newId()
        try db.run("INSERT INTO attachments(id, item_id, kind, path, text, in_text) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                   id, item, file.kind.rawValue, file.path, file.text, file.text != nil)
        return id
    }

    private func find(_ attachment: String) throws -> (item: String, kind: AttachmentKind?, path: String) {
        let found = try db.rows("SELECT item_id, kind, path FROM attachments WHERE id=?1", attachment) {
            ($0.text(0)!, AttachmentKind(rawValue: $0.text(1)!), $0.text(2)!)
        }
        guard let found = found.first else { throw CoreError.notFound }
        return found
    }

    /// Makes `text` all of the user's own words: those of the recordings are part of it.
    private func setOwnText(_ id: String, _ text: String) throws {
        try db.run("UPDATE items SET own_text=?1 WHERE id=?2", text, id)
        try db.run("UPDATE attachments SET in_text=1 WHERE item_id=?1 AND kind='audio' AND text IS NOT NULL", id)
    }

    func dropUnusedTags() throws { try db.run("DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM item_tags)") }

    private func load(_ id: String) throws -> Item {
        guard let item = try load(where: "i.id=?1", [id]).first else { throw CoreError.notFound }
        return item
    }

    private func load(where filter: String, _ arguments: [Any?]) throws -> [Item] {
        let sql = """
            SELECT id, created_at, place, own_text, title_user, text_user, title_ai, text_ai, suggested_tags, job_status, job_error,
                   remind_start, repeat_every, repeat_unit
            FROM items i WHERE \(filter)
            """
        let found = try db.query(sql, arguments) { row in
            let unit = row.text(13).flatMap(Repeat.Unit.init)
            let repeating = row.int(12).flatMap { every in unit.map { Repeat(every: every, unit: $0) } }
            let item = Item(
                id: row.text(0)!, createdAt: row.date(1)!,
                title: "", titleSource: .ownWords, text: "", textSource: .ownWords, preview: "", attachments: [],
                place: Place(key: row.text(2)!), tags: [],
                suggestedTags: (try? JSONDecoder().decode([String].self, from: Data(row.text(8)!.utf8))) ?? [],
                jobStatus: JobStatus(rawValue: row.text(9)!) ?? .failed, jobError: row.text(10),
                reminder: row.text(11).flatMap { Reminder($0, repeating) }
            )
            return (item, own: row.text(3), title: (row.text(4), row.text(6)), text: (row.text(5), row.text(7)))
        }
        let ids = found.map(\.0.id)
        let tags = try tags(of: ids), attachments = try attachments(of: ids), comments = try comments(of: ids)
        return found.map { item, own, title, text in
            var item = item
            item.attachments = attachments[item.id] ?? []
            item.comments = comments[item.id] ?? []
            item.tags = tags[item.id] ?? []
            let words = Words.own(own, item.attachments)
            (item.title, item.titleSource) = Self.resolve(title, else: Words.title(words))
            (item.text, item.textSource) = Self.resolve(text, else: words)
            if Words.same(item.text, item.title) == false { item.preview = item.text }
            // What the user wrote or said is not lost when the text has become another one.
            if item.textSource != .ownWords, !words.isEmpty, !Words.same(words, item.text) {
                item.attachments.append(Attachment(id: "\(item.id):original", kind: .original, text: words))
            }
            let assigned = Set(item.tags.compactMap { TagName.key($0.name) })
            item.suggestedTags.removeAll { TagName.key($0).map(assigned.contains) ?? true }
            return item
        }
    }

    private static func resolve(_ versions: (user: String?, model: String?), else words: String) -> (String, Source) {
        if let user = versions.user { return (user, .user) }
        if let model = versions.model, !model.allSatisfy(\.isWhitespace) { return (model, .model) }
        return (words, .ownWords)
    }

    /// Rows of several notes in one query, in the order they were added; the first column is the note's id.
    private func byItem<T>(_ sql: String, _ ids: [String], _ map: (Database.Row) -> T) throws -> [String: [T]] {
        let ids = String(decoding: try JSONEncoder().encode(ids), as: UTF8.self)
        return Dictionary(grouping: try db.rows(sql, ids) { ($0.text(0)!, map($0)) }, by: \.0).mapValues { $0.map(\.1) }
    }

    private func tags(of ids: [String]) throws -> [String: [Tag]] {
        try byItem("""
            SELECT it.item_id, t.id, t.name FROM item_tags it JOIN tags t ON t.id=it.tag_id
            WHERE it.item_id IN (SELECT value FROM json_each(?1)) ORDER BY it.rowid
            """, ids) { Tag(id: $0.text(1)!, name: $0.text(2)!) }
    }

    private func attachments(of ids: [String]) throws -> [String: [Attachment]] {
        try byItem("""
            SELECT item_id, id, kind, path, text, in_text FROM attachments
            WHERE item_id IN (SELECT value FROM json_each(?1)) ORDER BY rowid
            """, ids) {
            Attachment(id: $0.text(1)!, kind: AttachmentKind(rawValue: $0.text(2)!) ?? .image, path: $0.text(3), text: $0.text(4), inText: $0.int(5) == 1)
        }
    }

    private func comments(of ids: [String]) throws -> [String: [Comment]] {
        try byItem("""
            SELECT item_id, id, created_at, author, text FROM comments
            WHERE item_id IN (SELECT value FROM json_each(?1)) ORDER BY created_at, rowid
            """, ids) { Comment(id: $0.text(1)!, createdAt: $0.date(2)!, author: $0.text(3), text: $0.text(4)!) }
    }

    /// Rebuilds the search row of a note from what it shows.
    func reindex(_ id: String) throws {
        let item = try load(id)
        // With the original text, which is one of the attachments.
        let body = item.attachments.compactMap(\.text).joined(separator: "\n")
        try db.run("DELETE FROM items_fts WHERE item_id=?1", id)
        try db.run("INSERT INTO items_fts(item_id, title, text, body, tags) VALUES (?1, ?2, ?3, ?4, ?5)",
                   id, item.title, item.text, body, item.tags.map(\.name).joined(separator: " "))
    }
}
