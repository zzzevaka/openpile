//! Tauri commands: a thin transport. Parse args, call storage/ai/macos, return DTOs.

use putonstack_ai::models::{default_file, default_repo, DownloadState, InstalledModel, RemoteFile};
use putonstack_ai::prompts::PromptKind;
use putonstack_ai::{RuntimeStatus, ServerKind};
use putonstack_core::reminder::Repeat;
use putonstack_core::{AttachmentKind, Id, ItemView};
use putonstack_storage::{Profile, Storage, TagStat, UserField};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::state::{lock, model_key, prompt_key, AppState, CommentTarget};
use crate::tray::{notify_changed, profiles_changed, refresh_profiles, refresh_tray};
use crate::theme::{self, Theme};
use crate::hotkeys::{self, Action, Hotkey};
use crate::{agents, capture, cleanup, pipeline, reminders, windows};

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

// `async`: plain commands run on the main thread, where reading a long list would stall the windows.
#[tauri::command(async)]
pub fn list_items(state: tauri::State<AppState>, query: Option<String>, archived: bool) -> CmdResult<Vec<ItemView>> {
    let profile = state.storage.active_profile().map_err(err)?;
    let find = if archived { Storage::list_archive } else { Storage::list_items };
    find(&state.storage, &profile, query.as_deref()).map_err(err)
}

#[tauri::command]
pub fn quick_add(app: AppHandle, state: tauri::State<AppState>, text: String) -> CmdResult<String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("empty_note".into());
    }
    let profile = state.storage.active_profile().map_err(err)?;
    let id = state.storage.create_item(&profile, Some(text), &[]).map_err(err)?;
    state.jobs.notify_one();
    windows::hide_quick_add(&app);
    notify_changed(&app, Some(&id));
    Ok(id)
}

#[tauri::command]
pub fn set_field(app: AppHandle, state: tauri::State<AppState>, id: String, field: UserField, value: Option<String>) -> CmdResult<()> {
    state.storage.set_user_field(&id, field, value.as_deref()).map_err(err)?;
    notify_changed(&app, Some(&id));
    Ok(())
}

/// Another picture for a note: the body is the file, the headers tell which note.
#[tauri::command(async)]
pub fn attach_image(app: AppHandle, state: tauri::State<AppState>, request: tauri::ipc::Request) -> CmdResult<()> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("no file".into()) };
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let (id, extension) = (header("item"), header("extension"));
    let extension = if extension.chars().all(|c| c.is_ascii_alphanumeric()) && !extension.is_empty() { extension } else { "png".into() };
    let name = format!("{}.{extension}", uuid::Uuid::now_v7());
    let staged = pipeline::staging_path(&state.data_dir, &name).map_err(err)?;
    std::fs::write(&staged, bytes).map_err(err)?;
    pipeline::attach(&state.storage, &state.data_dir, &id, AttachmentKind::Image, &staged, &name, None)?;
    state.jobs.notify_one();
    notify_changed(&app, Some(&id));
    Ok(())
}

#[tauri::command]
pub fn remove_attachment(app: AppHandle, state: tauri::State<AppState>, id: String, attachment: String) -> CmdResult<()> {
    state.storage.remove_attachment(&attachment).map_err(err)?;
    cleanup::spawn(&app);
    notify_changed(&app, Some(&id));
    Ok(())
}

/// To the archive, or back to the stack.
#[tauri::command]
pub fn archive_item(app: AppHandle, state: tauri::State<AppState>, id: String, archived: bool) -> CmdResult<()> {
    state.storage.set_archived(&id, archived).map_err(err)?;
    notify_changed(&app, Some(&id));
    Ok(())
}

#[tauri::command]
pub fn delete_item(app: AppHandle, state: tauri::State<AppState>, id: String) -> CmdResult<()> {
    state.storage.delete_item(&id).map_err(err)?;
    cleanup::spawn(&app);
    notify_changed(&app, Some(&id));
    Ok(())
}

/// `start`: local time, "2026-12-13T09:00".
#[tauri::command]
pub fn set_reminder(app: AppHandle, state: tauri::State<AppState>, id: String, start: String, repeat: Option<Repeat>) -> CmdResult<()> {
    state.storage.set_reminder(&id, &start, repeat).map_err(err)?;
    reminders::changed(&app, &id, true);
    Ok(())
}

#[tauri::command]
pub fn remove_reminder(app: AppHandle, state: tauri::State<AppState>, id: String) -> CmdResult<()> {
    state.storage.remove_reminder(&id).map_err(err)?;
    reminders::changed(&app, &id, false);
    Ok(())
}

