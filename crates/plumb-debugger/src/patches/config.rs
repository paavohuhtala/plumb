//! `plumb-debugger.toml` next to the plugin: settings for games started without the launcher. The
//! format is in [`crate::settings`]. A variable set in the environment takes precedence over the
//! file.

use std::sync::OnceLock;

use crate::log;
use crate::settings::{self, Settings};

const FILE: &str = "plumb-debugger.toml";
const PREFIX: &str = "PLUMB_PATCH_";

static SETTINGS: OnceLock<Settings> = OnceLock::new();

/// The file's settings, read once. Empty when there is no file or it doesn't parse.
fn file() -> &'static Settings {
    SETTINGS.get_or_init(|| {
        let Some(path) = log::plugin_dir().map(|dir| dir.join(FILE)) else {
            return Settings::default();
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Settings::default();
        };
        match settings::parse(&text) {
            Ok(settings) => {
                log::line(format_args!("{FILE}: {settings:?}"));
                settings
            }
            Err(e) => {
                log::line(format_args!("{FILE}: {e}"));
                Settings::default()
            }
        }
    })
}

/// A patch setting from the file, by its variable's name.
pub fn get(variable: &str) -> Option<String> {
    let key = variable.strip_prefix(PREFIX)?.to_ascii_lowercase();
    file().patches.get(&key).cloned()
}

/// The file's `control` setting.
pub fn control() -> Option<bool> {
    file().control
}
