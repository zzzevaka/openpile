//! The core for the iPhone app: storage, prompts and the checks of the answers.
//!
//! The app is written in Swift and runs the models itself (Apple's and
//! whisper.cpp). It asks here what to send to a model and hands the answer back.
//! The C interface is one function with JSON in and out, so that a new request
//! needs no new binding.

mod ffi;

use std::path::Path;

use putonstack_core::reminder::Repeat;
use putonstack_core::spoken::NamedSpoken;
use putonstack_core::{now_ms, AiOutput, AttachmentKind, Job};
use putonstack_prompts as prompts;
use putonstack_prompts::Checked;
use putonstack_storage::{NewAttachment, Storage, UserField};
use serde::Deserialize;
use serde_json::{json, Value};

/// A phone's context is smaller than the Mac's.
const MAX_INPUT_CHARS: usize = 4_000;
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(10);

/// A file that the app has put into its folder.
#[derive(Deserialize)]
struct File {
    kind: AttachmentKind,
    path: String,
    /// What was heard in a recording, if it is part of the note's text already.
    text: Option<String>,
}

impl File {
    fn as_new(&self) -> NewAttachment<'_> {
        NewAttachment { kind: self.kind, path: &self.path, text: self.text.as_deref() }
    }
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Request {
    List {
        query: Option<String>,
        #[serde(default)]
        archived: bool,
    },
    Get { id: String },
    Create { text: Option<String>, files: Option<Vec<File>>, at: Option<i64> },
    /// The card is made again.
    Attach { id: String, file: File },
    /// By the id of the attachment.
    Detach { id: String },
    /// `[[id of the attachment, path], …]`: files to remove, each followed by `Forget`.
    Leftovers,
    Forget { id: String },
    SetField { id: String, field: UserField, value: Option<String> },
    /// To the archive, or back to the stack.
    Archive { id: String, archived: bool },
    Delete { id: String },
    AddTag { id: String, name: String },
    RemoveTag { id: String, tag: String },
    Tags,
    SetReminder { id: String, start: String, repeat: Option<Repeat> },
    RemoveReminder { id: String },
    Notifications,
    GetSetting { key: String },
    SetSetting { key: String, value: String },

    /// Where the user is, "Europe/Madrid". At the start and whenever it may have changed.
    TimeZone { name: String },

    /// Once at the start: jobs that were running when the app was closed.
    Recover,
    /// `{"job": …, "can_retry": …}`: the next note to make a card for, or null.
    Claim,
    /// Seconds until the next retry, or null.
    NextRetry,
    /// What was read in a picture or heard in a recording, by the id of the attachment.
    Recognized { id: String, text: String },
    /// `{"own": …, "pictures": …}`: the user's words, and those in the pictures.
    Words { job: Job },
    /// What to ask the model for the card. `language`: its English name, as the system
    /// recognizes it.
    AskCard { job: Job, fallback_lang: String, language: Option<String> },
    /// Its answer: `{"card": …}` to keep, or `{"again": message}`.
    CheckCard { job: Job, answer: String, retried: bool },
    /// What to ask about a reminder, or null if the words do not mention one.
    AskReminder { text: String },
    /// Its answer; true if a reminder has been set.
    CheckReminder { id: String, text: String, answer: String },
    Complete { job: Job, card: AiOutput, model: String },
    Fail { job: Job, error: String, retry: bool },
    /// Failed jobs whose error starts with this run again.
    Requeue { error: String },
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
            Request::List { query, archived } => {
                let profile = s.active_profile().map_err(text)?;
                let find = if archived { Storage::list_archive } else { Storage::list_items };
                json!(find(s, &profile, query.as_deref()).map_err(text)?)
            }
            Request::Get { id } => json!(s.get_item(&id).map_err(text)?),
            Request::Create { text: words, files, at } => {
                let words = words.as_deref().map(str::trim).filter(|t| !t.is_empty());
                let files = files.unwrap_or_default();
                if words.is_none() && files.is_empty() {
                    return Err("empty_note".into());
                }
                let files: Vec<_> = files.iter().map(File::as_new).collect();
                let profile = s.active_profile().map_err(text)?;
                json!(s.create_item_at(&profile, words, &files, at.unwrap_or_else(now_ms)).map_err(text)?)
            }
            Request::Attach { id, file } => json!(s.attach(&id, file.as_new()).map_err(text)?),
            Request::Detach { id } => json!(s.remove_attachment(&id).map_err(text)?),
            Request::Leftovers => json!(s.files_of_deleted().map_err(text)?),
            Request::Forget { id } => json!(s.forget_file(&id).map_err(text)?),
            Request::SetField { id, field, value } => json!(s.set_user_field(&id, field, value.as_deref()).map_err(text)?),
            Request::Archive { id, archived } => json!(s.set_archived(&id, archived).map_err(text)?),
            Request::Delete { id } => json!(s.delete_item(&id).map_err(text)?),
            Request::AddTag { id, name } => json!(s.assign_tag(&id, &name).map_err(text)?),
            Request::RemoveTag { id, tag } => json!(s.unassign_tag(&id, &tag).map_err(text)?),
            Request::Tags => json!(s.list_tags(&s.active_profile().map_err(text)?).map_err(text)?),
            Request::SetReminder { id, start, repeat } => json!(s.set_reminder(&id, &start, repeat).map_err(text)?),
            Request::RemoveReminder { id } => json!(s.remove_reminder(&id).map_err(text)?),
            Request::Notifications => json!(putonstack_core::notifications::plan(&s.items_to_remind().map_err(text)?, now_ms())),
            Request::GetSetting { key } => json!(s.get_setting(&key).map_err(text)?),
            Request::SetSetting { key, value } => json!(s.set_setting(&key, &value).map_err(text)?),

            Request::TimeZone { name } => match putonstack_core::set_zone(&name) {
                true => Value::Null,
                false => return Err(format!("unknown time zone: {name}")),
            },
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
            Request::Recognized { id, text: words } => json!(s.set_attachment_text(&id, &words).map_err(text)?),
            Request::Words { job } => json!({ "own": job.own_words(), "pictures": job.picture_text() }),
            Request::AskCard { job, fallback_lang, language } => {
                let tags = s.frequent_tag_names(&job.item_id, prompts::MAX_TAGS).unwrap_or_default();
                ask_card(&job, &tags, &fallback_lang, language.as_deref())
            }
            Request::CheckCard { job, answer, retried } => check_card(&job, &answer, retried)?,
            Request::AskReminder { text } if prompts::mentions_reminder(&text) => json!({
                "system": prompts::REMINDER_APPLE,
                "user": shortened(&text),
            }),
            Request::AskReminder { .. } => Value::Null,
            Request::CheckReminder { id, text: words, answer } => {
                let spoken = parse::<NamedSpoken>(&answer)?.checked(&words);
                json!(s.set_spoken_reminder(&id, &spoken).map_err(text)?)
            }
            Request::Complete { job, card, model } => json!(s.complete_job(&job, &card, &model, prompts::CARD_VERSION).map_err(text)?),
            Request::Fail { job, error, retry } => {
                let again = (retry && job.can_retry()).then_some(RETRY_AFTER);
                json!(s.fail_job(&job.id, &error, again).map_err(text)?)
            }
            Request::RedoNote { id } => json!(s.redo_item(&id).map_err(text)?),
            Request::Requeue { error } => json!(s.requeue_failed(&error).map_err(text)?),
        })
    }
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

