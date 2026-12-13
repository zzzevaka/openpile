//! The core for the iPhone app: storage, prompts and the checks of the answers.
//!
//! The app is written in Swift and runs the models itself (Apple's and
//! whisper.cpp). It asks here what to send to a model and hands the answer back.
//! The C interface is one function with JSON in and out, so that a new request
//! needs no new binding.

mod ffi;
mod grammar;

use std::path::Path;

use putonstack_core::reminder::Repeat;
use putonstack_core::spoken::{NamedSpoken, Spoken};
use putonstack_core::{now_ms, AiOutput, CaptureKind, Job};
use putonstack_prompts as prompts;
use putonstack_prompts::Checked;
use putonstack_storage::{Storage, UserField};
use serde::Deserialize;
use serde_json::{json, Value};

/// A phone's context is smaller than the Mac's.
const MAX_INPUT_CHARS: usize = 4_000;
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Request {
    List { query: Option<String> },
    Get { id: String },
    Create { kind: CaptureKind, text: Option<String>, file: Option<String>, at: Option<i64> },
    /// `file`: a picture for a note that has none.
    Attach { id: String, file: String },
    SetField { id: String, field: UserField, value: Option<String> },
    Delete { id: String },
    AddTag { id: String, name: String },
    RemoveTag { id: String, tag: String },
    Tags,
    SetReminder { id: String, start: String, repeat: Option<Repeat> },
    RemoveReminder { id: String },
    Notifications,
    GetSetting { key: String },
    SetSetting { key: String, value: String },

    /// Once at the start: jobs that were running when the app was closed.
    Recover,
    /// `{"job": …, "can_retry": …}`: the next note to make a card for, or null.
    Claim,
    /// Seconds until the next retry, or null.
    NextRetry,
    /// What to ask the model for the card. `language`: its English name, as the system
    /// recognizes it. `model` is who to ask: "apple", or "qwen" for Cyrillic, since
    /// Apple's knows no language written in it.
    AskCard { job: Job, transcript: Option<String>, picture_text: Option<String>, fallback_lang: String, language: Option<String> },
    /// Its answer: `{"card": …}` to keep, or `{"again": message}`.
    CheckCard { job: Job, transcript: Option<String>, picture_text: Option<String>, answer: String, retried: bool },
    /// What to ask about a reminder, or null if the words do not mention one.
    AskReminder { text: String },
    /// Its answer; true if a reminder has been set.
    CheckReminder { id: String, text: String, answer: String },
    Complete { job: Job, card: AiOutput, transcript: Option<String>, model: String },
    Fail { job: Job, error: String, retry: bool },
    /// Failed jobs whose error starts with this run again.
    Requeue { error: String },
    /// Notes completed with this model (`Complete`) run again.
    Redo { model: String },
    /// Makes the card of this note again.
    RedoNote { id: String },
}

pub struct Core {
    storage: Storage,
}

impl Core {
    pub fn open(path: &Path) -> Result<Self, String> {
        Ok(Self { storage: Storage::open(path).map_err(text)? })
    }

