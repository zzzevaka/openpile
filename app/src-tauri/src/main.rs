// Tauri commands are a thin transport: parse args, call storage/ai/macos, return DTOs.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use putonstack_ai::{Ai, RuntimeStatus};
use putonstack_core::{CaptureKind, ItemView};
use putonstack_macos::{MacError, Recorder};
use putonstack_storage::{ListQuery, Storage, TagStat, UserField};
use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent, Wry};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tokio::sync::Notify;

const IDLE_KEY: &str = "idle_unload_minutes";
const DEFAULT_IDLE_MIN: u64 = 10;

struct TrayItems {
    record: MenuItem<Wry>,
    queue: MenuItem<Wry>,
}

struct AppState {
    storage: Arc<Storage>,
    ai: Arc<Ai>,
    recorder: Recorder,
    data_dir: PathBuf,
    jobs: Arc<Notify>,
    tray: std::sync::Mutex<Option<TrayItems>>,
}

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn notify_changed(app: &AppHandle, id: Option<&str>) {
    let _ = app.emit("items-changed", id);
    refresh_tray(app);
}

fn refresh_tray(app: &AppHandle) {
    let state = app.state::<AppState>();
    let pending = state.storage.pending_count().unwrap_or(0);
    let recording = state.recorder.elapsed_secs();
    if let Some(t) = state.tray.lock().unwrap().as_ref() {
        let _ = t.queue.set_text(format!("В очереди: {pending}"));
        let _ = t.record.set_text(if recording.is_some() { "Stop Recording" } else { "Record Audio" });
    }
    if let Some(tray) = app.tray_by_id("main") {
        let title = match recording {
            Some(s) => Some(format!("● {}:{:02}", s / 60, s % 60)),
            None if pending > 0 => Some("•".to_string()),
            None => None,
        };
        let _ = tray.set_title(title);
    }
    let _ = app.emit("status-changed", ());
}

// ---------------- Commands ----------------

#[tauri::command]
fn list_items(state: tauri::State<AppState>, query: ListQuery) -> CmdResult<Vec<ItemView>> {
    state.storage.list_items(&query).map_err(err)
}

#[tauri::command]
fn get_item(state: tauri::State<AppState>, id: String) -> CmdResult<ItemView> {
    state.storage.get_item(&id).map_err(err)
}

#[tauri::command]
fn quick_add(app: AppHandle, state: tauri::State<AppState>, text: String, tags: Vec<String>) -> CmdResult<String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("пустая заметка".into());
    }
    let id = state.storage.create_item(CaptureKind::Text, Some(text), None).map_err(err)?;
    for t in tags {
        if !t.trim().is_empty() {
            state.storage.assign_tag(&id, &t).map_err(err)?;
        }
    }
    state.jobs.notify_one();
    if let Some(w) = app.get_webview_window("quickadd") {
        let _ = w.hide();
    }
    notify_changed(&app, Some(&id));
    Ok(id)
}

#[tauri::command]
fn set_field(app: AppHandle, state: tauri::State<AppState>, id: String, field: UserField, value: Option<String>) -> CmdResult<()> {
    state.storage.set_user_field(&id, field, value.as_deref()).map_err(err)?;
    notify_changed(&app, Some(&id));
    Ok(())
}

#[tauri::command]
fn set_archived(app: AppHandle, state: tauri::State<AppState>, id: String, archived: bool) -> CmdResult<()> {
    state.storage.set_archived(&id, archived).map_err(err)?;
    notify_changed(&app, Some(&id));
    Ok(())
}

#[tauri::command]
fn delete_item(app: AppHandle, state: tauri::State<AppState>, id: String) -> CmdResult<()> {
    state.storage.delete_item(&id).map_err(err)?;
    notify_changed(&app, Some(&id));
    Ok(())
}

#[tauri::command]
fn add_tag(app: AppHandle, state: tauri::State<AppState>, id: String, name: String) -> CmdResult<()> {
    state.storage.assign_tag(&id, &name).map_err(err)?;
    notify_changed(&app, Some(&id));
    Ok(())
}

#[tauri::command]
fn remove_tag(app: AppHandle, state: tauri::State<AppState>, id: String, tag_id: String) -> CmdResult<()> {
    state.storage.unassign_tag(&id, &tag_id).map_err(err)?;
    notify_changed(&app, Some(&id));
    Ok(())
}

