//! SQLite storage: notes, attachments, the queue of cards to make, tags, search.
//! The only code that knows SQL.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use putonstack_core::reminder::{local_ms, Reminder, Repeat, RepeatUnit};
use putonstack_core::spoken::{Spoken, SpokenWhen};
use putonstack_core::{
    new_id, normalize_tag, now_ms, own_words, placeholder_title, resolve_field, same_words, AiOutput, Attachment, AttachmentKind, FieldSource,
    Id, ItemView, Job, JobStatus, Place, Tag, TagError,
};
use rusqlite::{params, Connection, OptionalExtension, Row, ToSql, TransactionBehavior};
use serde::{Deserialize, Serialize};

const SCHEMA: &str = include_str!("schema.sql");
/// `PRAGMA user_version` of a database with this schema.
const VERSION: i64 = 1;

/// How late a "remind me in 5 minutes" is still kept, if the queue took longer than that.
const LATEST: i64 = 60 * 60 * 1000;
const LIST_LIMIT: usize = 500;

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

#[derive(Debug, Clone, Copy, Deserialize)]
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
    pub name: String,
    pub count: i64,
}

pub struct Storage(Mutex<Connection>);

impl Storage {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA busy_timeout=5000; PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;")?;
        conn.create_scalar_function(
            "lower_u",
            1,
            rusqlite::functions::FunctionFlags::SQLITE_UTF8 | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| Ok(ctx.get::<Option<String>>(0)?.map(|s| s.to_lowercase())),
        )?;
        // The command line is another process that writes: take the write lock at once, since a
        // transaction that starts by reading fails if somebody else writes in between.
        conn.set_transaction_behavior(TransactionBehavior::Immediate);
        let tx = conn.transaction()?;
        if tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 0 {
            tx.execute_batch(SCHEMA)?;
            tx.pragma_update(None, "user_version", VERSION)?;
        }
        tx.commit()?;
        Ok(Self(Mutex::new(conn)))
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs `body` in one transaction.
    fn write<T>(&self, body: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let result = body(&tx)?;
        tx.commit()?;
        Ok(result)
    }

