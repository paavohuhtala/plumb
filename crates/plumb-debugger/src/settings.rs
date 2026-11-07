//! Parsing `plumb-debugger.toml`, the settings file next to the plugin ([`crate::patches::config`]
//! reads it):
//!
//! ```toml
//! control = false   # no control channel; on by default
//!
//! [patches]
//! alloc = "off"     # mimalloc is on by default
//! refpack = 1
//! memory_log = 1    # minutes between memory log lines, 0 for none
//! skip_intro = true # the intro movies, as `plumb game run` skips them
//! ```
//!
//! Each `[patches]` key is a patch variable's name without `PLUMB_PATCH_`, in lower case.

use std::collections::HashMap;

/// The file's settings.
#[derive(Debug, Default, PartialEq)]
pub struct Settings {
    /// `[patches]`, keys in lower case, every value as text (`true`, `32`, `"off"` as `off`).
    pub patches: HashMap<String, String>,
    /// `control`: whether the plugin serves the control channel.
    pub control: Option<bool>,
}

pub fn parse(text: &str) -> Result<Settings, String> {
    let table = text.parse::<toml::Table>().map_err(|e| e.to_string())?;
    let control = match table.get("control") {
        None => None,
        Some(toml::Value::Boolean(on)) => Some(*on),
        Some(other) => return Err(format!("control = {other}: expected true or false")),
    };
    let patches = match table.get("patches") {
        None => HashMap::new(),
        Some(toml::Value::Table(patches)) => patches
            .iter()
            .map(|(key, value)| {
                let value = match value {
                    toml::Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                (key.to_ascii_lowercase(), value)
            })
            .collect(),
        Some(_) => return Err("patches: expected a table".into()),
    };
    Ok(Settings { patches, control })
}

/// A yes-or-no setting's value: `1`, `true`, `on` or `yes`, or `0`, `false`, `off` or `no`.
pub fn flag(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_patches_as_text() {
        let settings =
            parse("[patches]\nalloc = \"mimalloc\"\nLoadScreen = 32\nskip_intro = true\nmemory_log = 0\n").unwrap();
        assert_eq!(settings.patches["alloc"], "mimalloc");
        assert_eq!(settings.patches["loadscreen"], "32");
        assert_eq!(settings.patches["skip_intro"], "true");
        assert_eq!(settings.patches["memory_log"], "0");
        assert_eq!(settings.control, None);
    }

    #[test]
    fn reads_control() {
        assert_eq!(parse("control = false\n").unwrap().control, Some(false));
        assert_eq!(parse("control = true\n[patches]\n").unwrap().control, Some(true));
        assert!(parse("control = \"off\"\n").is_err());
    }

    #[test]
    fn empty_and_missing_tables() {
        assert_eq!(parse("").unwrap(), Settings::default());
        assert!(parse("[other]\nx = 1\n").unwrap().patches.is_empty());
        assert!(parse("patches = 1\n").is_err());
    }

    #[test]
    fn rejects_bad_toml() {
        assert!(parse("[patches\nalloc = 1").is_err());
        assert!(parse("[patches]\nalloc = \n").is_err());
    }

    #[test]
    fn flags() {
        for on in ["1", "true", "On", " yes "] {
            assert_eq!(flag(on), Some(true), "{on}");
        }
        for off in ["0", "false", "OFF", "no"] {
            assert_eq!(flag(off), Some(false), "{off}");
        }
        assert_eq!(flag("maybe"), None);
        assert_eq!(flag(""), None);
    }
}
