//! `plumb-debugger.toml` next to the plugin: patch settings for games started without the launcher.
//!
//! ```toml
//! [patches]
//! alloc = "off"     # mimalloc is on by default
//! refpack = 1
//! memory_log = 1    # minutes between memory log lines, 0 for none
//! skip_intro = true # the intro movies, as `plumb game run` skips them
//! ```
//!
//! Each key is a patch variable's name without `PLUMB_PATCH_`, in lower case. A variable set in
//! the environment takes precedence over the file.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::log;

const FILE: &str = "plumb-debugger.toml";
const PREFIX: &str = "PLUMB_PATCH_";

static SETTINGS: OnceLock<HashMap<String, String>> = OnceLock::new();

/// The file's `[patches]` table, read once. Empty when there is no file.
fn settings() -> &'static HashMap<String, String> {
    SETTINGS.get_or_init(|| {
        let Some(path) = log::plugin_dir().map(|dir| dir.join(FILE)) else {
            return HashMap::new();
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return HashMap::new();
        };
        let table = match text.parse::<toml::Table>() {
            Ok(table) => table,
            Err(e) => {
                log::line(format_args!("{FILE}: {e}"));
                return HashMap::new();
            }
        };
        let Some(patches) = table.get("patches").and_then(toml::Value::as_table) else {
            return HashMap::new();
        };
        let settings: HashMap<String, String> = patches
            .iter()
            .map(|(key, value)| {
                let value = match value {
                    toml::Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                (key.to_ascii_lowercase(), value)
            })
            .collect();
        log::line(format_args!("{FILE}: {settings:?}"));
        settings
    })
}

/// A patch setting from the file, by its variable's name.
pub fn get(variable: &str) -> Option<String> {
    let key = variable.strip_prefix(PREFIX)?.to_ascii_lowercase();
    settings().get(&key).cloned()
}
