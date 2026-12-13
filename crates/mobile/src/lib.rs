//! The core for the iPhone app: storage, prompts and the checks of the answers.
//!
//! The app is written in Swift and runs the models itself (Apple's and
//! whisper.cpp). It asks here what to send to a model and hands the answer back.
//! The C interface is one function with JSON in and out, so that a new request
//! needs no new binding.

mod ffi;

use std::path::Path;

use putonstack_core::reminder::{interval, says_tomorrow, Repeat, Spoken, SpokenWhen};
use putonstack_core::{now_ms, AiOutput, CaptureKind, Job};
use putonstack_prompts as prompts;
use putonstack_prompts::Checked;
use putonstack_storage::{Storage, UserField};
use serde::Deserialize;
use serde_json::{json, Value};

/// How many frequent tags go into the prompt.
const PROMPT_TAGS: usize = 50;
/// A phone's context is smaller than the Mac's.
const MAX_INPUT_CHARS: usize = 4_000;
/// Runs of one job, the first included.
const MAX_ATTEMPTS: i64 = 3;
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Request {
    List { query: Option<String> },
    Get { id: String },
    Create { kind: CaptureKind, text: Option<String>, file: Option<String>, at: Option<i64> },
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
    /// The next note to make a card for, or null.
    Claim,
    /// Seconds until the next retry, or null.
    NextRetry,
    /// What to ask the model for the card. `language`: its English name, as the system
    /// recognizes it. `cyrillic`: Apple's model knows no language
    /// written in it, so it need not be asked.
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
            Request::Claim => json!(s.claim_next_job().map_err(text)?),
            Request::NextRetry => json!(s.next_retry_in().map_err(text)?.map(|d| d.as_secs_f64())),
            Request::AskCard { job, transcript, picture_text, fallback_lang, language } => {
                let tags = s.frequent_tag_names(&job.item_id, PROMPT_TAGS).unwrap_or_default();
                ask_card(&job, transcript.as_deref(), picture_text.as_deref(), &tags, &fallback_lang, language.as_deref())
            }
            Request::CheckCard { job, transcript, picture_text, answer, retried } => {
                check_card(&job, transcript.as_deref(), picture_text, &answer, retried)?
            }
            Request::AskReminder { text } if prompts::mentions_reminder(&text) => json!({
                "system": prompts::REMINDER_APPLE,
                "user": shortened(&text),
                "cyrillic": prompts::language::is_cyrillic(&text),
            }),
            Request::AskReminder { .. } => Value::Null,
            Request::CheckReminder { id, text: words, answer } => {
                let spoken = parse::<AppleReminder>(&answer)?.spoken(&words);
                json!(s.set_spoken_reminder(&id, &spoken).map_err(text)?)
            }
            Request::Complete { job, card, transcript, model } => {
                json!(s.complete_job(&job, &card, transcript.as_deref(), &model, "card.v3").map_err(text)?)
            }
            Request::Fail { job, error, retry } => {
                // attempts was incremented on claim.
                let again = (retry && job.attempts + 1 < MAX_ATTEMPTS).then_some(RETRY_AFTER);
                json!(s.fail_job(&job.id, &error, again).map_err(text)?)
            }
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

/// The answer to `REMINDER_APPLE`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppleReminder {
    when: String,
    again: String,
    kind: SpokenWhen,
    amount: i64,
    unit: String,
    day: String,
    month: i64,
    day_of_month: i64,
    hour: i64,
    minute: i64,
    every: i64,
    every_unit: String,
}

impl AppleReminder {
    /// With repairs: the words are copied well, what they mean is often not.
    fn spoken(mut self, text: &str) -> Spoken {
        let when = self.when.to_lowercase();
        // It likes to repeat what was asked for once. A reminder too few is the smaller harm.
        if !says_again(text) {
            self.again.clear();
        } else if self.kind == SpokenWhen::None && !self.again.is_empty() {
            self.kind = SpokenWhen::Clock;
        }
        if self.kind == SpokenWhen::Delay && ["before", "antes"].iter().any(|w| when.contains(w)) {
            self.kind = SpokenWhen::Before;
        }
        if matches!(self.kind, SpokenWhen::Delay | SpokenWhen::Before) {
            let length = when.trim_start_matches("in ").trim_start_matches("en ").trim_start_matches("dentro de ");
            if let Some((amount, unit)) = interval(&format!("every {length}")) {
                (self.amount, self.unit) = (amount, unit.as_str().into());
            }
        }
        if self.kind == SpokenWhen::Clock && says_tomorrow(&when) {
            self.day = "tomorrow".into();
        }
        // The hour of an event is elsewhere in the note, that of the reminder itself in `when`.
        let named = said_hour(if self.kind == SpokenWhen::Before { text } else { &when });
        if let Some(named) = named {
            (self.hour, self.minute) = named;
        } else if !(0..24).contains(&self.hour) && self.kind != SpokenWhen::Delay {
            const PARTS: [(&str, i64); 9] = [
                ("evening", 19), ("tonight", 19), ("noche", 19), ("afternoon", 14), ("tarde", 14), ("noon", 12), ("mediodía", 12), ("morning", 9), ("la mañana", 9),
            ];
            (self.hour, self.minute) = (PARTS.iter().find(|(w, _)| when.contains(w)).map_or(-1, |(_, hour)| *hour), 0);
        }
        let day = match self.day.as_str() {
            "none" => String::new(),
            "date" => format!("{:02}-{:02}", self.month, self.day_of_month),
            "today" | "tomorrow" | "aftertomorrow" => self.day,
            weekday => weekday.chars().take(3).collect(),
        };
        let time = if (0..24).contains(&self.hour) { format!("{:02}:{:02}", self.hour, self.minute.clamp(0, 59)) } else { String::new() };
        let repeat = if self.again.is_empty() { String::new() } else { self.every_unit };
        Spoken {
            time_words: self.when,
            repeat_words: self.again,
            when: self.kind,
            amount: self.amount,
            unit: self.unit,
            day,
            time,
            every: self.every,
            repeat,
        }
        .checked(text)
    }
}

