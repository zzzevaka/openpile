//! UI language: the "language" setting ("system", "en", "ru", "es"); "system"
//! follows the macOS preferred language and falls back to English.

use putonstack_storage::Storage;
use serde::Serialize;

pub const LANG_KEY: &str = "language";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    En,
    Ru,
    Es,
}

impl Lang {
    pub fn parse(code: &str) -> Option<Self> {
        match code.to_ascii_lowercase().split(['-', '_']).next()? {
            "en" => Some(Self::En),
            "ru" => Some(Self::Ru),
            "es" => Some(Self::Es),
            _ => None,
        }
    }

    pub fn system() -> Self {
        sys_locale::get_locales().find_map(|l| Self::parse(&l)).unwrap_or(Self::En)
    }

    /// Language name for the model prompt.
    pub fn english_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Ru => "Russian",
            Self::Es => "Spanish",
        }
    }

    pub fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Ru,
            2 => Self::Es,
            _ => Self::En,
        }
    }
}

/// Stored setting: "system" or a language code.
pub fn setting(storage: &Storage) -> String {
    storage.get_setting(LANG_KEY).ok().flatten().unwrap_or_else(|| "system".into())
}

pub fn resolve(setting: &str) -> Lang {
    Lang::parse(setting).unwrap_or_else(Lang::system)
}

/// Name of the profile that exists from the start.
pub fn first_profile_name(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "Personal",
        Lang::Ru => "Личный",
        Lang::Es => "Personal",
    }
}

pub struct TrayText {
    pub show: &'static str,
    pub add: &'static str,
    pub shot: &'static str,
    pub record: &'static str,
    pub stop: &'static str,
    pub queue: &'static str,
    pub profile: &'static str,
    pub settings: &'static str,
    pub quit: &'static str,
}

pub fn tray_text(lang: Lang) -> TrayText {
    match lang {
        Lang::En => TrayText {
            show: "Show Stack",
            add: "Add Text",
            shot: "Capture Screenshot",
            record: "Record Audio",
            stop: "Stop Recording",
            queue: "Queued: {n}",
            profile: "Profile: {name}",
            settings: "Settings…",
            quit: "Quit Put On Stack",
        },
        Lang::Ru => TrayText {
            show: "Открыть Stack",
            add: "Добавить текст",
            shot: "Сделать скриншот",
            record: "Записать голос",
            stop: "Остановить запись",
            queue: "В очереди: {n}",
            profile: "Профиль: {name}",
            settings: "Настройки…",
            quit: "Выйти из Put On Stack",
        },
        Lang::Es => TrayText {
            show: "Mostrar Stack",
            add: "Añadir texto",
            shot: "Hacer captura",
            record: "Grabar audio",
            stop: "Detener grabación",
            queue: "En cola: {n}",
            profile: "Perfil: {name}",
            settings: "Ajustes…",
            quit: "Salir de Put On Stack",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tags_and_falls_back() {
        assert_eq!(Lang::parse("ru-RU"), Some(Lang::Ru));
        assert_eq!(Lang::parse("es_419"), Some(Lang::Es));
        assert_eq!(Lang::parse("EN"), Some(Lang::En));
        assert_eq!(Lang::parse("de-DE"), None);
        assert_eq!(resolve("es"), Lang::Es);
        for l in [Lang::En, Lang::Ru, Lang::Es] {
            assert_eq!(Lang::from_u8(l.to_u8()), l);
        }
    }
}