    /// Changes whenever another process has written to the database.
    pub fn version(&self) -> Result<i64> {
        Ok(self.conn().query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }

    // ---------------- Notes ----------------

    /// `at`: when it was made (UTC ms), which can be earlier, as by the iPhone's share sheet
    /// while the app was closed. "Remind me in an hour" counts from that moment.
    pub fn create_item(&self, text: Option<&str>, attachments: &[NewAttachment], at: i64) -> Result<Id> {
        self.write(|c| {
            let id = new_id();
            c.execute(
                "INSERT INTO items(id, created_at, own_text, job, job_status, queued_at) VALUES (?1, ?2, ?3, ?4, 'pending', ?5)",
                params![id, at, text, new_id(), now_ms()],
            )?;
            for a in attachments {
                insert_attachment(c, &id, a)?;
            }
            reindex(c, &id)?;
            Ok(id)
        })
    }

    pub fn get_item(&self, id: &str) -> Result<ItemView> {
        load_item(&self.conn(), id)
    }

    /// Newest first, in the archive what has been put there last.
    pub fn list_items(&self, place: Place, query: Option<&str>) -> Result<Vec<ItemView>> {
        self.find_items(place, query, None, LIST_LIMIT)
    }

    /// `query` searches titles, texts and tags, `tag` is a tag name.
    pub fn find_items(&self, place: Place, query: Option<&str>, tag: Option<&str>, limit: usize) -> Result<Vec<ItemView>> {
        let order = if place == Place::Archive { "i.moved_at" } else { "i.created_at" };
        let mut filter = format!("i.place='{}'", place.as_str());
        let mut args: Vec<String> = vec![];
        if let Some(tag) = tag {
            args.push(normalize_tag(tag)?);
            filter += " AND i.id IN (SELECT it.item_id FROM item_tags it JOIN tags t ON t.id=it.tag_id WHERE t.norm=?1)";
        }
        if let Some(text) = query.map(str::trim).filter(|t| !t.is_empty()) {
            let n = args.len() + 1;
            if text.chars().count() >= 3 {
                // Trigrams: quoted as a phrase, with its quotes escaped.
                args.push(format!("\"{}\"", text.replace('"', "\"\"")));
                filter += &format!(" AND i.id IN (SELECT item_id FROM items_fts WHERE items_fts MATCH ?{n})");
            } else {
                // Too short for them. SQLite's own LIKE ignores case only in ASCII.
                args.push(text.to_lowercase());
                filter += &format!(
                    " AND i.id IN (SELECT item_id FROM items_fts WHERE instr(lower_u(title || ' ' || text || ' ' || body || ' ' || tags), ?{n}) > 0)"
                );
            }
        }
        let args: Vec<&dyn ToSql> = args.iter().map(|a| a as &dyn ToSql).collect();
        load_items(&self.conn(), &format!("{filter} ORDER BY {order} DESC, i.id DESC LIMIT {limit}"), &args)
    }

    pub fn move_item(&self, id: &str, place: Place) -> Result<()> {
        changed(self.conn().execute("UPDATE items SET place=?1, moved_at=?2 WHERE id=?3", params![place.as_str(), now_ms(), id])?)
    }

    /// Returns the files of the note, for the caller to remove.
    pub fn delete_item(&self, id: &str) -> Result<Vec<String>> {
        self.write(|c| {
            let files = c.prepare("SELECT path FROM attachments WHERE item_id=?1")?.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            changed(c.execute("DELETE FROM items WHERE id=?1", [id])?)?;
            c.execute("DELETE FROM items_fts WHERE item_id=?1", [id])?;
            drop_unused_tags(c)?;
            Ok(files)
        })
    }

    /// None: back to the version of the AI.
    pub fn set_user_field(&self, id: &str, field: UserField, value: Option<&str>) -> Result<()> {
        self.write(|c| {
            let column = match field {
                UserField::Title => "title_user",
                UserField::Text => "text_user",
            };
            let rewritten = load_item(c, id)?.text_source == FieldSource::Ai;
            if let (UserField::Text, Some(text), false) = (field, value, rewritten) {
                // Still the user's own words: an edit of the original, not another text next to it.
                set_own_text(c, id, text)?;
            }
            c.execute(&format!("UPDATE items SET {column}=?1 WHERE id=?2"), params![value, id])?;
            reindex(c, id)
        })
    }

    // ---------------- Attachments ----------------

    /// Adds something to a note. The card is made again, with what is in it.
    pub fn attach(&self, item_id: &str, attachment: NewAttachment) -> Result<Id> {
        self.write(|c| {
            restart(c, item_id)?;
            let id = insert_attachment(c, item_id, &attachment)?;
            reindex(c, item_id)?;
            Ok(id)
        })
    }

    /// Returns its file, for the caller to remove. The card stays as it is.
    pub fn remove_attachment(&self, id: &str) -> Result<String> {
        self.write(|c| {
            let (item, kind, path) = attachment(c, id)?;
            if kind == AttachmentKind::Audio.as_str() {
                // What was said is the user's text and stays without the recording.
                let text: Option<String> = c.query_row("SELECT own_text FROM items WHERE id=?1", [&item], |r| r.get(0))?;
                let words = own_words(text.as_deref(), &attachments_of(c, &[&item])?.remove(&item).unwrap_or_default());
                if !words.is_empty() {
                    set_own_text(c, &item, &words)?;
                }
            }
            c.execute("DELETE FROM attachments WHERE id=?1", [id])?;
            reindex(c, &item)?;
            Ok(path)
        })
    }

    /// What was read in a picture or heard in a recording. Kept at once, so it is there even
    /// if no card can be made, and need not be done again.
    pub fn set_attachment_text(&self, id: &str, text: &str) -> Result<()> {
        self.write(|c| {
            let (item, ..) = attachment(c, id)?;
            c.execute("UPDATE attachments SET text=?1 WHERE id=?2", params![text, id])?;
            reindex(c, &item)
        })
    }

    // ---------------- Tags ----------------

    pub fn assign_tag(&self, item_id: &str, name: &str) -> Result<Tag> {
        self.write(|c| {
            load_item(c, item_id)?;
            let norm = normalize_tag(name)?;
            c.execute(
                "INSERT OR IGNORE INTO tags(id, name, norm) VALUES (?1, ?2, ?3)",
                params![new_id(), putonstack_core::clean_display_name(name), norm],
            )?;
            let tag = c.query_row("SELECT id, name FROM tags WHERE norm=?1", [norm], |r| Ok(Tag { id: r.get(0)?, name: r.get(1)? }))?;
            c.execute("INSERT OR IGNORE INTO item_tags(item_id, tag_id) VALUES (?1, ?2)", [item_id, &tag.id])?;
            reindex(c, item_id)?;
            Ok(tag)
        })
    }

    pub fn unassign_tag(&self, item_id: &str, tag_id: &str) -> Result<()> {
        self.write(|c| {
            c.execute("DELETE FROM item_tags WHERE item_id=?1 AND tag_id=?2", [item_id, tag_id])?;
            drop_unused_tags(c)?;
            reindex(c, item_id)
        })
    }

    /// The tags in use, wherever the notes are, the most used first.
    pub fn list_tags(&self) -> Result<Vec<TagStat>> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare_cached("SELECT t.name, COUNT(*) FROM tags t JOIN item_tags it ON it.tag_id=t.id GROUP BY t.id ORDER BY COUNT(*) DESC, t.name")?;
        let rows = stmt.query_map([], |r| Ok(TagStat { name: r.get(0)?, count: r.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---------------- Reminders ----------------

    /// Sets or replaces the reminder of a note.
    pub fn set_reminder(&self, item_id: &str, start: &str, repeat: Option<Repeat>) -> Result<()> {
        let reminder = Reminder::new(start, repeat, now_ms()).ok_or(StorageError::Code("reminder_invalid"))?;
        if reminder.next_at.is_none() {
            return Err(StorageError::Code("reminder_past"));
        }
        changed(self.conn().execute(
            "UPDATE items SET remind_start=?1, repeat_every=?2, repeat_unit=?3 WHERE id=?4",
            params![start, repeat.map(|r| r.every), repeat.map(|r| r.unit.as_str()), item_id],
        )?)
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
        changed(self.conn().execute("UPDATE items SET remind_start=NULL, repeat_every=NULL, repeat_unit=NULL WHERE id=?1", [item_id])?)
    }

    /// Notes with a reminder still to come; the archive does not remind.
    pub fn items_to_remind(&self) -> Result<Vec<ItemView>> {
        let mut items = load_items(&self.conn(), "i.place<>'archive' AND i.remind_start IS NOT NULL", &[])?;
        items.retain(|i| i.reminder.as_ref().is_some_and(|r| r.next_at.is_some()));
        Ok(items)
    }

    // ---------------- The queue ----------------

    /// At the start: what was running when the app was closed waits again.
    pub fn recover_jobs(&self) -> Result<usize> {
        Ok(self.conn().execute("UPDATE items SET job_status='pending' WHERE job_status='running'", [])?)
    }

    /// Takes the note that has waited longest and marks it running.
    pub fn claim_next_job(&self) -> Result<Option<Job>> {
        self.claim_next_job_at(now_ms())
    }

    /// `now`: retries up to then are due.
    fn claim_next_job_at(&self, now: i64) -> Result<Option<Job>> {
        self.write(|c| {
            let job = c
                .query_row(
                    "SELECT job, id, attempts, own_text FROM items
                     WHERE job_status='pending' AND (retry_at IS NULL OR retry_at <= ?1) ORDER BY queued_at, id LIMIT 1",
                    [now],
                    |r| Ok(Job { id: r.get(0)?, item_id: r.get(1)?, attempts: r.get(2)?, text: r.get(3)?, attachments: vec![] }),
                )
                .optional()?;
            let Some(mut job) = job else { return Ok(None) };
            job.attachments = attachments_of(c, &[&job.item_id])?.remove(&job.item_id).unwrap_or_default();
            c.execute("UPDATE items SET job_status='running', attempts=attempts+1, job_error=NULL, retry_at=NULL WHERE id=?1", [&job.item_id])?;
            Ok(Some(job))
        })
    }

    /// NotFound if the note is gone or its card is being made anew.
    pub fn complete_job(&self, job: &Job, output: &AiOutput) -> Result<()> {
        self.write(|c| {
            let tags = serde_json::to_string(&output.tags).unwrap_or_else(|_| "[]".into());
            changed(c.execute(
                "UPDATE items SET job_status='completed', title_ai=?1, text_ai=?2, suggested_tags=?3 WHERE job=?4 AND job_status='running'",
                params![output.title, output.description, tags, job.id],
            )?)?;
            reindex(c, &job.item_id)
        })
    }

    /// `retry_after`: it waits that long and runs again; None: it has failed for good.
    pub fn fail_job(&self, job_id: &str, error: &str, retry_after: Option<Duration>) -> Result<()> {
        let status = if retry_after.is_some() { JobStatus::Pending } else { JobStatus::Failed };
        let retry_at = retry_after.map(|d| now_ms() + d.as_millis() as i64);
        self.conn().execute(
            "UPDATE items SET job_status=?1, job_error=?2, retry_at=?3 WHERE job=?4 AND job_status='running'",
            params![status.as_str(), error, retry_at, job_id],
        )?;
        Ok(())
    }

    /// Queues failed jobs again if their error starts with `error_prefix`.
    /// For causes that have since gone, such as a missing model.
    pub fn requeue_failed(&self, error_prefix: &str) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE items SET job_status='pending', attempts=0, job_error=NULL WHERE job_status='failed' AND substr(job_error, 1, length(?1))=?1",
            [error_prefix],
        )?)
    }

    /// Makes the card of a note again. The old one stays until the new one is there.
    pub fn redo_item(&self, id: &str) -> Result<()> {
        restart(&self.conn(), id)
    }

    /// Time until the earliest delayed retry, if one is waiting.
    pub fn next_retry_in(&self) -> Result<Option<Duration>> {
        let at: Option<i64> = self.conn().query_row("SELECT MIN(retry_at) FROM items WHERE job_status='pending'", [], |r| r.get(0))?;
        Ok(at.map(|t| Duration::from_millis((t - now_ms()).max(0) as u64)))
    }
}

/// NotFound if a statement about one row has met none.
fn changed(rows: usize) -> Result<()> {
    if rows == 0 { Err(StorageError::NotFound) } else { Ok(()) }
}

fn restart(conn: &Connection, item_id: &str) -> Result<()> {
    changed(conn.execute(
        "UPDATE items SET job=?1, job_status='pending', job_error=NULL, attempts=0, queued_at=?2, retry_at=NULL WHERE id=?3",
        params![new_id(), now_ms(), item_id],
    )?)
}

fn insert_attachment(conn: &Connection, item_id: &str, a: &NewAttachment) -> Result<Id> {
    let id = new_id();
    conn.execute(
        "INSERT INTO attachments(id, item_id, kind, path, text, in_text) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, item_id, a.kind.as_str(), a.path, a.text, a.text.is_some()],
    )?;
    Ok(id)
}

/// Its note, kind and path.
fn attachment(conn: &Connection, id: &str) -> Result<(Id, String, String)> {
    conn.query_row("SELECT item_id, kind, path FROM attachments WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?
        .ok_or(StorageError::NotFound)
}

/// Makes `text` all of the user's own words: those of the recordings are part of it.
fn set_own_text(conn: &Connection, item_id: &str, text: &str) -> Result<()> {
    conn.execute("UPDATE items SET own_text=?1 WHERE id=?2", [text, item_id])?;
    conn.execute("UPDATE attachments SET in_text=1 WHERE item_id=?1 AND kind='audio' AND text IS NOT NULL", [item_id])?;
    Ok(())
}

fn drop_unused_tags(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM item_tags)", [])?;
    Ok(())
}

/// A row of `items` with the reminder worked out; its tags and attachments come separately.
struct RawItem {
    id: String,
    created_at: i64,
    place: String,
    own_text: Option<String>,
    title_user: Option<String>,
    text_user: Option<String>,
    title_ai: Option<String>,
    text_ai: Option<String>,
    suggested_tags: String,
    job_status: String,
    job_error: Option<String>,
    reminder: Option<Reminder>,
}

fn raw_item(r: &Row) -> rusqlite::Result<RawItem> {
    let start: Option<String> = r.get("remind_start")?;
    let unit = r.get::<_, Option<String>>("repeat_unit")?.and_then(|u| RepeatUnit::parse(&u));
    let repeat = r.get::<_, Option<u32>>("repeat_every")?.zip(unit).map(|(every, unit)| Repeat { every, unit });
    Ok(RawItem {
        id: r.get("id")?,
        created_at: r.get("created_at")?,
        place: r.get("place")?,
        own_text: r.get("own_text")?,
        title_user: r.get("title_user")?,
        text_user: r.get("text_user")?,
        title_ai: r.get("title_ai")?,
        text_ai: r.get("text_ai")?,
        suggested_tags: r.get("suggested_tags")?,
        job_status: r.get("job_status")?,
        job_error: r.get("job_error")?,
        reminder: start.and_then(|s| Reminder::new(&s, repeat, now_ms())),
    })
}

fn load_item(conn: &Connection, id: &str) -> Result<ItemView> {
    load_items(conn, "i.id=?1", &[&id])?.pop().ok_or(StorageError::NotFound)
}

/// `filter`: what follows WHERE.
fn load_items(conn: &Connection, filter: &str, args: &[&dyn ToSql]) -> Result<Vec<ItemView>> {
    let raws: Vec<RawItem> =
        conn.prepare_cached(&format!("SELECT i.* FROM items i WHERE {filter}"))?.query_map(args, raw_item)?.collect::<rusqlite::Result<_>>()?;
    let ids: Vec<&str> = raws.iter().map(|r| r.id.as_str()).collect();
    let mut tags = tags_of(conn, &ids)?;
    let mut attachments = attachments_of(conn, &ids)?;
    let views = raws.into_iter().map(|raw| {
        let (tags, attachments) = (tags.remove(&raw.id).unwrap_or_default(), attachments.remove(&raw.id).unwrap_or_default());
        assemble(raw, tags, attachments)
    });
    Ok(views.collect())
}

/// Rows of several notes in one query, in the order they were added; the first column is the note's id.
fn by_item<T>(conn: &Connection, sql: &str, ids: &[&str], map: impl Fn(&Row) -> rusqlite::Result<T>) -> Result<HashMap<String, Vec<T>>> {
    let ids = serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
    let mut found: HashMap<String, Vec<T>> = HashMap::new();
    let mut stmt = conn.prepare_cached(sql)?;
    let mut rows = stmt.query([ids])?;
    while let Some(r) = rows.next()? {
        found.entry(r.get(0)?).or_default().push(map(r)?);
    }
    Ok(found)
}

fn tags_of(conn: &Connection, ids: &[&str]) -> Result<HashMap<String, Vec<Tag>>> {
    let sql = "SELECT it.item_id, t.id, t.name FROM item_tags it JOIN tags t ON t.id=it.tag_id
               WHERE it.item_id IN (SELECT value FROM json_each(?1)) ORDER BY it.rowid";
    by_item(conn, sql, ids, |r| Ok(Tag { id: r.get(1)?, name: r.get(2)? }))
}

fn attachments_of(conn: &Connection, ids: &[&str]) -> Result<HashMap<String, Vec<Attachment>>> {
    let sql = "SELECT item_id, id, kind, path, text, in_text FROM attachments WHERE item_id IN (SELECT value FROM json_each(?1)) ORDER BY rowid";
    by_item(conn, sql, ids, |r| {
        let kind = AttachmentKind::parse(&r.get::<_, String>(2)?).unwrap_or(AttachmentKind::Image);
        Ok(Attachment { id: r.get(1)?, kind, path: r.get(3)?, text: r.get(4)?, in_text: r.get(5)? })
    })
}

fn assemble(raw: RawItem, tags: Vec<Tag>, mut attachments: Vec<Attachment>) -> ItemView {
    let words = own_words(raw.own_text.as_deref(), &attachments);
    let (title, title_source) = resolve_field(raw.title_user.as_deref(), raw.title_ai.as_deref(), || placeholder_title(&words));
    let (text, text_source) = resolve_field(raw.text_user.as_deref(), raw.text_ai.as_deref(), || words.clone());
    // What the user wrote or said is not lost when the text has become another one.
    if text_source != FieldSource::Placeholder && !words.is_empty() && !same_words(&words, &text) {
        attachments.push(Attachment {
            id: format!("{}:original", raw.id),
            kind: AttachmentKind::Original,
            path: None,
            text: Some(words),
            in_text: false,
        });
    }
    let suggested: Vec<String> = serde_json::from_str(&raw.suggested_tags).unwrap_or_default();
    let assigned: Vec<_> = tags.iter().filter_map(|t| normalize_tag(&t.name).ok()).collect();
    ItemView {
        id: raw.id,
        created_at: raw.created_at,
        preview: if same_words(&text, &title) { String::new() } else { text.clone() },
        title,
        title_source,
        text,
        text_source,
        attachments,
        place: Place::parse(&raw.place).unwrap_or_default(),
        suggested_tags: suggested.into_iter().filter(|t| normalize_tag(t).is_ok_and(|n| !assigned.contains(&n))).collect(),
        tags,
        job_status: JobStatus::parse(&raw.job_status).unwrap_or(JobStatus::Failed),
        job_error: raw.job_error,
        reminder: raw.reminder,
    }
}

/// Rebuilds the search row of a note from what it shows.
fn reindex(conn: &Connection, id: &str) -> Result<()> {
    let item = load_item(conn, id)?;
    // With the original text, which is one of the attachments.
    let body = item.attachments.iter().filter_map(|a| a.text.as_deref()).collect::<Vec<_>>().join("\n");
    let tags = item.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" ");
    conn.execute("DELETE FROM items_fts WHERE item_id=?1", [id])?;
    conn.execute(
        "INSERT INTO items_fts(item_id, title, text, body, tags) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, item.title, item.text, body, tags],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
