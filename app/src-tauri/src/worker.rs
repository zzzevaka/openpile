//! Background job worker: claims queued jobs one at a time and runs them.
//!
//! Wakes on `AppState::jobs` (new capture) or when the earliest
//! delayed retry is due; a slow poll is only a safety net.

use std::sync::Arc;
use std::time::Duration;

use putonstack_core::CaptureKind;
use tauri::{AppHandle, Manager};

use crate::{pipeline, reminders};
use crate::state::AppState;
use crate::tray::notify_changed;

const SAFETY_POLL: Duration = Duration::from_secs(60);

pub fn spawn_worker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let storage = Arc::clone(&state.storage);
        let ai = Arc::clone(&state.ai);
        let jobs = Arc::clone(&state.jobs);
        loop {
            let job = match storage.claim_next_job() {
                Ok(Some(j)) => j,
                Ok(None) => {
                    let wait = storage.next_retry_in().ok().flatten().map_or(SAFETY_POLL, |d| d.min(SAFETY_POLL));
                    let _ = tokio::time::timeout(wait, jobs.notified()).await;
                    continue;
                }
                Err(e) => {
                    tracing::error!("claim job: {e}");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                }
            };
            notify_changed(&app, Some(&job.item_id));
            pipeline::run_job(&storage, &ai, &job, app.state::<AppState>().lang().english_name()).await;
            // A voice note can have set a reminder; then notifications must be allowed.
            let reminded = job.kind == CaptureKind::Audio
                && storage.get_item(&job.item_id).is_ok_and(|i| i.reminder.is_some_and(|r| r.next_at.is_some()));
            reminders::changed(&app, &job.item_id, reminded);
        }
    });
}
