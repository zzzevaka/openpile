//! The instructions for the model. The user can replace them in Settings; the JSON
//! schema is enforced whatever they say, so an edit cannot break the answers' format.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::{AiError, Result};

/// Leaves room in the 8192-token context for the note, a picture and the answer.
const MAX_CHARS: usize = 8000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PromptKind {
    Card,
    Reminder,
}

impl PromptKind {
    pub const ALL: [PromptKind; 2] = [PromptKind::Card, PromptKind::Reminder];

    pub fn default_text(self) -> &'static str {
        match self {
            PromptKind::Card => include_str!("../prompts/card.v3.md").trim_ascii(),
            PromptKind::Reminder => include_str!("../prompts/reminder.v2.md").trim_ascii(),
        }
    }
}

/// The user's own texts, in the order of `PromptKind::ALL`.
#[derive(Default)]
pub(crate) struct Prompts(Mutex<[Option<String>; 2]>);

impl Prompts {
    pub fn custom(&self, kind: PromptKind) -> Option<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())[kind as usize].clone()
    }

    pub fn text(&self, kind: PromptKind) -> String {
        self.custom(kind).unwrap_or_else(|| kind.default_text().into())
    }

    /// An empty text, or the default one, brings the default back; it then also
    /// follows the improvements of later versions.
    pub fn set(&self, kind: PromptKind, text: Option<&str>) -> Result<()> {
        let text = text.map(str::trim).filter(|t| !t.is_empty() && *t != kind.default_text());
        if text.is_some_and(|t| t.chars().count() > MAX_CHARS) {
            return Err(AiError::Code("prompt_too_long"));
        }
        self.0.lock().unwrap_or_else(|e| e.into_inner())[kind as usize] = text.map(Into::into);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_text_until_it_is_reset() {
        let p = Prompts::default();
        assert_eq!(p.text(PromptKind::Card), PromptKind::Card.default_text());
        p.set(PromptKind::Card, Some("  Mine  ")).unwrap();
        assert_eq!(p.text(PromptKind::Card), "Mine");
        assert_eq!(p.custom(PromptKind::Reminder), None);
        assert!(p.set(PromptKind::Card, Some(&"x".repeat(MAX_CHARS + 1))).is_err());
        assert_eq!(p.text(PromptKind::Card), "Mine", "a refused text changes nothing");
        for reset in [None, Some("  "), Some(PromptKind::Card.default_text())] {
            p.set(PromptKind::Card, Some("Mine")).unwrap();
            p.set(PromptKind::Card, reset).unwrap();
            assert_eq!(p.custom(PromptKind::Card), None);
        }
        for kind in PromptKind::ALL {
            assert!(kind.default_text().chars().count() < MAX_CHARS / 2);
        }
    }
}
