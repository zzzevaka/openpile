//! Capture → storage → AI steps, free of Tauri so they can be tested.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use putonstack_ai::Ai;
use putonstack_core::{AttachmentKind, Id, Job};
use putonstack_storage::{NewAttachment, Storage, StorageError};

/// Moves a finished file from staging/ into the profile's attachments/<sub>/ (atomic rename)
/// and makes a thumbnail for images.
fn keep_file(storage: &Storage, data_dir: &Path, profile: &str, kind: AttachmentKind, staged: &Path, file_name: &str) -> Result<String, String> {
    let sub = match kind {
        AttachmentKind::Image => "images",
        AttachmentKind::Audio => "audio",
        AttachmentKind::Original => return Err("text is no file".into()),
    };
    let profile = storage.resolve_profile(profile).map_err(|e| e.to_string())?;
    // Captures made before profiles existed stay in <data>/attachments.
    let root = data_dir.join("profiles").join(&profile).join("attachments");
    let dir = root.join(sub);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dst = dir.join(file_name);
    std::fs::rename(staged, &dst).map_err(|e| e.to_string())?;
    if kind == AttachmentKind::Image {
        let thumbs = root.join("thumbs");
        let _ = std::fs::create_dir_all(&thumbs);
        if let Err(e) = putonstack_macos::make_thumbnail(&dst, &thumbs.join(file_name), 480) {
            tracing::warn!("thumbnail failed: {e}");
        }
    }
    Ok(dst.to_string_lossy().into_owned())
}

/// A capture as a note of its own. The job of a screenshot is held until its comment dialog
/// closes. If the transaction fails, the file stays in attachments/ (not lost).
pub fn store_capture(
    storage: &Storage,
    data_dir: &Path,
    profile: &str,
    kind: AttachmentKind,
    staged: &Path,
    file_name: &str,
) -> Result<Id, String> {
    let path = keep_file(storage, data_dir, profile, kind, staged, file_name)?;
    let file = [NewAttachment { kind, path: &path, text: None }];
    match kind {
        AttachmentKind::Image => storage.create_item_held(profile, &file),
        _ => storage.create_item(profile, None, &file),
    }
    .map_err(|e| e.to_string())
}

