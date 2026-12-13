//! Domain types and pure rules of putonstack. No SQL, no JSON from outside.

pub mod notifications;
pub mod reminder;
pub mod spoken;

use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

pub type Id = String;

/// Milliseconds since Unix epoch, UTC.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

static ZONE: std::sync::RwLock<Option<TimeZone>> = std::sync::RwLock::new(None);

/// The time zone of the user: the one named with `set_zone`, else that of the system.
pub fn zone() -> TimeZone {
    let named = ZONE.read().unwrap_or_else(|e| e.into_inner()).clone();
    named.unwrap_or_else(TimeZone::system)
}

/// For iPhones, where an app may not read what `TimeZone::system` looks at, and gets UTC.
/// `name`: "Europe/Madrid". False if there is no such zone; then nothing changes.
pub fn set_zone(name: &str) -> bool {
    let Ok(zone) = TimeZone::get(name) else { return false };
    *ZONE.write().unwrap_or_else(|e| e.into_inner()) = Some(zone);
    true
}

/// "2026-12-12 21:40" in the user's time zone.
pub fn local_time(ms: i64) -> String {
    let at = jiff::Timestamp::from_millisecond(ms).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    zone().to_datetime(at).strftime("%Y-%m-%d %H:%M").to_string()
}

pub fn new_id() -> Id {
    uuid::Uuid::now_v7().to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttachmentKind {
    Image,
    Audio,
    /// What the user wrote, once the text of the note is another one. Not stored as an
    /// attachment of its own: it is there as long as the two differ.
    Original,
}

impl AttachmentKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            AttachmentKind::Image => "image",
            AttachmentKind::Audio => "audio",
            AttachmentKind::Original => "original",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "image" => Some(Self::Image),
            "audio" => Some(Self::Audio),
            "original" => Some(Self::Original),
            _ => None,
        }
    }
}

/// Where a note is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    /// What is to be dealt with.
    #[default]
    Stack,
    /// Kept for good, out of the way of the stack.
    Permanent,
    /// Done with. It does not remind.
    Archive,
}

impl Place {
    pub fn as_str(&self) -> &'static str {
        match self {
            Place::Stack => "stack",
            Place::Permanent => "permanent",
            Place::Archive => "archive",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        [Self::Stack, Self::Permanent, Self::Archive].into_iter().find(|p| p.as_str() == s)
    }
}

/// Something that belongs to a note beside its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: Id,
    pub kind: AttachmentKind,
    pub path: Option<String>,
    /// Read in the picture, heard in the recording, or the original text. None: not yet.
    pub text: Option<String>,
    /// What was heard is part of the note's own text already: it was dictated into it.
    #[serde(default)]
    pub in_text: bool,
}

/// The user's own words: what was written, and what was said in recordings.
pub fn own_words(text: Option<&str>, attachments: &[Attachment]) -> String {
    let said = attachments.iter().filter(|a| a.kind == AttachmentKind::Audio && !a.in_text).filter_map(|a| a.text.as_deref());
    text.into_iter().chain(said).map(str::trim).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// Equal apart from case, punctuation and spacing.
pub fn same_words(a: &str, b: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
    };
    !a.trim().is_empty() && words(a) == words(b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Pending,
    Running,
    Completed,
    Failed,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobStatus::Pending => "pending",
            JobStatus::Running => "running",
            JobStatus::Completed => "completed",
            JobStatus::Failed => "failed",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// What the model returned for one job, after validation.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiOutput {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    /// Text recognized in a screenshot (for search).
    #[serde(default)]
    pub image_text: String,
}

pub const TITLE_MAX: usize = 120;
pub const DESCRIPTION_MAX: usize = 1000;
/// Letters and digits.
const MIN_PICTURE_TEXT: usize = 12;
/// Max AI-suggested tags per card (also the JSON schema's maxItems).
pub const MAX_SUGGESTED_TAGS: usize = 4;

impl AiOutput {
    /// Validate and trim model output: lengths, empty tags, duplicates.
    pub fn normalized(mut self) -> Self {
        self.title = capitalized(&truncate_chars(self.title.trim(), TITLE_MAX));
        self.description = truncate_chars(self.description.trim(), DESCRIPTION_MAX);
        let mut seen = std::collections::HashSet::new();
        self.tags = self
            .tags
            .into_iter()
            .filter_map(|t| {
                let key = normalize_tag(&t).ok()?;
                seen.insert(key).then(|| clean_display_name(&t))
            })
            .take(MAX_SUGGESTED_TAGS)
            .collect();
        self
    }
}

/// Upper-case first letter, unless the word has capitals of its own ("iPhone").
fn capitalized(s: &str) -> String {
    let first_word = s.split_whitespace().next().unwrap_or_default();
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if first_word.chars().all(char::is_lowercase) => c.to_uppercase().chain(chars).collect(),
        _ => s.to_string(),
    }
}