#[tauri::command]
fn list_tags(state: tauri::State<AppState>) -> CmdResult<Vec<TagStat>> {
    state.storage.list_tags().map_err(err)
}

#[tauri::command]
fn reprocess(app: AppHandle, state: tauri::State<AppState>, id: String) -> CmdResult<()> {
    state.storage.enqueue_job(&id).map_err(err)?;
    state.jobs.notify_one();
    notify_changed(&app, Some(&id));
    Ok(())
}

#[tauri::command]
fn capture_screenshot(app: AppHandle) {
    start_screenshot(&app);
}

#[tauri::command]
fn toggle_recording(app: AppHandle) {
    do_toggle_recording(&app);
}

#[derive(Serialize)]
struct Status {
    runtimes: Vec<RuntimeStatus>,
    pending: i64,
    recording_secs: Option<u64>,
    screen_permission: bool,
    idle_minutes: u64,
    data_dir: String,
}

#[tauri::command]
async fn status(state: tauri::State<'_, AppState>) -> CmdResult<Status> {
    Ok(Status {
        runtimes: state.ai.statuses().await,
        pending: state.storage.pending_count().map_err(err)?,
        recording_secs: state.recorder.elapsed_secs(),
        screen_permission: putonstack_macos::screen_capture_allowed(),
        idle_minutes: idle_minutes(&state.storage),
        data_dir: state.data_dir.display().to_string(),
    })
}

#[tauri::command]
fn set_idle_minutes(state: tauri::State<AppState>, minutes: u64) -> CmdResult<()> {
    state.storage.set_setting(IDLE_KEY, &minutes.max(1).to_string()).map_err(err)
}

#[tauri::command]
async fn stop_runtimes(state: tauri::State<'_, AppState>) -> CmdResult<()> {
    state.ai.shutdown().await;
    Ok(())
}

#[tauri::command]
fn open_permission_settings(pane: String) {
    let pane = if pane == "microphone" { "Privacy_Microphone" } else { "Privacy_ScreenCapture" };
    putonstack_macos::open_privacy_settings(pane);
}

#[tauri::command]
fn reveal_data_dir(state: tauri::State<AppState>) {
    let _ = std::process::Command::new("/usr/bin/open").arg(&state.data_dir).spawn();
}

#[tauri::command]
fn hide_quick_add(app: AppHandle) {
    if let Some(w) = app.get_webview_window("quickadd") {
        let _ = w.hide();
    }
}

#[tauri::command]
fn restart_app(app: AppHandle) {
    app.restart();
}

// ---------------- Actions ----------------

fn idle_minutes(storage: &Storage) -> u64 {
    storage
        .get_setting(IDLE_KEY)
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_IDLE_MIN)
}

fn show_inbox(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("inbox") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn show_quick_add(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("quickadd") {
        // Center on the monitor under the cursor (the active screen).
        if let Ok(pos) = app.cursor_position() {
            if let Ok(Some(m)) = app.monitor_from_point(pos.x, pos.y) {
                if let Ok(size) = w.outer_size() {
                    let mp = m.position();
                    let ms = m.size();
                    let x = mp.x + (ms.width as i32 - size.width as i32) / 2;
                    let y = mp.y + (ms.height as i32 - size.height as i32) / 3;
                    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
                }
            }
        }
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to("quickadd", "quickadd-shown", ());
    }
}

fn move_into(staging: &std::path::Path, dir: &std::path::Path, name: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let dst = dir.join(name);
    std::fs::rename(staging, &dst)?;
    Ok(dst)
}

fn start_screenshot(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let id = uuid::Uuid::now_v7().to_string();
        let staging = state.data_dir.join("staging");
        let _ = std::fs::create_dir_all(&staging);
        let tmp = staging.join(format!("{id}.png"));
        match putonstack_macos::capture_area(&tmp) {
            Ok(true) => {
                let res = (|| -> Result<String, String> {
                    let dst = move_into(&tmp, &state.data_dir.join("attachments/images"), &format!("{id}.png")).map_err(err)?;
                    let thumbs = state.data_dir.join("attachments/thumbs");
                    let _ = std::fs::create_dir_all(&thumbs);
                    let _ = putonstack_macos::make_thumbnail(&dst, &thumbs.join(format!("{id}.png")), 480);
                    state
                        .storage
                        .create_item(CaptureKind::Screenshot, None, Some(&dst.to_string_lossy()))
                        .map_err(err)
                })();
                match res {
                    Ok(item_id) => {
                        state.jobs.notify_one();
                        notify_changed(&app, Some(&item_id));
                    }
                    Err(e) => tracing::error!("screenshot save failed: {e}"),
                }
            }
            Ok(false) => tracing::info!("screenshot cancelled"),
            Err(MacError::NoScreenPermission) => {
                putonstack_macos::request_screen_capture();
                show_inbox(&app);
                let _ = app.emit("permission-needed", "screen");
            }
            Err(e) => tracing::error!("screenshot failed: {e}"),
        }
    });
}