/// "At 4 pm", "at 16:30", "a las 9" in a note that names one hour only.
fn said_hour(text: &str) -> Option<(i64, i64)> {
    let text = text.to_lowercase().replace("a las ", "at ").replace("a la ", "at ");
    let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).collect();
    let hours = words.iter().zip(words.iter().skip(1)).enumerate().filter(|(_, (at, _))| **at == "at").filter_map(|(i, (_, said))| {
        let said = said.trim_end_matches(['.', '!', '?']);
        let digits = said.trim_end_matches("am").trim_end_matches("pm");
        let (hour, minute) = digits.split_once(':').unwrap_or((digits, "0"));
        let (hour, minute): (i64, i64) = (hour.parse().ok()?, minute.parse().ok()?);
        let pm = said.ends_with("pm") || words.get(i + 2).is_some_and(|w| w.starts_with("pm") || w.starts_with("p.m"));
        ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some((if pm && hour < 12 { hour + 12 } else { hour }, minute))
    });
    let hours: Vec<_> = hours.collect();
    if let [one] = hours[..] { Some(one) } else { None }
}

fn says_again(text: &str) -> bool {
    let text = text.to_lowercase();
    let words = ["every", "each ", "hourly", "daily", "weekly", "monthly", "cada ", "todos los", "todas las", "diariamente", "semanalmente", "mensualmente"];
    words.iter().any(|w| text.contains(w))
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
        "cyrillic": prompts::language::is_cyrillic(&seen_or_said),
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
        let job = ask(&c, json!({"do": "claim"}));
        assert_eq!(job["item_id"], id);

        let q = ask(&c, json!({"do": "ask_card", "job": job, "fallback_lang": "English"}));
        assert!(q["system"].as_str().unwrap().contains("in Russian"));
        assert!(q["user"].as_str().unwrap().contains(words));
        assert_eq!(q["cyrillic"], true);
        let q = ask(&c, json!({"do": "ask_reminder", "text": "Remind me tomorrow to call Мария"}));
        assert_eq!(q["cyrillic"], false);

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
    fn days_and_hours_of_apples_model() {
        let spoken = |said: Value, text: &str| parse::<AppleReminder>(&apple(said)).unwrap().spoken(text);
        let s = spoken(json!({"day": "date", "month": 12, "dayOfMonth": 25, "hour": 10, "kind": "clock"}), "");
        assert_eq!((s.day.as_str(), s.time.as_str()), ("12-25", "10:00"));
        let s = spoken(json!({"day": "thursday", "again": "every Thursday", "every": 1, "everyUnit": "week", "kind": "clock"}), "every Thursday");
        assert_eq!((s.day.as_str(), s.time.as_str(), s.repeat.as_str()), ("thu", "", "week"));
        // As it has answered.
        let s = spoken(json!({"when": "every other day", "again": "every other day"}), "Remind me every other day");
        assert_eq!((s.when, s.every, s.repeat.as_str()), (SpokenWhen::Clock, 2, "day"));
        let s = spoken(json!({"when": "two hours before", "kind": "delay", "amount": 2, "unit": "minute", "day": "wednesday", "hour": 16}), "");
        assert_eq!((s.when, s.amount, s.unit.as_str(), s.time.as_str()), (SpokenWhen::Before, 2, "hour", "16:00"));
        let dentist = "Dentist on Wednesday at 4 pm, remind me two hours before";
        let s = spoken(json!({"when": "two hours before", "kind": "delay", "day": "wednesday", "hour": 14}), dentist);
        assert_eq!((s.when, s.time.as_str()), (SpokenWhen::Before, "16:00"));
        assert_eq!(said_hour("dentista a las 9:30, recuérdamelo una hora antes"), Some((9, 30)));
        assert_eq!(said_hour("at 5 or at 6"), None);
        assert_eq!(said_hour("look at Tom"), None);
        let s = spoken(json!({"when": "on Friday evening", "kind": "clock", "day": "friday"}), "");
        assert_eq!((s.day.as_str(), s.time.as_str()), ("fri", "19:00"));
        let s = spoken(json!({"when": "tomorrow", "again": "tomorrow", "kind": "clock", "day": "tomorrow", "every": 1, "everyUnit": "week"}), "tomorrow");
        assert_eq!((s.repeat_words.as_str(), s.repeat.as_str()), ("", ""));
    }

    #[test]
    fn the_text_of_a_screenshot_tells_its_language() {
        let (_dir, c) = core();
        ask(&c, json!({"do": "create", "kind": "screenshot", "file": "a.png"}));
        let job = ask(&c, json!({"do": "claim"}));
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
    fn errors_are_answers() {
        let (_dir, c) = core();
        assert_eq!(c.call(r#"{"do":"create","kind":"text","text":"  "}"#).unwrap_err(), "empty_note");
        assert!(c.call(r#"{"do":"nonsense"}"#).is_err());
        assert!(parse::<AiOutput>("I cannot").is_err());
    }
}
