//! The game's languages: names for pickers, codes for requests, and which ones an install has.

use plumb_resources::str::{DEFAULT_LANGUAGE, TRANSLATED};
use simantics_asm::forms::str::{language_code, language_id};

/// The translated languages' English and native names, by ID.
const NAMES: [(u8, &str, &str); 23] = [
    (1, "English (US)", "English (US)"),
    (2, "English (UK)", "English (UK)"),
    (3, "French", "Français"),
    (4, "German", "Deutsch"),
    (5, "Italian", "Italiano"),
    (6, "Spanish", "Español"),
    (7, "Dutch", "Nederlands"),
    (8, "Danish", "Dansk"),
    (9, "Swedish", "Svenska"),
    (10, "Norwegian", "Norsk"),
    (11, "Finnish", "Suomi"),
    (12, "Hebrew", "עברית"),
    (13, "Russian", "Русский"),
    (14, "Portuguese", "Português"),
    (15, "Japanese", "日本語"),
    (16, "Polish", "Polski"),
    (17, "Simplified Chinese", "简体中文"),
    (18, "Traditional Chinese", "繁體中文"),
    (19, "Thai", "ไทย"),
    (20, "Korean", "한국어"),
    (26, "Czech", "Čeština"),
    (28, "Hungarian", "Magyar"),
    (35, "Brazilian Portuguese", "Português (Brasil)"),
];

/// A language's English and native names.
pub fn names(id: u8) -> Option<(&'static str, &'static str)> {
    NAMES.iter().find(|n| n.0 == id).map(|n| (n.1, n.2))
}

/// The ID of a translated language from its code (`fi`, `en-us`, …); US English for none.
pub fn parse(code: Option<&str>) -> anyhow::Result<u8> {
    let Some(code) = code.map(str::trim).filter(|c| !c.is_empty()) else {
        return Ok(DEFAULT_LANGUAGE);
    };
    match language_id(&code.to_lowercase()) {
        Some(id) if TRANSLATED.contains(&id) => Ok(id),
        _ => anyhow::bail!("no language {code}"),
    }
}

pub fn code(id: u8) -> String {
    language_code(id)
}

/// The ID of a language by its English name, as the registry stores the game's language
/// (`Finnish`, `English US`, `Chinese (Simplified)`).
pub fn by_name(name: &str) -> Option<u8> {
    let simple = |s: &str| {
        s.to_lowercase()
            .chars()
            .filter(char::is_ascii_alphabetic)
            .collect::<String>()
    };
    let wanted = simple(name);
    let aliases = [
        ("english", 1),
        ("englishus", 1),
        ("ukenglish", 2),
        ("englishuk", 2),
        ("chinesesimplified", 17),
        ("chinesetraditional", 18),
        ("portuguesebrazil", 35),
        ("brazilian", 35),
    ];
    aliases
        .iter()
        .find(|(a, _)| *a == wanted)
        .map(|(_, id)| *id)
        .or_else(|| NAMES.iter().find(|n| simple(n.1) == wanted).map(|n| n.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_codes_and_registry_names() {
        assert_eq!(parse(Some("fi")).unwrap(), 11);
        assert_eq!(parse(Some("pt-BR")).unwrap(), 35);
        assert_eq!(parse(None).unwrap(), 1);
        assert!(parse(Some("hi")).is_err());
        assert_eq!(code(11), "fi");
        assert_eq!(by_name("Finnish"), Some(11));
        assert_eq!(by_name("English US"), Some(1));
        assert_eq!(names(11), Some(("Finnish", "Suomi")));
    }
}