fn do_toggle_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.recorder.is_recording() {
        match state.recorder.stop() {
            Ok((part, secs)) => {
                let name = part
                    .file_name()
                    .map(|n| n.to_string_lossy().trim_end_matches(".part").to_string())
                    .unwrap_or_else(|| format!("{}.wav", uuid::Uuid::now_v7()));
                if secs < 0.5 {
                    tracing::info!("recording too short ({secs}s), dropped");
                    let _ = std::fs::remove_file(&part);
                } else {
                    match move_into(&part, &state.data_dir.join("attachments/audio"), &name)
                        .map_err(err)
                        .and_then(|dst| {
                            state
                                .storage
                                .create_item(CaptureKind::Audio, None, Some(&dst.to_string_lossy()))
                                .map_err(err)
                        }) {
                        Ok(id) => {
                            state.jobs.notify_one();
                            notify_changed(app, Some(&id));
                        }
                        Err(e) => tracing::error!("audio save failed: {e}"),
                    }
                }
            }
            Err(e) => tracing::error!("stop recording: {e}"),
        }
        refresh_tray(app);
    } else {
        let staging = state.data_dir.join("staging");
        let _ = std::fs::create_dir_all(&staging);
        let part = staging.join(format!("{}.wav.part", uuid::Uuid::now_v7()));
        match state.recorder.start(part) {
            Ok(()) => {
                refresh_tray(app);
                // Tray timer + 15-minute limit.
                let app2 = app.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        let st = app2.state::<AppState>();
                        match st.recorder.elapsed_secs() {
                            Some(s) if s >= putonstack_macos::MAX_RECORDING_SECS => {
                                do_toggle_recording(&app2);
                                break;
                            }
                            Some(_) => refresh_tray(&app2),
                            None => break,
                        }
                    }
                });
            }
            Err(e) => {
                tracing::error!("start recording: {e}");
                show_inbox(app);
                let _ = app.emit("permission-needed", "microphone");
            }
        }
    }
}

fn spawn_worker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let storage = Arc::clone(&state.storage);
        let ai = Arc::clone(&state.ai);
        let jobs = Arc::clone(&state.jobs);
        loop {
            let job = match storage.claim_next_job() {
                Ok(Some(j)) => j,
                Ok(None) => {
                    let _ = tokio::time::timeout(Duration::from_secs(10), jobs.notified()).await;
                    continue;
                }
                Err(e) => {
                    tracing::error!("claim job: {e}");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                }
            };
            notify_changed(&app, Some(&job.item_id));
            let tags = storage.frequent_tag_names(50).unwrap_or_default();
            let started = std::time::Instant::now();
            let res = tokio::time::timeout(Duration::from_secs(120), ai.process(&job, &tags)).await;
            match res {
                Ok(Ok((out, transcript))) => {
                    tracing::info!("job {} done in {:?}", job.id, started.elapsed());
                    if let Err(e) = storage.complete_job(
                        &job,
                        &out,
                        transcript.as_deref(),
                        ai.model_label(),
                        putonstack_ai::PROMPT_VERSION,
                    ) {
                        tracing::error!("save result: {e}");
                    }
                }
                Ok(Err(e)) => {
                    // attempts was incremented on claim: up to 2 retries.
                    let retry = e.retryable() && job.attempts + 1 < 3;
                    tracing::warn!("job {} failed (retry={retry}): {e}", job.id);
                    let _ = storage.fail_job(&job.id, &e.to_string(), retry);
                    if retry {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                }
                Err(_) => {
                    tracing::warn!("job {} timed out", job.id);
                    let _ = storage.fail_job(&job.id, "timeout 120 s", false);
                }
            }
            notify_changed(&app, Some(&job.item_id));
        }
    });
}