/// Another file for a note. `text`: what was said in it, if the note's text has it already.
pub fn attach(
    storage: &Storage,
    data_dir: &Path,
    item: &str,
    kind: AttachmentKind,
    staged: &Path,
    file_name: &str,
    text: Option<&str>,
) -> Result<(), String> {
    let profile = storage.profile_of(item).map_err(|e| e.to_string())?;
    let path = keep_file(storage, data_dir, &profile, kind, staged, file_name)?;
    storage.attach(item, NewAttachment { kind, path: &path, text }).map(|_| ()).map_err(|e| e.to_string())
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

fn processing_key(kind: AttachmentKind) -> Option<&'static str> {
    match kind {
        AttachmentKind::Image => Some("process_screenshots"),
        AttachmentKind::Audio => Some("process_audio"),
        AttachmentKind::Original => None,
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
pub fn processing_enabled(storage: &Storage, kind: AttachmentKind) -> bool {
    ai_enabled(storage) && processing_key(kind).is_none_or(|key| is_on(storage, key))
}

pub fn set_processing(storage: &Storage, kind: AttachmentKind, on: bool) -> putonstack_storage::Result<()> {
    let Some(key) = processing_key(kind) else { return Ok(()) };
    storage.set_setting(key, if on { "on" } else { "off" })
}

/// Runs one claimed job through the model and records the outcome.
/// `fallback_lang`: language for the card when the capture has no clear language.
/// `on_reminder` is called if a reminder has been set, usually before the card is ready.
pub async fn run_job(storage: &Storage, ai: &Ai, job: &Job, fallback_lang: &str, on_reminder: impl Fn()) -> JobOutcome {
    // Checked here, not at capture: covers jobs that were queued before the switch. What is
    // turned off is left out; the rest of the note is processed all the same.
    let mut job = job.clone();
    job.attachments.retain(|a| processing_enabled(storage, a.kind) || (a.kind == AttachmentKind::Audio && a.text.is_some()));
    if !ai_enabled(storage) || (job.attachments.is_empty() && job.own_words().is_empty()) {
        if let Err(e) = storage.cancel_job(&job.id) {
            tracing::error!("cancel job {}: {e}", job.id);
        }
        return JobOutcome::Skipped;
    }
    let tags = storage.frequent_tag_names(&job.item_id, putonstack_prompts::MAX_TAGS).unwrap_or_default();
    let started = Instant::now();
    let work = async {
        let mut job = job.clone();
        let keep = |a: &putonstack_core::Attachment| {
            if let Err(e) = storage.set_attachment_text(&a.id, a.text.as_deref().unwrap_or_default()) {
                tracing::error!("transcript of {}: {e}", a.id);
            }
        };
        ai.hear(&mut job, keep).await?;
        // Two questions to the model at once; each answer is shown when it is there.
        let words = job.own_words();
        let (card, ()) = tokio::join!(
            ai.card_for(&job, &tags, fallback_lang),
            set_spoken_reminder(storage, ai, &job.item_id, &words, &on_reminder),
        );
        card
    };
    let res: Result<putonstack_ai::Result<_>, _> = tokio::time::timeout(putonstack_ai::JOB_TIMEOUT, work).await;
    let can_retry = job.can_retry();
    match res {
        Ok(Ok(out)) => {
            tracing::info!("job {} done in {:?}", job.id, started.elapsed());
            match storage.complete_job(&job, &out, &ai.llama.model().label, ai.prompt_version()) {
                Ok(()) => JobOutcome::Completed,
                Err(StorageError::NotFound) => {
                    // Item deleted (job cancelled) while the model was busy.
                    tracing::info!("job {} was cancelled, result dropped", job.id);
                    JobOutcome::Failed
                }
                Err(e) => {
                    // Left as running, the card would say "processing" until the next start.
                    tracing::error!("save result of {}: {e}", job.id);
                    fail(storage, &job, &e.to_string(), can_retry)
                }
            }
        }
        Ok(Err(e)) => {
            let retry = e.retryable() && can_retry;
            tracing::warn!("job {} failed (retry={retry}): {e}", job.id);
            fail(storage, &job, &e.to_string(), retry)
        }
        Err(_) => {
            tracing::warn!("job {} timed out", job.id);
            // Code, translated by the UI.
            let msg = format!("timeout:{}", putonstack_ai::JOB_TIMEOUT.as_secs());
            fail(storage, &job, &msg, can_retry)
        }
    }
}

/// Sets the reminder that the user's own words ask for; the text in a picture does not count.
/// A failure here only costs the reminder, not the card.
async fn set_spoken_reminder(storage: &Storage, ai: &Ai, item_id: &str, text: &str, on_reminder: &impl Fn()) {
    let Ok(item) = storage.get_item(item_id) else { return }; // deleted meanwhile
    if item.reminder.is_some() {
        return; // set by hand, or by an earlier attempt at this job
    }
    let spoken = match ai.spoken_reminder(text).await {
        Ok(Some(s)) => s,
        Ok(None) => return,
        Err(e) => return tracing::warn!("reminder of {item_id} not recognized: {e}"),
    };
    match storage.set_spoken_reminder(item_id, &spoken) {
        Ok(true) => {
            tracing::info!("reminder of {item_id} set from its words");
            on_reminder();
        }
        Ok(false) => {}
        Err(e) => tracing::warn!("reminder of {item_id}: {e}"),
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
        let id = storage.create_item(&storage.active_profile().unwrap(), Some("молоко"), &[]).unwrap();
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
        let id = store_capture(&storage, d.path(), &storage.active_profile().unwrap(), AttachmentKind::Audio, &staged, "a.wav").unwrap();
        assert!(!staged.exists());
        let item = storage.get_item(&id).unwrap();
        assert!(item.attachments[0].path.as_deref().unwrap().ends_with("attachments/audio/a.wav"));
        let job = storage.claim_next_job().unwrap().unwrap();
        assert_eq!(run_job(&storage, &ai, &job, "English", || ()).await, JobOutcome::Completed);
        let item = storage.get_item(&id).unwrap();
        assert_eq!(item.attachments[0].text.as_deref(), Some("Купить молоко по дороге домой."));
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
                let id = storage.create_item(profile, None, &[NewAttachment::audio(wav.to_str().unwrap())]).unwrap();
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
        let text = |t: &str| storage.create_item(&profile, Some(t), &[]).unwrap();
        text("напомни через полчаса про молоко");
        assert!(run_next().await.is_some(), "typed note");
        text("молоко");
        assert!(run_next().await.is_none());
        let png = d.path().join("s.png");
        std::fs::write(&png, TINY_PNG).unwrap();
        for on in [true, false] {
            set_processing(&storage, AttachmentKind::Image, on).unwrap();
            let id = storage.create_item_held(&profile, &[NewAttachment::image(png.to_str().unwrap())]).unwrap();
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
        assert!(processing_enabled(&storage, AttachmentKind::Audio), "on by default");
        // Queued before the switch.
        let id = storage.create_item(&profile, None, &[NewAttachment::audio("/a.wav")]).unwrap();
        set_processing(&storage, AttachmentKind::Audio, false).unwrap();
        assert!(processing_enabled(&storage, AttachmentKind::Image));
        let job = storage.claim_next_job().unwrap().unwrap();
        assert_eq!(run_job(&storage, &ai, &job, "English", || ()).await, JobOutcome::Skipped);
        let item = storage.get_item(&id).unwrap();
        assert_eq!((item.job_status, item.job_error), (Some(JobStatus::Cancelled), None));
        assert_eq!(storage.pending_count().unwrap(), 0);
        // Everything off: not even the reminder is looked for.
        set_ai(&storage, false).unwrap();
        assert!(!processing_enabled(&storage, AttachmentKind::Image));
        let id = storage.create_item(&profile, Some("напомни через час"), &[]).unwrap();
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
        store_capture(&storage, d.path(), &storage.active_profile().unwrap(), AttachmentKind::Image, &staged, "s.png").unwrap();
        let root = d.path().join("profiles").join(storage.active_profile().unwrap()).join("attachments");
        assert!(root.join("images/s.png").is_file());
        assert!(root.join("thumbs/s.png").is_file());
        assert!(store_capture(&storage, d.path(), &storage.active_profile().unwrap(), AttachmentKind::Original, &staged, "x").is_err());
    }

    #[tokio::test]
    async fn permanent_error_fails_runtime_error_retries_then_fails() {
        let d = tempfile::tempdir().unwrap();
        let storage = Storage::open(&d.path().join("db.sqlite")).unwrap();
        // No model files: permanent error, no retry.
        let ai = fake_ai(d.path(), false);
        let id = storage.create_item(&storage.active_profile().unwrap(), Some("x"), &[]).unwrap();
        let job = storage.claim_next_job().unwrap().unwrap();
        assert_eq!(run_job(&storage, &ai, &job, "English", || ()).await, JobOutcome::Failed);
        let item = storage.get_item(&id).unwrap();
        assert_eq!(item.job_status, Some(JobStatus::Failed));
        assert!(item.job_error.unwrap().contains("model file missing"));

        // A runtime that dies on every request: retried, then failed after the last attempt.
        let ai = fake_ai(d.path(), true);
        let id = storage.create_item(&storage.active_profile().unwrap(), Some("CRASH"), &[]).unwrap();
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
