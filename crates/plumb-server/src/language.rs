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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_codes() {
        assert_eq!(parse(Some("fi")).unwrap(), 11);
        assert_eq!(parse(Some("pt-BR")).unwrap(), 35);
        assert_eq!(parse(None).unwrap(), 1);
        assert!(parse(Some("hi")).is_err());
        assert_eq!(code(11), "fi");
        assert_eq!(names(11), Some(("Finnish", "Suomi")));
    }
}
