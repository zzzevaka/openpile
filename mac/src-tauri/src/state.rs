//! Shared application state and settings helpers.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex, MutexGuard};

use putonstack_ai::prompts::PromptKind;
use putonstack_ai::{Ai, ServerKind};
use putonstack_core::Id;
use putonstack_macos::Recorder;
use putonstack_storage::Storage;
use serde::Serialize;
use tauri::menu::{MenuItem, Submenu};
use tauri::Wry;
use tokio::sync::Notify;

use crate::hotkeys::{self, Hotkeys};
use crate::i18n::{self, Lang};

/// The data behind these locks stays valid if a holder panics, so poisoning is ignored.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Screenshot waiting for its optional comment.
#[derive(Clone, Serialize)]
pub struct CommentTarget {
    pub id: Id,
    pub path: String,
}

#[derive(Clone)]
pub struct TrayItems {
    pub show: MenuItem<Wry>,
    pub profiles: Submenu<Wry>,
    pub add: MenuItem<Wry>,
    pub shot: MenuItem<Wry>,
    pub record: MenuItem<Wry>,
    pub queue: MenuItem<Wry>,
    pub settings: MenuItem<Wry>,
    pub quit: MenuItem<Wry>,
}

pub struct AppState {
    pub storage: Arc<Storage>,
    pub ai: Arc<Ai>,
    pub recorder: Recorder,
    pub data_dir: PathBuf,
    pub jobs: Arc<Notify>,
    /// Wakes the reminder loop.
    pub reminders: Arc<Notify>,
    /// The reminder loop must hand everything to macOS again.
    pub reschedule: Arc<AtomicBool>,
    /// Item of a clicked notification, until the Stack window takes it.
    pub open_item: Mutex<Option<Id>>,
    pub tray: Mutex<Option<TrayItems>>,
    pub hotkeys: Mutex<Hotkeys>,
    /// Released while a new one is being chosen in Settings.
    pub hotkeys_off: AtomicBool,
    /// One screenshot selection at a time.
    pub capturing: AtomicBool,
    /// Screenshot whose comment dialog is open.
    pub commenting: Mutex<Option<CommentTarget>>,
    /// The microphone is being opened, which takes a moment.
    pub starting: AtomicBool,
    /// The running recording is dictation for that comment, not a voice note.
    pub dictating: AtomicBool,
    /// Recordings of the open comment, with what was said in them.
    pub dictated: Mutex<Vec<(PathBuf, String)>>,
    /// Profile of the running voice note: the one it was started in.
    pub recording_profile: Mutex<Id>,
    /// Bumped on each recording start; a timer loop stops when it is stale.
    pub recording_gen: AtomicU64,
    /// Resolved UI language, for the tray and the model prompt.
    lang: Mutex<Lang>,
}

impl AppState {
    pub fn new(storage: Arc<Storage>, ai: Arc<Ai>, data_dir: PathBuf) -> Self {
        for kind in [ServerKind::Llama, ServerKind::Whisper] {
            if let Some(file) = storage.get_setting(model_key(kind)).ok().flatten() {
                // The file may be gone: then as if nothing had been selected.
                if let Err(e) = ai.set_model(kind, &file) {
                    tracing::warn!("selected model: {e}");
                }
            }
            ai.use_installed_model(kind);
        }
        for kind in PromptKind::ALL {
            let text = storage.get_setting(prompt_key(kind)).ok().flatten();
            if let Err(e) = ai.set_prompt(kind, text.as_deref()) {
                tracing::warn!("own prompt: {e}");
            }
        }
        let lang = i18n::resolve(&i18n::setting(&storage));
        let hotkeys = Mutex::new(hotkeys::load(&storage));
        Self {
            storage,
            ai,
            recorder: Recorder::default(),
            data_dir,
            jobs: Arc::new(Notify::new()),
            reminders: Arc::new(Notify::new()),
            reschedule: Arc::new(AtomicBool::new(false)),
            open_item: Default::default(),
            tray: Default::default(),
            hotkeys,
            hotkeys_off: AtomicBool::new(false),
            capturing: AtomicBool::new(false),
            commenting: Default::default(),
            starting: AtomicBool::new(false),
            dictating: AtomicBool::new(false),
            dictated: Mutex::default(),
            recording_profile: Default::default(),
            recording_gen: AtomicU64::new(0),
            lang: Mutex::new(lang),
        }
    }

    pub fn comment_target(&self) -> Option<CommentTarget> {
        lock(&self.commenting).clone()
    }

    pub fn lang(&self) -> Lang {
        *lock(&self.lang)
    }

    pub fn set_lang(&self, lang: Lang) {
        *lock(&self.lang) = lang;
    }
}

/// Setting that keeps the selected model file.
pub fn model_key(kind: ServerKind) -> &'static str {
    match kind {
        ServerKind::Llama => "model_llama",
        ServerKind::Whisper => "model_whisper",
    }
}

/// Setting with the user's own prompt; empty: the default one.
pub fn prompt_key(kind: PromptKind) -> &'static str {
    match kind {
        PromptKind::Card => "prompt_card",
        PromptKind::Reminder => "prompt_reminder",
    }
}

/// Leftovers of captures interrupted by a crash or quit; nothing is in flight at startup.
pub fn clear_staging(data_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(data_dir.join("staging")) else { return };
    for e in entries.flatten() {
        if e.path().is_file() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}