pub fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum TagError {
    #[error("tag name is empty")]
    Empty,
    #[error("tag name is longer than 40 characters")]
    TooLong,
}

pub const TAG_MAX: usize = 40;

/// Display form: trim, collapse whitespace, strip leading '#', NFC.
pub fn clean_display_name(raw: &str) -> String {
    let nfc: String = raw.nfc().collect();
    let collapsed = nfc.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.trim_start_matches('#').trim().to_string()
}

/// Normalized key of a tag: NFC, trimmed, collapsed whitespace, no leading '#',
/// Unicode case folding (works for Cyrillic, unlike SQLite lower()).
pub fn normalize_tag(raw: &str) -> Result<String, TagError> {
    let display = clean_display_name(raw);
    if display.is_empty() {
        return Err(TagError::Empty);
    }
    if display.chars().count() > TAG_MAX {
        return Err(TagError::TooLong);
    }
    let folded = caseless::default_case_fold_str(&display);
    Ok(folded.nfc().collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldSource {
    User,
    Ai,
    Placeholder,
}

/// Card field resolution: user edit → AI result → placeholder. AI never overrides user.
pub fn resolve_field(
    user: Option<&str>,
    ai: Option<&str>,
    placeholder: impl FnOnce() -> String,
) -> (String, FieldSource) {
    if let Some(u) = user {
        return (u.to_string(), FieldSource::User);
    }
    if let Some(a) = ai.filter(|a| !a.trim().is_empty()) {
        return (a.to_string(), FieldSource::Ai);
    }
    (placeholder(), FieldSource::Placeholder)
}

/// Title before the AI is ready, or without it: the start of the user's words, or empty.
/// The UI shows its own localized label for an empty one.
pub fn placeholder_title(words: &str) -> String {
    truncate_chars(&words.split_whitespace().collect::<Vec<_>>().join(" "), 60)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tag {
    pub id: Id,
    pub name: String,
}

/// A card as the UI sees it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemView {
    pub id: Id,
    pub created_at: i64,
    pub title: String,
    pub title_source: FieldSource,
    /// The main text: the user's edit, the AI's version, or the user's own words as they came
    /// (`Placeholder`). In the last two cases and if they differ, the words are an attachment.
    pub text: String,
    pub text_source: FieldSource,
    /// The text for a list: empty if it only says what the title says.
    pub preview: String,
    pub attachments: Vec<Attachment>,
    pub place: Place,
    pub tags: Vec<Tag>,
    /// AI-suggested tags not yet assigned (display names).
    pub suggested_tags: Vec<String>,
    pub job_status: JobStatus,
    pub job_error: Option<String>,
    pub reminder: Option<reminder::Reminder>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: Id,
    pub item_id: Id,
    pub attempts: i64,
    /// What the user wrote.
    pub text: Option<String>,
    pub attachments: Vec<Attachment>,
}

impl Job {
    pub fn of_kind(&self, kind: AttachmentKind) -> impl Iterator<Item = &Attachment> {
        self.attachments.iter().filter(move |a| a.kind == kind)
    }

    pub fn own_words(&self) -> String {
        own_words(self.text.as_deref(), &self.attachments)
    }

    /// What was read in the pictures, if it is enough to say something about them. The model
    /// does not see the pictures: asked about one with a word or two, it makes up the rest.
    pub fn picture_text(&self) -> String {
        let texts = self.of_kind(AttachmentKind::Image).filter_map(|a| a.text.as_deref()).filter(|t| !t.is_empty());
        let text = texts.collect::<Vec<_>>().join("\n\n");
        if text.chars().filter(|c| c.is_alphanumeric()).count() < MIN_PICTURE_TEXT { String::new() } else { text }
    }

    /// Runs of one job, the first included, for failures that may pass.
    const MAX_ATTEMPTS: i64 = 3;

    /// It has had all its runs and none has ended, not even with an error: the program was
    /// ended each time, on a phone probably for the memory that the model takes.
    pub fn is_stuck(&self) -> bool {
        self.attempts >= Self::MAX_ATTEMPTS
    }

    /// Whether it may run again after this run. `attempts` was incremented on claim.
    pub fn can_retry(&self) -> bool {
        self.attempts + 1 < Self::MAX_ATTEMPTS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_normalization_cyrillic_and_case() {
        assert_eq!(normalize_tag("Дизайн").unwrap(), normalize_tag("дизайн").unwrap());
        assert_eq!(normalize_tag("ДИЗАЙН").unwrap(), "дизайн");
        assert_eq!(normalize_tag("  #Design  ").unwrap(), "design");
        assert_eq!(normalize_tag("a   b").unwrap(), "a b");
        assert_eq!(normalize_tag("#").unwrap_err(), TagError::Empty);
        assert_eq!(normalize_tag(&"x".repeat(41)).unwrap_err(), TagError::TooLong);
    }

    #[test]
    fn user_field_wins_over_ai() {
        let (v, s) = resolve_field(Some("mine"), Some("ai"), || "ph".into());
        assert_eq!((v.as_str(), s), ("mine", FieldSource::User));
        let (v, s) = resolve_field(None, Some("ai"), || "ph".into());
        assert_eq!((v.as_str(), s), ("ai", FieldSource::Ai));
        let (v, s) = resolve_field(None, Some("  "), || "ph".into());
        assert_eq!((v.as_str(), s), ("ph", FieldSource::Placeholder));
    }

    #[test]
    fn enums_roundtrip_through_strings() {
        for k in [AttachmentKind::Image, AttachmentKind::Audio, AttachmentKind::Original] {
            assert_eq!(AttachmentKind::parse(k.as_str()), Some(k));
        }
        for s in [
            JobStatus::Pending,
            JobStatus::Running,
            JobStatus::Completed,
            JobStatus::Failed,
        ] {
            assert_eq!(JobStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(AttachmentKind::parse("video"), None);
        assert_eq!(JobStatus::parse(""), None);
    }

    #[test]
    fn placeholder_titles() {
        assert_eq!(placeholder_title("  a\n b "), "a b");
        assert_eq!(placeholder_title("   "), "");
        assert_eq!(placeholder_title(&"я".repeat(100)).chars().count(), 60);
    }

    #[test]
    fn words_come_from_the_text_and_the_recordings() {
        let audio = |text: &str, in_text| Attachment { id: "a".into(), kind: AttachmentKind::Audio, path: None, text: Some(text.into()), in_text };
        let image = Attachment { kind: AttachmentKind::Image, ..audio("in the picture", false) };
        assert_eq!(own_words(Some(" look "), &[audio("call Tom", false), image.clone()]), "look\n\ncall Tom");
        assert_eq!(own_words(Some("look, call Tom"), &[audio("call Tom", true)]), "look, call Tom", "dictated into the text");
        assert_eq!(own_words(None, &[image]), "");
    }

    #[test]
    fn same_words_ignores_punctuation() {
        assert!(same_words("Позвонить маме.", "позвонить  маме"));
        assert!(!same_words("Позвонить маме, код 12", "позвонить маме"));
        assert!(!same_words("", ""));
    }

    #[test]
    fn titles_start_with_a_capital() {
        assert_eq!(capitalized("убрать в комнате"), "Убрать в комнате");
        assert_eq!(capitalized("iPhone не заряжается"), "iPhone не заряжается");
        assert_eq!(capitalized("2 билета"), "2 билета");
        assert_eq!(capitalized(""), "");
    }

    #[test]
    fn ai_output_truncates_and_caps_tags() {
        let o = AiOutput {
            title: "t".repeat(500),
            description: "d".repeat(5000),
            tags: (0..10).map(|i| format!("tag{i}")).collect(),
            image_text: String::new(),
        }
        .normalized();
        assert_eq!(o.title.chars().count(), TITLE_MAX);
        assert_eq!(o.description.chars().count(), DESCRIPTION_MAX);
        assert_eq!(o.tags.len(), MAX_SUGGESTED_TAGS);
    }

    #[test]
    fn tag_normalization_nfc() {
        // "й" as decomposed (и + combining breve) equals precomposed.
        assert_eq!(normalize_tag("и\u{0306}").unwrap(), normalize_tag("й").unwrap());
        assert_eq!(clean_display_name("  ##  Мой   тег "), "Мой тег");
    }

    #[test]
    fn ai_output_normalized_dedupes_tags() {
        let o = AiOutput {
            title: "  T ".into(),
            description: "d".into(),
            tags: vec!["Rust".into(), "#rust".into(), "".into(), "Дизайн".into()],
            image_text: String::new(),
        }
        .normalized();
        assert_eq!(o.title, "T");
        assert_eq!(o.tags, vec!["Rust".to_string(), "Дизайн".to_string()]);
    }
}
