//! Capture → storage → AI steps, free of Tauri so they can be tested.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use putonstack_ai::Ai;
use putonstack_core::{CaptureKind, Id, Job};
use putonstack_storage::Storage;

/// Retries after the first attempt for runtime crashes / timeouts.
pub const MAX_ATTEMPTS: i64 = 3;
/// How many frequent tags go into the prompt.
const PROMPT_TAGS: usize = 50;

/// Moves a finished file from staging/ into attachments/<sub>/ (atomic rename),
/// makes a thumbnail for images and creates the item + job in one transaction.
/// A screenshot's job is held until its comment dialog closes.
/// If the transaction fails, the file stays in attachments/ (not lost).
pub fn store_attachment(
    storage: &Storage,
    data_dir: &Path,
    kind: CaptureKind,
    staged: &Path,
    file_name: &str,
) -> Result<Id, String> {
    let sub = match kind {
        CaptureKind::Screenshot => "images",
        CaptureKind::Audio => "audio",
        CaptureKind::Text => return Err("text has no attachment".into()),
    };
    let dir = data_dir.join("attachments").join(sub);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dst = dir.join(file_name);
    std::fs::rename(staged, &dst).map_err(|e| e.to_string())?;
    if kind == CaptureKind::Screenshot {
        let thumbs = data_dir.join("attachments/thumbs");
        let _ = std::fs::create_dir_all(&thumbs);
        if let Err(e) = putonstack_macos::make_thumbnail(&dst, &thumbs.join(file_name), 480) {
            tracing::warn!("thumbnail failed: {e}");
        }
    }
    let path = dst.to_string_lossy();
    match kind {
        CaptureKind::Screenshot => storage.create_item_held(kind, &path),
        _ => storage.create_item(kind, None, Some(&path)),
    }
    .map_err(|e| e.to_string())
}

pub fn staging_path(data_dir: &Path, file_name: &str) -> std::io::Result<PathBuf> {
    let dir = data_dir.join("staging");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(file_name))
}

#[derive(Debug, PartialEq, Eq)]
pub enum JobOutcome {
    Completed,
    Retry,
    Failed,
}

/// Runs one claimed job through the model and records the outcome.
/// `fallback_lang`: language for the card when the capture has no clear language.
pub async fn run_job(storage: &Storage, ai: &Ai, job: &Job, fallback_lang: &str) -> JobOutcome {
    let tags = storage.frequent_tag_names(PROMPT_TAGS).unwrap_or_default();
    let started = Instant::now();
    let res = tokio::time::timeout(putonstack_ai::JOB_TIMEOUT, ai.process(job, &tags, fallback_lang)).await;
    // attempts was incremented on claim.
    let can_retry = job.attempts + 1 < MAX_ATTEMPTS;
    match res {
        Ok(Ok((out, transcript))) => {
            tracing::info!("job {} done in {:?}", job.id, started.elapsed());
            match storage.complete_job(
                job,
                &out,
                transcript.as_deref(),
                &ai.llama.model().label,
                putonstack_ai::PROMPT_VERSION,
            ) {
                Ok(()) => JobOutcome::Completed,
                Err(putonstack_storage::StorageError::NotFound) => {
                    // Item deleted (job cancelled) while the model was busy.
                    tracing::info!("job {} was cancelled, result dropped", job.id);
                    JobOutcome::Failed
                }
                Err(e) => {
                    tracing::error!("save result of {}: {e}", job.id);
                    JobOutcome::Failed
                }
            }
        }
        Ok(Err(e)) => {
            let retry = e.retryable() && can_retry;
            tracing::warn!("job {} failed (retry={retry}): {e}", job.id);
            let _ = storage.fail_job(&job.id, &e.to_string(), retry.then(|| retry_delay(job)));
            if retry {
                JobOutcome::Retry
            } else {
                JobOutcome::Failed
            }
        }
        Err(_) => {
            tracing::warn!("job {} timed out", job.id);
            // Code, translated by the UI.
            let msg = format!("timeout:{}", putonstack_ai::JOB_TIMEOUT.as_secs());
            let _ = storage.fail_job(&job.id, &msg, can_retry.then(|| retry_delay(job)));
            if can_retry {
                JobOutcome::Retry
            } else {
                JobOutcome::Failed
            }
        }
    }
}

/// Base pause before a retried job is picked up again; grows with each attempt.
/// Other jobs keep running meanwhile.
const RETRY_BASE: Duration = Duration::from_secs(3);

