//! The language of a note. The card is to be in it, whatever the app's own is.

use whatlang::Lang;

/// What to tell the model. Short notes are often too short to be sure of anything
/// but the script; then no language is named.
pub fn rule(text: &str) -> String {
    match detect(text) {
        Some(name) => rule_for(name),
        None => "Write title, description and tags in the language of the note, do not translate it.".into(),
    }
}

/// The same for a language that is known.
pub fn rule_for(name: &str) -> String {
    format!("The note is in {name}: write title, description and tags in {name}.")
}

/// English name of the language, if it is clear.
fn detect(text: &str) -> Option<&'static str> {
    let found = whatlang::detect(text).filter(|i| i.is_reliable()).map(|i| i.lang());
    match (found, script(text)?) {
        // Of two or three words it cannot tell the Slavic languages apart, the letters can.
        (_, Script::Cyrillic) if text.chars().any(|c| "іїєґўјљњћђџѓќѕ".contains(c.to_lowercase().next().unwrap_or(c))) => None,
        (None, Script::Cyrillic) => Some("Russian"),
        (lang, _) => lang.map(|l| if l == Lang::Cmn { "Chinese" } else { l.eng_name() }),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Cyrillic,
    Other,
}

/// The script of most letters. Names and terms in another one do not change it.
fn script(text: &str) -> Option<Script> {
    let mut counts = [0usize; 3];
    for c in text.chars().filter(|c| c.is_alphabetic()) {
        counts[match c {
            '\u{0041}'..='\u{024F}' => 0,
            '\u{0400}'..='\u{052F}' => 1,
            _ => 2,
        }] += 1;
    }
    let most = (0..3).max_by_key(|i| counts[*i]).filter(|i| counts[*i] > 0)?;
    Some([Script::Latin, Script::Cyrillic, Script::Other][most])
}

pub fn is_cyrillic(text: &str) -> bool {
    script(text) == Some(Script::Cyrillic)
}

/// False if the text has been translated into a language of another script. A text
/// that mixes scripts itself proves nothing, and neither does one without letters.
pub fn same_script(source: &str, text: &str) -> bool {
    let (Some(a), Some(b)) = (script(source), script(text)) else { return true };
    a == b || is_mixed(source)
}

/// Whether a tag is in a script that has nothing to do with the note: Qwen slips into
/// Chinese now and then. Latin is at home everywhere, as in "grafana".
pub fn is_stray(source: &str, tag: &str) -> bool {
    script(tag) == Some(Script::Other) && script(source) != Some(Script::Other)
}

fn is_mixed(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let latin = text.chars().filter(|c| matches!(c, '\u{0041}'..='\u{024F}') && c.is_alphabetic()).count();
    (letters / 4..=letters - letters / 4).contains(&latin) && latin > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_language_only_when_clear() {
        assert_eq!(detect("купить молоко"), Some("Russian"));
        assert_eq!(detect("Отправить отчёт Ане до пятницы, она просила добавить цифры"), Some("Russian"));
        assert_eq!(detect("Check why the deploy failed on staging yesterday, the logs are in Grafana"), Some("English"));
        let spanish = "La reunión con el equipo fue muy bien y hemos acordado que el contrato llegará el martes que viene";
        assert_eq!(detect(spanish), Some("Spanish"));
        assert_eq!(detect("Що робити з документами для банку, її треба підписати"), None, "not Russian");
        assert_eq!(detect("4471"), None);
        assert!(rule("buy milk").contains("do not translate") || rule("buy milk").contains("English"), "{}", rule("buy milk"));
    }

    #[test]
    fn notices_a_translation() {
        assert!(!same_script("купить молоко", "Buy milk"));
        assert!(!same_script("buy milk", "Купить молоко"));
        assert!(same_script("проверить CDC миграцию", "Проверить миграцию CDC"));
        assert!(same_script("Deploy build на staging", "Deploy build"), "mixed itself");
        assert!(same_script("купить молоко", ""));
        assert!(is_stray("убрать в комнате", "家务") && !is_stray("логи в Grafana", "grafana") && !is_stray("打扫房间", "家务"));
        assert!(same_script("4471", "Code 4471"));
    }
}
