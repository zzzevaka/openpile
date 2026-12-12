//! Screenshot and voice capture: macOS capture -> staged file -> item + job.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use putonstack_core::{CaptureKind, Id};
use putonstack_macos::MacError;
use tauri::{AppHandle, Emitter, Manager};

use crate::pipeline;
use crate::state::{AppState, CommentTarget};
use crate::tray::{notify_changed, refresh_tray};
use crate::windows::{hide_comment, hide_recorder, show_comment, show_recorder, show_stack};

/// Common tail of every file capture: store, wake the worker, tell the UI.
fn finish(app: &AppHandle, profile: &str, kind: CaptureKind, staged: &Path, name: &str) -> Option<Id> {
    let state = app.state::<AppState>();
    match pipeline::store_attachment(&state.storage, &state.data_dir, profile, kind, staged, name) {
        Ok(id) => {
            state.jobs.notify_one();
            notify_changed(app, Some(&id));
            Some(id)
        }
        Err(e) => {
            tracing::error!("{} save failed: {e}", kind.as_str());
            None
        }
    }
}

pub fn start_screenshot(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.comment_target().is_some() {
        return show_comment(app); // finish the previous screenshot first
    }
    if state.capturing.swap(true, Ordering::SeqCst) {
        return; // selection already on screen
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let profile = state.storage.active_profile().unwrap_or_default();
        let name = format!("{}.png", uuid::Uuid::now_v7());
        let result = pipeline::staging_path(&state.data_dir, &name)
            .map_err(MacError::Io)
            .and_then(|tmp| putonstack_macos::capture_area(&tmp).map(|ok| (ok, tmp)));
        state.capturing.store(false, Ordering::SeqCst);
        match result {
            Ok((true, tmp)) => {
                if let Some(id) = finish(&app, &profile, CaptureKind::Screenshot, &tmp, &name) {
                    ask_comment(&app, id);
                }
            }
            Ok((false, _)) => tracing::info!("screenshot cancelled"),
            Err(MacError::NoScreenPermission) => {
                putonstack_macos::request_screen_capture();
                show_stack(&app);
                let _ = app.emit("permission-needed", "screen");
            }
            Err(e) => tracing::error!("screenshot failed: {e}"),
        }
    });
}

/// The screenshot is already saved; its processing waits for `finish_comment`.
fn ask_comment(app: &AppHandle, id: Id) {
    let state = app.state::<AppState>();
    let path = match state.storage.get_item(&id) {
        Ok(item) => item.attachment_path.unwrap_or_default(),
        Err(e) => return tracing::warn!("comment dialog: {e}"), // deleted meanwhile
    };
    *state.commenting.lock().unwrap_or_else(|e| e.into_inner()) = Some(CommentTarget { id, path });
    show_comment(app);
}

/// Closes the comment dialog and starts processing, with or without a comment.
pub fn finish_comment(app: &AppHandle, comment: Option<&str>) {
    let state = app.state::<AppState>();
    let target = state.commenting.lock().unwrap_or_else(|e| e.into_inner()).take();
    hide_comment(app);
    cancel_dictation(app);
    let Some(target) = target else { return };
    if let Err(e) = state.storage.release_item(&target.id, comment) {
        tracing::warn!("comment not saved: {e}"); // item deleted while the dialog was open
    }
    state.jobs.notify_one();
    notify_changed(app, Some(&target.id));
}

pub fn start_dictation(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    if !pipeline::processing_enabled(&state.storage, CaptureKind::Audio) {
        return Err("audio_off".into());
    }
    if state.recorder.is_recording() {
        return Err("recorder_busy".into());
    }
    let part = pipeline::staging_path(&state.data_dir, &format!("{}.wav.part", uuid::Uuid::now_v7()))
        .map_err(|e| e.to_string())?;
    // Set first: a hotkey press right after start must already see dictation.
    state.dictating.store(true, Ordering::SeqCst);
    if let Err(e) = state.recorder.start(part) {
        state.dictating.store(false, Ordering::SeqCst);
        tracing::error!("start dictation: {e}");
        return Err(match e {
            MacError::NoMicrophonePermission => "no_mic_access".into(),
            MacError::NoMicrophone => "no_mic".into(),
            e => e.to_string(),
        });
    }
    watch_recording(app);
    refresh_tray(app);
    Ok(())
}

