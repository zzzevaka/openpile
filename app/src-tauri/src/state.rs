//! Shared application state and settings helpers.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::Arc;

use putonstack_ai::Ai;
use putonstack_macos::Recorder;
use putonstack_storage::Storage;
use tauri::menu::MenuItem;
use tauri::Wry;
use tokio::sync::Notify;

pub const IDLE_KEY: &str = "idle_unload_minutes";
const DEFAULT_IDLE_MIN: u64 = 10;
pub const MAX_IDLE_MIN: u64 = 24 * 60;

pub struct TrayItems {
    pub record: MenuItem<Wry>,
    pub queue: MenuItem<Wry>,
}

pub struct AppState {
    pub storage: Arc<Storage>,
    pub ai: Arc<Ai>,
    pub recorder: Recorder,
    pub data_dir: PathBuf,
    pub jobs: Arc<Notify>,
    pub tray: std::sync::Mutex<Option<TrayItems>>,
    /// One screenshot selection at a time.
    pub capturing: AtomicBool,
    /// Bumped on each recording start; a timer loop stops when it is stale.
    pub recording_gen: AtomicU64,
}

impl AppState {
    pub fn new(storage: Arc<Storage>, ai: Arc<Ai>, data_dir: PathBuf) -> Self {
        Self {
            storage,
            ai,
            recorder: Recorder::default(),
            data_dir,
            jobs: Arc::new(Notify::new()),
            tray: std::sync::Mutex::new(None),
            capturing: AtomicBool::new(false),
            recording_gen: AtomicU64::new(0),
        }
    }
}

pub fn idle_minutes(storage: &Storage) -> u64 {
    storage
        .get_setting(IDLE_KEY)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_IDLE_MIN)
        .clamp(1, MAX_IDLE_MIN)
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
