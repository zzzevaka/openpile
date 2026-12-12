//! Shared application state and settings helpers.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

use putonstack_ai::{Ai, ServerKind};
use putonstack_core::Id;
use putonstack_macos::Recorder;
use putonstack_storage::Storage;
use serde::Serialize;
use tauri::menu::{MenuItem, Submenu};
use tauri::Wry;
use tokio::sync::Notify;

use crate::i18n::{self, Lang};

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
    pub open_item: std::sync::Mutex<Option<Id>>,
    pub tray: std::sync::Mutex<Option<TrayItems>>,
    /// One screenshot selection at a time.
    pub capturing: AtomicBool,
    /// Screenshot whose comment dialog is open.
    pub commenting: std::sync::Mutex<Option<CommentTarget>>,
    /// The running recording is dictation for that comment, not a voice note.
    pub dictating: AtomicBool,
    /// Profile of the running voice note: the one it was started in.
    pub recording_profile: std::sync::Mutex<Id>,
    /// Bumped on each recording start; a timer loop stops when it is stale.
    pub recording_gen: AtomicU64,
    /// Resolved UI language (`Lang::to_u8`), for the tray and the model prompt.
    lang: AtomicU8,
}

impl AppState {
    pub fn new(storage: Arc<Storage>, ai: Arc<Ai>, data_dir: PathBuf) -> Self {
        for kind in [ServerKind::Llama, ServerKind::Whisper] {
            if let Some(file) = storage.get_setting(model_key(kind)).ok().flatten() {
                // The file may be gone: the default model stays active then.
                if let Err(e) = ai.set_model(kind, &file) {
                    tracing::warn!("selected model: {e}");
                }
            }
        }
        let lang = i18n::resolve(&i18n::setting(&storage));
        Self {
            storage,
            ai,
            recorder: Recorder::default(),
            data_dir,
            jobs: Arc::new(Notify::new()),
            reminders: Arc::new(Notify::new()),
            reschedule: Arc::new(AtomicBool::new(false)),
            open_item: Default::default(),
            tray: std::sync::Mutex::new(None),
            capturing: AtomicBool::new(false),
            commenting: Default::default(),
            dictating: AtomicBool::new(false),
            recording_profile: Default::default(),
            recording_gen: AtomicU64::new(0),
            lang: AtomicU8::new(lang.to_u8()),
        }
    }

    pub fn comment_target(&self) -> Option<CommentTarget> {
        self.commenting.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn lang(&self) -> Lang {
        Lang::from_u8(self.lang.load(Ordering::Relaxed))
    }

    pub fn set_lang(&self, lang: Lang) {
        self.lang.store(lang.to_u8(), Ordering::Relaxed);
    }
}

/// Setting that keeps the selected model file.
pub fn model_key(kind: ServerKind) -> &'static str {
    match kind {
        ServerKind::Llama => "model_llama",
        ServerKind::Whisper => "model_whisper",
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