fn retry_delay(job: &Job) -> Duration {
    // attempts is the count before this run.
    RETRY_BASE * (job.attempts as u32 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use putonstack_ai::{BinarySource, Catalog};
    use putonstack_core::{FieldSource, JobStatus};
    use std::sync::Arc;

    fn fake_ai(data: &Path, with_models: bool) -> Arc<Ai> {
        let models = data.join("models");
        std::fs::create_dir_all(&models).unwrap();
        if with_models {
            for f in [Catalog::VLM_FILE, Catalog::VLM_MMPROJ, Catalog::WHISPER_FILE] {
                std::fs::write(models.join(f), b"fake").unwrap();
            }
        }
        let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/ai/tests/fake_server.py");
        Ai::with_binaries(data, BinarySource::Fixed(fake.clone()), BinarySource::Fixed(fake))
    }

    #[tokio::test]
    async fn text_capture_end_to_end() {
        let d = tempfile::tempdir().unwrap();
        let storage = Storage::open(&d.path().join("db.sqlite")).unwrap();
        let ai = fake_ai(d.path(), true);
        let id = storage.create_item(CaptureKind::Text, Some("молоко"), None).unwrap();
        let job = storage.claim_next_job().unwrap().unwrap();
        assert_eq!(run_job(&storage, &ai, &job, "English").await, JobOutcome::Completed);
        let item = storage.get_item(&id).unwrap();
        assert_eq!(item.title, "Купить молоко");
        assert_eq!(item.title_source, FieldSource::Ai);
        assert_eq!(item.suggested_tags, vec!["Покупки".to_string(), "дом".to_string()]);
        ai.shutdown().await;
    }

    #[tokio::test]
    async fn audio_capture_end_to_end() {
        let d = tempfile::tempdir().unwrap();
        let storage = Storage::open(&d.path().join("db.sqlite")).unwrap();
        let ai = fake_ai(d.path(), true);
        let staged = staging_path(d.path(), "a.wav.part").unwrap();
        std::fs::write(&staged, b"RIFF").unwrap();
        let id = store_attachment(&storage, d.path(), CaptureKind::Audio, &staged, "a.wav").unwrap();
        assert!(!staged.exists());
        let item = storage.get_item(&id).unwrap();
        assert!(item.attachment_path.unwrap().ends_with("attachments/audio/a.wav"));
        let job = storage.claim_next_job().unwrap().unwrap();
        assert_eq!(run_job(&storage, &ai, &job, "English").await, JobOutcome::Completed);
        let item = storage.get_item(&id).unwrap();
        assert_eq!(item.transcript.as_deref(), Some("Купить молоко по дороге домой."));
        assert_eq!(storage.list_items(&putonstack_storage::ListQuery {
            query: Some("дороге".into()),
            ..Default::default()
        }).unwrap().len(), 1);
        ai.shutdown().await;
    }

    #[test]
    fn screenshot_gets_thumbnail() {
        let d = tempfile::tempdir().unwrap();
        let storage = Storage::open(&d.path().join("db.sqlite")).unwrap();
        let staged = staging_path(d.path(), "s.png").unwrap();
        std::fs::write(&staged, TINY_PNG).unwrap();
        store_attachment(&storage, d.path(), CaptureKind::Screenshot, &staged, "s.png").unwrap();
        assert!(d.path().join("attachments/images/s.png").is_file());
        assert!(d.path().join("attachments/thumbs/s.png").is_file());
        assert!(store_attachment(&storage, d.path(), CaptureKind::Text, &staged, "x").is_err());
    }

    #[tokio::test]
    async fn permanent_error_fails_runtime_error_retries_then_fails() {
        let d = tempfile::tempdir().unwrap();
        let storage = Storage::open(&d.path().join("db.sqlite")).unwrap();
        // No model files: permanent error, no retry.
        let ai = fake_ai(d.path(), false);
        let id = storage.create_item(CaptureKind::Text, Some("x"), None).unwrap();
        let job = storage.claim_next_job().unwrap().unwrap();
        assert_eq!(run_job(&storage, &ai, &job, "English").await, JobOutcome::Failed);
        let item = storage.get_item(&id).unwrap();
        assert_eq!(item.job_status, Some(JobStatus::Failed));
        assert!(item.job_error.unwrap().contains("model file missing"));

        // A runtime that dies on every request: retried, then failed after MAX_ATTEMPTS.
        let ai = fake_ai(d.path(), true);
        let id = storage.create_item(CaptureKind::Text, Some("CRASH"), None).unwrap();
        let mut outcomes = vec![];
        // Claim "in the future" so the retry delays do not slow the test.
        while let Some(job) = storage.claim_next_job_at(i64::MAX).unwrap() {
            outcomes.push(run_job(&storage, &ai, &job, "English").await);
        }
        assert_eq!(outcomes, vec![JobOutcome::Retry, JobOutcome::Retry, JobOutcome::Failed]);
        assert_eq!(storage.get_item(&id).unwrap().job_status, Some(JobStatus::Failed));
        ai.shutdown().await;
    }

    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
        0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
        0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
        0x42, 0x60, 0x82,
    ];
}
