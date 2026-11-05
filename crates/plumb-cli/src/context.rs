//! What every command can draw on: the global options, and the config and index setup they
//! name, loaded on first use so that commands working on files alone need no config file.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};

use anyhow::Result;
use plumb_db::IndexPaths;
use plumb_server::Setup;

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
        let setup = Setup {
            game_dir: config.game_dir.clone(),
            user_dir: config.user_dir.clone(),
            paths: IndexPaths::new(&config.game_dir, config.user_dir.as_deref(), self.db.as_deref())?,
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
}
