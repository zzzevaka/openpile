//! Screenshot and voice capture: macOS capture -> staged file -> item + job.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use putonstack_core::{AttachmentKind, Id};
use putonstack_macos::{MacError, Recording, Stopped};
use tauri::{AppHandle, Emitter, Manager};

use crate::pipeline;
use crate::state::{lock, AppState, CommentTarget};
use crate::tray::{notify_changed, refresh_tray};
use crate::windows::{hide_comment, hide_recorder, show_comment, show_recorder, show_stack};

/// Common tail of every file capture: store, wake the worker, tell the UI.
fn finish(app: &AppHandle, profile: &str, kind: AttachmentKind, staged: &Path, name: &str) -> Option<Id> {
    let state = app.state::<AppState>();
    match pipeline::store_capture(&state.storage, &state.data_dir, profile, kind, staged, name) {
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
                if let Some(id) = finish(&app, &profile, AttachmentKind::Image, &tmp, &name) {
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
        Ok(item) => item.attachments.into_iter().find_map(|a| a.path).unwrap_or_default(),
        Err(e) => return tracing::warn!("comment dialog: {e}"), // deleted meanwhile
    };
    *lock(&state.commenting) = Some(CommentTarget { id, path });
    show_comment(app);
}

/// Closes the comment dialog and starts processing, with or without a comment.
pub fn finish_comment(app: &AppHandle, comment: Option<&str>) {
    let state = app.state::<AppState>();
    let target = lock(&state.commenting).take();
    hide_comment(app);
    cancel_dictation(app);
    let dictated = std::mem::take(&mut *lock(&state.dictated));
    let Some(target) = target else { return };
    for (path, said) in dictated {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // With the comment its recordings stay, without it nobody wants them.
        let result = match comment.map(str::trim) {
            Some(c) if !c.is_empty() => {
                pipeline::attach(&state.storage, &state.data_dir, &target.id, AttachmentKind::Audio, &path, &name, Some(&said))
            }
            _ => std::fs::remove_file(&path).map_err(|e| e.to_string()),
        };
        if let Err(e) = result {
            tracing::warn!("recording of the comment: {e}");
        }
    }
    if let Err(e) = state.storage.release_item(&target.id, comment) {
        tracing::warn!("comment not saved: {e}"); // item deleted while the dialog was open
    }
    state.jobs.notify_one();
    notify_changed(app, Some(&target.id));
}

pub fn start_dictation(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    if !pipeline::processing_enabled(&state.storage, AttachmentKind::Audio) {
        return Err("audio_off".into());
    }
    if state.starting.load(Ordering::SeqCst) || state.recorder.is_recording() {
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
    if !state.dictating.load(Ordering::SeqCst) {
        // The dialog was closed while the microphone was opening.
        let _ = state.recorder.stop();
        return Ok(());
    }
    watch_recording(app);
    refresh_tray(app);
    Ok(())
}

/// Returns what was said. The recording is kept for `finish_comment`.
pub async fn stop_dictation(app: &AppHandle) -> Result<String, String> {
    let state = app.state::<AppState>();
    if !state.dictating.swap(false, Ordering::SeqCst) {
        return Ok(String::new());
    }
    let target = state.comment_target().map(|t| t.id);
    let stopped = state.recorder.stop();
    refresh_tray(app);
    let rec = match stopped.and_then(Stopped::save) {
        Err(MacError::NotRecording) => return Ok(String::new()), // stopped before it had started
        other => other.map_err(|e| e.to_string())?,
    };
    let result = match unusable(&rec) {
        Some(Unusable::Silent) => Err("no_mic_access".into()),
        Some(Unusable::Short) => Ok(String::new()),
        None => state.ai.transcribe(&rec.path).await.map_err(|e| e.to_string()),
    };
    match &result {
        Ok(said) if !said.is_empty() && state.comment_target().map(|t| t.id) == target => lock(&state.dictated).push((rec.path, said.clone())),
        _ => drop(std::fs::remove_file(&rec.path)),
    }
    result
}

fn cancel_dictation(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.dictating.swap(false, Ordering::SeqCst) {
        return;
    }
    if let Err(e) = state.recorder.stop() {
        tracing::warn!("cancel dictation: {e}");
    }
    refresh_tray(app);
}

pub fn toggle_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.starting.load(Ordering::SeqCst) {
        return; // pressed twice
    }
    let note_running = state.recorder.is_recording() && !state.dictating.load(Ordering::SeqCst);
    if state.comment_target().is_some() && !note_running {
        // With the comment dialog open, the hotkey and the tray dictate into it.
        show_comment(app);
        let _ = app.emit_to("comment", "comment-dictate", ());
        return;
    }
    if note_running {
        stop_recording(app);
        refresh_tray(app);
    } else if !state.starting.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        std::thread::spawn(move || {
            start_recording(&app);
            app.state::<AppState>().starting.store(false, Ordering::SeqCst);
            refresh_tray(&app);
        });
    }
}

