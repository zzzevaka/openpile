//! In a process of its own, since the time zone is one for the whole process.
use putonstack_mobile::Core;
use serde_json::{json, Value};

/// On an iPhone an app cannot find out the zone of the system by itself: reminders were
/// taken for UTC and came an hour late in Madrid.
#[test]
fn reminders_are_in_the_zone_that_the_app_names() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(&dir.path().join("db.sqlite")).unwrap();
    let ask = |request: Value| core.call(&request.to_string()).unwrap();
    let id = ask(json!({"do": "create", "kind": "text", "text": "x"}));
    let next = || ask(json!({"do": "get", "id": id}))["reminder"]["next_at"].as_i64().unwrap();

    ask(json!({"do": "time_zone", "name": "Europe/Madrid"}));
    ask(json!({"do": "set_reminder", "id": id, "start": "2099-01-15T13:00:00"}));
    let madrid = next();
    assert_eq!(madrid, 4_072_161_600_000, "12:00 UTC");

    // Still 13:00, wherever the user is.
    ask(json!({"do": "time_zone", "name": "Asia/Tokyo"}));
    assert_eq!(madrid - next(), 8 * 3_600_000);

    assert!(core.call(r#"{"do":"time_zone","name":"Nowhere/Land"}"#).is_err());
    assert_eq!(madrid - next(), 8 * 3_600_000, "a bad name changes nothing");
}
