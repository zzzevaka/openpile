//! What the model is asked and how its answers are checked. No model, no HTTP: the Mac
//! app and the iPhone app run different models with the same rules.

pub mod language;

use putonstack_core::{AiOutput, MAX_SUGGESTED_TAGS};
use serde_json::{json, Value};

/// Kept with every card.
pub const CARD_VERSION: &str = "card.v3";
pub const CARD: &str = include_str!("../prompts/card.v3.md").trim_ascii();
pub const REMINDER: &str = include_str!("../prompts/reminder.v2.md").trim_ascii();
/// For Apple's model on the iPhone: it needs names instead of letters, and takes no Russian.
pub const REMINDER_APPLE: &str = include_str!("../prompts/reminder.apple.v1.md").trim_ascii();

/// How many frequent tags go into the prompt for a card.
pub const MAX_TAGS: usize = 50;
pub const MAX_INPUT_CHARS: usize = 12_000;
/// Less text in a screenshot does not decide the language of its card.
const MIN_PICTURE_LETTERS: usize = 30;
const MIN_COMMENT_LETTERS: usize = 8;

/// The user message for a note or a transcript.
pub fn text_message(what: &str, text: &str, rule: &str) -> String {
    // Again at the end: small models follow what they have read last.
    format!("Here is {what}:\n\n{text}\n\n({rule})")
}

pub fn image_rule(comment: Option<&str>, fallback_lang: &str) -> String {
    match comment {
        Some(c) => card_rules(c),
        None => format!("Write the card in the language of the text in the screenshot. If it has little text, write in {fallback_lang}."),
    }
}

/// The card shows the note itself: a description that only repeats it says nothing.
pub fn without_repetition(mut card: AiOutput, source: &str) -> AiOutput {
    if same_words(&card.description, source) || same_words(&card.description, &card.title) {
        card.description.clear();
    }
    card
}

#[derive(Debug, PartialEq)]
pub enum Checked {
    Keep(AiOutput),
    /// The card is a translation: ask again with this message.
    AskAgain(String),
}

/// Small models translate now and then. Such a card is asked for once more. If a
/// note is translated again, the card is dropped: the note itself is a better title.
/// `words`: what the user wrote. For a screenshot without a real comment the text
/// in it (`card.image_text`) tells the language.
pub fn check_language(mut card: AiOutput, words: &str, image: bool, retried: bool) -> Checked {
    // "OK" as a comment says nothing about the language, nor do a word or two in a picture.
    let letters = |s: &str| s.chars().filter(|c| c.is_alphabetic()).count();
    let (source, enough) = if image && letters(words) < MIN_COMMENT_LETTERS {
        (card.image_text.clone(), MIN_PICTURE_LETTERS)
    } else {
        (words.to_string(), 0)
    };
    card.tags.retain(|t| !language::is_stray(&source, t));
    // What is in a picture is not shown otherwise: a translated title beats none.
    if image && (retried || letters(&source) < enough) {
        return Checked::Keep(card);
    }
    if language::same_script(&source, &format!("{} {}", card.title, card.description)) {
        return Checked::Keep(card);
    }
    if retried {
        card.title.clear();
        card.description.clear();
        card.tags.retain(|t| language::same_script(&source, t));
        return Checked::Keep(card);
    }
    Checked::AskAgain(format!("This is a translation. {} Return the card again.", language::rule(&source)))
}

/// What depends on the user's words: the language, and that the reminder is kept apart.
pub fn card_rules(words: &str) -> String {
    let mut rules = language::rule(words);
    if mentions_reminder(words) {
        rules.push_str(
            " The request to be reminded and its time are stored separately: the title and the description name only the task itself, \
             without \"remind\", \"reminder\", \"every hour\", \"tomorrow\" and the like. \
             \"Remind me every hour to call Tom\" has the title \"Call Tom\" and the description \"\".",
        );
    }
    rules
}

/// Equal apart from case, punctuation and spacing.
pub fn same_words(a: &str, b: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
    };
    !a.trim().is_empty() && words(a) == words(b)
}

pub fn image_intro(comment: Option<&str>) -> String {
    match comment {
        Some(c) => {
            let c: String = c.chars().take(MAX_INPUT_CHARS).collect();
            format!(
                "The user captured the screenshot below and commented on it:\n\n{c}\n\n\
                 The comment says why it matters or what to do with it: base the title and description \
                 on it first, write in its language, and take the details from the screenshot."
            )
        }
        None => "Here is a screenshot the user captured:".into(),
    }
}

pub fn system_prompt(prompt: &str, known_tags: &[String], image: bool, language_rule: &str) -> String {
    let tags = if known_tags.is_empty() { "(none yet)".to_string() } else { known_tags.join(", ") };
    let rule = if image {
        "- \"image_text\": the important readable text in the screenshot (headings, key lines), up to ~500 characters, for search."
    } else {
        ""
    };
    prompt.replace("{{TAGS}}", &tags).replace("{{IMAGE_TEXT_RULE}}", rule).replace("{{LANGUAGE_RULE}}", language_rule)
}

