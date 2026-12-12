//! Keeps macOS's list of pending notifications equal to the reminders in storage.
//!
//! The next few occurrences are handed over in advance, so they arrive even if
//! the app is closed. This loop tops them up and follows every change.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use putonstack_core::{now_ms, Id, ItemView};
use putonstack_macos::notifications;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;
use crate::tray::{notify_changed, profiles_changed};
use crate::windows;

/// macOS keeps 64 pending notifications per app.
const MAX_PENDING: usize = 60;
const PER_REMINDER: usize = 8;
const MAX_BODY: usize = 200;
/// Also the longest delay after sleep: timers do not run then.
const POLL: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Planned {
    at: i64,
    title: String,
    body: String,
}

/// Notification id: item and time, so every occurrence has its own.
fn key(item: &str, at: i64) -> String {
    format!("{item}:{at}")
}

/// The earliest occurrences of all reminders.
fn plan(items: &[ItemView], now: i64) -> HashMap<String, Planned> {
    let mut all: Vec<(&ItemView, i64)> = items
        .iter()
        .filter_map(|i| Some((i, i.reminder.as_ref()?)))
        .flat_map(|(i, r)| r.occurrences(now, PER_REMINDER).into_iter().map(move |at| (i, at)))
        .collect();
    all.sort_by_key(|(_, at)| *at);
    all.truncate(MAX_PENDING);
    all.into_iter()
        .map(|(i, at)| {
            let title = if i.title.is_empty() { "Put On Stack" } else { &i.title };
            let body = i.description.chars().take(MAX_BODY).collect();
            (key(&i.id, at), Planned { at, title: title.into(), body })
        })
        .collect()
}

pub fn spawn(app: &AppHandle) {
    let handle = app.clone();
    notifications::init(move |id| open(&handle, &id));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Texts and times may be from an older run; everything is added again below.
        notifications::cancel_all();
        let state = app.state::<AppState>();
        let mut scheduled: HashMap<String, Planned> = HashMap::new();
        loop {
            if state.reschedule.swap(false, Ordering::SeqCst) {
                scheduled.clear();
            }
            let now = now_ms();
            match state.storage.items_to_remind() {
                Ok(items) => {
                    let planned = plan(&items, now);
                    // Past ones are left alone: macOS has shown or is showing them.
                    let gone: Vec<&str> = scheduled
                        .iter()
                        .filter(|(k, p)| p.at > now && !planned.contains_key(*k))
                        .map(|(k, _)| k.as_str())
                        .collect();
                    if !gone.is_empty() {
                        notifications::cancel(&gone);
                    }
                    for (k, p) in &planned {
                        if scheduled.get(k) != Some(p) {
                            let retry = Arc::clone(&state.reschedule);
                            notifications::schedule(k, p.at, &p.title, &p.body, move || retry.store(true, Ordering::SeqCst));
                        }
                    }
                    let fired = scheduled.values().any(|p| p.at <= now);
                    scheduled = planned;
                    if fired {
                        // Cards show the next time, or that the reminder is over.
                        let _ = app.emit("items-changed", ());
                    }
                }
                Err(e) => tracing::error!("reminders: {e}"),
            }
            let next = scheduled.values().map(|p| p.at).min();
            let wait = next.map_or(POLL, |at| Duration::from_millis((at - now_ms()).max(0) as u64 + 500).min(POLL));
            let _ = tokio::time::timeout(wait, state.reminders.notified()).await;
        }
    });
}

/// Click on a notification: shows its item, switching the profile if needed.
fn open(app: &AppHandle, notification: &str) {
    let item: Id = notification.split(':').next().unwrap_or_default().into();
    let state = app.state::<AppState>();
    if let Ok(profile) = state.storage.profile_of(&item) {
        // Kept until the window asks: at launch it is not listening yet.
        *state.open_item.lock().unwrap_or_else(|e| e.into_inner()) = Some(item);
        if state.storage.active_profile().ok().as_deref() != Some(&profile) && state.storage.select_profile(&profile).is_ok() {
            profiles_changed(app);
        }
        let _ = app.emit_to("stack", "open-item", ());
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || windows::show_stack(&handle));
}

/// Asks for permission when a reminder is set, so the question has an obvious reason.
pub fn changed(app: &AppHandle, id: &str, ask: bool) {
    notify_changed(app, Some(id));
    if !ask {
        return;
    }
    let app = app.clone();
    notifications::request_permission(move |granted| {
        let state = app.state::<AppState>();
        if granted {
            // Anything added before the answer was refused.
            state.reschedule.store(true, Ordering::SeqCst);
            state.reminders.notify_one();
        } else {
            let _ = app.emit("permission-needed", "notifications");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use putonstack_core::reminder::{Repeat, RepeatUnit};
    use putonstack_core::CaptureKind;
    use putonstack_storage::Storage;

    #[test]
    fn plan_takes_the_earliest_and_respects_the_limit() {
        let d = tempfile::tempdir().unwrap();
        let s = Storage::open(&d.path().join("db.sqlite")).unwrap();
        let p = s.active_profile().unwrap();
        for n in 0..10 {
            let id = s.create_item(&p, CaptureKind::Text, Some(&format!("n{n}")), None).unwrap();
            s.set_reminder(&id, "2020-01-01T09:00", Some(Repeat { every: 1, unit: RepeatUnit::Hour })).unwrap();
        }
        let once = s.create_item(&p, CaptureKind::Text, Some("once"), None).unwrap();
        s.set_reminder(&once, "2099-01-01T09:00", None).unwrap();

        let now = now_ms();
        let planned = plan(&s.items_to_remind().unwrap(), now);
        assert_eq!(planned.len(), MAX_PENDING);
        assert!(planned.values().all(|p| p.at > now && p.at <= now + 8 * 3_600_000));
        assert!(!planned.keys().any(|k| k.starts_with(&once)), "far ones wait for their turn");

        let only: Vec<_> = s.items_to_remind().unwrap().into_iter().filter(|i| i.id == once).collect();
        let planned = plan(&only, now);
        let (k, p) = planned.iter().next().unwrap();
        assert_eq!((planned.len(), p.title.as_str()), (1, "once"));
        assert_eq!(*k, key(&once, p.at));
    }
}