fn has_pictures(job: &Job) -> bool {
    job.of_kind(AttachmentKind::Image).next().is_some()
}

fn ask_card(job: &Job, tags: &[String], fallback_lang: &str, language: Option<&str>) -> Value {
    let words = shortened(&job.own_words());
    let (rule, message) = if has_pictures(job) {
        // The text is read by the system here, the model does not see the pictures.
        let seen = shortened(&job.picture_text());
        let comment = Some(words.as_str()).filter(|w| !w.is_empty());
        let rule = match (comment, language) {
            (None, Some(name)) => prompts::language::rule_for(name),
            _ => prompts::image_rule(comment, fallback_lang),
        };
        let message = format!("{}\n\nText in the screenshot, line by line:\n{seen}\n\n({rule})", prompts::image_intro(comment));
        (rule, message)
    } else {
        let written = job.text.as_deref().is_some_and(|t| !t.trim().is_empty());
        let mut rule = prompts::card_rules(&words);
        if let Some(name) = language {
            rule = rule.replace(&prompts::language::rule(&words), &prompts::language::rule_for(name));
        }
        let message = prompts::text_message(if written { "a text note" } else { "a voice memo transcript" }, &words, &rule);
        (rule, message)
    };
    json!({
        "system": prompts::system_prompt(prompts::CARD, tags, false, &rule),
        "user": message,
    })
}

