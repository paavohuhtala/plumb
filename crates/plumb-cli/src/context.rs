//! What every command can draw on: the global options, and the config and index setup they
//! name, loaded on first use so that commands working on files alone need no config file.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use plumb_db::IndexPaths;
use plumb_server::{Setup, language};

use crate::config::Config;

pub struct Context {
    config_path: Option<PathBuf>,
    db: Option<PathBuf>,
    config: OnceCell<Config>,
    setup: OnceCell<Setup>,
}

impl Context {
    pub fn new(config_path: Option<PathBuf>, db: Option<PathBuf>) -> Self {
        Self {
            config_path,
            db,
            config: OnceCell::new(),
            setup: OnceCell::new(),
        }
    }

    pub fn config(&self) -> Result<&Config> {
        if let Some(config) = self.config.get() {
            return Ok(config);
        }
        let config = Config::load(self.config_path.as_deref())?;
        Ok(self.config.get_or_init(|| config))
    }

    /// The install and the index files the config and `--db` name.
    pub fn setup(&self) -> Result<&Setup> {
        if let Some(setup) = self.setup.get() {
            return Ok(setup);
        }
        let config = self.config()?;
        let game_language = plumb_core::install::game_language();
        let mut languages = Vec::new();
        for code in &config.languages {
            languages
                .push(language::parse(Some(code)).with_context(|| format!("languages in {}", config.path.display()))?);
        }
        languages.extend(game_language);
        let setup = Setup {
            game_dir: config.game_dir.clone(),
            user_dir: config.user_dir.clone(),
            paths: IndexPaths::new(&config.game_dir, config.user_dir.as_deref(), self.db.as_deref())?,
            game_language,
            languages,
            annotations: annotation_folders(config),
            library: library_folders(config),
            editor: config.editor.clone(),
        };
        Ok(self.setup.get_or_init(|| setup))
    }

    /// The game index file given with `--db`.
    pub fn db(&self) -> Option<&Path> {
        self.db.as_deref()
    }

    /// The daemon file of this setup's workspace.
    pub fn daemon_file(&self) -> Result<PathBuf> {
        Ok(plumb_server::daemon_path(&self.setup()?.paths.game))
    }

    /// The annotation folders of this setup.
    pub fn annotations(&self) -> Result<plumb_server::annotations::Store> {
        Ok(plumb_server::annotations::Store::new(self.setup()?.annotations.clone()))
    }

    /// The library folders of this setup.
    pub fn library(&self) -> Result<plumb_server::library::Store> {
        Ok(plumb_server::library::Store::new(self.setup()?.library.clone()))
    }
}

/// Where annotations are read from, in order: the user's folder, which edits go to, then the
/// shared set, which ships next to the executable and in a checkout is the repository's
/// `annotations` folder beside the config file. A project's folder will come first once
/// projects exist.
fn annotation_folders(config: &Config) -> Vec<PathBuf> {
    let user = config
        .annotations_dir
        .clone()
        .or_else(|| dirs::data_dir().map(|d| d.join("Plumb").join("annotations")));
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("annotations")))
        .filter(|d| d.is_dir());
    let shared = beside_exe.or_else(|| Some(config.path.parent()?.join("annotations")));
    user.into_iter().chain(shared).collect()
}

/// Where library declarations are read from: a `library` folder beside each annotation folder,
/// in the same order.
fn library_folders(config: &Config) -> Vec<PathBuf> {
    annotation_folders(config)
        .iter()
        .filter_map(|a| Some(a.parent()?.join("library")))
        .collect()
}
