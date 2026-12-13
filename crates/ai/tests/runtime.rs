//! Integration tests: the supervisor and HTTP clients against a fake model server.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use putonstack_ai::{Ai, AiError, BinarySource, Catalog, RuntimeState, ServerKind};
use putonstack_core::{CaptureKind, Job};

fn fake_bin() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake_server.py")
}

fn setup(with_models: bool) -> (tempfile::TempDir, Arc<Ai>) {
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().join("models");
    std::fs::create_dir_all(&models).unwrap();
    if with_models {
        for f in [Catalog::VLM_FILE, Catalog::VLM_MMPROJ, Catalog::WHISPER_FILE] {
            std::fs::write(models.join(f), b"fake").unwrap();
        }
    }
    let ai = Ai::with_binaries(dir.path(), BinarySource::Fixed(fake_bin()), BinarySource::Fixed(fake_bin()));
    (dir, ai)
}

fn job(kind: CaptureKind, text: Option<&str>, path: Option<&Path>) -> Job {
    Job {
        id: "j".into(),
        item_id: "i".into(),
        kind,
        attempts: 0,
        content_text: text.map(Into::into),
        attachment_path: path.map(|p| p.display().to_string()),
    }
}

/// 1×1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

#[tokio::test]
async fn text_job_starts_runtime_and_returns_card() {
    let (_d, ai) = setup(true);
    assert_eq!(ai.llama.status().await.state, RuntimeState::Stopped);
    let (out, transcript) = ai.process(&job(CaptureKind::Text, Some("молоко"), None), &[], "English").await.unwrap();
    assert_eq!(out.title, "Купить молоко");
    assert_eq!(out.tags, vec!["Покупки".to_string(), "дом".to_string()], "deduped by normalized name");
    assert!(transcript.is_none());
    let st = ai.llama.status().await;
    assert_eq!(st.state, RuntimeState::Running);
    assert!(st.pid.is_some());
    assert_eq!(ai.whisper.status().await.state, RuntimeState::Stopped, "whisper stays lazy");
    ai.shutdown().await;
    assert_eq!(ai.llama.status().await.state, RuntimeState::Stopped);
}

#[tokio::test]
async fn screenshot_job_sends_image_and_reads_image_text() {
    let (d, ai) = setup(true);
    let png = d.path().join("s.png");
    std::fs::write(&png, PNG).unwrap();
    let (out, _) = ai.process(&job(CaptureKind::Screenshot, None, Some(&png)), &[], "English").await.unwrap();
    assert_eq!(out.title, "Скриншот дашборда");
    assert_eq!(out.image_text, "checkout 5xx");
    ai.shutdown().await;
}

#[tokio::test]
async fn audio_job_transcribes_then_summarizes() {
    let (d, ai) = setup(true);
    let wav = d.path().join("a.wav");
    std::fs::write(&wav, b"RIFF....WAVE").unwrap();
    let (out, transcript) = ai.process(&job(CaptureKind::Audio, None, Some(&wav)), &[], "English").await.unwrap();
    assert_eq!(transcript.as_deref(), Some("Купить молоко по дороге домой."));
    assert_eq!(out.title, "Купить молоко");

    let silent = d.path().join("s.wav");
    std::fs::write(&silent, b"SILENCE").unwrap();
    let (out, transcript) = ai.process(&job(CaptureKind::Audio, None, Some(&silent)), &[], "English").await.unwrap();
    assert_eq!(transcript.as_deref(), Some(""));
    assert!(out.title.is_empty(), "no AI title: card keeps its placeholder");
    ai.shutdown().await;
}

#[tokio::test]
async fn bad_output_is_not_retryable() {
    let (_d, ai) = setup(true);
    let err = ai.process(&job(CaptureKind::Text, Some("BADJSON"), None), &[], "English").await.unwrap_err();
    assert!(matches!(err, AiError::BadOutput(_)));
    assert!(!err.retryable());
    ai.shutdown().await;
}

#[tokio::test]
async fn crashed_runtime_is_restarted_on_next_request() {
    let (_d, ai) = setup(true);
    let err = ai.process(&job(CaptureKind::Text, Some("CRASH"), None), &[], "English").await.unwrap_err();
    assert!(err.retryable(), "a dead process is worth a retry: {err}");
    let (out, _) = ai.process(&job(CaptureKind::Text, Some("ok"), None), &[], "English").await.unwrap();
    assert_eq!(out.title, "Купить молоко");
    ai.shutdown().await;
}

#[tokio::test]
async fn missing_model_or_binary_fails_fast() {
    let (_d, ai) = setup(false);
    let err = ai.process(&job(CaptureKind::Text, Some("x"), None), &[], "English").await.unwrap_err();
    assert!(matches!(err, AiError::ModelMissing(_)));
    let st = ai.llama.status().await;
    assert!(!st.model_present);
    assert!(st.last_error.is_some());

    let dir = tempfile::tempdir().unwrap();
    let ai = Ai::with_binaries(
        dir.path(),
        BinarySource::Fixed(dir.path().join("nope")),
        BinarySource::Fixed(dir.path().join("nope")),
    );
    let err = ai.process(&job(CaptureKind::Text, Some("x"), None), &[], "English").await.unwrap_err();
    assert!(matches!(err, AiError::BinaryMissing(_)));
}