/// Item of a notification the user clicked, once.
#[tauri::command]
pub fn take_open_item(state: tauri::State<AppState>) -> Option<Id> {
    lock(&state.open_item).take()
}

/// Deletes every item of a profile; the UI asks for confirmation first. The id comes
/// from the UI, so a switch in the tray cannot redirect a confirmed deletion.
#[tauri::command(async)]
pub fn clear_stack(app: AppHandle, state: tauri::State<AppState>, profile: String) -> CmdResult<usize> {
    let n = state.storage.clear_items(&profile).map_err(err)?;
    cleanup::spawn(&app);
    notify_changed(&app, None);
    Ok(n)
}

#[tauri::command]
pub fn comment_target(state: tauri::State<AppState>) -> Option<CommentTarget> {
    state.comment_target()
}

#[tauri::command]
pub fn save_comment(app: AppHandle, text: Option<String>) {
    capture::finish_comment(&app, text.as_deref());
}

#[tauri::command]
pub async fn start_dictation(app: AppHandle) -> CmdResult<()> {
    capture::start_dictation(&app)
}

/// Stops dictation and returns the recognized text.
#[tauri::command]
pub async fn stop_dictation(app: AppHandle) -> CmdResult<String> {
    capture::stop_dictation(&app).await
}

#[tauri::command]
pub fn add_tag(app: AppHandle, state: tauri::State<AppState>, id: String, name: String) -> CmdResult<()> {
    state.storage.assign_tag(&id, &name).map_err(err)?;
    notify_changed(&app, Some(&id));
    Ok(())
}

#[tauri::command]
pub fn remove_tag(app: AppHandle, state: tauri::State<AppState>, id: String, tag_id: String) -> CmdResult<()> {
    state.storage.unassign_tag(&id, &tag_id).map_err(err)?;
    notify_changed(&app, Some(&id));
    Ok(())
}

#[tauri::command(async)]
pub fn list_tags(state: tauri::State<AppState>) -> CmdResult<Vec<TagStat>> {
    let profile = state.storage.active_profile().map_err(err)?;
    state.storage.list_tags(&profile).map_err(err)
}

#[tauri::command]
pub fn capture_screenshot(app: AppHandle) {
    capture::start_screenshot(&app);
}

#[tauri::command]
pub fn toggle_recording(app: AppHandle) {
    capture::toggle_recording(&app);
}

#[tauri::command]
pub fn save_recording(app: AppHandle) {
    capture::save_recording(&app);
}

#[tauri::command]
pub fn cancel_recording(app: AppHandle) {
    capture::cancel_recording(&app);
}

#[derive(Serialize)]
pub struct RecordingState {
    secs: u64,
    /// Input level 0..1 over the last ~50 ms, for the meter.
    level: f32,
}

/// Polled by the recorder window; None when nothing is being recorded.
#[tauri::command]
pub fn recording_state(state: tauri::State<AppState>) -> Option<RecordingState> {
    let secs = state.recorder.elapsed_secs()?;
    Some(RecordingState { secs, level: state.recorder.level().unwrap_or(0.0) })
}

#[derive(Serialize)]
pub struct Profiles {
    active: String,
    profiles: Vec<Profile>,
}

#[tauri::command(async)]
pub fn list_profiles(state: tauri::State<AppState>) -> CmdResult<Profiles> {
    Ok(Profiles {
        active: state.storage.active_profile().map_err(err)?,
        profiles: state.storage.list_profiles().map_err(err)?,
    })
}