    pub fn call(&self, request: &str) -> Result<Value, String> {
        let s = &self.storage;
        let request = serde_json::from_str(request).map_err(text)?;
        Ok(match request {
            Request::List { query } => {
                let profile = s.active_profile().map_err(text)?;
                json!(s.list_items(&profile, query.as_deref()).map_err(text)?)
            }
            Request::Get { id } => json!(s.get_item(&id).map_err(text)?),
            Request::Create { kind, text: words, file, at } => {
                let words = words.as_deref().map(str::trim).filter(|t| !t.is_empty());
                if words.is_none() && file.is_none() {
                    return Err("empty_note".into());
                }
                let profile = s.active_profile().map_err(text)?;
                json!(s.create_item_at(&profile, kind, words, file.as_deref(), at.unwrap_or_else(now_ms)).map_err(text)?)
            }
            Request::Attach { id, file } => json!(s.attach_picture(&id, &file).map_err(text)?),
            Request::SetField { id, field, value } => json!(s.set_user_field(&id, field, value.as_deref()).map_err(text)?),
            Request::Delete { id } => json!(s.delete_item(&id).map_err(text)?),
            Request::AddTag { id, name } => json!(s.assign_tag(&id, &name).map_err(text)?),
            Request::RemoveTag { id, tag } => json!(s.unassign_tag(&id, &tag).map_err(text)?),
            Request::Tags => json!(s.list_tags(&s.active_profile().map_err(text)?).map_err(text)?),
            Request::SetReminder { id, start, repeat } => json!(s.set_reminder(&id, &start, repeat).map_err(text)?),
            Request::RemoveReminder { id } => json!(s.remove_reminder(&id).map_err(text)?),
            Request::Notifications => json!(putonstack_core::notifications::plan(&s.items_to_remind().map_err(text)?, now_ms())),
            Request::GetSetting { key } => json!(s.get_setting(&key).map_err(text)?),
            Request::SetSetting { key, value } => json!(s.set_setting(&key, &value).map_err(text)?),

            Request::Recover => json!(s.recover_jobs().map_err(text)?),
            Request::Claim => loop {
                match s.claim_next_job().map_err(text)? {
                    // Once more, and the app might never stay open.
                    Some(job) if job.is_stuck() => s.fail_job(&job.id, "interrupted", None).map_err(text)?,
                    Some(job) => break json!({ "can_retry": job.can_retry(), "job": job }),
                    None => break Value::Null,
                }
            },
            Request::NextRetry => json!(s.next_retry_in().map_err(text)?.map(|d| d.as_secs_f64())),
            Request::AskCard { job, transcript, picture_text, fallback_lang, language } => {
                let tags = s.frequent_tag_names(&job.item_id, prompts::MAX_TAGS).unwrap_or_default();
                ask_card(&job, transcript.as_deref(), picture_text.as_deref(), &tags, &fallback_lang, language.as_deref())
            }
            Request::CheckCard { job, transcript, picture_text, answer, retried } => {
                check_card(&job, transcript.as_deref(), picture_text, &answer, retried)?
            }
            Request::AskReminder { text } if prompts::mentions_reminder(&text) => {
                let model = model_for(&text);
                json!({
                    "system": if model == QWEN { prompts::REMINDER } else { prompts::REMINDER_APPLE },
                    "user": shortened(&text),
                    "grammar": grammar::REMINDER,
                    "model": model,
                })
            }
            Request::AskReminder { .. } => Value::Null,
            Request::CheckReminder { id, text: words, answer } => {
                let spoken = match model_for(&words) {
                    QWEN => parse::<Spoken>(&answer)?.checked(&words),
                    _ => parse::<NamedSpoken>(&answer)?.checked(&words),
                };
                json!(s.set_spoken_reminder(&id, &spoken).map_err(text)?)
            }
            Request::Complete { job, card, transcript, model } => {
                json!(s.complete_job(&job, &card, transcript.as_deref(), &model, prompts::CARD_VERSION).map_err(text)?)
            }
            Request::Fail { job, error, retry } => {
                let again = (retry && job.can_retry()).then_some(RETRY_AFTER);
                json!(s.fail_job(&job.id, &error, again).map_err(text)?)
            }
            Request::RedoNote { id } => json!(s.redo_item(&id).map_err(text)?),
            Request::Redo { model } => json!(s.redo_completed(&model).map_err(text)?),
            Request::Requeue { error } => json!(s.requeue_failed(&error).map_err(text)?),
        })
    }
}

const APPLE: &str = "apple";
const QWEN: &str = "qwen";

fn model_for(text: &str) -> &'static str {
    if prompts::language::is_cyrillic(text) { QWEN } else { APPLE }
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn shortened(s: &str) -> String {
    s.chars().take(MAX_INPUT_CHARS).collect()
}

/// The JSON in a model's answer; a model without a grammar may put words or ``` around it.
fn parse<T: serde::de::DeserializeOwned>(answer: &str) -> Result<T, String> {
    let json = match (answer.find('{'), answer.rfind('}')) {
        (Some(a), Some(b)) if a < b => &answer[a..=b],
        _ => return Err(format!("bad answer: {answer}")),
    };
    serde_json::from_str(json).map_err(|e| format!("bad answer: {e}: {answer}"))
}

fn ask_card(job: &Job, transcript: Option<&str>, picture_text: Option<&str>, tags: &[String], fallback_lang: &str, language: Option<&str>) -> Value {
    let words = transcript.or(job.content_text.as_deref()).map(shortened);
    let (rule, message, seen_or_said) = match job.kind {
        CaptureKind::Screenshot => {
            // The text is read by the system here, the model does not see the picture.
            let seen = shortened(picture_text.unwrap_or_default());
            let rule = match (&words, language) {
                (None, Some(name)) => prompts::language::rule_for(name),
                _ => prompts::image_rule(words.as_deref(), fallback_lang),
            };
            let message = format!("{}\n\nText in the screenshot, line by line:\n{seen}\n\n({rule})", prompts::image_intro(words.as_deref()));
            // What was said about a picture decides, if anything was.
            (rule, message, words.unwrap_or(seen))
        }
        kind => {
            let what = if kind == CaptureKind::Audio { "a voice memo transcript" } else { "a text note" };
            let words = words.unwrap_or_default();
            let mut rule = prompts::card_rules(&words);
            if let Some(name) = language {
                rule = rule.replace(&prompts::language::rule(&words), &prompts::language::rule_for(name));
            }
            let message = prompts::text_message(what, &words, &rule);
            (rule, message, words)
        }
    };
    json!({
        "system": prompts::system_prompt(prompts::CARD, tags, false, &rule),
        "user": message,
        "grammar": grammar::CARD,
        "model": model_for(&seen_or_said),
    })
}