#[tokio::test]
async fn switching_the_model_restarts_the_runtime() {
    let (d, ai) = setup(true);
    ai.process(&job(CaptureKind::Text, Some("x"), None), &[], "English").await.unwrap();
    let other = "hf/o/r/other-Q8.gguf";
    let dir = d.path().join("models/hf/o/r");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("other-Q8.gguf"), b"fake").unwrap();
    assert!(ai.select_model(ServerKind::Llama, other).await.is_err(), "no projector: not usable");
    assert_eq!(ai.llama.status().await.state, RuntimeState::Running, "a refused switch changes nothing");
    std::fs::write(dir.join("mmproj-F16.gguf"), b"fake").unwrap();

    ai.select_model(ServerKind::Llama, other).await.unwrap();
    let st = ai.llama.status().await;
    assert_eq!((st.state, st.model.as_str()), (RuntimeState::Stopped, "other-Q8"));
    assert_eq!(ai.delete_model(ServerKind::Llama, other).unwrap_err().to_string(), "model_active");
    ai.process(&job(CaptureKind::Text, Some("x"), None), &[], "English").await.unwrap();
    ai.delete_model(ServerKind::Llama, Catalog::VLM_FILE).unwrap();
    assert_eq!(ai.installed_models(ServerKind::Llama).len(), 1);
    ai.shutdown().await;
}

#[tokio::test]
async fn idle_runtime_is_unloaded_and_stale_pid_killed() {
    let (d, ai) = setup(true);
    ai.process(&job(CaptureKind::Text, Some("x"), None), &[], "English").await.unwrap();
    ai.reap_idle(Duration::from_secs(3600)).await;
    assert_eq!(ai.llama.status().await.state, RuntimeState::Running, "not idle yet");
    ai.reap_idle(Duration::ZERO).await;
    assert_eq!(ai.llama.status().await.state, RuntimeState::Stopped);
    assert!(!d.path().join("logs/llama-server.pid").exists());

    // A runtime left behind by a crashed app is killed on the next start.
    ai.process(&job(CaptureKind::Text, Some("x"), None), &[], "English").await.unwrap();
    let pid = ai.llama.status().await.pid.unwrap();
    std::mem::forget(ai); // simulate a crash: no shutdown, no drop
    let _ai2 = Ai::with_binaries(d.path(), BinarySource::Fixed(fake_bin()), BinarySource::Fixed(fake_bin()));
    tokio::time::sleep(Duration::from_millis(300)).await;
    // The test process is still its parent, so a killed child lingers as a zombie (Z).
    let out = std::process::Command::new("/bin/ps").args(["-p", &pid.to_string(), "-o", "stat="]).output().unwrap();
    let stat = String::from_utf8_lossy(&out.stdout);
    assert!(stat.trim().is_empty() || stat.contains('Z'), "stale runtime {pid} still running: {stat}");
}

#[tokio::test]
async fn stop_does_not_wait_for_a_model_that_is_loading() {
    let (d, ai) = setup(true);
    std::fs::write(d.path().join("models").join(Catalog::VLM_FILE), b"slow").unwrap();
    let worker = Arc::clone(&ai);
    let job = tokio::spawn(async move { worker.process(&job(CaptureKind::Text, Some("x"), None), &[], "English").await });
    while !d.path().join("logs/llama-server.pid").exists() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::timeout(Duration::from_secs(5), ai.shutdown()).await.expect("stopped at once");
    assert!(job.await.unwrap().unwrap_err().retryable());
    assert_eq!(ai.llama.status().await.state, RuntimeState::Stopped);
    assert!(!d.path().join("logs/llama-server.pid").exists());
}

#[tokio::test]
async fn a_translated_card_is_asked_for_again_and_then_dropped() {
    let (_d, ai) = setup(true);
    let (out, _) = ai.process(&job(CaptureKind::Text, Some("обязательно купить молоко по дороге домой TRANSLATE"), None), &[], "English").await.unwrap();
    assert_eq!(out.title, "Купить молоко");
    let (out, _) =
        ai.process(&job(CaptureKind::Text, Some("обязательно купить молоко по дороге домой и позвонить маме вечером TRANSLATE STUBBORN"), None), &[], "English").await.unwrap();
    assert_eq!((out.title.as_str(), out.tags), ("", vec!["дом".to_string()]), "the note itself is shown instead");
    ai.shutdown().await;
}

#[tokio::test]
async fn a_model_on_disk_is_used_before_the_default_is_asked_for() {
    let (d, ai) = setup(false);
    ai.use_installed_model(ServerKind::Llama);
    assert_eq!(ai.active_model(ServerKind::Llama).file, Catalog::VLM_FILE, "nothing there: the default, to be downloaded");
    let models = d.path().join("models");
    std::fs::write(models.join("other-Q4.gguf"), b"fake").unwrap();
    std::fs::write(models.join("mmproj-other-F16.gguf"), b"fake").unwrap();
    ai.use_installed_model(ServerKind::Llama);
    assert_eq!(ai.active_model(ServerKind::Llama).file, "other-Q4.gguf");
    for f in [Catalog::VLM_FILE, Catalog::VLM_MMPROJ] {
        std::fs::write(models.join(f), b"fake").unwrap();
    }
    ai.set_model(ServerKind::Llama, Catalog::VLM_FILE).unwrap();
    ai.use_installed_model(ServerKind::Llama);
    assert_eq!(ai.active_model(ServerKind::Llama).file, Catalog::VLM_FILE);
}