#[tauri::command]
pub fn select_profile(app: AppHandle, state: tauri::State<AppState>, id: String) -> CmdResult<()> {
    state.storage.select_profile(&id).map_err(err)?;
    profiles_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn create_profile(app: AppHandle, state: tauri::State<AppState>, name: String) -> CmdResult<()> {
    state.storage.create_profile(&name).map_err(err)?;
    profiles_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn rename_profile(app: AppHandle, state: tauri::State<AppState>, id: String, name: String) -> CmdResult<()> {
    state.storage.rename_profile(&id, &name).map_err(err)?;
    profiles_changed(&app);
    Ok(())
}

/// Deletes the profile with its items; the UI asks for confirmation first.
#[tauri::command(async)]
pub fn delete_profile(app: AppHandle, state: tauri::State<AppState>, id: String) -> CmdResult<()> {
    state.storage.delete_profile(&id).map_err(err)?;
    cleanup::spawn(&app);
    profiles_changed(&app);
    Ok(())
}

#[derive(Serialize)]
pub struct Language {
    /// "system" or a language code.
    setting: String,
    resolved: crate::i18n::Lang,
    system: crate::i18n::Lang,
}

#[tauri::command]
pub fn get_language(state: tauri::State<AppState>) -> Language {
    let setting = crate::i18n::setting(&state.storage);
    Language { resolved: state.lang(), setting, system: crate::i18n::Lang::system() }
}

#[tauri::command]
pub fn set_language(app: AppHandle, state: tauri::State<AppState>, setting: String) -> CmdResult<()> {
    let setting = if crate::i18n::Lang::parse(&setting).is_some() { setting } else { "system".into() };
    state.storage.set_setting(crate::i18n::LANG_KEY, &setting).map_err(err)?;
    state.set_lang(crate::i18n::resolve(&setting));
    refresh_tray(&app);
    refresh_profiles(&app);
    let _ = app.emit("language-changed", ());
    Ok(())
}

#[tauri::command]
pub fn get_theme(state: tauri::State<AppState>) -> Theme {
    theme::stored(&state.storage)
}

#[tauri::command]
pub fn set_theme(app: AppHandle, state: tauri::State<AppState>, theme: Theme) -> CmdResult<()> {
    theme::store(&state.storage, theme).map_err(err)?;
    theme::apply(&app, theme);
    Ok(())
}

#[tauri::command]
pub fn list_hotkeys(app: AppHandle) -> Vec<Hotkey> {
    hotkeys::list(&app)
}

#[tauri::command]
pub fn set_hotkey(app: AppHandle, action: Action, keys: Option<String>) -> CmdResult<()> {
    hotkeys::set(&app, action, keys.as_deref())
}

#[tauri::command]
pub fn reset_hotkeys(app: AppHandle) -> CmdResult<()> {
    hotkeys::reset(&app)
}

/// Off while the user presses a new combination.
#[tauri::command]
pub fn listen_hotkeys(app: AppHandle, on: bool) {
    hotkeys::listen(&app, on);
}

#[tauri::command]
pub fn agent_access(state: tauri::State<AppState>) -> agents::Access {
    agents::access(&state)
}

/// Opens Claude Desktop's install dialog for the extension.
#[tauri::command(async)]
pub fn install_in_claude_desktop(state: tauri::State<AppState>) -> CmdResult<()> {
    agents::install_in_claude_desktop(&state.data_dir).map_err(err)
}

#[tauri::command]
pub fn set_agent_access(state: tauri::State<AppState>, on: bool) -> CmdResult<()> {
    putonstack_mcp::set_enabled(&state.storage, on).map_err(err)
}

#[derive(Serialize)]
pub struct Status {
    runtimes: Vec<RuntimeStatus>,
    pending: i64,
    recording_secs: Option<u64>,
    screen_permission: bool,
    data_dir: String,
    /// The main switch; the two below are also off without it.
    process_notes: bool,
    process_screenshots: bool,
    process_audio: bool,
}

#[tauri::command]
pub async fn status(state: tauri::State<'_, AppState>) -> CmdResult<Status> {
    Ok(Status {
        runtimes: state.ai.statuses().await,
        pending: state.storage.pending_count().map_err(err)?,
        recording_secs: state.recorder.elapsed_secs(),
        screen_permission: putonstack_macos::screen_capture_allowed(),
        data_dir: state.data_dir.display().to_string(),
        process_notes: pipeline::ai_enabled(&state.storage),
        process_screenshots: pipeline::processing_enabled(&state.storage, AttachmentKind::Image),
        process_audio: pipeline::processing_enabled(&state.storage, AttachmentKind::Audio),
    })
}

/// Turns all AI processing on or off.
#[tauri::command]
pub fn set_ai(app: AppHandle, state: tauri::State<AppState>, on: bool) -> CmdResult<()> {
    pipeline::set_ai(&state.storage, on).map_err(err)?;
    state.jobs.notify_one(); // what is queued is dropped right away
    refresh_tray(&app);
    Ok(())
}

/// Turns AI processing of screenshots or audio on or off.
#[tauri::command]
pub fn set_processing(app: AppHandle, state: tauri::State<AppState>, kind: AttachmentKind, on: bool) -> CmdResult<()> {
    pipeline::set_processing(&state.storage, kind, on).map_err(err)?;
    state.jobs.notify_one(); // queued captures of this kind are dropped right away
    refresh_tray(&app);
    Ok(())
}

#[derive(Serialize)]
pub struct Prompt {
    kind: PromptKind,
    text: String,
    /// Not the default one.
    custom: bool,
}

#[tauri::command]
pub fn prompts(state: tauri::State<AppState>) -> Vec<Prompt> {
    PromptKind::ALL
        .map(|kind| Prompt { kind, text: state.ai.prompt(kind), custom: state.ai.custom_prompt(kind).is_some() })
        .into()
}

/// None: back to the default. Used from the next note on.
#[tauri::command]
pub fn set_prompt(state: tauri::State<AppState>, kind: PromptKind, text: Option<String>) -> CmdResult<()> {
    state.ai.set_prompt(kind, text.as_deref()).map_err(err)?;
    let own = state.ai.custom_prompt(kind).unwrap_or_default();
    state.storage.set_setting(prompt_key(kind), &own).map_err(err)
}

#[tauri::command]
pub async fn stop_runtimes(state: tauri::State<'_, AppState>) -> CmdResult<()> {
    state.ai.shutdown().await;
    Ok(())
}

#[derive(Serialize)]
pub struct Models {
    active: String,
    installed: Vec<InstalledModel>,
}

#[tauri::command]
pub async fn list_models(state: tauri::State<'_, AppState>, kind: ServerKind) -> CmdResult<Models> {
    Ok(Models { active: state.ai.active_model(kind).file, installed: state.ai.installed_models(kind) })
}

#[tauri::command]
pub async fn select_model(app: AppHandle, state: tauri::State<'_, AppState>, kind: ServerKind, file: String) -> CmdResult<()> {
    activate(&app, &state, kind, &file).await
}

async fn activate(app: &AppHandle, state: &AppState, kind: ServerKind, file: &str) -> CmdResult<()> {
    state.ai.select_model(kind, file).await.map_err(err)?;
    state.storage.set_setting(model_key(kind), file).map_err(err)?;
    let _ = app.emit("models-changed", ());
    // Captures made before there was a model get their turn now.
    if state.storage.requeue_failed(putonstack_ai::MODEL_MISSING).map_err(err)? > 0 {
        state.jobs.notify_one();
        notify_changed(app, None);
    }
    Ok(())
}

#[tauri::command]
pub async fn delete_model(app: AppHandle, state: tauri::State<'_, AppState>, kind: ServerKind, file: String) -> CmdResult<()> {
    state.ai.delete_model(kind, &file).map_err(err)?;
    let _ = app.emit("models-changed", ());
    Ok(())
}

/// Model files of a Hugging Face repository.
#[tauri::command]
pub async fn hf_files(state: tauri::State<'_, AppState>, kind: ServerKind, repo: String) -> CmdResult<Vec<RemoteFile>> {
    state.ai.downloads.files(kind, &repo).await.map_err(err)
}

/// Runs until the download ends; a finished model becomes the active one.
#[tauri::command]
pub async fn download_model(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    kind: ServerKind,
    repo: String,
    file: String,
) -> CmdResult<()> {
    match state.ai.downloads.download(kind, &repo, &file).await.map_err(err)? {
        Some(id) => activate(&app, &state, kind, &id).await,
        None => Ok(()),
    }
}

/// First run: fetches the default models that are missing, one after another.
#[tauri::command]
pub async fn download_default_models(app: AppHandle, state: tauri::State<'_, AppState>) -> CmdResult<()> {
    for kind in [ServerKind::Llama, ServerKind::Whisper] {
        let needed = kind == ServerKind::Llama || pipeline::processing_enabled(&state.storage, AttachmentKind::Audio);
        if !needed || state.ai.model_present(kind) {
            continue;
        }
        match state.ai.downloads.download(kind, default_repo(kind), default_file(kind)).await.map_err(err)? {
            Some(id) => activate(&app, &state, kind, &id).await?,
            None => break, // cancelled
        }
    }
    Ok(())
}

#[tauri::command]
pub fn cancel_download(state: tauri::State<AppState>) {
    state.ai.downloads.cancel();
}

#[tauri::command]
pub fn download_state(state: tauri::State<AppState>) -> Option<DownloadState> {
    state.ai.downloads.state()
}

#[tauri::command]
pub fn open_permission_settings(pane: String) {
    if pane == "notifications" {
        return putonstack_macos::open_notification_settings();
    }
    let pane = if pane == "microphone" { "Privacy_Microphone" } else { "Privacy_ScreenCapture" };
    putonstack_macos::open_privacy_settings(pane);
}

#[tauri::command]
pub fn reveal_data_dir(state: tauri::State<AppState>) {
    let _ = std::process::Command::new("/usr/bin/open").arg(&state.data_dir).spawn();
}

#[tauri::command]
pub fn show_quick_add(app: AppHandle) {
    windows::show_quick_add(&app);
}

#[tauri::command]
pub fn hide_quick_add(app: AppHandle) {
    windows::hide_quick_add(&app);
}

#[tauri::command]
pub fn restart_app(app: AppHandle) {
    // Not `restart`: on the main thread that skips the exit event, which stops the model servers.
    app.request_restart();
}
