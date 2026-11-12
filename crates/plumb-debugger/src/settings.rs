//! The plugin's settings: `plumb-debugger.toml` next to the plugin, each setting overridden by an
//! environment variable ([`crate::config`] reads both once).
//!
//! ```toml
//! [automation]
//! control = false     # PLUMB_GAME_CONTROL: the control channel; on by default
//! skip_intro = true   # PLUMB_GAME_SKIP_INTRO: the intro movies
//! skip_notice = true  # PLUMB_GAME_SKIP_NOTICE: the notice about packs without a sub-neighbourhood
//!
//! [patches]
//! alloc = "off"       # PLUMB_PATCH_ALLOC: mimalloc, on by default
//! refpack = "verify"  # PLUMB_PATCH_REFPACK: off, on or verify
//! loadscreen = 32     # PLUMB_PATCH_LOADSCREEN: the loading screens' speed-up, 0 or 2 to 1000
//! memory_log = 1      # PLUMB_PATCH_MEMORY_LOG: minutes between memory log lines, 0 for none
//!
//! [debugger]
//! errors = false      # PLUMB_DEBUG_ERRORS: snapshots of VM errors, on by default
//! history = 256       # PLUMB_DEBUG_HISTORY: nodes of history per thread, 0 for none
//! ```
//!
//! A setting's variable is `PLUMB_GAME_<KEY>` for `[automation]`, `PLUMB_PATCH_<KEY>` for
//! `[patches]` and `PLUMB_DEBUG_<KEY>` for `[debugger]`. `[automation]` also has `profile` and `profile_functions`, which `plumb game run`
//! sets for a load profile. A value that doesn't parse leaves the setting at its default.

use std::fmt;