fn check_card(job: &Job, transcript: Option<&str>, picture_text: Option<String>, answer: &str, retried: bool) -> Result<Value, String> {
    let image = job.kind == CaptureKind::Screenshot;
    let words = transcript.or(job.content_text.as_deref()).unwrap_or_default();
    let mut card = parse::<AiOutput>(answer)?.normalized();
    card.image_text = picture_text.unwrap_or_default();
    Ok(match prompts::check_language(card, words, image, retried) {
        Checked::Keep(card) => json!({ "card": prompts::without_repetition(card, words) }),
        Checked::AskAgain(message) => json!({ "again": message }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core() -> (tempfile::TempDir, Core) {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::open(&dir.path().join("db.sqlite")).unwrap();
        (dir, core)
    }

    fn ask(core: &Core, request: Value) -> Value {
        core.call(&request.to_string()).unwrap()
    }

    #[test]
    fn a_note_becomes_a_card_with_a_reminder() {
        let (_dir, c) = core();
        let words = "Напомни завтра утром оплатить счёт";
        let id = ask(&c, json!({"do": "create", "kind": "text", "text": words}));
        let job = ask(&c, json!({"do": "claim"}))["job"].clone();
        assert_eq!(job["item_id"], id);

        let q = ask(&c, json!({"do": "ask_card", "job": job, "fallback_lang": "English"}));
        assert!(q["system"].as_str().unwrap().contains("in Russian"));
        assert!(q["user"].as_str().unwrap().contains(words));
        assert_eq!(q["model"], "qwen");
        let q = ask(&c, json!({"do": "ask_reminder", "text": "Remind me tomorrow to call Мария"}));
        assert_eq!(q["model"], "apple");

        let check = |answer: &str, retried: bool| ask(&c, json!({"do": "check_card", "job": job, "answer": answer, "retried": retried}));
        let translated = r#"{"title":"Pay the bill","description":"","tags":[]}"#;
        assert!(check(translated, false)["again"].as_str().unwrap().contains("Russian"));
        assert_eq!(check(translated, true)["card"]["title"], "");
        let good = check("```json\n{\"title\":\"оплатить счёт\",\"description\":\"\",\"tags\":[\"финансы\"]}\n```", false);
        assert_eq!(good["card"]["title"], "Оплатить счёт");

        assert!(ask(&c, json!({"do": "ask_reminder", "text": "купить молоко"})).is_null());
        assert!(!ask(&c, json!({"do": "ask_reminder", "text": words})).is_null());
        let answer = r#"{"a":"завтра утром","b":"","c":"clock","f":"tomorrow","g":"09:00"}"#;
        assert_eq!(ask(&c, json!({"do": "check_reminder", "id": id, "text": words, "answer": answer})), json!(true));

        ask(&c, json!({"do": "complete", "job": job, "card": good["card"], "model": "test"}));
        let item = &ask(&c, json!({"do": "list"}))[0];
        assert_eq!(item["title"], "Оплатить счёт");
        assert_eq!(item["suggested_tags"], json!(["финансы"]));
        assert!(item["reminder"]["repeat"].is_null(), "said once");
        assert!(item["reminder"]["start"].as_str().unwrap().ends_with("T09:00:00"));
        assert_eq!(ask(&c, json!({"do": "notifications"})).as_object().unwrap().len(), 1);
    }

    /// An answer with these fields, the others say nothing.
    fn apple(said: Value) -> String {
        let mut answer = json!({"when": "", "again": "", "kind": "none", "amount": 0, "unit": "none", "day": "none", "month": 0,
            "dayOfMonth": 0, "hour": -1, "minute": 0, "every": 0, "everyUnit": "none"});
        for (field, value) in said.as_object().unwrap() {
            answer[field] = value.clone();
        }
        answer.to_string()
    }

    #[test]
    fn the_text_of_a_screenshot_tells_its_language() {
        let (_dir, c) = core();
        ask(&c, json!({"do": "create", "kind": "screenshot", "file": "a.png"}));
        let job = ask(&c, json!({"do": "claim"}))["job"].clone();
        let seen = "Ваш заказ 4471 готов к выдаче в пункте на улице Ленина";
        let q = ask(&c, json!({"do": "ask_card", "job": job, "picture_text": seen, "fallback_lang": "English"}));
        assert!(q["user"].as_str().unwrap().contains(seen));
        let answer = r#"{"title":"Order 4471 is ready","description":"","tags":[]}"#;
        let r = ask(&c, json!({"do": "check_card", "job": job, "picture_text": seen, "answer": answer, "retried": false}));
        assert!(r["again"].is_string());
    }

    #[test]
    fn a_shared_note_counts_from_when_it_was_shared() {
        let (_dir, c) = core();
        let at = now_ms() - 600_000;
        let id = ask(&c, json!({"do": "create", "kind": "text", "text": "Remind me in an hour to call Tom", "at": at}));
        let answer = apple(json!({"when": "in an hour", "kind": "delay", "amount": 1, "unit": "hour"}));
        ask(&c, json!({"do": "check_reminder", "id": id, "text": "Remind me in an hour to call Tom", "answer": answer}));
        let next = ask(&c, json!({"do": "get", "id": id}))["reminder"]["next_at"].as_i64().unwrap();
        assert!((next - at - 3_600_000).abs() < 2_000, "{next} {at}");
    }

    #[test]
    fn a_note_without_a_card_can_run_again() {
        let (_dir, c) = core();
        ask(&c, json!({"do": "create", "kind": "audio", "file": "a.wav"}));
        let complete = |model: &str, title: &str| {
            let job = ask(&c, json!({"do": "claim"}))["job"].clone();
            let card = json!({"title": title, "description": "", "tags": []});
            ask(&c, json!({"do": "complete", "job": job, "card": card, "transcript": "call Tom", "model": model}));
        };
        complete("none", "");
        assert_eq!(ask(&c, json!({"do": "redo", "model": "none"})), 1);
        assert_eq!(ask(&c, json!({"do": "list"}))[0]["transcript"], "call Tom", "kept meanwhile");
        complete("apple", "Call Tom");
        assert_eq!(ask(&c, json!({"do": "redo", "model": "none"})), 0);
        assert_eq!(ask(&c, json!({"do": "list"}))[0]["title"], "Call Tom");
    }

    #[test]
    fn a_note_can_get_a_picture_later() {
        let (_dir, c) = core();
        let id = ask(&c, json!({"do": "create", "kind": "text", "text": "check in online"}));
        let old = ask(&c, json!({"do": "claim"}))["job"].clone();
        ask(&c, json!({"do": "attach", "id": id, "file": "a.png"}));
        let card = json!({"title": "About the text alone", "description": "", "tags": []});
        assert!(c.call(&json!({"do": "complete", "job": old, "card": card, "model": "apple"}).to_string()).is_err());
        let job = ask(&c, json!({"do": "claim"}))["job"].clone();
        assert_eq!((&job["kind"], &job["content_text"], &job["attachment_path"]), (&json!("screenshot"), &json!("check in online"), &json!("a.png")));
        assert_eq!(c.call(&json!({"do": "attach", "id": id, "file": "b.png"}).to_string()).unwrap_err(), "has_attachment");
    }

    #[test]
    fn a_note_that_ends_the_app_is_given_up() {
        let (_dir, c) = core();
        let id = ask(&c, json!({"do": "create", "kind": "text", "text": "купить молоко"}));
        for _ in 0..3 {
            assert!(ask(&c, json!({"do": "claim"}))["job"].is_object());
            ask(&c, json!({"do": "recover"})); // the app was ended and starts again
        }
        assert!(ask(&c, json!({"do": "claim"})).is_null());
        assert_eq!(ask(&c, json!({"do": "get", "id": id}))["job_error"], "interrupted");
        ask(&c, json!({"do": "redo_note", "id": id}));
        assert!(ask(&c, json!({"do": "claim"}))["job"].is_object(), "the user may insist");
    }

    #[test]
    fn errors_are_answers() {
        let (_dir, c) = core();
        assert_eq!(c.call(r#"{"do":"create","kind":"text","text":"  "}"#).unwrap_err(), "empty_note");
        assert!(c.call(r#"{"do":"nonsense"}"#).is_err());
        assert!(parse::<AiOutput>("I cannot").is_err());
    }
}
