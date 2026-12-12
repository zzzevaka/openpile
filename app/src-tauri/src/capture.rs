//! Screenshot and voice capture: macOS capture -> staged file -> item + job.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use putonstack_core::CaptureKind;
use putonstack_macos::MacError;
use tauri::{AppHandle, Emitter, Manager};

use crate::pipeline;
use crate::state::AppState;
use crate::tray::{notify_changed, refresh_tray};
use crate::windows::{hide_recorder, show_recorder, show_stack};

/// Common tail of every file capture: store, wake the worker, tell the UI.
fn finish(app: &AppHandle, kind: CaptureKind, staged: &Path, name: &str) {
    let state = app.state::<AppState>();
    match pipeline::store_attachment(&state.storage, &state.data_dir, kind, staged, name) {
        Ok(id) => {
            state.jobs.notify_one();
            notify_changed(app, Some(&id));
        }
        Err(e) => tracing::error!("{} save failed: {e}", kind.as_str()),
    }
}

pub fn start_screenshot(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.capturing.swap(true, Ordering::SeqCst) {
        return; // selection already on screen
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let name = format!("{}.png", uuid::Uuid::now_v7());
        let result = pipeline::staging_path(&state.data_dir, &name)
            .map_err(MacError::Io)
            .and_then(|tmp| putonstack_macos::capture_area(&tmp).map(|ok| (ok, tmp)));
        state.capturing.store(false, Ordering::SeqCst);
        match result {
            Ok((true, tmp)) => finish(&app, CaptureKind::Screenshot, &tmp, &name),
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

pub fn toggle_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.recorder.is_recording() {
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
    finish(app, CaptureKind::Audio, &rec.path, &name);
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
    show_recorder(app);
    // Tray timer + 15-minute limit; stops when a newer recording starts.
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
