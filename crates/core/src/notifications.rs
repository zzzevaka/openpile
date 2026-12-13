//! Which notifications the system should have pending for the reminders.

use std::collections::HashMap;

use serde::Serialize;

use crate::ItemView;

/// macOS and iOS keep 64 pending notifications per app.
pub const MAX_PENDING: usize = 60;
const PER_REMINDER: usize = 8;
const MAX_BODY: usize = 200;

/// One notification to hand over to the system.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Planned {
    pub at: i64,
    pub title: String,
    pub body: String,
}

/// Notification id: item and time, so every occurrence has its own.
pub fn key(item: &str, at: i64) -> String {
    format!("{item}:{at}")
}

/// The earliest occurrences of all reminders.
pub fn plan(items: &[ItemView], now: i64) -> HashMap<String, Planned> {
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