/// The audio is only a way to type: it is transcribed and removed.
pub async fn stop_dictation(app: &AppHandle) -> Result<String, String> {
    let state = app.state::<AppState>();
    if !state.dictating.swap(false, Ordering::SeqCst) {
        return Ok(String::new());
    }
    let rec = state.recorder.stop().map_err(|e| e.to_string())?;
    refresh_tray(app);
    let result = if rec.peak == 0.0 {
        Err("no_mic_access".into())
    } else if rec.secs < 0.5 {
        Ok(String::new())
    } else {
        state.ai.transcribe(&rec.path).await.map_err(|e| e.to_string())
    };
    let _ = std::fs::remove_file(&rec.path);
    result
}

fn cancel_dictation(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.dictating.swap(false, Ordering::SeqCst) {
        return;
    }
    match state.recorder.stop() {
        Ok(rec) => {
            let _ = std::fs::remove_file(&rec.path);
        }
        Err(e) => tracing::warn!("cancel dictation: {e}"),
    }
    refresh_tray(app);
}

pub fn toggle_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    let note_running = state.recorder.is_recording() && !state.dictating.load(Ordering::SeqCst);
    if state.comment_target().is_some() && !note_running {
        // With the comment dialog open, the hotkey and the tray dictate into it.
        show_comment(app);
        let _ = app.emit_to("comment", "comment-dictate", ());
        return;
    }
    if note_running {
        stop_recording(app);
    } else {
        start_recording(app);
    }
    refresh_tray(app);
}

/// Stops without saving (recorder window: Esc / Cancel).
pub fn cancel_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    hide_recorder(app);
    match state.recorder.stop() {
        Ok(rec) => {
            let _ = std::fs::remove_file(&rec.path);
            tracing::info!("recording cancelled ({:.1}s)", rec.secs);
        }
        Err(e) => tracing::warn!("cancel recording: {e}"),
    }
    refresh_tray(app);
}

/// Stops and saves, if a recording is running (recorder window: Enter / Save).
pub fn save_recording(app: &AppHandle) {
    if app.state::<AppState>().recorder.is_recording() {
        toggle_recording(app);
    }
}

fn stop_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    hide_recorder(app);
    let rec = match state.recorder.stop() {
        Ok(r) => r,
        Err(e) => return tracing::error!("stop recording: {e}"),
    };
    if rec.peak == 0.0 {
        // macOS delivers digital silence when microphone access is denied.
        let _ = std::fs::remove_file(&rec.path);
        show_stack(app);
        let _ = app.emit("permission-needed", "microphone");
        return;
    }
    if rec.secs < 0.5 {
        tracing::info!("recording too short ({}s), dropped", rec.secs);
        let _ = std::fs::remove_file(&rec.path);
        return;
    }
    let name = rec
        .path
        .file_name()
        .map(|n| n.to_string_lossy().trim_end_matches(".part").to_string())
        .unwrap_or_else(|| format!("{}.wav", uuid::Uuid::now_v7()));
    let profile = state.recording_profile.lock().unwrap_or_else(|e| e.into_inner()).clone();
    finish(app, &profile, CaptureKind::Audio, &rec.path, &name);
}

fn start_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    let part = match pipeline::staging_path(&state.data_dir, &format!("{}.wav.part", uuid::Uuid::now_v7())) {
        Ok(p) => p,
        Err(e) => return tracing::error!("staging dir: {e}"),
    };
    if let Err(e) = state.recorder.start(part) {
        tracing::error!("start recording: {e}");
        // Banner kinds: "microphone" = permission, "no-input" = no device; other errors only log.
        let banner = match e {
            MacError::NoMicrophonePermission => Some("microphone"),
            MacError::NoMicrophone => Some("no-input"),
            _ => None,
        };
        if let Some(b) = banner {
            show_stack(app);
            let _ = app.emit("permission-needed", b);
        }
        return;
    }
    *state.recording_profile.lock().unwrap_or_else(|e| e.into_inner()) =
        state.storage.active_profile().unwrap_or_default();
    show_recorder(app);
    watch_recording(app);
}

/// Tray timer + 15-minute limit; stops when a newer recording starts.
fn watch_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    let gen = state.recording_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let st = app.state::<AppState>();
            if st.recording_gen.load(Ordering::SeqCst) != gen {
                break;
            }
            match st.recorder.elapsed_secs() {
                Some(s) if s >= putonstack_macos::MAX_RECORDING_SECS => {
                    toggle_recording(&app);
                    break;
                }
                Some(_) => refresh_tray(&app),
                None => break,
            }
        }
    });
}
