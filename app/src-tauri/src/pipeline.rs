//! Capture → storage → AI steps, free of Tauri so they can be tested.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use putonstack_ai::Ai;
use putonstack_core::reminder::{Spoken, SpokenWhen};
use putonstack_core::{now_ms, CaptureKind, Id, Job};
use putonstack_storage::{Storage, StorageError};

/// Runs of one job, the first included, for runtime crashes / timeouts.
const MAX_ATTEMPTS: i64 = 3;
/// How many frequent tags go into the prompt.
const PROMPT_TAGS: usize = 50;

/// Moves a finished file from staging/ into the profile's attachments/<sub>/ (atomic rename),
/// makes a thumbnail for images and creates the item + job in one transaction.
/// A screenshot's job is held until its comment dialog closes.
/// If the transaction fails, the file stays in attachments/ (not lost).
pub fn store_attachment(
    storage: &Storage,
    data_dir: &Path,
    profile: &str,
    kind: CaptureKind,
    staged: &Path,
    file_name: &str,
) -> Result<Id, String> {
    let sub = match kind {
        CaptureKind::Screenshot => "images",
        CaptureKind::Audio => "audio",
        CaptureKind::Text => return Err("text has no attachment".into()),
    };
    let profile = storage.resolve_profile(profile).map_err(|e| e.to_string())?;
    // Captures made before profiles existed stay in <data>/attachments.
    let root = data_dir.join("profiles").join(&profile).join("attachments");
    let dir = root.join(sub);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dst = dir.join(file_name);
    std::fs::rename(staged, &dst).map_err(|e| e.to_string())?;
    if kind == CaptureKind::Screenshot {
        let thumbs = root.join("thumbs");
        let _ = std::fs::create_dir_all(&thumbs);
        if let Err(e) = putonstack_macos::make_thumbnail(&dst, &thumbs.join(file_name), 480) {
            tracing::warn!("thumbnail failed: {e}");
        }
    }
    let path = dst.to_string_lossy();
    match kind {
        CaptureKind::Screenshot => storage.create_item_held(&profile, kind, &path),
        _ => storage.create_item(&profile, kind, None, Some(&path)),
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
    /// Processing of this kind is turned off in Settings.
    Skipped,
}

fn processing_key(kind: CaptureKind) -> Option<&'static str> {
    match kind {
        CaptureKind::Screenshot => Some("process_screenshots"),
        CaptureKind::Audio => Some("process_audio"),
        CaptureKind::Text => None,
    }
}

/// The main switch: without it notes are kept as they are and no model is needed.
const AI_KEY: &str = "process_notes";

fn is_on(storage: &Storage, key: &str) -> bool {
    storage.get_setting(key).ok().flatten().as_deref() != Some("off")
}

pub fn ai_enabled(storage: &Storage) -> bool {
    is_on(storage, AI_KEY)
}

pub fn set_ai(storage: &Storage, on: bool) -> putonstack_storage::Result<()> {
    storage.set_setting(AI_KEY, if on { "on" } else { "off" })
}

/// On unless turned off in Settings, for everything or for this kind.
pub fn processing_enabled(storage: &Storage, kind: CaptureKind) -> bool {
    ai_enabled(storage) && processing_key(kind).is_none_or(|key| is_on(storage, key))
}

pub fn set_processing(storage: &Storage, kind: CaptureKind, on: bool) -> putonstack_storage::Result<()> {
    let Some(key) = processing_key(kind) else { return Ok(()) };
    storage.set_setting(key, if on { "on" } else { "off" })
}

