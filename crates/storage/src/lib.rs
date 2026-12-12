//! The only owner of the SQLite database. Everything else goes through this API.

use std::path::Path;
use std::sync::Mutex;

use putonstack_core::{
    new_id, normalize_tag, now_ms, placeholder_title, resolve_field, AiOutput, CaptureKind, Id, ItemView, Job, JobStatus, Tag, TagError,
};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

const MIGRATIONS: &[(&str, &str)] = &[
    ("0001_init", include_str!("../migrations/0001_init.sql")),
    ("0002_retry_backoff", include_str!("../migrations/0002_retry_backoff.sql")),
];

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Tag(#[from] TagError),
    #[error("not found")]
    NotFound,
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, StorageError>;

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ListQuery {
    /// None = archived and active together (the UI shows one stack).
    #[serde(default)]
    pub archived: Option<bool>,
    pub query: Option<String>,
    pub tag_id: Option<String>,
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserField {
    Title,
    Description,
}

#[derive(Debug, Clone, Serialize)]
pub struct TagStat {
    pub id: Id,
    pub name: String,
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
        let conn = connect(path)?;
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

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .read()
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn().execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// One transaction: item + processing job + FTS row.
    pub fn create_item(
        &self,
        kind: CaptureKind,
        content_text: Option<&str>,
        attachment_path: Option<&str>,
    ) -> Result<Id> {
        self.create_item_tagged(kind, content_text, attachment_path, &[])
    }

    /// Like `create_item`, plus manual tags in the same transaction:
    /// an invalid tag rejects the whole capture instead of leaving a half-saved item.
    pub fn create_item_tagged(
        &self,
        kind: CaptureKind,
        content_text: Option<&str>,
        attachment_path: Option<&str>,
        tags: &[String],
    ) -> Result<Id> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let id = new_id();
        let now = now_ms();
        tx.execute(
            "INSERT INTO items(id, kind, created_at, updated_at, device_id, content_text, attachment_path)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6)",
            params![id, kind.as_str(), now, self.device_id, content_text, attachment_path],
        )?;
        tx.execute(
            "INSERT INTO processing_jobs(id, item_id, status, created_at) VALUES (?1, ?2, 'pending', ?3)",
            params![new_id(), id, now],
        )?;
        for name in tags.iter().filter(|t| !t.trim().is_empty()) {
            let tag = get_or_create_tag(&tx, name)?;
            tx.execute(
                "INSERT OR IGNORE INTO item_tags(item_id, tag_id, created_at) VALUES (?1, ?2, ?3)",
                params![id, tag.id, now],
            )?;
        }
        reindex(&tx, &id)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn get_item(&self, id: &str) -> Result<ItemView> {
        let conn = self.read();
        load_item(&conn, id)?.ok_or(StorageError::NotFound)
    }

    pub fn list_items(&self, q: &ListQuery) -> Result<Vec<ItemView>> {
        let conn = self.read();
        let mut sql = format!("{ITEM_SELECT} WHERE i.deleted_at IS NULL");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        match q.archived {
            Some(true) => sql.push_str(" AND i.archived_at IS NOT NULL"),
            Some(false) => sql.push_str(" AND i.archived_at IS NULL"),
            None => {}
        }
        if let Some(tag) = q.tag_id.as_deref().filter(|t| !t.is_empty()) {
            args.push(Box::new(tag.to_string()));
            sql.push_str(&format!(
                " AND EXISTS (SELECT 1 FROM item_tags it WHERE it.item_id=i.id AND it.tag_id=?{})",
                args.len()
            ));
        }
        if let Some(text) = q.query.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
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
        sql.push_str(" ORDER BY i.created_at DESC LIMIT 500");
        let mut stmt = conn.prepare(&sql)?;
        let raws: Vec<RawItem> = stmt
            .query_map(rusqlite::params_from_iter(args.iter().map(|b| b.as_ref())), raw_from_row)?
            .collect::<std::result::Result<_, _>>()?;
        let ids: Vec<&str> = raws.iter().map(|r| r.id.as_str()).collect();
        let mut tags = tags_of(&conn, &ids)?;
        Ok(raws
            .into_iter()
            .map(|raw| {
                let t = tags.remove(&raw.id).unwrap_or_default();
                assemble(raw, t)
            })
            .collect())
    }

    /// Set (Some) or clear (None → "return AI variant") a manual field.
    pub fn set_user_field(&self, id: &str, field: UserField, value: Option<&str>) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let col = match field {
            UserField::Title => "title_user",
            UserField::Description => "description_user",
        };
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

    pub fn set_archived(&self, id: &str, archived: bool) -> Result<()> {
        let now = now_ms();
        let n = self.conn().execute(
            "UPDATE items SET archived_at=?1, updated_at=?2, revision=revision+1 WHERE id=?3 AND deleted_at IS NULL",
            params![archived.then_some(now), now, id],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        Ok(())
    }

    /// Soft delete. Files are kept (physical cleanup is out of PoC scope).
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

    pub fn assign_tag(&self, item_id: &str, name: &str) -> Result<Tag> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        ensure_alive(&tx, item_id)?;
        let tag = get_or_create_tag(&tx, name)?;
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

    pub fn list_tags(&self) -> Result<Vec<TagStat>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT t.id, t.name, COUNT(i.id)
             FROM tags t
             LEFT JOIN item_tags it ON it.tag_id=t.id
             LEFT JOIN items i ON i.id=it.item_id AND i.deleted_at IS NULL
             WHERE t.deleted_at IS NULL
             GROUP BY t.id ORDER BY COUNT(i.id) DESC, t.name",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TagStat { id: r.get(0)?, name: r.get(1)?, count: r.get(2)? })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Most used tag names, as a hint for the model.
    pub fn frequent_tag_names(&self, limit: usize) -> Result<Vec<String>> {
        Ok(self.list_tags()?.into_iter().filter(|t| t.count > 0).take(limit).map(|t| t.name).collect())
    }

    /// "Reprocess": a new job; old results stay in history.
    /// If the item already has a pending or running job, returns that one instead.
    pub fn enqueue_job(&self, item_id: &str) -> Result<Id> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        ensure_alive(&tx, item_id)?;
        let open: Option<String> = tx
            .query_row(
                "SELECT id FROM processing_jobs WHERE item_id=?1 AND status IN ('pending','running')",
                [item_id],
                |r| r.get(0),
            )
            .optional()?;
        let id = match open {
            Some(id) => id,
            None => {
                let id = new_id();
                tx.execute(
                    "INSERT INTO processing_jobs(id, item_id, status, created_at) VALUES (?1, ?2, 'pending', ?3)",
                    params![id, item_id, now_ms()],
                )?;
                id
            }
        };
        tx.commit()?;
        Ok(id)
    }

    pub fn pending_count(&self) -> Result<i64> {
        Ok(self.read().query_row(
            "SELECT COUNT(*) FROM processing_jobs WHERE status IN ('pending','running')",
            [],
            |r| r.get(0),
        )?)
    }

    /// On startup: running jobs go back to pending.
    pub fn recover_running_jobs(&self) -> Result<usize> {
        Ok(self
            .conn()
            .execute("UPDATE processing_jobs SET status='pending' WHERE status='running'", [])?)
    }

    /// Takes the oldest pending job and marks it running.
    pub fn claim_next_job(&self) -> Result<Option<Job>> {
        self.claim_next_job_at(now_ms())
    }

    /// Oldest pending job whose retry time (if any) has come by `now`.
    pub fn claim_next_job_at(&self, now: i64) -> Result<Option<Job>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let job = tx
            .query_row(
                "SELECT j.id, j.item_id, i.kind, j.attempts, i.content_text, i.attachment_path
                 FROM processing_jobs j JOIN items i ON i.id=j.item_id
                 WHERE j.status='pending' AND i.deleted_at IS NULL
                   AND (j.next_attempt_at IS NULL OR j.next_attempt_at <= ?1)
                 ORDER BY j.created_at LIMIT 1",
                [now],
                |r| {
                    Ok(Job {
                        id: r.get(0)?,
                        item_id: r.get(1)?,
                        kind: CaptureKind::parse(&r.get::<_, String>(2)?).unwrap_or(CaptureKind::Text),
                        attempts: r.get(3)?,
                        content_text: r.get(4)?,
                        attachment_path: r.get(5)?,
                    })
                },
            )
            .optional()?;
        if let Some(j) = &job {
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
        transcript: Option<&str>,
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
            "INSERT INTO processing_results(id, job_id, item_id, title, description, suggested_tags, transcript, image_text, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                rid,
                job.id,
                job.item_id,
                output.title,
                output.description,
                serde_json::to_string(&output.tags).unwrap_or_else(|_| "[]".into()),
                transcript,
                (!output.image_text.is_empty()).then_some(&output.image_text),
                now
            ],
        )?;
        tx.execute(
            "UPDATE items SET current_result_id=?1, updated_at=?2, revision=revision+1 WHERE id=?3",
            params![rid, now, job.item_id],
        )?;
        reindex(&tx, &job.item_id)?;
        tx.commit()?;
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

/// NotFound unless the item exists and is not deleted.
fn ensure_alive(conn: &Connection, item_id: &str) -> Result<()> {
    conn.query_row("SELECT 1 FROM items WHERE id=?1 AND deleted_at IS NULL", [item_id], |_| Ok(()))
        .optional()?
        .ok_or(StorageError::NotFound)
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

fn get_or_create_tag(conn: &Connection, name: &str) -> Result<Tag> {
    let norm = normalize_tag(name)?;
    let display = putonstack_core::clean_display_name(name);
    let existing: Option<(String, String, Option<i64>)> = conn
        .query_row("SELECT id, name, deleted_at FROM tags WHERE norm=?1", [&norm], |r| {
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
                "INSERT INTO tags(id, name, norm, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
                params![id, display, norm, now],
            )?;
            Ok(Tag { id, name: display })
        }
    }
}

fn created_label(ms: i64) -> String {
    use chrono::{Local, TimeZone};
    const MONTHS: [&str; 12] =
        ["янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];
    match Local.timestamp_millis_opt(ms).single() {
        Some(dt) => {
            use chrono::{Datelike, Timelike};
            format!(
                "{} {} {:02}:{:02}",
                dt.day(),
                MONTHS[dt.month0() as usize],
                dt.hour(),
                dt.minute()
            )
        }
        None => String::new(),
    }
}

struct LatestJob {
    status: String,
    error: Option<String>,
    model: Option<String>,
    started_at: Option<i64>,
    finished_at: Option<i64>,
}

struct RawItem {
    id: String,
    kind: CaptureKind,
    created_at: i64,
    updated_at: i64,
    archived: bool,
    content_text: Option<String>,
    attachment_path: Option<String>,
    title_user: Option<String>,
    description_user: Option<String>,
    ai_title: Option<String>,
    ai_description: Option<String>,
    suggested_tags: Option<String>,
    transcript: Option<String>,
    image_text: Option<String>,
    job: Option<LatestJob>,
}

/// Item + current AI result + latest job in one row. Callers append WHERE/ORDER.
const ITEM_SELECT: &str = "SELECT i.id, i.kind, i.created_at, i.updated_at, i.archived_at, i.content_text, i.attachment_path,
        i.title_user, i.description_user, r.title, r.description, r.suggested_tags, r.transcript, r.image_text,
        j.status, j.error, j.model, j.started_at, j.finished_at
 FROM items i
 LEFT JOIN processing_results r ON r.id=i.current_result_id
 LEFT JOIN processing_jobs j ON j.id=(SELECT id FROM processing_jobs WHERE item_id=i.id ORDER BY created_at DESC LIMIT 1)";

fn raw_from_row(r: &Row) -> rusqlite::Result<RawItem> {
    let job = r.get::<_, Option<String>>(14)?.map(|status| -> rusqlite::Result<LatestJob> {
        Ok(LatestJob { status, error: r.get(15)?, model: r.get(16)?, started_at: r.get(17)?, finished_at: r.get(18)? })
    });
    Ok(RawItem {
        id: r.get(0)?,
        kind: CaptureKind::parse(&r.get::<_, String>(1)?).unwrap_or(CaptureKind::Text),
        created_at: r.get(2)?,
        updated_at: r.get(3)?,
        archived: r.get::<_, Option<i64>>(4)?.is_some(),
        content_text: r.get(5)?,
        attachment_path: r.get(6)?,
        title_user: r.get(7)?,
        description_user: r.get(8)?,
        ai_title: r.get(9)?,
        ai_description: r.get(10)?,
        suggested_tags: r.get(11)?,
        transcript: r.get(12)?,
        image_text: r.get(13)?,
        job: job.transpose()?,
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

fn load_item(conn: &Connection, id: &str) -> Result<Option<ItemView>> {
    let raw = conn
        .query_row(&format!("{ITEM_SELECT} WHERE i.id=?1 AND i.deleted_at IS NULL"), [id], raw_from_row)
        .optional()?;
    let Some(raw) = raw else { return Ok(None) };
    let tags = tags_of(conn, &[id])?.remove(id).unwrap_or_default();
    Ok(Some(assemble(raw, tags)))
}

/// Resolves user/AI/placeholder fields and filters suggestions already assigned.
fn assemble(raw: RawItem, tags: Vec<Tag>) -> ItemView {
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

    let label = created_label(raw.created_at);
    let (title, title_source) = resolve_field(raw.title_user.as_deref(), raw.ai_title.as_deref(), || {
        placeholder_title(raw.kind, raw.content_text.as_deref(), &label)
    });
    let (description, description_source) = resolve_field(
        raw.description_user.as_deref(),
        raw.ai_description.as_deref(),
        String::new,
    );
    let (job_status, job_error, model, processing_ms) = match raw.job {
        Some(j) => {
            let st = JobStatus::parse(&j.status);
            let ms = match (st, j.started_at, j.finished_at) {
                (Some(JobStatus::Completed), Some(s), Some(f)) => Some(f - s),
                _ => None,
            };
            (st, j.error, j.model, ms)
        }
        None => (None, None, None, None),
    };
    ItemView {
        id: raw.id,
        kind: raw.kind,
        created_at: raw.created_at,
        updated_at: raw.updated_at,
        archived: raw.archived,
        title,
        title_source,
        description,
        description_source,
        content_text: raw.content_text,
        attachment_path: raw.attachment_path,
        transcript: raw.transcript,
        image_text: raw.image_text,
        tags,
        suggested_tags,
        job_status,
        job_error,
        model,
        processing_ms,
    }
}

/// Rebuild the FTS row of one item from the resolved card fields.
fn reindex(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM items_fts WHERE item_id=?1", [id])?;
    let Some(item) = load_item(conn, id)? else { return Ok(()) };
    let body = [item.content_text.as_deref(), item.transcript.as_deref(), item.image_text.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n");
    let tags = item.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" ");
    conn.execute(
        "INSERT INTO items_fts(item_id, title, description, body, tags) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, item.title, item.description, body, tags],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use putonstack_core::FieldSource;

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
        let id = s.create_item(CaptureKind::Text, Some("купить молоко и хлеб"), None).unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.title_source, FieldSource::Placeholder);
        assert_eq!(item.job_status, Some(JobStatus::Pending));

        let job = s.claim_next_job().unwrap().unwrap();
        assert_eq!(job.item_id, id);
        s.complete_job(&job, &ai("Покупки"), None, "m", "text.v1").unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.title, "Покупки");
        assert_eq!(item.title_source, FieldSource::Ai);
        assert_eq!(item.suggested_tags.len(), 2);

        s.set_user_field(&id, UserField::Title, Some("Моё")).unwrap();
        // Reprocess must not override the user title.
        s.enqueue_job(&id).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.complete_job(&job, &ai("Другое"), None, "m", "text.v1").unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.title, "Моё");
        assert_eq!(item.title_source, FieldSource::User);
        // "Return AI variant".
        s.set_user_field(&id, UserField::Title, None).unwrap();
        assert_eq!(s.get_item(&id).unwrap().title, "Другое");
    }

    #[test]
    fn tags_dedupe_and_suggestions_filter() {
        let (_d, s) = store();
        let id = s.create_item(CaptureKind::Text, Some("x"), None).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.complete_job(&job, &ai("t"), None, "m", "v").unwrap();
        let a = s.assign_tag(&id, "дизайн").unwrap();
        let b = s.assign_tag(&id, "ДИЗАЙН").unwrap();
        assert_eq!(a.id, b.id);
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.tags.len(), 1);
        assert_eq!(item.suggested_tags, vec!["rust".to_string()]);
        assert_eq!(s.list_tags().unwrap()[0].count, 1);
        let filtered = s.list_items(&ListQuery { tag_id: Some(a.id.clone()), ..Default::default() }).unwrap();
        assert_eq!(filtered.len(), 1);
    }

    #[test]
    fn search_fts_and_like() {
        let (_d, s) = store();
        let id = s.create_item(CaptureKind::Text, Some("Позвонить в банк насчёт карты"), None).unwrap();
        s.create_item(CaptureKind::Text, Some("other note"), None).unwrap();
        let r = s.list_items(&ListQuery { query: Some("банк".into()), ..Default::default() }).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, id);
        let r = s.list_items(&ListQuery { query: Some("ба".into()), ..Default::default() }).unwrap();
        assert_eq!(r.len(), 1);
        let r = s.list_items(&ListQuery { query: Some("note".into()), ..Default::default() }).unwrap();
        assert_eq!(r.len(), 1);
    }

    #[test]
    fn archive_delete_recover() {
        let (_d, s) = store();
        let id = s.create_item(CaptureKind::Text, Some("x"), None).unwrap();
        s.claim_next_job().unwrap().unwrap();
        assert_eq!(s.recover_running_jobs().unwrap(), 1);
        s.set_archived(&id, true).unwrap();
        assert_eq!(s.list_items(&ListQuery::default()).unwrap().len(), 1, "default = one stack, archived included");
        assert!(s.list_items(&ListQuery { archived: Some(false), ..Default::default() }).unwrap().is_empty());
        assert_eq!(s.list_items(&ListQuery { archived: Some(true), ..Default::default() }).unwrap().len(), 1);
        s.delete_item(&id).unwrap();
        assert!(s.list_items(&ListQuery::default()).unwrap().is_empty());
        assert_eq!(s.pending_count().unwrap(), 0);
    }

    fn q(text: &str) -> ListQuery {
        ListQuery { query: Some(text.into()), ..Default::default() }
    }

    #[test]
    fn reopen_keeps_data_without_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite");
        let (id, device) = {
            let s = Storage::open(&path).unwrap();
            (s.create_item(CaptureKind::Text, Some("x"), None).unwrap(), s.device_id.clone())
        };
        let s = Storage::open(&path).unwrap();
        assert_eq!(s.device_id, device);
        assert_eq!(s.get_item(&id).unwrap().content_text.as_deref(), Some("x"));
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
    fn enqueue_dedupes_open_jobs_and_rejects_deleted() {
        let (_d, s) = store();
        let id = s.create_item(CaptureKind::Text, Some("x"), None).unwrap();
        let first = s.enqueue_job(&id).unwrap();
        assert_eq!(s.enqueue_job(&id).unwrap(), first);
        assert_eq!(s.pending_count().unwrap(), 1);
        s.delete_item(&id).unwrap();
        assert!(matches!(s.enqueue_job(&id), Err(StorageError::NotFound)));
        assert!(s.claim_next_job().unwrap().is_none(), "jobs of deleted items are cancelled");
    }

    #[test]
    fn retry_then_fail_is_visible_on_card() {
        let (_d, s) = store();
        let id = s.create_item(CaptureKind::Screenshot, None, Some("/tmp/x.png")).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        assert_eq!(job.attempts, 0);
        s.fail_job(&job.id, "crash", Some(std::time::Duration::from_secs(60))).unwrap();
        assert_eq!(s.get_item(&id).unwrap().job_status, Some(JobStatus::Pending));
        assert!(s.claim_next_job().unwrap().is_none(), "retry waits for its time");
        let wait = s.next_retry_in().unwrap().unwrap();
        assert!(wait > std::time::Duration::from_secs(50) && wait <= std::time::Duration::from_secs(60));
        let other = s.create_item(CaptureKind::Text, Some("next"), None).unwrap();
        let j2 = s.claim_next_job().unwrap().unwrap();
        assert_eq!(j2.item_id, other, "a delayed retry does not block other jobs");
        s.complete_job(&j2, &ai("t"), None, "m", "v").unwrap();
        let job = s.claim_next_job_at(now_ms() + 61_000).unwrap().unwrap();
        assert_eq!(job.attempts, 1);
        s.fail_job(&job.id, "bad output", None).unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.job_status, Some(JobStatus::Failed));
        assert_eq!(item.job_error.as_deref(), Some("bad output"));
        assert!(item.title.starts_with("Скриншот, "));
        assert!(s.claim_next_job().unwrap().is_none());
    }

    #[test]
    fn stale_job_result_is_rejected() {
        let (_d, s) = store();
        let id = s.create_item(CaptureKind::Text, Some("x"), None).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.recover_running_jobs().unwrap(); // e.g. app restarted meanwhile
        assert!(matches!(
            s.complete_job(&job, &ai("t"), None, "m", "v"),
            Err(StorageError::NotFound)
        ));
        assert_eq!(s.get_item(&id).unwrap().title_source, FieldSource::Placeholder);
    }

    #[test]
    fn completed_job_reports_model_and_time() {
        let (_d, s) = store();
        let id = s.create_item(CaptureKind::Audio, None, Some("/tmp/a.wav")).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.complete_job(&job, &ai("Голос"), Some("расшифровка встречи"), "Qwen", "card.v1").unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.job_status, Some(JobStatus::Completed));
        assert_eq!(item.model.as_deref(), Some("Qwen"));
        assert!(item.processing_ms.is_some());
        assert_eq!(item.transcript.as_deref(), Some("расшифровка встречи"));
        assert_eq!(s.list_items(&q("встреч")).unwrap().len(), 1, "transcript is searchable");
    }

    #[test]
    fn search_follows_edits_tags_and_archive() {
        let (_d, s) = store();
        let id = s.create_item(CaptureKind::Text, Some("alpha"), None).unwrap();
        s.set_user_field(&id, UserField::Title, Some("Квартальный отчёт")).unwrap();
        assert_eq!(s.list_items(&q("квартал")).unwrap().len(), 1, "user title indexed");
        s.set_user_field(&id, UserField::Description, Some("про бюджет")).unwrap();
        assert_eq!(s.list_items(&q("бюджет")).unwrap().len(), 1, "user description indexed");
        s.assign_tag(&id, "финансы").unwrap();
        assert_eq!(s.list_items(&q("финанс")).unwrap().len(), 1, "tag names indexed");
        s.set_archived(&id, true).unwrap();
        let active = ListQuery { archived: Some(false), query: Some("финанс".into()), tag_id: None };
        assert!(s.list_items(&active).unwrap().is_empty());
        let archived = ListQuery { archived: Some(true), query: Some("финанс".into()), tag_id: None };
        assert_eq!(s.list_items(&archived).unwrap().len(), 1);
    }

    #[test]
    fn search_escapes_special_characters() {
        let (_d, s) = store();
        s.create_item(CaptureKind::Text, Some("скидка 50% на всё"), None).unwrap();
        s.create_item(CaptureKind::Text, Some("цена 500"), None).unwrap();
        assert_eq!(s.list_items(&q("0%")).unwrap().len(), 1, "% is literal in LIKE");
        assert_eq!(s.list_items(&q("\"50%")).unwrap().len(), 0, "quote does not break FTS");
        assert_eq!(s.list_items(&q("  ")).unwrap().len(), 2, "blank query = no filter");
    }

    #[test]
    fn unassign_and_counts_ignore_deleted_items() {
        let (_d, s) = store();
        let a = s.create_item(CaptureKind::Text, Some("a"), None).unwrap();
        let b = s.create_item(CaptureKind::Text, Some("b"), None).unwrap();
        let t = s.assign_tag(&a, "work").unwrap();
        s.assign_tag(&b, "Work").unwrap();
        assert_eq!(s.list_tags().unwrap()[0].count, 2);
        s.delete_item(&b).unwrap();
        assert_eq!(s.list_tags().unwrap()[0].count, 1);
        assert_eq!(s.frequent_tag_names(5).unwrap(), vec!["work".to_string()]);
        s.unassign_tag(&a, &t.id).unwrap();
        assert!(s.get_item(&a).unwrap().tags.is_empty());
        assert!(s.frequent_tag_names(5).unwrap().is_empty());
        assert!(matches!(s.assign_tag(&a, " # "), Err(StorageError::Tag(TagError::Empty))));
    }

    #[test]
    fn short_query_is_case_insensitive_for_cyrillic() {
        let (_d, s) = store();
        s.create_item(CaptureKind::Text, Some("Яблоко"), None).unwrap();
        assert_eq!(s.list_items(&q("яб")).unwrap().len(), 1);
        assert_eq!(s.list_items(&q("ЯБ")).unwrap().len(), 1);
        assert_eq!(s.list_items(&q("яблок")).unwrap().len(), 1, "trigram path folds case too");
    }

    #[test]
    fn capture_with_invalid_tag_is_rolled_back() {
        let (_d, s) = store();
        let bad = vec!["ok".to_string(), "x".repeat(41)];
        assert!(matches!(
            s.create_item_tagged(CaptureKind::Text, Some("note"), None, &bad),
            Err(StorageError::Tag(TagError::TooLong))
        ));
        assert!(s.list_items(&ListQuery::default()).unwrap().is_empty());
        assert_eq!(s.pending_count().unwrap(), 0);
        let id = s
            .create_item_tagged(CaptureKind::Text, Some("note"), None, &["Дом".into(), " ".into()])
            .unwrap();
        let item = s.get_item(&id).unwrap();
        assert_eq!(item.tags.len(), 1);
        assert_eq!(s.list_items(&q("дом")).unwrap().len(), 1, "tags indexed on create");
    }

    #[test]
    fn deleting_cancels_running_job() {
        let (_d, s) = store();
        let id = s.create_item(CaptureKind::Text, Some("x"), None).unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.delete_item(&id).unwrap();
        assert_eq!(s.pending_count().unwrap(), 0);
        assert!(matches!(s.complete_job(&job, &ai("t"), None, "m", "v"), Err(StorageError::NotFound)));
        assert!(matches!(s.delete_item(&id), Err(StorageError::NotFound)));
    }

    #[test]
    fn list_batches_tags_and_jobs_per_item() {
        let (_d, s) = store();
        let a = s.create_item(CaptureKind::Text, Some("a"), None).unwrap();
        let b = s.create_item(CaptureKind::Text, Some("b"), None).unwrap();
        s.assign_tag(&a, "one").unwrap();
        s.assign_tag(&a, "two").unwrap();
        let job = s.claim_next_job().unwrap().unwrap();
        s.complete_job(&job, &ai("A"), None, "m", "v").unwrap();
        let list = s.list_items(&ListQuery::default()).unwrap();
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
        let id = s.create_item(CaptureKind::Text, Some("x"), None).unwrap();
        let _writer = s.conn(); // e.g. the worker inside a long transaction
        assert_eq!(s.list_items(&ListQuery::default()).unwrap().len(), 1);
        assert_eq!(s.get_item(&id).unwrap().id, id);
        assert_eq!(s.pending_count().unwrap(), 1);
    }

    #[test]
    fn readers_see_committed_writes_and_cannot_write() {
        let (_d, s) = store();
        assert!(s.list_items(&ListQuery::default()).unwrap().is_empty());
        let id = s.create_item(CaptureKind::Text, Some("новое"), None).unwrap();
        assert_eq!(s.list_items(&ListQuery::default()).unwrap()[0].id, id);
        assert!(s.read().execute("DELETE FROM items", []).is_err(), "query_only");
    }

    #[test]
    fn upgrade_from_0001_backs_up_and_adds_retry_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite");
        {
            let s = Storage::open(&path).unwrap();
            s.create_item(CaptureKind::Text, Some("старая"), None).unwrap();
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
        let id = s.create_item(CaptureKind::Text, Some("x"), None).unwrap();
        s.delete_item(&id).unwrap();
        assert!(matches!(s.get_item(&id), Err(StorageError::NotFound)));
        assert!(matches!(s.set_archived(&id, true), Err(StorageError::NotFound)));
        assert!(matches!(
            s.set_user_field(&id, UserField::Title, Some("t")),
            Err(StorageError::NotFound)
        ));
        assert!(matches!(s.assign_tag(&id, "t"), Err(StorageError::NotFound)));
        assert!(matches!(s.unassign_tag(&id, "t"), Err(StorageError::NotFound)));
    }
}