fn build_tray(app: &AppHandle) -> tauri::Result<TrayItems> {
    let inbox = MenuItem::with_id(app, "inbox", "Show Inbox", true, Some("Ctrl+Alt+Space"))?;
    let add = MenuItem::with_id(app, "add", "Add Text", true, Some("Ctrl+Alt+T"))?;
    let shot = MenuItem::with_id(app, "shot", "Capture Screenshot", true, Some("Ctrl+Alt+S"))?;
    let record = MenuItem::with_id(app, "record", "Record Audio", true, Some("Ctrl+Alt+R"))?;
    let queue = MenuItem::with_id(app, "queue", "В очереди: 0", false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit putonstack", true, Some("Cmd+Q"))?;
    let menu = Menu::with_items(
        app,
        &[
            &inbox,
            &add,
            &shot,
            &record,
            &PredefinedMenuItem::separator(app)?,
            &queue,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    TrayIconBuilder::with_id("main")
        .icon_templated(tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "inbox" => show_inbox(app),
            "add" => show_quick_add(app),
            "shot" => start_screenshot(app),
            "record" => do_toggle_recording(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(TrayItems { record, queue })
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,putonstack=debug".into()),
        )
        .init();

    let ctrl_alt = Some(Modifiers::CONTROL | Modifiers::ALT);
    let sc_inbox = Shortcut::new(ctrl_alt, Code::Space);
    let sc_add = Shortcut::new(ctrl_alt, Code::KeyT);
    let sc_shot = Shortcut::new(ctrl_alt, Code::KeyS);
    let sc_rec = Shortcut::new(ctrl_alt, Code::KeyR);

    let app = tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, sc, ev| {
                    if ev.state() != ShortcutState::Pressed {
                        return;
                    }
                    if sc == &sc_inbox {
                        show_inbox(app);
                    } else if sc == &sc_add {
                        show_quick_add(app);
                    } else if sc == &sc_shot {
                        start_screenshot(app);
                    } else if sc == &sc_rec {
                        do_toggle_recording(app);
                    }
                })
                .build(),
        )
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            // Leftovers of an interrupted capture are not lost: they stay in staging/.
            let storage = Arc::new(Storage::open(&data_dir.join("putonstack.sqlite"))?);
            let recovered = storage.recover_running_jobs()?;
            if recovered > 0 {
                tracing::info!("recovered {recovered} running jobs");
            }
            let ai = Ai::new(&data_dir);
            {
                let st = Arc::clone(&storage);
                tauri::async_runtime::spawn(ai.idle_reaper(move || Duration::from_secs(idle_minutes(&st) * 60)));
            }
            app.manage(AppState {
                storage,
                ai,
                recorder: Recorder::default(),
                data_dir,
                jobs: Arc::new(Notify::new()),
                tray: std::sync::Mutex::new(None),
            });
            let items = build_tray(app.handle())?;
            *app.state::<AppState>().tray.lock().unwrap() = Some(items);

            for sc in [sc_inbox, sc_add, sc_shot, sc_rec] {
                if let Err(e) = app.global_shortcut().register(sc) {
                    tracing::warn!("shortcut {sc:?} not registered: {e}");
                }
            }
            spawn_worker(app.handle().clone());
            refresh_tray(app.handle());
            show_inbox(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            WindowEvent::Focused(false) if window.label() == "quickadd" => {
                let _ = window.hide();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            list_items,
            get_item,
            quick_add,
            set_field,
            set_archived,
            delete_item,
            add_tag,
            remove_tag,
            list_tags,
            reprocess,
            capture_screenshot,
            toggle_recording,
            status,
            set_idle_minutes,
            stop_runtimes,
            open_permission_settings,
            reveal_data_dir,
            hide_quick_add,
            restart_app
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            let ai = Arc::clone(&app.state::<AppState>().ai);
            tauri::async_runtime::block_on(async move { ai.shutdown().await });
        }
    });
}
