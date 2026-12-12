//! The only owner of the SQLite database. Everything else goes through this API.

use std::path::Path;
use std::sync::Mutex;

use putonstack_core::{
    new_id, normalize_tag, now_ms, placeholder_title, resolve_field, AiOutput, CaptureKind,
    FieldSource, Id, ItemView, Job, JobStatus, Tag, TagError,
};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

const MIGRATIONS: &[(&str, &str)] = &[("0001_init", include_str!("../migrations/0001_init.sql"))];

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
    #[serde(default)]
    pub archived: bool,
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
    pub last_used: Option<i64>,
}

pub struct Storage {
    conn: Mutex<Connection>,
    device_id: String,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;",
        )?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS _migrations (name TEXT PRIMARY KEY, applied_at INTEGER NOT NULL);",
        )?;
        let needs_migration = MIGRATIONS.iter().any(|(name, _)| {
            conn.query_row("SELECT 1 FROM _migrations WHERE name=?1", [name], |_| Ok(()))
                .optional()
                .ok()
                .flatten()
                .is_none()
        });
        if needs_migration && path.exists() && std::fs::metadata(path)?.len() > 0 {
            // Backup before migrating an existing database.
            let backup = path.with_extension(format!("bak-{}", now_ms()));
            conn.execute("VACUUM INTO ?1", [backup.to_string_lossy()])?;
        }
        for (name, sql) in MIGRATIONS {
            let done: Option<i64> = conn
                .query_row("SELECT 1 FROM _migrations WHERE name=?1", [name], |r| r.get(0))
                .optional()?;
            if done.is_none() {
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
        Ok(Self { conn: Mutex::new(conn), device_id })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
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
        reindex(&tx, &id)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn get_item(&self, id: &str) -> Result<ItemView> {
        let conn = self.conn();
        load_item(&conn, id)?.ok_or(StorageError::NotFound)
    }

    pub fn list_items(&self, q: &ListQuery) -> Result<Vec<ItemView>> {
        let conn = self.conn();
        let mut sql = String::from("SELECT i.id FROM items i WHERE i.deleted_at IS NULL");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        sql.push_str(if q.archived {
            " AND i.archived_at IS NOT NULL"
        } else {
            " AND i.archived_at IS NULL"
        });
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
                args.push(Box::new(format!(
                    "%{}%",
                    text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
                )));
                sql.push_str(&format!(
                    " AND i.id IN (SELECT item_id FROM items_fts WHERE title LIKE ?{n} ESCAPE '\\' OR description LIKE ?{n} ESCAPE '\\' OR body LIKE ?{n} ESCAPE '\\' OR tags LIKE ?{n} ESCAPE '\\')",
                    n = args.len()
                ));
            }
        }
        sql.push_str(" ORDER BY i.created_at DESC LIMIT 500");
        let ids: Vec<String> = {
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(
                rusqlite::params_from_iter(args.iter().map(|b| b.as_ref())),
                |r| r.get::<_, String>(0),
            )?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(item) = load_item(&conn, &id)? {
                out.push(item);
            }
        }
        Ok(out)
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
            "UPDATE items SET archived_at=?1, updated_at=?2, revision=revision+1 WHERE id=?3",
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
        tx.execute(
            "UPDATE items SET deleted_at=?1, updated_at=?1, revision=revision+1 WHERE id=?2",
            params![now, id],
        )?;
        tx.execute(
            "UPDATE processing_jobs SET status='cancelled', finished_at=?1 WHERE item_id=?2 AND status='pending'",
            params![now, id],
        )?;
        tx.execute("DELETE FROM items_fts WHERE item_id=?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn assign_tag(&self, item_id: &str, name: &str) -> Result<Tag> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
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
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT t.id, t.name, COUNT(i.id), MAX(it.created_at)
             FROM tags t
             LEFT JOIN item_tags it ON it.tag_id=t.id
             LEFT JOIN items i ON i.id=it.item_id AND i.deleted_at IS NULL
             WHERE t.deleted_at IS NULL
             GROUP BY t.id ORDER BY COUNT(i.id) DESC, t.name",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TagStat { id: r.get(0)?, name: r.get(1)?, count: r.get(2)?, last_used: r.get(3)? })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Most used tag names, as a hint for the model.
    pub fn frequent_tag_names(&self, limit: usize) -> Result<Vec<String>> {
        Ok(self.list_tags()?.into_iter().filter(|t| t.count > 0).take(limit).map(|t| t.name).collect())
    }

    /// "Reprocess": a new job; old results stay in history.
    pub fn enqueue_job(&self, item_id: &str) -> Result<Id> {
        let id = new_id();
        self.conn().execute(
            "INSERT INTO processing_jobs(id, item_id, status, created_at) VALUES (?1, ?2, 'pending', ?3)",
            params![id, item_id, now_ms()],
        )?;
        Ok(id)
    }

    pub fn pending_count(&self) -> Result<i64> {
        Ok(self.conn().query_row(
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
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let job = tx
            .query_row(
                "SELECT j.id, j.item_id, i.kind, j.attempts, i.content_text, i.attachment_path
                 FROM processing_jobs j JOIN items i ON i.id=j.item_id
                 WHERE j.status='pending' AND i.deleted_at IS NULL
                 ORDER BY j.created_at LIMIT 1",
                [],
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
                "UPDATE processing_jobs SET status='running', started_at=?1, attempts=attempts+1, error=NULL WHERE id=?2",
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
            "UPDATE processing_jobs SET status='completed', finished_at=?1, model=?2, prompt_version=?3 WHERE id=?4",
            params![now, model, prompt_version, job.id],
        )?;
        tx.execute(
            "UPDATE items SET current_result_id=?1, updated_at=?2, revision=revision+1 WHERE id=?3",
            params![rid, now, job.item_id],
        )?;
        reindex(&tx, &job.item_id)?;
        tx.commit()?;
        Ok(())
    }

    /// retry=true puts the job back to pending (runtime crash), else failed.
    pub fn fail_job(&self, job_id: &str, error: &str, retry: bool) -> Result<()> {
        let status = if retry { JobStatus::Pending } else { JobStatus::Failed };
        self.conn().execute(
            "UPDATE processing_jobs SET status=?1, error=?2, finished_at=?3 WHERE id=?4",
            params![status.as_str(), error, now_ms(), job_id],
        )?;
        Ok(())
    }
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
}

fn raw_from_row(r: &Row) -> rusqlite::Result<RawItem> {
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
    })
}

fn load_item(conn: &Connection, id: &str) -> Result<Option<ItemView>> {
    let raw = conn
        .query_row(
            "SELECT i.id, i.kind, i.created_at, i.updated_at, i.archived_at, i.content_text, i.attachment_path,
                    i.title_user, i.description_user, r.title, r.description, r.suggested_tags, r.transcript, r.image_text
             FROM items i LEFT JOIN processing_results r ON r.id=i.current_result_id
             WHERE i.id=?1 AND i.deleted_at IS NULL",
            [id],
            raw_from_row,
        )
        .optional()?;
    let Some(raw) = raw else { return Ok(None) };

    let tags: Vec<Tag> = {
        let mut stmt = conn.prepare(
            "SELECT t.id, t.name FROM item_tags it JOIN tags t ON t.id=it.tag_id
             WHERE it.item_id=?1 AND t.deleted_at IS NULL ORDER BY it.created_at",
        )?;
        let rows = stmt.query_map([id], |r| Ok(Tag { id: r.get(0)?, name: r.get(1)? }))?;
        rows.collect::<std::result::Result<_, _>>()?
    };

    let job: Option<(String, Option<String>, Option<String>, Option<i64>, Option<i64>)> = conn
        .query_row(
            "SELECT status, error, model, started_at, finished_at FROM processing_jobs
             WHERE item_id=?1 ORDER BY created_at DESC LIMIT 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;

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
    let (job_status, job_error, model, processing_ms) = match job {
        Some((status, error, model, started, finished)) => {
            let st = JobStatus::parse(&status);
            let ms = match (st, started, finished) {
                (Some(JobStatus::Completed), Some(s), Some(f)) => Some(f - s),
                _ => None,
            };
            (st, error, model, ms)
        }
        None => (None, None, None, None),
    };
    Ok(Some(ItemView {
        id: raw.id,
        kind: raw.kind,
        created_at: raw.created_at,
        updated_at: raw.updated_at,
        archived: raw.archived,
        title,
        title_source,
        description,
        description_source: if description_source == FieldSource::Placeholder {
            FieldSource::Placeholder
        } else {
            description_source
        },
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
    }))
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
        assert!(s.list_items(&ListQuery::default()).unwrap().is_empty());
        assert_eq!(s.list_items(&ListQuery { archived: true, ..Default::default() }).unwrap().len(), 1);
        s.delete_item(&id).unwrap();
        assert!(s.list_items(&ListQuery { archived: true, ..Default::default() }).unwrap().is_empty());
        assert_eq!(s.pending_count().unwrap(), 0);
    }
}