pub fn card_schema(image: bool) -> Value {
    let mut props = json!({
        "title": {"type": "string"},
        "description": {"type": "string"},
        "tags": {"type": "array", "items": {"type": "string"}, "maxItems": MAX_SUGGESTED_TAGS}
    });
    let mut required = vec!["title", "description", "tags"];
    if image {
        props["image_text"] = json!({"type": "string"});
        required.push("image_text");
    }
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

/// Cheap check before asking the model: stems of "remind", "напомни", "напоминание", "recuérdame", "recordatorio".
pub fn mentions_reminder(text: &str) -> bool {
    // "Напоминаем, что…" is how companies write to the user. Only such forms: speech
    // recognition also hears "напоминаем мне" for "напоминай мне".
    let mut text = text.to_lowercase();
    for form in ["напоминаем, что", "напоминаем что", "напоминаем вам", "напоминаем о", "напоминаем:"] {
        text = text.replace(form, "");
    }
    ["remind", "напомн", "напомин", "recuerd", "recuérd", "recordar", "recordator"].iter().any(|s| text.contains(s))
}

/// The model fills the fields in alphabetical order: it quotes the words first,
/// without that it invents repeats. One letter each, since every token takes time.
pub fn reminder_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "a": {"type": "string"},
            "b": {"type": "string"},
            "c": {"type": "string", "enum": ["none", "delay", "clock", "before"]},
            "d": {"type": "integer"},
            "e": {"type": "string", "enum": ["minute", "hour", "day", "week", "month"]},
            "f": {"type": "string"},
            "g": {"type": "string"},
            "h": {"type": "integer"},
            "i": {"type": "string", "enum": ["minute", "hour", "day", "week", "month"]}
        },
        "required": ["a", "b", "c"],
        "additionalProperties": false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_text_is_no_description() {
        assert!(same_words("Позвонить маме.", "позвонить  маме"));
        assert!(!same_words("Позвонить маме, код 12", "позвонить маме"));
        assert!(!same_words("", ""));
    }

    #[test]
    fn only_words_about_reminding_cost_a_request() {
        for yes in ["Напомни завтра", "поставь напоминание", "Remind me", "recuérdame", "напоминай мне", "Напоминаем мне каждые полчаса"] {
            assert!(mentions_reminder(yes), "{yes}");
        }
        for no in ["купить молоко завтра в 9", "Напоминаем об отключении воды", "Напоминаем, что офис закрыт"] {
            assert!(!mentions_reminder(no), "{no}");
        }
    }

    #[test]
    fn prompt_lists_tags_and_image_rule() {
        let p = system_prompt(CARD, &["work".into(), "дом".into()], true, "Write in Spanish.");
        assert!(p.contains("Existing tags: work, дом"));
        assert!(p.contains("\"image_text\""));
        assert!(!p.contains("{{"));
        assert!(p.contains("Write in Spanish."));
        let p = system_prompt(CARD, &[], false, "Write in English.");
        assert!(p.contains("(none yet)"));
        assert!(!p.contains("image_text"));
    }

    #[test]
    fn screenshot_comment_reaches_the_prompt() {
        assert!(image_intro(Some("оплатить до пятницы")).contains("оплатить до пятницы"));
        assert!(!image_intro(None).contains("comment"));
    }

    #[test]
    fn schema_requires_image_text_only_for_images() {
        let s = card_schema(true);
        assert!(s["required"].as_array().unwrap().iter().any(|v| v == "image_text"));
        assert_eq!(s["properties"]["tags"]["maxItems"], MAX_SUGGESTED_TAGS);
        let s = card_schema(false);
        assert!(s["properties"].get("image_text").is_none());
    }

    #[test]
    fn a_translated_card_is_asked_for_again_then_dropped() {
        let card = |title: &str| AiOutput { title: title.into(), tags: vec!["shopping".into(), "дом".into()], ..Default::default() };
        assert_eq!(check_language(card("Купить молоко"), "купить молоко", false, false), Checked::Keep(card("Купить молоко")));
        assert!(matches!(check_language(card("Buy milk"), "купить молоко", false, false), Checked::AskAgain(m) if m.contains("Russian")));
        let Checked::Keep(dropped) = check_language(card("Buy milk"), "купить молоко", false, true) else { panic!() };
        assert_eq!((dropped.title.as_str(), dropped.tags), ("", vec!["дом".to_string()]));
        // A picture with hardly any text says nothing about the language.
        let picture = AiOutput { image_text: "ОК".into(), ..card("Buy milk") };
        assert_eq!(check_language(picture.clone(), "", true, false), Checked::Keep(picture));
    }
}