/// Runs one claimed job through the model and records the outcome.
/// `fallback_lang`: language for the card when the capture has no clear language.
/// `on_reminder` is called if a reminder has been set, usually before the card is ready.
pub async fn run_job(storage: &Storage, ai: &Ai, job: &Job, fallback_lang: &str, on_reminder: impl Fn()) -> JobOutcome {
    // Checked here, not at capture: covers jobs that were queued before the switch.
    if !processing_enabled(storage, job.kind) {
        if let Err(e) = storage.cancel_job(&job.id) {
            tracing::error!("cancel job {}: {e}", job.id);
        }
        if ai_enabled(storage) {
            set_spoken_reminder(storage, ai, job, None, &on_reminder).await; // the comment is the user's, not the screenshot
        }
        return JobOutcome::Skipped;
    }
    let tags = storage.frequent_tag_names(&job.item_id, PROMPT_TAGS).unwrap_or_default();
    let started = Instant::now();
    let work = async {
        let transcript = ai.transcript(job).await?;
        // Two questions to the model at once; each answer is shown when it is there.
        let (card, ()) = tokio::join!(
            ai.card_for(job, transcript.as_deref(), &tags, fallback_lang),
            set_spoken_reminder(storage, ai, job, transcript.as_deref(), &on_reminder),
        );
        Ok((card?, transcript))
    };
    let res: Result<putonstack_ai::Result<_>, _> = tokio::time::timeout(putonstack_ai::JOB_TIMEOUT, work).await;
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
                Err(StorageError::NotFound) => {
                    // Item deleted (job cancelled) while the model was busy.
                    tracing::info!("job {} was cancelled, result dropped", job.id);
                    JobOutcome::Failed
                }
                Err(e) => {
                    // Left as running, the card would say "processing" until the next start.
                    tracing::error!("save result of {}: {e}", job.id);
                    fail(storage, job, &e.to_string(), can_retry)
                }
            }
        }
        Ok(Err(e)) => {
            let retry = e.retryable() && can_retry;
            tracing::warn!("job {} failed (retry={retry}): {e}", job.id);
            fail(storage, job, &e.to_string(), retry)
        }
        Err(_) => {
            tracing::warn!("job {} timed out", job.id);
            // Code, translated by the UI.
            let msg = format!("timeout:{}", putonstack_ai::JOB_TIMEOUT.as_secs());
            fail(storage, job, &msg, can_retry)
        }
    }
}

/// Sets the reminder that a note, a voice note or the comment on a screenshot asks for; the text in the
/// screenshot itself does not count. A failure here only costs the reminder, not the card.
async fn set_spoken_reminder(storage: &Storage, ai: &Ai, job: &Job, transcript: Option<&str>, on_reminder: &impl Fn()) {
    let Some(text) = transcript.or(job.content_text.as_deref()) else { return };
    let item_id = &job.item_id;
    let Ok(item) = storage.get_item(item_id) else { return }; // deleted meanwhile
    if item.reminder.is_some() {
        return; // set by hand, or by an earlier attempt at this job
    }
    let spoken = match ai.spoken_reminder(text).await {
        Ok(Some(s)) => s,
        Ok(None) => return,
        Err(e) => return tracing::warn!("reminder of {item_id} not recognized: {e}"),
    };
    let Some((start, repeat)) = spoken.resolve(item.created_at) else { return };
    // Read again: the user may have set one by hand while the model was busy.
    if !storage.get_item(item_id).is_ok_and(|i| i.reminder.is_none()) {
        return;
    }
    let mut result = storage.set_reminder(item_id, &start, repeat);
    if spoken.when == SpokenWhen::Delay && matches!(result, Err(StorageError::Code("reminder_past"))) {
        // "In 5 minutes", but the queue took longer: better late than never.
        let soon = Spoken { time_words: spoken.time_words, when: SpokenWhen::Delay, amount: 1, unit: "minute".into(), ..Default::default() };
        if let Some((start, _)) = soon.resolve(now_ms()) {
            result = storage.set_reminder(item_id, &start, repeat);
        }
    }
    match result {
        Ok(()) => {
            tracing::info!("reminder of {item_id}: {start}, {repeat:?}");
            on_reminder();
        }
        Err(e) => tracing::warn!("reminder of {item_id} ({start}): {e}"),
    }
}

