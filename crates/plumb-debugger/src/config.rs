//! The plugin's settings ([`crate::settings`]), read once from `plumb-debugger.toml` next to the
//! plugin and the environment.

use std::sync::OnceLock;

use crate::log;
use crate::settings::{self, Settings};

static SETTINGS: OnceLock<Settings> = OnceLock::new();

pub fn get() -> &'static Settings {
    SETTINGS.get_or_init(|| {
        let text = log::plugin_dir().and_then(|dir| std::fs::read_to_string(dir.join(settings::FILE)).ok());
        let (settings, problems) = settings::resolve(text.as_deref(), |name| std::env::var(name).ok());
        for problem in problems {
            log::line(format_args!("settings: {problem}"));
        }
        log::line(format_args!("settings: {settings:?}"));
        settings
    })
}
