//! The only owner of the SQLite database. Everything else goes through this API.

use std::path::Path;
use std::sync::Mutex;

use putonstack_core::reminder::{local_ms, Reminder, Repeat, RepeatUnit};
use putonstack_core::spoken::{Spoken, SpokenWhen};
use putonstack_core::{
    new_id, normalize_tag, now_ms, own_words, placeholder_title, resolve_field, same_words, AiOutput, Attachment, AttachmentKind, FieldSource,
    Id, ItemView, Job, JobStatus, Tag, TagError,
};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

/// `next_attempt_at` of a job that waits for the user (screenshot comment dialog).
const HELD: i64 = i64::MAX;

/// Setting with the id of the profile in use on this device.
const ACTIVE_PROFILE: &str = "active_profile";
/// A delay asked for in words is made up for until this much later (ms).
const LATEST: i64 = 3_600_000;
const MAX_PROFILE_NAME: usize = 40;

const MIGRATIONS: &[(&str, &str)] = &[
    ("0001_init", include_str!("../migrations/0001_init.sql")),
    ("0002_retry_backoff", include_str!("../migrations/0002_retry_backoff.sql")),
    ("0003_profiles", include_str!("../migrations/0003_profiles.sql")),
    ("0004_reminders", include_str!("../migrations/0004_reminders.sql")),
    ("0005_attachments", include_str!("../migrations/0005_attachments.sql")),
];