/// Records the error; the job goes back to the queue or ends as failed.
fn fail(storage: &Storage, job: &Job, error: &str, retry: bool) -> JobOutcome {
    if let Err(e) = storage.fail_job(&job.id, error, retry.then(|| retry_delay(job))) {
        tracing::error!("save failure of {}: {e}", job.id);
    }
    if retry {
        JobOutcome::Retry
    } else {
        JobOutcome::Failed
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
        let id = storage.create_item(&storage.active_profile().unwrap(), CaptureKind::Text, Some("молоко"), None).unwrap();
        let job = storage.claim_next_job().unwrap().unwrap();
        assert_eq!(run_job(&storage, &ai, &job, "English", || ()).await, JobOutcome::Completed);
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
        let id = store_attachment(&storage, d.path(), &storage.active_profile().unwrap(), CaptureKind::Audio, &staged, "a.wav").unwrap();
        assert!(!staged.exists());
        let item = storage.get_item(&id).unwrap();
        assert!(item.attachment_path.unwrap().ends_with("attachments/audio/a.wav"));
        let job = storage.claim_next_job().unwrap().unwrap();
        assert_eq!(run_job(&storage, &ai, &job, "English", || ()).await, JobOutcome::Completed);
        let item = storage.get_item(&id).unwrap();
        assert_eq!(item.transcript.as_deref(), Some("Купить молоко по дороге домой."));
        assert_eq!(storage.list_items(&storage.active_profile().unwrap(), Some("дороге")).unwrap().len(), 1);
        ai.shutdown().await;
    }

    #[tokio::test]
    async fn captures_set_the_reminder_they_ask_for() {
        let d = tempfile::tempdir().unwrap();
        let storage = Storage::open(&d.path().join("db.sqlite")).unwrap();
        let ai = fake_ai(d.path(), true);
        let profile = storage.active_profile().unwrap();
        let wav = d.path().join("a.wav");
        std::fs::write(&wav, b"REMIND").unwrap();
        let run = |by_hand: bool| {
            let (storage, ai, wav, profile) = (&storage, &ai, &wav, &profile);
            async move {
                let id = storage.create_item(profile, CaptureKind::Audio, None, Some(wav.to_str().unwrap())).unwrap();
                if by_hand {
                    storage.set_reminder(&id, "2099-01-01T09:00", None).unwrap();
                }
                let job = storage.claim_next_job().unwrap().unwrap();
                assert_eq!(run_job(storage, ai, &job, "English", || ()).await, JobOutcome::Completed);
                storage.get_item(&id).unwrap()
            }
        };
        let item = run(false).await;
        let minutes = (item.reminder.unwrap().next_at.unwrap() - item.created_at) as f64 / 60_000.0;
        assert!((29.9..30.1).contains(&minutes), "{minutes}");
        assert_eq!(run(true).await.reminder.unwrap().start, "2099-01-01T09:00", "one set by hand stays");

        let run_next = async || {
            let job = storage.claim_next_job().unwrap().unwrap();
            run_job(&storage, &ai, &job, "English", || ()).await;
            storage.get_item(&job.item_id).unwrap().reminder
        };
        let text = |t: &str| storage.create_item(&profile, CaptureKind::Text, Some(t), None).unwrap();
        text("напомни через полчаса про молоко");
        assert!(run_next().await.is_some(), "typed note");
        text("молоко");
        assert!(run_next().await.is_none());
        let png = d.path().join("s.png");
        std::fs::write(&png, TINY_PNG).unwrap();
        for on in [true, false] {
            set_processing(&storage, CaptureKind::Screenshot, on).unwrap();
            let id = storage.create_item_held(&profile, CaptureKind::Screenshot, png.to_str().unwrap()).unwrap();
            storage.release_item(&id, Some("напомни через полчаса")).unwrap();
            assert!(run_next().await.is_some(), "comment on a screenshot, processing {on}");
        }
        ai.shutdown().await;
    }

    #[tokio::test]
    async fn turned_off_audio_is_kept_without_starting_a_model() {
        let d = tempfile::tempdir().unwrap();
        let storage = Storage::open(&d.path().join("db.sqlite")).unwrap();
        let ai = fake_ai(d.path(), true);
        let profile = storage.active_profile().unwrap();
        assert!(processing_enabled(&storage, CaptureKind::Audio), "on by default");
        // Queued before the switch.
        let id = storage.create_item(&profile, CaptureKind::Audio, None, Some("/a.wav")).unwrap();
        set_processing(&storage, CaptureKind::Audio, false).unwrap();
        assert!(processing_enabled(&storage, CaptureKind::Screenshot));
        let job = storage.claim_next_job().unwrap().unwrap();
        assert_eq!(run_job(&storage, &ai, &job, "English", || ()).await, JobOutcome::Skipped);
        let item = storage.get_item(&id).unwrap();
        assert_eq!((item.job_status, item.job_error), (Some(JobStatus::Cancelled), None));
        assert_eq!(storage.pending_count().unwrap(), 0);
        // Everything off: not even the reminder is looked for.
        set_ai(&storage, false).unwrap();
        assert!(!processing_enabled(&storage, CaptureKind::Text));
        let id = storage.create_item(&profile, CaptureKind::Text, Some("напомни через час"), None).unwrap();
        let job = storage.claim_next_job().unwrap().unwrap();
        assert_eq!(run_job(&storage, &ai, &job, "English", || ()).await, JobOutcome::Skipped);
        assert!(storage.get_item(&id).unwrap().reminder.is_none());
        for s in ai.statuses().await {
            assert_eq!(s.state, putonstack_ai::RuntimeState::Stopped);
        }
    }

    #[test]
    fn screenshot_gets_thumbnail() {
        let d = tempfile::tempdir().unwrap();
        let storage = Storage::open(&d.path().join("db.sqlite")).unwrap();
        let staged = staging_path(d.path(), "s.png").unwrap();
        std::fs::write(&staged, TINY_PNG).unwrap();
        store_attachment(&storage, d.path(), &storage.active_profile().unwrap(), CaptureKind::Screenshot, &staged, "s.png").unwrap();
        let root = d.path().join("profiles").join(storage.active_profile().unwrap()).join("attachments");
        assert!(root.join("images/s.png").is_file());
        assert!(root.join("thumbs/s.png").is_file());
        assert!(store_attachment(&storage, d.path(), &storage.active_profile().unwrap(), CaptureKind::Text, &staged, "x").is_err());
    }

    #[tokio::test]
    async fn permanent_error_fails_runtime_error_retries_then_fails() {
        let d = tempfile::tempdir().unwrap();
        let storage = Storage::open(&d.path().join("db.sqlite")).unwrap();
        // No model files: permanent error, no retry.
        let ai = fake_ai(d.path(), false);
        let id = storage.create_item(&storage.active_profile().unwrap(), CaptureKind::Text, Some("x"), None).unwrap();
        let job = storage.claim_next_job().unwrap().unwrap();
        assert_eq!(run_job(&storage, &ai, &job, "English", || ()).await, JobOutcome::Failed);
        let item = storage.get_item(&id).unwrap();
        assert_eq!(item.job_status, Some(JobStatus::Failed));
        assert!(item.job_error.unwrap().contains("model file missing"));

        // A runtime that dies on every request: retried, then failed after MAX_ATTEMPTS.
        let ai = fake_ai(d.path(), true);
        let id = storage.create_item(&storage.active_profile().unwrap(), CaptureKind::Text, Some("CRASH"), None).unwrap();
        let mut outcomes = vec![];
        // Claim "in the future" so the retry delays do not slow the test.
        while let Some(job) = storage.claim_next_job_at(i64::MAX).unwrap() {
            outcomes.push(run_job(&storage, &ai, &job, "English", || ()).await);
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