/// Stops without saving (recorder window: Esc / Cancel).
pub fn cancel_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    hide_recorder(app);
    match state.recorder.stop() {
        Ok(_) => tracing::info!("recording cancelled"),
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

/// Why a recording is not worth keeping.
enum Unusable {
    /// macOS delivers digital silence when microphone access is denied.
    Silent,
    Short,
}

fn unusable(rec: &Recording) -> Option<Unusable> {
    if rec.peak == 0.0 {
        Some(Unusable::Silent)
    } else if rec.secs < 0.5 {
        Some(Unusable::Short)
    } else {
        None
    }
}

/// `<id>.wav` for the staged `<id>.wav.part`.
fn wav_name(rec: &Recording) -> String {
    rec.path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn stop_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    hide_recorder(app);
    let stopped = match state.recorder.stop() {
        Ok(s) => s,
        Err(e) => return tracing::error!("stop recording: {e}"),
    };
    // Read here: the next recording may start while this one is being saved.
    let profile = lock(&state.recording_profile).clone();
    let app = app.clone();
    std::thread::spawn(move || save_stopped(&app, &profile, stopped));
}

fn save_stopped(app: &AppHandle, profile: &str, stopped: Stopped) {
    let rec = match stopped.save() {
        Ok(r) => r,
        Err(e) => return tracing::error!("save recording: {e}"),
    };
    let Some(reason) = unusable(&rec) else {
        finish(app, profile, AttachmentKind::Audio, &rec.path, &wav_name(&rec));
        return;
    };
    let _ = std::fs::remove_file(&rec.path);
    match reason {
        Unusable::Silent => {
            show_stack(app);
            let _ = app.emit("permission-needed", "microphone");
        }
        Unusable::Short => tracing::info!("recording too short ({}s), dropped", rec.secs),
    }
}

/// Quitting during a voice note keeps it; it is processed after the next start.
pub fn save_on_exit(state: &AppState) {
    let Ok(stopped) = state.recorder.stop_on_exit() else { return };
    if state.dictating.load(Ordering::SeqCst) {
        return;
    }
    let profile = lock(&state.recording_profile).clone();
    let saved = stopped.save().map_err(|e| e.to_string()).and_then(|rec| match unusable(&rec) {
        Some(_) => Ok(()),
        None => pipeline::store_capture(&state.storage, &state.data_dir, &profile, AttachmentKind::Audio, &rec.path, &wav_name(&rec))
            .map(|_| ()),
    });
    if let Err(e) = saved {
        tracing::error!("save recording on exit: {e}");
    }
}

fn start_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    let part = match pipeline::staging_path(&state.data_dir, &format!("{}.wav.part", uuid::Uuid::now_v7())) {
        Ok(p) => p,
        Err(e) => return tracing::error!("staging dir: {e}"),
    };
    let profile = state.storage.active_profile().unwrap_or_default();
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
    *lock(&state.recording_profile) = profile;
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