pub const FILE: &str = "plumb-debugger.toml";

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub automation: Automation,
    pub patches: Patches,
    pub debugger: Debugger,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Automation {
    /// Whether the plugin serves the control channel.
    pub control: bool,
    pub skip_intro: bool,
    pub skip_notice: bool,
    /// The load profile.
    pub profile: bool,
    /// Functions to time, `<hex address>[=name],…`.
    pub profile_functions: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Patches {
    pub alloc: bool,
    pub refpack: RefPack,
    /// The loading screens' speed-up factor; 0 is off.
    pub loadscreen: u32,
    /// Minutes between memory log lines; 0 is off.
    pub memory_log: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Debugger {
    /// Whether a VM error keeps a snapshot of its thread. Free until one is thrown.
    pub errors: bool,
    /// Nodes of history kept per thread, a power of two up to [`MAX_HISTORY`]; 0 is off.
    pub history: u32,
}

/// The most history entries per thread.
pub const MAX_HISTORY: u32 = 4096;

/// A requested history length as the length the plugin keeps: 0, or the next power of two.
pub fn round_history(entries: u32) -> u32 {
    if entries == 0 { 0 } else { entries.next_power_of_two() }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefPack {
    Off,
    On,
    /// Both decoders on every stream, compared.
    Verify,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            automation: Automation {
                control: true,
                skip_intro: false,
                skip_notice: false,
                profile: false,
                profile_functions: String::new(),
            },
            patches: Patches {
                alloc: true,
                refpack: RefPack::Off,
                loadscreen: 0,
                memory_log: 0,
            },
            debugger: Debugger {
                errors: true,
                history: 0,
            },
        }
    }
}

const AUTOMATION: &str = "automation";
const PATCHES: &str = "patches";
const DEBUGGER: &str = "debugger";

struct Setting {
    table: &'static str,
    key: &'static str,
    apply: fn(&mut Settings, &str) -> Result<(), String>,
}

const SETTINGS: &[Setting] = &[
    Setting {
        table: AUTOMATION,
        key: "control",
        apply: |s, v| flag(v).map(|on| s.automation.control = on),
    },
    Setting {
        table: AUTOMATION,
        key: "skip_intro",
        apply: |s, v| flag(v).map(|on| s.automation.skip_intro = on),
    },
    Setting {
        table: AUTOMATION,
        key: "skip_notice",
        apply: |s, v| flag(v).map(|on| s.automation.skip_notice = on),
    },
    Setting {
        table: AUTOMATION,
        key: "profile",
        apply: |s, v| flag(v).map(|on| s.automation.profile = on),
    },
    Setting {
        table: AUTOMATION,
        key: "profile_functions",
        apply: |s, v| {
            s.automation.profile_functions = v.to_owned();
            Ok(())
        },
    },
    Setting {
        table: PATCHES,
        key: "alloc",
        apply: |s, v| {
            s.patches.alloc = match v.to_ascii_lowercase().as_str() {
                "mimalloc" => true,
                other => flag(other).map_err(|_| "expected mimalloc or off".to_owned())?,
            };
            Ok(())
        },
    },
    Setting {
        table: PATCHES,
        key: "refpack",
        apply: |s, v| {
            s.patches.refpack = match v.to_ascii_lowercase().as_str() {
                "verify" => RefPack::Verify,
                other => match flag(other) {
                    Ok(true) => RefPack::On,
                    Ok(false) => RefPack::Off,
                    Err(_) => return Err("expected on, off or verify".into()),
                },
            };
            Ok(())
        },
    },
    Setting {
        table: PATCHES,
        key: "loadscreen",
        apply: |s, v| {
            s.patches.loadscreen = v
                .parse::<u32>()
                .ok()
                .filter(|f| *f == 0 || (2..=1000).contains(f))
                .ok_or("expected 0, or 2 to 1000")?;
            Ok(())
        },
    },
    Setting {
        table: PATCHES,
        key: "memory_log",
        apply: |s, v| {
            s.patches.memory_log = v.parse::<u32>().map_err(|_| "expected minutes")?;
            Ok(())
        },
    },
    Setting {
        table: DEBUGGER,
        key: "errors",
        apply: |s, v| flag(v).map(|on| s.debugger.errors = on),
    },
    Setting {
        table: DEBUGGER,
        key: "history",
        apply: |s, v| {
            let entries = v
                .parse::<u32>()
                .ok()
                .filter(|n| *n <= MAX_HISTORY)
                .ok_or_else(|| format!("expected 0 to {MAX_HISTORY}"))?;
            s.debugger.history = round_history(entries);
            Ok(())
        },
    },
];

/// A setting's environment variable.
pub fn variable(table: &str, key: &str) -> String {
    let prefix = match table {
        PATCHES => "PLUMB_PATCH_",
        DEBUGGER => "PLUMB_DEBUG_",
        _ => "PLUMB_GAME_",
    };
    format!("{prefix}{}", key.to_ascii_uppercase())
}

/// A problem with the file or a value, for the log.
#[derive(Debug, PartialEq)]
pub struct Problem(pub String);

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The settings from the file's text, if there is a file, and the environment.
pub fn resolve(file: Option<&str>, env: impl Fn(&str) -> Option<String>) -> (Settings, Vec<Problem>) {
    let mut problems = Vec::new();
    let table = match file.map(str::parse::<toml::Table>) {
        None => toml::Table::new(),
        Some(Ok(table)) => table,
        Some(Err(e)) => {
            problems.push(Problem(format!("{FILE}: {}", e.message())));
            toml::Table::new()
        }
    };
    for (name, value) in &table {
        let known = SETTINGS.iter().any(|s| s.table == name);
        match value {
            toml::Value::Table(keys) if known => {
                for key in keys.keys() {
                    if !SETTINGS.iter().any(|s| s.table == name && s.key == key) {
                        problems.push(Problem(format!("{name}.{key}: not a setting")));
                    }
                }
            }
            _ if known => problems.push(Problem(format!("{name}: expected a table"))),
            _ => problems.push(Problem(format!("{name}: not a setting"))),
        }
    }

    let mut settings = Settings::default();
    for setting in SETTINGS {
        let variable = variable(setting.table, setting.key);
        let from_env = env(&variable).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let (value, source) = match from_env {
            Some(v) => (v, variable),
            None => {
                let Some(value) = table
                    .get(setting.table)
                    .and_then(toml::Value::as_table)
                    .and_then(|t| t.get(setting.key))
                else {
                    continue;
                };
                let source = format!("{}.{}", setting.table, setting.key);
                match value {
                    toml::Value::String(s) => (s.trim().to_owned(), source),
                    toml::Value::Boolean(_) | toml::Value::Integer(_) => (value.to_string(), source),
                    other => {
                        problems.push(Problem(format!(
                            "{source} = {other}: expected text, a number or a boolean"
                        )));
                        continue;
                    }
                }
            }
        };
        if let Err(e) = (setting.apply)(&mut settings, &value) {
            problems.push(Problem(format!("{source} = {value}: {e}")));
        }
    }
    (settings, problems)
}

/// A yes-or-no value: `1`, `true`, `on` or `yes`, or `0`, `false`, `off` or `no`.
fn flag(value: &str) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Ok(true),
        "0" | "false" | "off" | "no" => Ok(false),
        _ => Err("expected true or false".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(text: &str) -> (Settings, Vec<Problem>) {
        resolve(Some(text), |_| None)
    }

    #[test]
    fn defaults() {
        let (settings, problems) = resolve(None, |_| None);
        assert_eq!(settings, Settings::default());
        assert!(problems.is_empty());
        assert!(settings.automation.control);
        assert!(settings.patches.alloc);
        assert_eq!(settings.patches.refpack, RefPack::Off);
    }

    #[test]
    fn reads_the_file() {
        let (settings, problems) = file(
            "[automation]\ncontrol = false\nskip_intro = true\n\
             [patches]\nalloc = \"mimalloc\"\nloadscreen = 32\nmemory_log = 1\nrefpack = \"verify\"\n",
        );
        assert!(problems.is_empty(), "{problems:?}");
        assert!(!settings.automation.control);
        assert!(settings.automation.skip_intro);
        assert!(!settings.automation.skip_notice);
        assert!(settings.patches.alloc);
        assert_eq!(settings.patches.loadscreen, 32);
        assert_eq!(settings.patches.memory_log, 1);
        assert_eq!(settings.patches.refpack, RefPack::Verify);
    }

    #[test]
    fn the_environment_overrides_the_file() {
        let env = |name: &str| match name {
            "PLUMB_GAME_CONTROL" => Some("1".to_owned()),
            "PLUMB_PATCH_ALLOC" => Some("off".to_owned()),
            "PLUMB_PATCH_LOADSCREEN" => Some("  ".to_owned()),
            _ => None,
        };
        let (settings, problems) = resolve(Some("[automation]\ncontrol = false\n[patches]\nloadscreen = 8\n"), env);
        assert!(problems.is_empty(), "{problems:?}");
        assert!(settings.automation.control);
        assert!(!settings.patches.alloc);
        // An empty variable counts as unset.
        assert_eq!(settings.patches.loadscreen, 8);
    }

    #[test]
    fn variables() {
        assert_eq!(variable("automation", "skip_intro"), "PLUMB_GAME_SKIP_INTRO");
        assert_eq!(variable("patches", "memory_log"), "PLUMB_PATCH_MEMORY_LOG");
        assert_eq!(variable("debugger", "history"), "PLUMB_DEBUG_HISTORY");
        for setting in SETTINGS {
            assert!([AUTOMATION, PATCHES, DEBUGGER].contains(&setting.table));
        }
    }

    #[test]
    fn bad_values_keep_the_default() {
        let (settings, problems) =
            file("[automation]\ncontrol = \"maybe\"\n[patches]\nalloc = 2\nloadscreen = 1\nrefpack = [1]\n");
        assert_eq!(settings, Settings::default());
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert!(problems[0].0.starts_with("automation.control = maybe"));
    }

    #[test]
    fn unknown_keys_and_tables() {
        let (_, problems) = file("control = false\n[patches]\nskip_intro = true\n[other]\nx = 1\n");
        let mut problems: Vec<_> = problems.into_iter().map(|p| p.0).collect();
        problems.sort();
        assert_eq!(
            problems,
            [
                "control: not a setting",
                "other: not a setting",
                "patches.skip_intro: not a setting"
            ]
        );
        let (_, problems) = file("patches = 1\n");
        assert_eq!(problems, [Problem("patches: expected a table".into())]);
    }

    #[test]
    fn bad_toml() {
        let (settings, problems) = file("[patches\nalloc = 1");
        assert_eq!(settings, Settings::default());
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn debugger_settings_default_to_snapshots_without_history() {
        let (settings, problems) = resolve(None, |_| None);
        assert!(problems.is_empty());
        assert!(settings.debugger.errors);
        assert_eq!(settings.debugger.history, 0);
        // The play settings file predates them and still resolves to the defaults.
        let (settings, problems) = file(
            "[patches]
alloc = \"mimalloc\"
memory_log = 1
[automation]
skip_intro = true
",
        );
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(settings.debugger, Settings::default().debugger);
    }

    #[test]
    fn history_is_rounded_to_a_power_of_two() {
        let history = |text: &str| {
            file(&format!(
                "[debugger]
history = {text}
"
            ))
        };
        for (given, kept) in [
            ("0", 0),
            ("1", 1),
            ("100", 128),
            ("256", 256),
            ("257", 512),
            ("4096", 4096),
        ] {
            let (settings, problems) = history(given);
            assert!(problems.is_empty(), "{given}: {problems:?}");
            assert_eq!(settings.debugger.history, kept, "{given}");
        }
        for bad in ["4097", "-1", "\"many\""] {
            let (settings, problems) = history(bad);
            assert_eq!(problems.len(), 1, "{bad}");
            assert_eq!(settings.debugger.history, 0);
        }
        let env = |name: &str| (name == "PLUMB_DEBUG_HISTORY").then(|| "200".to_owned());
        assert_eq!(
            resolve(
                Some(
                    "[debugger]
history = 8
"
                ),
                env
            )
            .0
            .debugger
            .history,
            256
        );
    }

    #[test]
    fn errors_can_be_turned_off() {
        let (settings, problems) = file(
            "[debugger]
errors = false
",
        );
        assert!(problems.is_empty());
        assert!(!settings.debugger.errors);
        let env = |name: &str| (name == "PLUMB_DEBUG_ERRORS").then(|| "1".to_owned());
        assert!(
            resolve(
                Some(
                    "[debugger]
errors = false
"
                ),
                env
            )
            .0
            .debugger
            .errors
        );
    }

    #[test]
    fn flags() {
        for on in ["1", "true", "On", " yes "] {
            assert_eq!(flag(on), Ok(true), "{on}");
        }
        for off in ["0", "false", "OFF", "no"] {
            assert_eq!(flag(off), Ok(false), "{off}");
        }
        assert!(flag("maybe").is_err());
        assert!(flag("").is_err());
    }
}