fn check_card(job: &Job, answer: &str, retried: bool) -> Result<Value, String> {
    let words = job.own_words();
    let mut card = parse::<AiOutput>(answer)?.normalized();
    card.image_text = job.picture_text(); // only to tell the language, each picture has its own
    Ok(match prompts::check_language(card, &words, has_pictures(job), retried) {
        Checked::Keep(card) => json!({ "card": prompts::without_repetition(AiOutput { image_text: String::new(), ..card }, &words) }),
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
        let id = ask(&c, json!({"do": "create", "text": words}));
        let job = ask(&c, json!({"do": "claim"}))["job"].clone();
        assert_eq!(job["item_id"], id);

        let q = ask(&c, json!({"do": "ask_card", "job": job, "fallback_lang": "English"}));
        assert!(q["system"].as_str().unwrap().contains("in Russian"));
        assert!(q["user"].as_str().unwrap().contains(words));

        let check = |answer: &str, retried: bool| ask(&c, json!({"do": "check_card", "job": job, "answer": answer, "retried": retried}));
        let translated = r#"{"title":"Pay the bill","description":"","tags":[]}"#;
        assert!(check(translated, false)["again"].as_str().unwrap().contains("Russian"));
        assert_eq!(check(translated, true)["card"]["title"], "");
        let good = check("```json\n{\"title\":\"оплатить счёт\",\"description\":\"\",\"tags\":[\"финансы\"]}\n```", false);
        assert_eq!(good["card"]["title"], "Оплатить счёт");

        assert!(ask(&c, json!({"do": "ask_reminder", "text": "купить молоко"})).is_null());
        assert!(!ask(&c, json!({"do": "ask_reminder", "text": words})).is_null());
        let answer = apple(json!({"when": "завтра утром", "again": "завтра", "kind": "clock", "day": "tomorrow", "hour": 9, "every": 1, "everyUnit": "day"}));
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
        ask(&c, json!({"do": "create", "files": [{"kind": "image", "path": "a.png"}]}));
        let mut job = ask(&c, json!({"do": "claim"}))["job"].clone();
        let seen = "Ваш заказ 4471 готов к выдаче в пункте на улице Ленина";
        ask(&c, json!({"do": "recognized", "id": job["attachments"][0]["id"], "text": seen}));
        job["attachments"][0]["text"] = json!(seen);
        assert_eq!(ask(&c, json!({"do": "words", "job": job})), json!({"own": "", "pictures": seen}));
        let q = ask(&c, json!({"do": "ask_card", "job": job, "fallback_lang": "English"}));
        assert!(q["user"].as_str().unwrap().contains(seen));
        let check = |answer: &str| ask(&c, json!({"do": "check_card", "job": job, "answer": answer, "retried": false}));
        assert!(check(r#"{"title":"Order 4471 is ready","description":"","tags":[]}"#)["again"].is_string());
        let card = check(r#"{"title":"Заказ 4471 готов","description":"","tags":[]}"#)["card"].clone();
        ask(&c, json!({"do": "complete", "job": job, "card": card, "model": "apple"}));
        assert_eq!(ask(&c, json!({"do": "list", "query": "Ленина"}))[0]["title"], "Заказ 4471 готов");
    }

    #[test]
    fn a_shared_note_counts_from_when_it_was_shared() {
        let (_dir, c) = core();
        let at = now_ms() - 600_000;
        let id = ask(&c, json!({"do": "create", "text": "Remind me in an hour to call Tom", "at": at}));
        let answer = apple(json!({"when": "in an hour", "kind": "delay", "amount": 1, "unit": "hour"}));
        ask(&c, json!({"do": "check_reminder", "id": id, "text": "Remind me in an hour to call Tom", "answer": answer}));
        let next = ask(&c, json!({"do": "get", "id": id}))["reminder"]["next_at"].as_i64().unwrap();
        assert!((next - at - 3_600_000).abs() < 2_000, "{next} {at}");
    }

    #[test]
    fn what_was_heard_stays_without_a_card() {
        let (_dir, c) = core();
        ask(&c, json!({"do": "create", "files": [{"kind": "audio", "path": "a.wav"}]}));
        let job = ask(&c, json!({"do": "claim"}))["job"].clone();
        ask(&c, json!({"do": "recognized", "id": job["attachments"][0]["id"], "text": "call Tom"}));
        ask(&c, json!({"do": "fail", "job": job, "error": "model unavailable", "retry": false}));
        assert_eq!(ask(&c, json!({"do": "list"}))[0]["text"], "call Tom");
        assert_eq!(ask(&c, json!({"do": "requeue", "error": "model unavailable"})), 1);
        assert_eq!(ask(&c, json!({"do": "claim"}))["job"]["attachments"][0]["text"], "call Tom", "not to be heard again");
    }

    #[test]
    fn a_note_can_get_more_pictures_and_lose_them() {
        let (_dir, c) = core();
        let id = ask(&c, json!({"do": "create", "text": "check in online"}));
        let old = ask(&c, json!({"do": "claim"}))["job"].clone();
        let picture = |name: &str| ask(&c, json!({"do": "attach", "id": id, "file": {"kind": "image", "path": name}}));
        let first = picture("a.png");
        picture("b.png");
        let card = json!({"title": "About the text alone", "description": "", "tags": []});
        assert!(c.call(&json!({"do": "complete", "job": old, "card": card, "model": "apple"}).to_string()).is_err());
        let job = ask(&c, json!({"do": "claim"}))["job"].clone();
        assert_eq!((job["text"].as_str(), job["attachments"].as_array().unwrap().len()), (Some("check in online"), 2));

        ask(&c, json!({"do": "detach", "id": first}));
        assert_eq!(ask(&c, json!({"do": "leftovers"})), json!([[first, "a.png"]]));
        ask(&c, json!({"do": "forget", "id": first}));
        assert_eq!(ask(&c, json!({"do": "leftovers"})), json!([]));
    }

    #[test]
    fn a_note_that_ends_the_app_is_given_up() {
        let (_dir, c) = core();
        let id = ask(&c, json!({"do": "create", "text": "купить молоко"}));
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
        assert_eq!(c.call(r#"{"do":"create","text":"  "}"#).unwrap_err(), "empty_note");
        assert!(c.call(r#"{"do":"nonsense"}"#).is_err());
        assert!(parse::<AiOutput>("I cannot").is_err());
    }
}