/// Cancels what is running or waiting for an item and queues a new job.
fn restart(tx: &Connection, item_id: &str, now: i64) -> Result<()> {
    tx.execute(
        "UPDATE processing_jobs SET status='cancelled', finished_at=?1 WHERE item_id=?2 AND status IN ('pending', 'running')",
        params![now, item_id],
    )?;
    tx.execute(
        "INSERT INTO processing_jobs(id, item_id, status, created_at) VALUES (?1, ?2, 'pending', ?3)",
        params![new_id(), item_id, now],
    )?;
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Tag(#[from] TagError),
    /// Message code, translated by the UI.
    #[error("{0}")]
    Code(&'static str),
    #[error("not found")]
    NotFound,
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, StorageError>;

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserField {
    Title,
    Text,
}

/// A file for a note. The file is in its place already.
#[derive(Debug, Clone, Copy)]
pub struct NewAttachment<'a> {
    pub kind: AttachmentKind,
    pub path: &'a str,
    /// What was heard in a recording, if it is part of the note's text already.
    pub text: Option<&'a str>,
}

impl<'a> NewAttachment<'a> {
    pub fn image(path: &'a str) -> Self {
        Self { kind: AttachmentKind::Image, path, text: None }
    }
    pub fn audio(path: &'a str) -> Self {
        Self { kind: AttachmentKind::Audio, path, text: None }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TagStat {
    pub id: Id,
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Profile {
    pub id: Id,
    pub name: String,
    /// Its items, with the archived ones.
    pub count: i64,
}

/// Reader connections. WAL lets them run beside the writer, so the UI list
/// does not wait for the job worker (and vice versa).
const READERS: usize = 3;

pub struct Storage {
    /// The only connection that writes.
    conn: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    next_reader: std::sync::atomic::AtomicUsize,
    device_id: String,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let existed = path.is_file() && std::fs::metadata(path)?.len() > 0;
        let mut conn = connect(path)?;
        // The MCP server is another process that writes: take the write lock at once, since a
        // transaction that starts by reading fails if somebody else writes in between.
        conn.set_transaction_behavior(rusqlite::TransactionBehavior::Immediate);
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS _migrations (name TEXT PRIMARY KEY, applied_at INTEGER NOT NULL);",
        )?;
        let mut backed_up = false;
        for (name, sql) in MIGRATIONS {
            let done: Option<i64> = conn
                .query_row("SELECT 1 FROM _migrations WHERE name=?1", [name], |r| r.get(0))
                .optional()?;
            if done.is_none() {
                if existed && !backed_up {
                    // Copy of an existing database before the first pending migration.
                    let backup = path.with_extension(format!("bak-{}", now_ms()));
                    conn.execute("VACUUM INTO ?1", [backup.to_string_lossy()])?;
                    backed_up = true;
                }
                let tx = conn.unchecked_transaction()?;
                tx.execute_batch(sql)?;
                tx.execute(
                    "INSERT INTO _migrations(name, applied_at) VALUES (?1, ?2)",
                    params![name, now_ms()],
                )?;
                tx.commit()?;
            }
        }
        let device_id: String = match conn
            .query_row("SELECT value FROM settings WHERE key='device_id'", [], |r| r.get(0))
            .optional()?
        {
            Some(v) => v,
            None => {
                let id = new_id();
                conn.execute("INSERT INTO settings(key, value) VALUES ('device_id', ?1)", [&id])?;
                id
            }
        };
        // Readers open after migrations, so they see the final schema.
        let readers = (0..READERS)
            .map(|_| {
                let c = connect(path)?;
                c.execute_batch("PRAGMA query_only=ON;")?;
                Ok(Mutex::new(c))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self { conn: Mutex::new(conn), readers, next_reader: Default::default(), device_id })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A free reader if there is one, else the next in turn.
    fn read(&self) -> std::sync::MutexGuard<'_, Connection> {
        for r in &self.readers {
            if let Ok(g) = r.try_lock() {
                return g;
            }
        }
        let i = self.next_reader.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % self.readers.len();
        self.readers[i].lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes whenever anybody, also another process, has written to the database.
    pub fn version(&self) -> Result<i64> {
        // Always the same connection: the number means something only within one.
        let conn = self.readers[0].lock().unwrap_or_else(|e| e.into_inner());
        Ok(conn.query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .read()
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        set_setting(&self.conn(), key, value)
    }

    /// Oldest first.
    pub fn list_profiles(&self) -> Result<Vec<Profile>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT p.id, p.name, (SELECT COUNT(*) FROM items i WHERE i.profile_id=p.id AND i.deleted_at IS NULL)
             FROM profiles p WHERE p.deleted_at IS NULL ORDER BY p.created_at, p.id",
        )?;
        let rows = stmt.query_map([], |r| Ok(Profile { id: r.get(0)?, name: r.get(1)?, count: r.get(2)? }))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// The selected profile, or the oldest one if none is selected.
    pub fn active_profile(&self) -> Result<Id> {
        active_profile(&self.read())
    }

    /// `id` while that profile exists, else the active one.
    pub fn resolve_profile(&self, id: &str) -> Result<Id> {
        resolve_profile(&self.read(), id)
    }

    pub fn select_profile(&self, id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        ensure_profile(&tx, id)?;
        set_setting(&tx, ACTIVE_PROFILE, id)?;
        tx.commit()?;
        Ok(())
    }

    /// Creates a profile and makes it the active one.
    pub fn create_profile(&self, name: &str) -> Result<Id> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let name = profile_name(&tx, name, None)?;
        let id = new_id();
        let now = now_ms();
        tx.execute(
            "INSERT INTO profiles(id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
            params![id, name, now],
        )?;
        set_setting(&tx, ACTIVE_PROFILE, &id)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn rename_profile(&self, id: &str, name: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        ensure_profile(&tx, id)?;
        let name = profile_name(&tx, name, Some(id))?;
        tx.execute(
            "UPDATE profiles SET name=?1, updated_at=?2, revision=revision+1 WHERE id=?3",
            params![name, now_ms(), id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Names the profile made by the migration; later calls change nothing.
    pub fn name_first_profile(&self, name: &str) -> Result<()> {
        self.conn().execute("UPDATE profiles SET name=?1 WHERE name=''", [name])?;
        Ok(())
    }

    /// Soft-deletes a profile with its items. The last one cannot be deleted.
    pub fn delete_profile(&self, id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        ensure_profile(&tx, id)?;
        let alive: i64 = tx.query_row("SELECT COUNT(*) FROM profiles WHERE deleted_at IS NULL", [], |r| r.get(0))?;
        if alive < 2 {
            return Err(StorageError::Code("last_profile"));
        }
        clear_items(&tx, id, true)?;
        tx.execute(
            "UPDATE profiles SET deleted_at=?1, updated_at=?1, revision=revision+1 WHERE id=?2",
            params![now_ms(), id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// One transaction: item + attachments + processing job + FTS row.
    pub fn create_item(&self, profile: &str, text: Option<&str>, attachments: &[NewAttachment]) -> Result<Id> {
        self.insert_item(profile, text, attachments, None, now_ms())
    }

    /// Like `create_item`, but the job is not claimable until `release_item`
    /// (or the next app start, see `recover_jobs`).
    pub fn create_item_held(&self, profile: &str, attachments: &[NewAttachment]) -> Result<Id> {
        self.insert_item(profile, None, attachments, Some(HELD), now_ms())
    }

    /// A capture made earlier (UTC ms) and handed over now, as by the iPhone's share sheet
    /// while the app was closed. "Remind me in an hour" counts from that moment.
    pub fn create_item_at(&self, profile: &str, text: Option<&str>, attachments: &[NewAttachment], at: i64) -> Result<Id> {
        self.insert_item(profile, text, attachments, None, at)
    }

    /// Ends the hold; a non-empty comment becomes the item's text.
    pub fn release_item(&self, id: &str, comment: Option<&str>) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        ensure_alive(&tx, id)?;
        if let Some(text) = comment.map(str::trim).filter(|t| !t.is_empty()) {
            tx.execute(
                "UPDATE items SET content_text=?1, updated_at=?2, revision=revision+1 WHERE id=?3",
                params![text, now_ms(), id],
            )?;
            reindex(&tx, id)?;
        }
        tx.execute(
            "UPDATE processing_jobs SET next_attempt_at=NULL WHERE item_id=?1 AND next_attempt_at=?2",
            params![id, HELD],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Adds something to a note. The card is made again, with what is in it.
    pub fn attach(&self, item_id: &str, attachment: NewAttachment) -> Result<Id> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        ensure_alive(&tx, item_id)?;
        let now = now_ms();
        let id = insert_attachment(&tx, item_id, attachment, now)?;
        touch(&tx, item_id, now)?;
        // A job that waits for `release_item` goes on waiting and will see it too.
        let held = "SELECT EXISTS(SELECT 1 FROM processing_jobs WHERE item_id=?1 AND status='pending' AND next_attempt_at=?2)";
        if !tx.query_row(held, params![item_id, HELD], |r| r.get::<_, bool>(0))? {
            restart(&tx, item_id, now)?;
        }
        reindex(&tx, item_id)?;
        tx.commit()?;
        Ok(id)
    }

    /// The file is the caller's to remove, see `files_of_deleted`. The card stays as it is.
    pub fn remove_attachment(&self, id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let item_id = attachment_item(&tx, id)?;
        let now = now_ms();
        // What was said is the user's text and stays without the recording.
        let kind: String = tx.query_row("SELECT kind FROM attachments WHERE id=?1", [id], |r| r.get(0))?;
        if kind == AttachmentKind::Audio.as_str() {
            let words = own_words_of(&tx, &item_id)?;
            if !words.is_empty() {
                own_text(&tx, &item_id, &words)?;
            }
        }
        tx.execute("UPDATE attachments SET deleted_at=?1, updated_at=?1, revision=revision+1 WHERE id=?2", params![now, id])?;
        touch(&tx, &item_id, now)?;
        reindex(&tx, &item_id)?;
        tx.commit()?;
        Ok(())
    }

    /// What was read in a picture or heard in a recording. Kept at once, so it is there even
    /// if no card can be made, and need not be done again.
    pub fn set_attachment_text(&self, id: &str, text: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let item_id = attachment_item(&tx, id)?;
        let now = now_ms();
        tx.execute("UPDATE attachments SET text=?1, updated_at=?2, revision=revision+1 WHERE id=?3", params![text, now, id])?;
        touch(&tx, &item_id, now)?;
        reindex(&tx, &item_id)?;
        tx.commit()?;
        Ok(())
    }

    /// Makes the card of a note again. The old result stays until the new one is there.
    pub fn redo_item(&self, id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        ensure_alive(&tx, id)?;
        restart(&tx, id, now_ms())?;
        tx.commit()?;
        Ok(())
    }

    /// If `profile` was deleted meanwhile, the capture goes to the active one.
    fn insert_item(
        &self,
        profile: &str,
        text: Option<&str>,
        attachments: &[NewAttachment],
        next_attempt_at: Option<i64>,
        created_at: i64,
    ) -> Result<Id> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let profile = resolve_profile(&tx, profile)?;
        let id = new_id();
        let now = now_ms();
        tx.execute(
            "INSERT INTO items(id, created_at, updated_at, device_id, content_text, profile_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, created_at, now, self.device_id, text, profile],
        )?;
        for a in attachments {
            insert_attachment(&tx, &id, *a, created_at)?;
        }
        tx.execute(
            "INSERT INTO processing_jobs(id, item_id, status, created_at, next_attempt_at) VALUES (?1, ?2, 'pending', ?3, ?4)",
            params![new_id(), id, now, next_attempt_at],
        )?;
        reindex(&tx, &id)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn get_item(&self, id: &str) -> Result<ItemView> {
        let conn = self.read();
        load_item(&conn, id)?.ok_or(StorageError::NotFound)
    }

    /// The stack as the app shows it.
    pub fn list_items(&self, profile: &str, query: Option<&str>) -> Result<Vec<ItemView>> {
        self.find_items(profile, false, query, None, 500)
    }

    /// What has been archived, the latest first.
    pub fn list_archive(&self, profile: &str, query: Option<&str>) -> Result<Vec<ItemView>> {
        self.find_items(profile, true, query, None, 500)
    }

    /// Moves an item to the archive or back. There it keeps everything but does not remind.
    pub fn set_archived(&self, id: &str, archived: bool) -> Result<()> {
        let now = now_ms();
        let n = self.conn().execute(
            "UPDATE items SET archived_at=?1, updated_at=?2, revision=revision+1 WHERE id=?3 AND deleted_at IS NULL",
            params![archived.then_some(now), now, id],
        )?;
        if n == 0 { Err(StorageError::NotFound) } else { Ok(()) }
    }

    /// Newest first, on the stack or in the archive; `query` searches titles, texts and tags,
    /// `tag` is a tag name.
    pub fn find_items(
        &self,
        profile: &str,
        archived: bool,
        query: Option<&str>,
        tag: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ItemView>> {
        let conn = self.read();
        let place = if archived { "IS NOT NULL" } else { "IS NULL" };
        let mut sql = format!("{ITEM_SELECT} WHERE i.profile_id=?1 AND i.deleted_at IS NULL AND i.archived_at {place}");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(profile.to_string())];
        if let Some(tag) = tag {
            args.push(Box::new(normalize_tag(tag)?));
            sql.push_str(&format!(
                " AND EXISTS (SELECT 1 FROM item_tags it JOIN tags t ON t.id=it.tag_id
                   WHERE it.item_id=i.id AND t.deleted_at IS NULL AND t.norm=?{})",
                args.len()
            ));
        }
        if let Some(text) = query.map(str::trim).filter(|t| !t.is_empty()) {
            if text.chars().count() >= 3 {
                // Trigram FTS: quote as a phrase, escape quotes.
                args.push(Box::new(format!("\"{}\"", text.replace('"', "\"\""))));
                sql.push_str(&format!(
                    " AND i.id IN (SELECT item_id FROM items_fts WHERE items_fts MATCH ?{})",
                    args.len()
                ));
            } else {
                // Too short for trigrams: Unicode-aware substring scan (SQLite LIKE folds ASCII only).
                args.push(Box::new(text.to_lowercase()));
                sql.push_str(&format!(
                    " AND i.id IN (SELECT item_id FROM items_fts WHERE instr(lower_u(title || ' ' || description || ' ' || body || ' ' || tags), ?{}) > 0)",
                    args.len()
                ));
            }
        }
        sql.push_str(&format!(" ORDER BY {} DESC LIMIT {limit}", if archived { "i.archived_at" } else { "i.created_at" }));
        let mut stmt = conn.prepare(&sql)?;
        let raws: Vec<RawItem> = stmt
            .query_map(rusqlite::params_from_iter(args.iter().map(|b| b.as_ref())), raw_from_row)?
            .collect::<std::result::Result<_, _>>()?;
        let ids: Vec<&str> = raws.iter().map(|r| r.id.as_str()).collect();
        let mut tags = tags_of(&conn, &ids)?;
        let mut attachments = attachments_of(&conn, &ids)?;
        Ok(raws
            .into_iter()
            .map(|raw| {
                let t = tags.remove(&raw.id).unwrap_or_default();
                let a = attachments.remove(&raw.id).unwrap_or_default();
                assemble(raw, t, a)
            })
            .collect())
    }

    /// Set (Some) or clear (None → "return AI variant") a manual field.
    pub fn set_user_field(&self, id: &str, field: UserField, value: Option<&str>) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let col = match field {
            UserField::Title => "title_user",
            UserField::Text => "description_user",
        };
        let rewritten = matches!(load_item(&tx, id)?, Some(i) if i.text_source == FieldSource::Ai);
        if let (UserField::Text, Some(text), false) = (field, value, rewritten) {
            // Still the user's own words: an edit of the original, not another text next to it.
            own_text(&tx, id, text)?;
        }
        let n = tx.execute(
            &format!(
                "UPDATE items SET {col}=?1, updated_at=?2, revision=revision+1 WHERE id=?3 AND deleted_at IS NULL"
            ),
            params![value, now_ms(), id],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        reindex(&tx, id)?;
        tx.commit()?;
        Ok(())
    }

    /// Sets or replaces the item's reminder.
    pub fn set_reminder(&self, item_id: &str, start: &str, repeat: Option<Repeat>) -> Result<()> {
        let now = now_ms();
        let reminder = Reminder::new(start, repeat, now).ok_or(StorageError::Code("reminder_invalid"))?;
        if reminder.next_at.is_none() {
            return Err(StorageError::Code("reminder_past"));
        }
        let conn = self.conn();
        ensure_alive(&conn, item_id)?;
        conn.execute(
            "INSERT INTO reminders(item_id, start_local, repeat_every, repeat_unit, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(item_id) DO UPDATE SET start_local=?2, repeat_every=?3, repeat_unit=?4,
               updated_at=?5, revision=revision+1, deleted_at=NULL",
            params![item_id, start, repeat.map(|r| r.every), repeat.map(|r| r.unit.as_str()), now],
        )?;
        Ok(())
    }

    /// Sets the reminder that the user's words ask for, unless there is one already.
    /// Returns whether it has been set.
    pub fn set_spoken_reminder(&self, item_id: &str, spoken: &Spoken) -> Result<bool> {
        // Read now: the user may have set one by hand while the model was busy.
        let item = self.get_item(item_id)?;
        let Some((start, repeat)) = spoken.resolve(item.created_at).filter(|_| item.reminder.is_none()) else { return Ok(false) };
        match self.set_reminder(item_id, &start, repeat) {
            // "In 5 minutes", but the queue took longer: better late than never. Not for an
            // old note whose card is made again.
            Err(StorageError::Code("reminder_past"))
                if spoken.when == SpokenWhen::Delay && local_ms(&start).is_some_and(|at| now_ms() - at < LATEST) =>
            {
                let soon = Spoken {
                    time_words: "soon".into(),
                    when: SpokenWhen::Delay,
                    amount: 1,
                    unit: "minute".into(),
                    ..Default::default()
                };
                let Some((start, _)) = soon.resolve(now_ms()) else { return Ok(false) };
                self.set_reminder(item_id, &start, repeat)?;
            }
            result => result?,
        }
        Ok(true)
    }

    pub fn remove_reminder(&self, item_id: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE reminders SET deleted_at=?1, updated_at=?1, revision=revision+1 WHERE item_id=?2 AND deleted_at IS NULL",
            params![now_ms(), item_id],
        )?;
        Ok(())
    }

    /// Items of all profiles that have a reminder still to come.
    pub fn items_to_remind(&self) -> Result<Vec<ItemView>> {
        let conn = self.read();
        let mut stmt = conn.prepare_cached(&format!("{ITEM_SELECT} WHERE i.deleted_at IS NULL AND i.archived_at IS NULL AND m.item_id IS NOT NULL"))?;
        let rows = stmt.query_map([], raw_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        let mut attachments = attachments_of(&conn, &ids)?;
        Ok(rows
            .into_iter()
            .map(|raw| {
                let a = attachments.remove(&raw.id).unwrap_or_default();
                assemble(raw, vec![], a)
            })
            .filter(|i| i.reminder.as_ref().is_some_and(|r| r.next_at.is_some()))
            .collect())
    }

    /// Profile of an item that is not deleted.
    pub fn profile_of(&self, item_id: &str) -> Result<Id> {
        ensure_alive(&self.read(), item_id)
    }

    /// Soft delete. The files are the caller's to remove, see `files_of_deleted`.
    pub fn delete_item(&self, id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let now = now_ms();
        let n = tx.execute(
            "UPDATE items SET deleted_at=?1, updated_at=?1, revision=revision+1 WHERE id=?2 AND deleted_at IS NULL",
            params![now, id],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        tx.execute(
            "UPDATE processing_jobs SET status='cancelled', finished_at=?1 WHERE item_id=?2 AND status IN ('pending','running')",
            params![now, id],
        )?;
        tx.execute("DELETE FROM items_fts WHERE item_id=?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    /// Id and file of attachments that are deleted, alone or with their note, and still have a
    /// file that nothing else uses.
    pub fn files_of_deleted(&self) -> Result<Vec<(Id, String)>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT a.id, a.path FROM attachments a JOIN items i ON i.id=a.item_id
             WHERE a.path IS NOT NULL AND (a.deleted_at IS NOT NULL OR i.deleted_at IS NOT NULL)
               AND NOT EXISTS (SELECT 1 FROM attachments b JOIN items j ON j.id=b.item_id
                               WHERE b.path=a.path AND b.deleted_at IS NULL AND j.deleted_at IS NULL)",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// The file of a deleted attachment is gone.
    pub fn forget_file(&self, attachment_id: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE attachments SET path=NULL, updated_at=?1, revision=revision+1 WHERE id=?2",
            params![now_ms(), attachment_id],
        )?;
        Ok(())
    }

    /// Soft-deletes everything in the profile's stack and cancels its jobs. Returns the number of items.
    pub fn clear_items(&self, profile: &str) -> Result<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let n = clear_items(&tx, profile, false)?;
        tx.commit()?;
        Ok(n)
    }

    pub fn assign_tag(&self, item_id: &str, name: &str) -> Result<Tag> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let profile = ensure_alive(&tx, item_id)?;
        let tag = get_or_create_tag(&tx, &profile, name)?;
        let now = now_ms();
        tx.execute(
            "INSERT OR IGNORE INTO item_tags(item_id, tag_id, created_at) VALUES (?1, ?2, ?3)",
            params![item_id, tag.id, now],
        )?;
        tx.execute(
            "UPDATE items SET updated_at=?1, revision=revision+1 WHERE id=?2",
            params![now, item_id],
        )?;
        reindex(&tx, item_id)?;
        tx.commit()?;
        Ok(tag)
    }

    pub fn unassign_tag(&self, item_id: &str, tag_id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        ensure_alive(&tx, item_id)?;
        tx.execute(
            "DELETE FROM item_tags WHERE item_id=?1 AND tag_id=?2",
            params![item_id, tag_id],
        )?;
        tx.execute(
            "UPDATE items SET updated_at=?1, revision=revision+1 WHERE id=?2",
            params![now_ms(), item_id],
        )?;
        reindex(&tx, item_id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_tags(&self, profile: &str) -> Result<Vec<TagStat>> {
        list_tags(&self.read(), profile)
    }

    /// Most used tag names in the item's profile, as a hint for the model.
    pub fn frequent_tag_names(&self, item_id: &str, limit: usize) -> Result<Vec<String>> {
        let conn = self.read();
        let profile = ensure_alive(&conn, item_id)?;
        Ok(list_tags(&conn, &profile)?.into_iter().filter(|t| t.count > 0).take(limit).map(|t| t.name).collect())
    }

    pub fn pending_count(&self) -> Result<i64> {
        Ok(self.read().query_row(
            "SELECT COUNT(*) FROM processing_jobs WHERE status IN ('pending','running')",
            [],
            |r| r.get(0),
        )?)
    }

    /// On startup: running jobs go back to pending, held ones are released.
    pub fn recover_jobs(&self) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE processing_jobs SET status='pending', next_attempt_at=NULLIF(next_attempt_at, ?1)
             WHERE status='running' OR (status='pending' AND next_attempt_at=?1)",
            [HELD],
        )?)
    }

    /// Takes the oldest pending job and marks it running.
    pub fn claim_next_job(&self) -> Result<Option<Job>> {
        self.claim_next_job_at(now_ms())
    }

    /// Oldest pending job whose retry time (if any) has come by `now`.
    pub fn claim_next_job_at(&self, now: i64) -> Result<Option<Job>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let mut job = tx
            .query_row(
                "SELECT j.id, j.item_id, j.attempts, i.content_text
                 FROM processing_jobs j JOIN items i ON i.id=j.item_id
                 WHERE j.status='pending' AND i.deleted_at IS NULL
                   AND (j.next_attempt_at IS NULL OR j.next_attempt_at <= ?1)
                 ORDER BY j.created_at LIMIT 1",
                [now],
                |r| {
                    Ok(Job {
                        id: r.get(0)?,
                        item_id: r.get(1)?,
                        attempts: r.get(2)?,
                        text: r.get(3)?,
                        attachments: vec![],
                    })
                },
            )
            .optional()?;
        if let Some(j) = &mut job {
            j.attachments = attachments_of(&tx, &[&j.item_id])?.remove(&j.item_id).unwrap_or_default();
            tx.execute(
                "UPDATE processing_jobs SET status='running', started_at=?1, attempts=attempts+1, error=NULL, next_attempt_at=NULL WHERE id=?2",
                params![now_ms(), j.id],
            )?;
        }
        tx.commit()?;
        Ok(job)
    }

    pub fn complete_job(
        &self,
        job: &Job,
        output: &AiOutput,
        model: &str,
        prompt_version: &str,
    ) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let now = now_ms();
        // Only a running job can complete (a cancelled or recovered one is ignored).
        let n = tx.execute(
            "UPDATE processing_jobs SET status='completed', finished_at=?1, model=?2, prompt_version=?3
             WHERE id=?4 AND status='running'",
            params![now, model, prompt_version, job.id],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        let rid = new_id();
        tx.execute(
            "INSERT INTO processing_results(id, job_id, item_id, title, description, suggested_tags, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                rid,
                job.id,
                job.item_id,
                output.title,
                output.description,
                serde_json::to_string(&output.tags).unwrap_or_else(|_| "[]".into()),
                now
            ],
        )?;
        if !output.image_text.is_empty() {
            // A model that sees the pictures itself tells the text of all of them at once.
            tx.execute(
                "UPDATE attachments SET text=?1, updated_at=?2, revision=revision+1 WHERE id=
                   (SELECT id FROM attachments WHERE item_id=?3 AND kind='image' AND deleted_at IS NULL ORDER BY created_at, rowid LIMIT 1)",
                params![output.image_text, now, job.item_id],
            )?;
        }
        tx.execute(
            "UPDATE items SET current_result_id=?1, updated_at=?2, revision=revision+1 WHERE id=?3",
            params![rid, now, job.item_id],
        )?;
        reindex(&tx, &job.item_id)?;
        tx.commit()?;
        Ok(())
    }

    /// Drops a claimed job: the item stays without AI processing.
    pub fn cancel_job(&self, job_id: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE processing_jobs SET status='cancelled', finished_at=?1 WHERE id=?2 AND status='running'",
            params![now_ms(), job_id],
        )?;
        Ok(())
    }

    /// `retry_after: Some(d)` puts the job back to pending, claimable after `d`
    /// (runtime crash, timeout); `None` marks it failed.
    pub fn fail_job(&self, job_id: &str, error: &str, retry_after: Option<std::time::Duration>) -> Result<()> {
        let now = now_ms();
        let (status, finished, next) = match retry_after {
            Some(d) => (JobStatus::Pending, None, Some(now + d.as_millis() as i64)),
            None => (JobStatus::Failed, Some(now), None),
        };
        self.conn().execute(
            "UPDATE processing_jobs SET status=?1, error=?2, finished_at=?3, next_attempt_at=?4
             WHERE id=?5 AND status='running'",
            params![status.as_str(), error, finished, next, job_id],
        )?;
        Ok(())
    }

    /// Queues failed jobs again if their error starts with `error_prefix`.
    /// For causes the user has since fixed, such as a missing model.
    pub fn requeue_failed(&self, error_prefix: &str) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE processing_jobs AS j
             SET status='pending', attempts=0, error=NULL, finished_at=NULL, next_attempt_at=NULL
             WHERE status='failed' AND substr(error, 1, length(?1))=?1
               AND NOT EXISTS (SELECT 1 FROM processing_jobs n WHERE n.item_id=j.item_id AND n.created_at>j.created_at)",
            [error_prefix],
        )?)
    }

    /// Time until the earliest delayed retry, if one is waiting.
    pub fn next_retry_in(&self) -> Result<Option<std::time::Duration>> {
        let at: Option<i64> = self.read().query_row(
            "SELECT MIN(j.next_attempt_at) FROM processing_jobs j JOIN items i ON i.id=j.item_id
             WHERE j.status='pending' AND i.deleted_at IS NULL AND j.next_attempt_at IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        Ok(at.map(|t| std::time::Duration::from_millis((t - now_ms()).max(0) as u64)))
    }
}

fn insert_attachment(conn: &Connection, item_id: &str, a: NewAttachment, now: i64) -> Result<Id> {
    let id = new_id();
    conn.execute(
        "INSERT INTO attachments(id, item_id, kind, path, text, in_text, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![id, item_id, a.kind.as_str(), a.path, a.text, a.text.is_some(), now],
    )?;
    Ok(id)
}

/// The note of an attachment; NotFound unless both exist and are not deleted.
fn attachment_item(conn: &Connection, id: &str) -> Result<Id> {
    conn.query_row(
        "SELECT i.id FROM attachments a JOIN items i ON i.id=a.item_id WHERE a.id=?1 AND a.deleted_at IS NULL AND i.deleted_at IS NULL",
        [id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(StorageError::NotFound)
}

fn own_words_of(conn: &Connection, item_id: &str) -> Result<String> {
    let text: Option<String> = conn.query_row("SELECT content_text FROM items WHERE id=?1", [item_id], |r| r.get(0))?;
    let attachments = attachments_of(conn, &[item_id])?.remove(item_id).unwrap_or_default();
    Ok(own_words(text.as_deref(), &attachments))
}

/// Makes `text` all of the user's own words: those of the recordings are part of it.
fn own_text(conn: &Connection, item_id: &str, text: &str) -> Result<()> {
    conn.execute("UPDATE items SET content_text=?1 WHERE id=?2", params![text, item_id])?;
    conn.execute("UPDATE attachments SET in_text=1 WHERE item_id=?1 AND kind='audio' AND text IS NOT NULL", [item_id])?;
    Ok(())
}

fn touch(conn: &Connection, item_id: &str, now: i64) -> Result<()> {
    conn.execute("UPDATE items SET updated_at=?1, revision=revision+1 WHERE id=?2", params![now, item_id])?;
    Ok(())
}

/// The item's profile; NotFound unless the item exists and is not deleted.
fn ensure_alive(conn: &Connection, item_id: &str) -> Result<Id> {
    conn.query_row("SELECT profile_id FROM items WHERE id=?1 AND deleted_at IS NULL", [item_id], |r| r.get(0))
        .optional()?
        .ok_or(StorageError::NotFound)
}

fn ensure_profile(conn: &Connection, id: &str) -> Result<()> {
    conn.query_row("SELECT 1 FROM profiles WHERE id=?1 AND deleted_at IS NULL", [id], |_| Ok(()))
        .optional()?
        .ok_or(StorageError::NotFound)
}

fn active_profile(conn: &Connection) -> Result<Id> {
    Ok(conn.query_row(
        "SELECT id FROM profiles WHERE deleted_at IS NULL
         ORDER BY id=(SELECT value FROM settings WHERE key=?1) DESC, created_at, id LIMIT 1",
        [ACTIVE_PROFILE],
        |r| r.get(0),
    )?)
}

fn resolve_profile(conn: &Connection, id: &str) -> Result<Id> {
    match ensure_profile(conn, id) {
        Ok(()) => Ok(id.into()),
        Err(StorageError::NotFound) => active_profile(conn),
        Err(e) => Err(e),
    }
}

/// Cleans and checks a name; `except` is the profile being renamed.
fn profile_name(conn: &Connection, name: &str, except: Option<&str>) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(StorageError::Code("profile_empty"));
    }
    if name.chars().count() > MAX_PROFILE_NAME {
        return Err(StorageError::Code("profile_too_long"));
    }
    let taken: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM profiles WHERE deleted_at IS NULL AND lower_u(name)=?1 AND id IS NOT ?2)",
        params![name.to_lowercase(), except],
        |r| r.get(0),
    )?;
    if taken {
        return Err(StorageError::Code("profile_exists"));
    }
    Ok(name)
}

fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn clear_items(conn: &Connection, profile: &str, with_archive: bool) -> Result<usize> {
    let now = now_ms();
    let which = if with_archive { "profile_id=?1" } else { "profile_id=?1 AND archived_at IS NULL" };
    conn.execute(
        &format!(
            "UPDATE processing_jobs SET status='cancelled', finished_at=?2
             WHERE status IN ('pending','running') AND item_id IN (SELECT id FROM items WHERE {which})"
        ),
        params![profile, now],
    )?;
    conn.execute(&format!("DELETE FROM items_fts WHERE item_id IN (SELECT id FROM items WHERE {which})"), [profile])?;
    Ok(conn.execute(
        &format!("UPDATE items SET deleted_at=?2, updated_at=?2, revision=revision+1 WHERE {which} AND deleted_at IS NULL"),
        params![profile, now],
    )?)
}

fn list_tags(conn: &Connection, profile: &str) -> Result<Vec<TagStat>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.name, COUNT(i.id)
         FROM tags t
         LEFT JOIN item_tags it ON it.tag_id=t.id
         LEFT JOIN items i ON i.id=it.item_id AND i.deleted_at IS NULL
         WHERE t.profile_id=?1 AND t.deleted_at IS NULL
         GROUP BY t.id ORDER BY COUNT(i.id) DESC, t.name",
    )?;
    let rows = stmt.query_map([profile], |r| {
        Ok(TagStat { id: r.get(0)?, name: r.get(1)?, count: r.get(2)? })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// One connection with the app's pragmas and SQL functions.
fn connect(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;")?;
    conn.create_scalar_function(
        "lower_u",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8 | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| Ok(ctx.get::<Option<String>>(0)?.map(|s| s.to_lowercase())),
    )?;
    Ok(conn)
}

fn get_or_create_tag(conn: &Connection, profile: &str, name: &str) -> Result<Tag> {
    let norm = normalize_tag(name)?;
    let display = putonstack_core::clean_display_name(name);
    let existing: Option<(String, String, Option<i64>)> = conn
        .query_row("SELECT id, name, deleted_at FROM tags WHERE profile_id=?1 AND norm=?2", [profile, &norm], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let now = now_ms();
    match existing {
        Some((id, name, deleted)) => {
            if deleted.is_some() {
                conn.execute(
                    "UPDATE tags SET deleted_at=NULL, updated_at=?1, revision=revision+1 WHERE id=?2",
                    params![now, id],
                )?;
            }
            Ok(Tag { id, name })
        }
        None => {
            let id = new_id();
            conn.execute(
                "INSERT INTO tags(id, name, norm, created_at, updated_at, profile_id) VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
                params![id, display, norm, now, profile],
            )?;
            Ok(Tag { id, name: display })
        }
    }
}

struct LatestJob {
    status: String,
    error: Option<String>,
}

struct RawItem {
    id: String,
    created_at: i64,
    updated_at: i64,
    content_text: Option<String>,
    title_user: Option<String>,
    description_user: Option<String>,
    ai_title: Option<String>,
    ai_description: Option<String>,
    suggested_tags: Option<String>,
    job: Option<LatestJob>,
    reminder: Option<Reminder>,
    archived: bool,
}

/// Item + current AI result + latest job in one row. Callers append WHERE/ORDER.
const ITEM_SELECT: &str = "SELECT i.id, i.created_at, i.updated_at, i.content_text,
        i.title_user, i.description_user, r.title, r.description, r.suggested_tags,
        j.status, j.error, m.start_local, m.repeat_every, m.repeat_unit, i.archived_at IS NOT NULL
 FROM items i
 LEFT JOIN processing_results r ON r.id=i.current_result_id
 LEFT JOIN reminders m ON m.item_id=i.id AND m.deleted_at IS NULL
 LEFT JOIN processing_jobs j ON j.id=(SELECT id FROM processing_jobs WHERE item_id=i.id ORDER BY created_at DESC LIMIT 1)";

fn reminder_from_row(r: &Row) -> rusqlite::Result<Option<Reminder>> {
    let Some(start) = r.get::<_, Option<String>>(11)? else { return Ok(None) };
    let unit = r.get::<_, Option<String>>(13)?.and_then(|u| RepeatUnit::parse(&u));
    let repeat = r.get::<_, Option<u32>>(12)?.zip(unit).map(|(every, unit)| Repeat { every, unit });
    Ok(Reminder::new(&start, repeat, now_ms()))
}

fn raw_from_row(r: &Row) -> rusqlite::Result<RawItem> {
    let job = r.get::<_, Option<String>>(9)?.map(|status| -> rusqlite::Result<LatestJob> {
        Ok(LatestJob { status, error: r.get(10)? })
    });
    Ok(RawItem {
        id: r.get(0)?,
        created_at: r.get(1)?,
        updated_at: r.get(2)?,
        content_text: r.get(3)?,
        title_user: r.get(4)?,
        description_user: r.get(5)?,
        ai_title: r.get(6)?,
        ai_description: r.get(7)?,
        suggested_tags: r.get(8)?,
        job: job.transpose()?,
        reminder: reminder_from_row(r)?,
        archived: r.get(14)?,
    })
}

/// Tags of many items in one query, in assignment order.
fn tags_of(conn: &Connection, ids: &[&str]) -> Result<std::collections::HashMap<String, Vec<Tag>>> {
    let mut out: std::collections::HashMap<String, Vec<Tag>> = std::collections::HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let json = serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
    let mut stmt = conn.prepare_cached(
        "SELECT it.item_id, t.id, t.name FROM item_tags it JOIN tags t ON t.id=it.tag_id
         WHERE t.deleted_at IS NULL AND it.item_id IN (SELECT value FROM json_each(?1))
         ORDER BY it.created_at",
    )?;
    let rows = stmt.query_map([json], |r| Ok((r.get::<_, String>(0)?, Tag { id: r.get(1)?, name: r.get(2)? })))?;
    for row in rows {
        let (item, tag) = row?;
        out.entry(item).or_default().push(tag);
    }
    Ok(out)
}

/// Attachments of many items in one query, in the order they were added.
fn attachments_of(conn: &Connection, ids: &[&str]) -> Result<std::collections::HashMap<String, Vec<Attachment>>> {
    let mut out: std::collections::HashMap<String, Vec<Attachment>> = std::collections::HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let json = serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
    let mut stmt = conn.prepare_cached(
        "SELECT item_id, id, kind, path, text, in_text FROM attachments
         WHERE deleted_at IS NULL AND item_id IN (SELECT value FROM json_each(?1)) ORDER BY created_at, rowid",
    )?;
    let rows = stmt.query_map([json], |r| {
        let kind = AttachmentKind::parse(&r.get::<_, String>(2)?).unwrap_or(AttachmentKind::Image);
        Ok((r.get::<_, String>(0)?, Attachment { id: r.get(1)?, kind, path: r.get(3)?, text: r.get(4)?, in_text: r.get(5)? }))
    })?;
    for row in rows {
        let (item, attachment) = row?;
        out.entry(item).or_default().push(attachment);
    }
    Ok(out)
}

fn load_item(conn: &Connection, id: &str) -> Result<Option<ItemView>> {
    let raw = conn
        .query_row(&format!("{ITEM_SELECT} WHERE i.id=?1 AND i.deleted_at IS NULL"), [id], raw_from_row)
        .optional()?;
    let Some(raw) = raw else { return Ok(None) };
    let tags = tags_of(conn, &[id])?.remove(id).unwrap_or_default();
    let attachments = attachments_of(conn, &[id])?.remove(id).unwrap_or_default();
    Ok(Some(assemble(raw, tags, attachments)))
}

/// Resolves user/AI/placeholder fields and filters suggestions already assigned.
fn assemble(raw: RawItem, tags: Vec<Tag>, mut attachments: Vec<Attachment>) -> ItemView {
    let assigned: std::collections::HashSet<String> =
        tags.iter().filter_map(|t| normalize_tag(&t.name).ok()).collect();
    let suggested_tags: Vec<String> = raw
        .suggested_tags
        .as_deref()
        .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|t| normalize_tag(t).map(|n| !assigned.contains(&n)).unwrap_or(false))
        .collect();

    let words = own_words(raw.content_text.as_deref(), &attachments);
    let (title, title_source) = resolve_field(raw.title_user.as_deref(), raw.ai_title.as_deref(), || placeholder_title(&words));
    let (text, text_source) = resolve_field(raw.description_user.as_deref(), raw.ai_description.as_deref(), || words.clone());
    // What the user wrote or said is not lost when the text has become another one.
    if text_source != FieldSource::Placeholder && !words.trim().is_empty() && !same_words(&words, &text) {
        attachments.push(Attachment {
            id: format!("{}:original", raw.id),
            kind: AttachmentKind::Original,
            path: None,
            text: Some(words),
            in_text: false,
        });
    }
    let preview = if same_words(&text, &title) { String::new() } else { text.clone() };
    let (job_status, job_error) = match raw.job {
        Some(j) => (JobStatus::parse(&j.status), j.error),
        None => (None, None),
    };
    ItemView {
        id: raw.id,
        created_at: raw.created_at,
        updated_at: raw.updated_at,
        title,
        title_source,
        text,
        text_source,
        preview,
        attachments,
        tags,
        suggested_tags,
        job_status,
        job_error,
        reminder: raw.reminder,
        archived: raw.archived,
    }
}

/// Rebuild the FTS row of one item from the resolved card fields.
fn reindex(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM items_fts WHERE item_id=?1", [id])?;
    let Some(item) = load_item(conn, id)? else { return Ok(()) };
    // With the original text, which is one of the attachments.
    let body = item.attachments.iter().filter_map(|a| a.text.as_deref()).collect::<Vec<_>>().join("\n");
    let tags = item.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" ");
    conn.execute(
        "INSERT INTO items_fts(item_id, title, description, body, tags) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, item.title, item.text, body, tags],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Storage) {
        let dir = tempfile::tempdir().unwrap();
        let s = Storage::open(&dir.path().join("db.sqlite")).unwrap();
        (dir, s)
    }

    fn ai(title: &str) -> AiOutput {
        AiOutput {
            title: title.into(),
            description: "desc".into(),
            tags: vec!["Дизайн".into(), "rust".into()],
            image_text: String::new(),
        }
    }

    #[test]
    fn capture_process_and_user_priority() {
        let (_d, s) = store();
        let id = s.create_item(&s.active_profile().unwrap(), Some("купить молоко и хлеб"), &[]).unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.title_source, FieldSource::Placeholder);
        assert_eq!(item.job_status, Some(JobStatus::Pending));

        // A title typed while the job runs must win over the AI result.
        s.set_user_field(&id, UserField::Title, Some("Моё")).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        assert_eq!(job.item_id, id);
        s.complete_job(&job, &ai("Покупки"), "m", "text.v1").unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.title, "Моё");
        assert_eq!(item.title_source, FieldSource::User);
        assert_eq!(item.suggested_tags.len(), 2);
        // "Return AI variant".
        s.set_user_field(&id, UserField::Title, None).unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.title, "Покупки");
        assert_eq!(item.title_source, FieldSource::Ai);
    }

    #[test]
    fn tags_dedupe_and_suggestions_filter() {
        let (_d, s) = store();
        let id = s.create_item(&s.active_profile().unwrap(), Some("x"), &[]).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.complete_job(&job, &ai("t"), "m", "v").unwrap();
        let a = s.assign_tag(&id, "дизайн").unwrap();
        let b = s.assign_tag(&id, "ДИЗАЙН").unwrap();
        assert_eq!(a.id, b.id);
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.tags.len(), 1);
        assert_eq!(item.suggested_tags, vec!["rust".to_string()]);
        assert_eq!(s.list_tags(&s.active_profile().unwrap()).unwrap()[0].count, 1);
    }

    #[test]
    fn search_fts_and_like() {
        let (_d, s) = store();
        let id = s.create_item(&s.active_profile().unwrap(), Some("Позвонить в банк насчёт карты"), &[]).unwrap();
        s.create_item(&s.active_profile().unwrap(), Some("other note"), &[]).unwrap();
        let r = s.list_items(&s.active_profile().unwrap(), Some("банк")).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, id);
        let r = s.list_items(&s.active_profile().unwrap(), Some("ба")).unwrap();
        assert_eq!(r.len(), 1);
        let r = s.list_items(&s.active_profile().unwrap(), Some("note")).unwrap();
        assert_eq!(r.len(), 1);
    }

    #[test]
    fn delete_and_recover() {
        let (_d, s) = store();
        let id = s.create_item(&s.active_profile().unwrap(), Some("x"), &[]).unwrap();
        s.claim_next_job().unwrap().unwrap();
        assert_eq!(s.recover_jobs().unwrap(), 1);
        s.delete_item(&id).unwrap();
        assert!(s.list_items(&s.active_profile().unwrap(), None).unwrap().is_empty());
        assert_eq!(s.pending_count().unwrap(), 0);
    }

    #[test]
    fn reopen_keeps_data_without_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite");
        let (id, device) = {
            let s = Storage::open(&path).unwrap();
            (s.create_item(&s.active_profile().unwrap(), Some("x"), &[]).unwrap(), s.device_id.clone())
        };
        let s = Storage::open(&path).unwrap();
        assert_eq!(s.device_id, device);
        assert_eq!(s.get_item(&id).unwrap().text, "x");
        let backups = std::fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains("bak-"))
            .count();
        assert_eq!(backups, 0, "no pending migrations, no backup");
    }

    #[test]
    fn settings_roundtrip() {
        let (_d, s) = store();
        assert_eq!(s.get_setting("k").unwrap(), None);
        s.set_setting("k", "1").unwrap();
        s.set_setting("k", "2").unwrap();
        assert_eq!(s.get_setting("k").unwrap().as_deref(), Some("2"));
    }


    #[test]
    fn requeue_takes_only_the_named_failure() {
        let (_d, s) = store();
        let p = s.active_profile().unwrap();
        let missing = s.create_item(&p, Some("a"), &[]).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.fail_job(&job.id, "model file missing: /x", None).unwrap();
        let other = s.create_item(&p, Some("b"), &[]).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.fail_job(&job.id, "bad output", None).unwrap();

        assert_eq!(s.requeue_failed("model file missing").unwrap(), 1);
        assert_eq!(s.get_item(&other).unwrap().job_status, Some(JobStatus::Failed));
        let item = s.get_item(&missing).unwrap();
        assert_eq!((item.job_status, item.job_error), (Some(JobStatus::Pending), None));
        assert_eq!(s.claim_next_job().unwrap().unwrap().item_id, missing);
    }

    #[test]
    fn retry_then_fail_is_visible_on_card() {
        let (_d, s) = store();
        let id = s.create_item(&s.active_profile().unwrap(), None, &[NewAttachment::image("/tmp/x.png")]).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        assert_eq!(job.attempts, 0);
        s.fail_job(&job.id, "crash", Some(std::time::Duration::from_secs(60))).unwrap();
        assert_eq!(s.get_item(&id).unwrap().job_status, Some(JobStatus::Pending));
        assert!(s.claim_next_job().unwrap().is_none(), "retry waits for its time");
        let wait = s.next_retry_in().unwrap().unwrap();
        assert!(wait > std::time::Duration::from_secs(50) && wait <= std::time::Duration::from_secs(60));
        let other = s.create_item(&s.active_profile().unwrap(), Some("next"), &[]).unwrap();
        let j2 = s.claim_next_job().unwrap().unwrap();
        assert_eq!(j2.item_id, other, "a delayed retry does not block other jobs");
        s.complete_job(&j2, &ai("t"), "m", "v").unwrap();
        let job = s.claim_next_job_at(now_ms() + 61_000).unwrap().unwrap();
        assert_eq!(job.attempts, 1);
        s.fail_job(&job.id, "bad output", None).unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.job_status, Some(JobStatus::Failed));
        assert_eq!(item.job_error.as_deref(), Some("bad output"));
        assert_eq!(item.title_source, FieldSource::Placeholder);
        assert!(s.claim_next_job().unwrap().is_none());
    }

    #[test]
    fn stale_job_result_is_rejected() {
        let (_d, s) = store();
        let id = s.create_item(&s.active_profile().unwrap(), Some("x"), &[]).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.recover_jobs().unwrap(); // e.g. app restarted meanwhile
        assert!(matches!(
            s.complete_job(&job, &ai("t"), "m", "v"),
            Err(StorageError::NotFound)
        ));
        assert_eq!(s.get_item(&id).unwrap().title_source, FieldSource::Placeholder);
    }

    #[test]
    fn completed_job_indexes_transcript() {
        let (_d, s) = store();
        let id = s.create_item(&s.active_profile().unwrap(), None, &[NewAttachment::audio("/tmp/a.wav")]).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.set_attachment_text(&job.attachments[0].id, "расшифровка встречи").unwrap();
        assert_eq!(s.get_item(&id).unwrap().text, "расшифровка встречи", "there before the card");
        s.complete_job(&job, &ai("Голос"), "Qwen", "card.v1").unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.job_status, Some(JobStatus::Completed));
        assert_eq!(item.text, "desc");
        let original = &item.attachments[1];
        assert_eq!((original.kind, original.text.as_deref()), (AttachmentKind::Original, Some("расшифровка встречи")));
        assert_eq!(s.list_items(&s.active_profile().unwrap(), Some("встреч")).unwrap().len(), 1, "transcript is searchable");
    }

    #[test]
    fn search_follows_edits_and_tags() {
        let (_d, s) = store();
        let id = s.create_item(&s.active_profile().unwrap(), Some("alpha"), &[]).unwrap();
        s.set_user_field(&id, UserField::Title, Some("Квартальный отчёт")).unwrap();
        assert_eq!(s.list_items(&s.active_profile().unwrap(), Some("квартал")).unwrap().len(), 1, "user title indexed");
        s.set_user_field(&id, UserField::Text, Some("про бюджет")).unwrap();
        assert_eq!(s.list_items(&s.active_profile().unwrap(), Some("бюджет")).unwrap().len(), 1, "user description indexed");
        s.assign_tag(&id, "финансы").unwrap();
        assert_eq!(s.list_items(&s.active_profile().unwrap(), Some("финанс")).unwrap().len(), 1, "tag names indexed");
    }

    #[test]
    fn another_process_can_write_and_is_noticed() {
        let (dir, s) = store();
        let other = Storage::open(&dir.path().join("db.sqlite")).unwrap();
        let id = s.create_item(&s.active_profile().unwrap(), Some("x"), &[]).unwrap();
        let before = s.version().unwrap();
        assert_eq!(s.version().unwrap(), before);
        other.assign_tag(&id, "Агент").unwrap();
        assert_ne!(s.version().unwrap(), before);
        assert_eq!(s.find_items(&s.active_profile().unwrap(), false, None, Some("#агент"), 10).unwrap().len(), 1);
        // Both at once: each waits for the other instead of failing.
        std::thread::scope(|t| {
            for (n, store) in [&s, &other].into_iter().enumerate() {
                let id = &id;
                t.spawn(move || (0..40).for_each(|i| drop(store.assign_tag(id, &format!("{n}-{i}")).unwrap())));
            }
        });
        assert_eq!(s.get_item(&id).unwrap().tags.len(), 81);
    }

    #[test]
    fn search_escapes_special_characters() {
        let (_d, s) = store();
        s.create_item(&s.active_profile().unwrap(), Some("скидка 50% на всё"), &[]).unwrap();
        s.create_item(&s.active_profile().unwrap(), Some("цена 500"), &[]).unwrap();
        assert_eq!(s.list_items(&s.active_profile().unwrap(), Some("0%")).unwrap().len(), 1, "% is literal in LIKE");
        assert_eq!(s.list_items(&s.active_profile().unwrap(), Some("\"50%")).unwrap().len(), 0, "quote does not break FTS");
        assert_eq!(s.list_items(&s.active_profile().unwrap(), Some("  ")).unwrap().len(), 2, "blank query = no filter");
    }

    #[test]
    fn unassign_and_counts_ignore_deleted_items() {
        let (_d, s) = store();
        let a = s.create_item(&s.active_profile().unwrap(), Some("a"), &[]).unwrap();
        let b = s.create_item(&s.active_profile().unwrap(), Some("b"), &[]).unwrap();
        let t = s.assign_tag(&a, "work").unwrap();
        s.assign_tag(&b, "Work").unwrap();
        assert_eq!(s.list_tags(&s.active_profile().unwrap()).unwrap()[0].count, 2);
        s.delete_item(&b).unwrap();
        assert_eq!(s.list_tags(&s.active_profile().unwrap()).unwrap()[0].count, 1);
        assert_eq!(s.frequent_tag_names(&a, 5).unwrap(), vec!["work".to_string()]);
        s.unassign_tag(&a, &t.id).unwrap();
        assert!(s.get_item(&a).unwrap().tags.is_empty());
        assert!(s.frequent_tag_names(&a, 5).unwrap().is_empty());
        assert!(matches!(s.assign_tag(&a, " # "), Err(StorageError::Tag(TagError::Empty))));
    }

    #[test]
    fn short_query_is_case_insensitive_for_cyrillic() {
        let (_d, s) = store();
        s.create_item(&s.active_profile().unwrap(), Some("Яблоко"), &[]).unwrap();
        assert_eq!(s.list_items(&s.active_profile().unwrap(), Some("яб")).unwrap().len(), 1);
        assert_eq!(s.list_items(&s.active_profile().unwrap(), Some("ЯБ")).unwrap().len(), 1);
        assert_eq!(s.list_items(&s.active_profile().unwrap(), Some("яблок")).unwrap().len(), 1, "trigram path folds case too");
    }

    #[test]
    fn held_item_waits_for_its_comment() {
        let (_d, s) = store();
        let id = s.create_item_held(&s.active_profile().unwrap(), &[NewAttachment::image("/tmp/a.png")]).unwrap();
        assert!(s.claim_next_job().unwrap().is_none());
        s.release_item(&id, Some("  оплатить счёт ")).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        assert_eq!(job.text.as_deref(), Some("оплатить счёт"));
        assert_eq!(s.list_items(&s.active_profile().unwrap(), Some("счёт")).unwrap().len(), 1, "comment is searchable");

        // No comment: released as is. App restart with the dialog open: released too.
        let id = s.create_item_held(&s.active_profile().unwrap(), &[NewAttachment::image("/tmp/b.png")]).unwrap();
        s.release_item(&id, Some(" ")).unwrap();
        assert_eq!(s.claim_next_job().unwrap().unwrap().text, None);
        let id = s.create_item_held(&s.active_profile().unwrap(), &[NewAttachment::image("/tmp/c.png")]).unwrap();
        s.recover_jobs().unwrap();
        s.delete_item(&id).unwrap();
        assert!(matches!(s.release_item(&id, Some("x")), Err(StorageError::NotFound)));
        assert!(s.claim_next_job().unwrap().is_some());
    }

    #[test]
    fn clear_removes_everything_and_cancels_jobs() {
        let (_d, s) = store();
        s.create_item(&s.active_profile().unwrap(), Some("alpha"), &[]).unwrap();
        s.create_item_held(&s.active_profile().unwrap(), &[NewAttachment::image("/tmp/a.png")]).unwrap();
        let running = s.claim_next_job().unwrap().unwrap();
        assert_eq!(s.clear_items(&s.active_profile().unwrap()).unwrap(), 2);
        assert!(s.list_items(&s.active_profile().unwrap(), None).unwrap().is_empty());
        assert!(s.list_items(&s.active_profile().unwrap(), Some("alpha")).unwrap().is_empty());
        assert_eq!(s.pending_count().unwrap(), 0);
        assert!(s.complete_job(&running, &ai("late"), "m", "v").is_err());
        let id = s.create_item(&s.active_profile().unwrap(), Some("new"), &[]).unwrap();
        assert_eq!(s.list_items(&s.active_profile().unwrap(), None).unwrap()[0].id, id);
    }

    #[test]
    fn deleting_cancels_running_job() {
        let (_d, s) = store();
        let id = s.create_item(&s.active_profile().unwrap(), Some("x"), &[]).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.delete_item(&id).unwrap();
        assert_eq!(s.pending_count().unwrap(), 0);
        assert!(matches!(s.complete_job(&job, &ai("t"), "m", "v"), Err(StorageError::NotFound)));
        assert!(matches!(s.delete_item(&id), Err(StorageError::NotFound)));
    }

    #[test]
    fn list_batches_tags_and_jobs_per_item() {
        let (_d, s) = store();
        let a = s.create_item(&s.active_profile().unwrap(), Some("a"), &[]).unwrap();
        let b = s.create_item(&s.active_profile().unwrap(), Some("b"), &[]).unwrap();
        s.assign_tag(&a, "one").unwrap();
        s.assign_tag(&a, "two").unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.complete_job(&job, &ai("A"), "m", "v").unwrap();
        let list = s.list_items(&s.active_profile().unwrap(), None).unwrap();
        let get = |id: &str| list.iter().find(|i| i.id == id).unwrap();
        let names: Vec<_> = get(&a).tags.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["one", "two"], "assignment order kept");
        assert!(get(&b).tags.is_empty());
        assert_eq!(get(&a).job_status, Some(JobStatus::Completed));
        assert_eq!(get(&b).job_status, Some(JobStatus::Pending));
        assert_eq!(get(&a).title, "A");
    }

    #[test]
    fn reads_do_not_wait_for_the_writer() {
        let (_d, s) = store();
        let id = s.create_item(&s.active_profile().unwrap(), Some("x"), &[]).unwrap();
        let _writer = s.conn(); // e.g. the worker inside a long transaction
        assert_eq!(s.list_items(&s.active_profile().unwrap(), None).unwrap().len(), 1);
        assert_eq!(s.get_item(&id).unwrap().id, id);
        assert_eq!(s.pending_count().unwrap(), 1);
    }

    #[test]
    fn readers_see_committed_writes_and_cannot_write() {
        let (_d, s) = store();
        assert!(s.list_items(&s.active_profile().unwrap(), None).unwrap().is_empty());
        let id = s.create_item(&s.active_profile().unwrap(), Some("новое"), &[]).unwrap();
        assert_eq!(s.list_items(&s.active_profile().unwrap(), None).unwrap()[0].id, id);
        assert!(s.read().execute("DELETE FROM items", []).is_err(), "query_only");
    }

    #[test]
    fn upgrade_from_0001_backs_up_and_adds_retry_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite");
        {
            let s = Storage::open(&path).unwrap();
            s.create_item(&s.active_profile().unwrap(), Some("старая"), &[]).unwrap();
            // Roll the file back to the 0001 schema, as on a PoC install from before.
            s.conn()
                .execute_batch(
                    "ALTER TABLE processing_jobs DROP COLUMN next_attempt_at;
                     DELETE FROM _migrations WHERE name='0002_retry_backoff';",
                )
                .unwrap();
        }
        let s = Storage::open(&path).unwrap();
        let backups = std::fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains("bak-"))
            .count();
        assert_eq!(backups, 1);
        let job = s.claim_next_job().unwrap().unwrap();
        s.fail_job(&job.id, "crash", Some(std::time::Duration::ZERO)).unwrap();
        assert!(s.claim_next_job().unwrap().is_some());
    }

    #[test]
    fn edits_on_deleted_items_fail() {
        let (_d, s) = store();
        let id = s.create_item(&s.active_profile().unwrap(), Some("x"), &[]).unwrap();
        s.delete_item(&id).unwrap();
        assert!(matches!(s.get_item(&id), Err(StorageError::NotFound)));
        assert!(matches!(
            s.set_user_field(&id, UserField::Title, Some("t")),
            Err(StorageError::NotFound)
        ));
        assert!(matches!(s.assign_tag(&id, "t"), Err(StorageError::NotFound)));
        assert!(matches!(s.unassign_tag(&id, "t"), Err(StorageError::NotFound)));
    }

    #[test]
    fn profiles_keep_items_tags_and_search_apart() {
        let (_d, s) = store();
        let home = s.active_profile().unwrap();
        s.name_first_profile("Личный").unwrap();
        let a = s.create_item(&home, Some("общая заметка"), &[]).unwrap();
        s.assign_tag(&a, "план").unwrap();

        let work = s.create_profile("  Рабочий ").unwrap();
        assert_eq!(s.active_profile().unwrap(), work, "a new profile becomes active");
        assert!(s.list_items(&work, Some("")).unwrap().is_empty());
        assert!(s.list_tags(&work).unwrap().is_empty());
        let b = s.create_item(&work, Some("общая работа"), &[]).unwrap();
        s.assign_tag(&b, "ПЛАН").unwrap();
        assert_eq!(s.list_items(&work, Some("общая")).unwrap().len(), 1);
        assert_eq!(s.frequent_tag_names(&b, 5).unwrap(), vec!["ПЛАН".to_string()]);
        assert_eq!(s.frequent_tag_names(&a, 5).unwrap(), vec!["план".to_string()]);

        assert_eq!(s.clear_items(&work).unwrap(), 1);
        assert_eq!(s.list_items(&home, Some("общая")).unwrap().len(), 1, "other profile untouched");
        assert_eq!(s.claim_next_job().unwrap().unwrap().item_id, a, "jobs of every profile are processed");
        let names: Vec<_> = s.list_profiles().unwrap().into_iter().map(|p| (p.name, p.count)).collect();
        assert_eq!(names, vec![("Личный".to_string(), 1), ("Рабочий".to_string(), 0)]);
    }

    #[test]
    fn profile_names_and_deletion() {
        let (_d, s) = store();
        let home = s.active_profile().unwrap();
        s.name_first_profile("Home").unwrap();
        s.name_first_profile("Other").unwrap();
        assert_eq!(s.list_profiles().unwrap()[0].name, "Home");
        let code = |r: Result<()>| r.unwrap_err().to_string();
        assert_eq!(code(s.delete_profile(&home)), "last_profile");
        assert_eq!(code(s.create_profile("HOME").map(|_| ())), "profile_exists");
        assert_eq!(code(s.create_profile("  ").map(|_| ())), "profile_empty");
        assert_eq!(code(s.create_profile(&"x".repeat(41)).map(|_| ())), "profile_too_long");
        s.rename_profile(&home, "home").unwrap();

        let work = s.create_profile("Work").unwrap();
        s.create_item(&work, Some("x"), &[]).unwrap();
        s.delete_profile(&work).unwrap();
        assert_eq!(s.active_profile().unwrap(), home);
        assert_eq!(s.pending_count().unwrap(), 0);
        assert!(matches!(s.select_profile(&work), Err(StorageError::NotFound)));
        // A recording started in the deleted profile is not lost.
        s.create_item(&work, None, &[NewAttachment::audio("/a.wav")]).unwrap();
        assert_eq!(s.list_items(&home, Some("")).unwrap().len(), 1);
        s.create_profile("Work").unwrap(); // the name is free again
    }

    #[test]
    fn reminder_set_replace_remove() {
        let (_d, s) = store();
        let p = s.active_profile().unwrap();
        let id = s.create_item(&p, Some("a"), &[]).unwrap();
        let daily = Some(Repeat { every: 1, unit: RepeatUnit::Day });
        assert!(matches!(s.set_reminder(&id, "2020-01-01T09:00", None), Err(StorageError::Code("reminder_past"))));
        assert!(matches!(s.set_reminder(&id, "soon", None), Err(StorageError::Code("reminder_invalid"))));
        assert!(matches!(s.set_reminder("nope", "2099-01-01T09:00", None), Err(StorageError::NotFound)));

        s.set_reminder(&id, "2099-01-01T09:00", None).unwrap();
        s.set_reminder(&id, "2020-01-01T09:00", daily).unwrap();
        let r = s.get_item(&id).unwrap().reminder.unwrap();
        assert_eq!((r.start.as_str(), r.repeat), ("2020-01-01T09:00", daily));
        assert!(r.next_at.unwrap() > now_ms());
        assert_eq!(s.items_to_remind().unwrap().len(), 1);

        s.remove_reminder(&id).unwrap();
        assert!(s.get_item(&id).unwrap().reminder.is_none());
        // Set again after removal, then the item goes away.
        s.set_reminder(&id, "2099-01-01T09:00", None).unwrap();
        assert_eq!(s.profile_of(&id).unwrap(), p);
        s.delete_item(&id).unwrap();
        assert!(s.items_to_remind().unwrap().is_empty());
    }

    #[test]
    fn migration_moves_existing_data_into_the_first_profile() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("db.sqlite");
        {
            let c = connect(&path).unwrap();
            c.execute_batch("CREATE TABLE _migrations (name TEXT PRIMARY KEY, applied_at INTEGER NOT NULL);").unwrap();
            for (name, sql) in &MIGRATIONS[..2] {
                c.execute_batch(sql).unwrap();
                c.execute("INSERT INTO _migrations VALUES (?1, 0)", [name]).unwrap();
            }
            c.execute_batch(
                "INSERT INTO items(id, kind, created_at, updated_at, device_id, content_text) VALUES ('i','text',1,1,'d','старая');
                 INSERT INTO items_fts VALUES ('i','старая','','старая','Дом');
                 INSERT INTO tags(id, name, norm, created_at, updated_at) VALUES ('t','Дом','дом',1,1);
                 INSERT INTO item_tags VALUES ('i','t',1);
                 INSERT INTO items(id, kind, created_at, updated_at, device_id, content_text, attachment_path, current_result_id)
                   VALUES ('p','screenshot',2,2,'d','оплатить','/p.png','rp'), ('v','audio',3,3,'d',NULL,'/v.wav','rv');
                 INSERT INTO processing_jobs(id, item_id, status, created_at) VALUES ('jp','p','completed',2), ('jv','v','completed',3);
                 INSERT INTO processing_results(id, job_id, item_id, title, description, transcript, image_text, created_at)
                   VALUES ('rp','jp','p','Счёт','За свет',NULL,'148 EUR',2), ('rv','jv','v','Звонок','','позвонить Ане',NULL,3);",
            )
            .unwrap();
        }
        let s = Storage::open(&path).unwrap();
        let p = s.active_profile().unwrap();
        assert_eq!(p.len(), 36);
        let items = s.list_items(&p, Some("старая")).unwrap();
        assert_eq!(items[0].tags[0].id, "t");
        s.assign_tag("i", "дом").unwrap();
        assert_eq!(s.list_tags(&p).unwrap().len(), 1);
        let picture = s.get_item("p").unwrap();
        assert_eq!((picture.title.as_str(), picture.text.as_str()), ("Счёт", "За свет"));
        let kinds: Vec<_> = picture.attachments.iter().map(|a| (a.kind, a.path.as_deref(), a.text.as_deref())).collect();
        assert_eq!(kinds, [(AttachmentKind::Image, Some("/p.png"), Some("148 EUR")), (AttachmentKind::Original, None, Some("оплатить"))]);
        let voice = s.get_item("v").unwrap();
        assert_eq!((voice.text.as_str(), voice.attachments[0].kind), ("позвонить Ане", AttachmentKind::Audio));
        assert_ne!(voice.attachments[0].id, picture.attachments[0].id);
        let broken: i64 =
            s.conn().query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).unwrap();
        assert_eq!(broken, 0);
    }

    #[test]
    fn the_original_text_becomes_an_attachment_when_the_ai_changes_it() {
        let (_d, s) = store();
        let p = s.active_profile().unwrap();
        let id = s.create_item(&p, Some("зуб болит, в среду в 16 стоматолог"), &[]).unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!((item.text.as_str(), item.attachments.len()), ("зуб болит, в среду в 16 стоматолог", 0));
        assert_eq!(item.preview, "", "the title says it all");

        let job = s.claim_next_job().unwrap().unwrap();
        s.complete_job(&job, &AiOutput { description: String::new(), ..ai("Стоматолог") }, "m", "v").unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!((item.text.as_str(), item.attachments.len()), ("зуб болит, в среду в 16 стоматолог", 0), "only a title");

        s.redo_item(&id).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.complete_job(&job, &ai("Стоматолог"), "m", "v").unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.text, "desc");
        assert_eq!(item.attachments[0].kind, AttachmentKind::Original);
        assert_eq!(item.attachments[0].text.as_deref(), Some("зуб болит, в среду в 16 стоматолог"));
        assert_eq!(s.list_items(&p, Some("болит")).unwrap().len(), 1, "and is found");
    }

    #[test]
    fn several_attachments_of_one_note() {
        let (_d, s) = store();
        let p = s.active_profile().unwrap();
        let dictated = NewAttachment { text: Some("купить билеты"), ..NewAttachment::audio("/a.wav") };
        let id = s.create_item(&p, Some("купить билеты"), &[dictated, NewAttachment::image("/1.png")]).unwrap();
        let old = s.claim_next_job().unwrap().unwrap();
        assert_eq!(old.own_words(), "купить билеты", "not twice");

        let second = s.attach(&id, NewAttachment::image("/2.png")).unwrap();
        assert!(s.complete_job(&old, &ai("t"), "m", "v").is_err(), "made without the second picture");
        let job = s.claim_next_job().unwrap().unwrap();
        let paths: Vec<_> = job.of_kind(AttachmentKind::Image).filter_map(|a| a.path.clone()).collect();
        assert_eq!(paths, ["/1.png", "/2.png"]);
        s.complete_job(&job, &AiOutput { image_text: "рейс 4471".into(), ..ai("Билеты") }, "m", "v").unwrap();
        assert_eq!(s.list_items(&p, Some("4471")).unwrap().len(), 1);

        s.remove_attachment(&second).unwrap();
        assert!(s.files_of_deleted().unwrap().iter().any(|(a, path)| *a == second && path == "/2.png"));
        s.forget_file(&second).unwrap();
        assert!(s.files_of_deleted().unwrap().is_empty());
        assert!(matches!(s.remove_attachment(&second), Err(StorageError::NotFound)));
        s.delete_item(&id).unwrap();
        assert_eq!(s.files_of_deleted().unwrap().len(), 2);
    }

    #[test]
    fn editing_the_own_words_makes_no_second_text() {
        let (_d, s) = store();
        let p = s.active_profile().unwrap();
        let id = s.create_item(&p, None, &[NewAttachment::audio("/a.wav")]).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.set_attachment_text(&job.attachments[0].id, "позвонить Анне").unwrap();
        s.set_user_field(&id, UserField::Text, Some("позвонить Ане")).unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!((item.text.as_str(), item.attachments.len()), ("позвонить Ане", 1));
        s.redo_item(&id).unwrap();
        assert_eq!(s.claim_next_job().unwrap().unwrap().own_words(), "позвонить Ане");
    }

    #[test]
    fn what_was_said_stays_without_the_recording() {
        let (_d, s) = store();
        let p = s.active_profile().unwrap();
        let id = s.create_item(&p, Some("срочно"), &[NewAttachment::audio("/a.wav"), NewAttachment::image("/a.png")]).unwrap();
        let files = s.claim_next_job().unwrap().unwrap().attachments;
        let audio = files[0].id.clone();
        s.set_attachment_text(&audio, "позвонить Ане").unwrap();
        s.remove_attachment(&files[1].id).unwrap();
        assert!(!s.get_item(&id).unwrap().attachments[0].in_text, "a picture has none of the user's words");
        s.remove_attachment(&audio).unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!((item.text.as_str(), item.attachments.len()), ("срочно\n\nпозвонить Ане", 0));
    }

    #[test]
    fn a_dictated_comment_does_not_end_the_hold() {
        let (_d, s) = store();
        let p = s.active_profile().unwrap();
        let id = s.create_item_held(&p, &[NewAttachment::image("/a.png")]).unwrap();
        s.attach(&id, NewAttachment { text: Some("для Ани"), ..NewAttachment::audio("/a.wav") }).unwrap();
        assert!(s.claim_next_job().unwrap().is_none());
        s.release_item(&id, Some("для Ани")).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        assert_eq!((job.attachments.len(), job.own_words().as_str()), (2, "для Ани"));
        assert!(s.claim_next_job().unwrap().is_none());
    }

    #[test]
    fn the_archive_keeps_notes_out_of_the_way() {
        let (_d, s) = store();
        let p = s.active_profile().unwrap();
        let id = s.create_item(&p, Some("купить молоко"), &[]).unwrap();
        let other = s.create_item(&p, Some("купить хлеб"), &[]).unwrap();
        let start = putonstack_core::local_time(now_ms() + 86_400_000).replace(' ', "T");
        s.set_reminder(&id, &start, None).unwrap();
        s.set_archived(&id, true).unwrap();
        assert!(s.get_item(&id).unwrap().archived);
        let ids = |items: Vec<ItemView>| items.into_iter().map(|i| i.id).collect::<Vec<_>>();
        assert_eq!(ids(s.list_items(&p, Some("купить")).unwrap()), [other.as_str()]);
        assert_eq!(ids(s.list_archive(&p, Some("купить")).unwrap()), [id.as_str()]);
        assert!(s.items_to_remind().unwrap().is_empty(), "silent in the archive");

        assert_eq!(s.clear_items(&p).unwrap(), 1, "only the stack is cleared");
        assert_eq!(s.list_archive(&p, Some("молоко")).unwrap().len(), 1, "still found");
        s.set_archived(&id, false).unwrap();
        assert_eq!(ids(s.list_items(&p, None).unwrap()), [id.as_str()]);
        assert_eq!(s.items_to_remind().unwrap().len(), 1);
        s.delete_item(&id).unwrap();
        assert!(matches!(s.set_archived(&id, true), Err(StorageError::NotFound)));
    }
}
