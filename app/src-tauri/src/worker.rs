//! Background job worker: claims queued jobs one at a time and runs them.

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::pipeline::{self, JobOutcome};
use crate::state::AppState;
use crate::tray::notify_changed;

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
            let outcome = pipeline::run_job(&storage, &ai, &job).await;
            notify_changed(&app, Some(&job.item_id));
            if outcome == JobOutcome::Retry {
                tokio::time::sleep(pipeline::RETRY_DELAY).await;
            }
        }
    });
}
