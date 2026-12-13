//! Light or dark appearance: the "theme" setting. It is applied to the whole app,
//! so the pages (`prefers-color-scheme`), title bars and system controls all follow.

use putonstack_storage::Storage;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

const THEME_KEY: &str = "theme";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

pub fn stored(storage: &Storage) -> Theme {
    match storage.get_setting(THEME_KEY).ok().flatten().as_deref() {
        Some("light") => Theme::Light,
        Some("dark") => Theme::Dark,
        _ => Theme::System,
    }
}

pub fn store(storage: &Storage, theme: Theme) -> putonstack_storage::Result<()> {
    storage.set_setting(THEME_KEY, theme.as_str())
}

pub fn apply(app: &AppHandle, theme: Theme) {
    app.set_theme(match theme {
        Theme::System => None, // follows macOS, also when it changes later
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_system_until_chosen() {
        let d = tempfile::tempdir().unwrap();
        let s = Storage::open(&d.path().join("db.sqlite")).unwrap();
        assert_eq!(stored(&s), Theme::System);
        for theme in [Theme::Dark, Theme::Light, Theme::System] {
            store(&s, theme).unwrap();
            assert_eq!(stored(&s), theme);
        }
    }
}
