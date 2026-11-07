//! What every command can draw on: the global options, and the config and index setup they
//! name, loaded on first use so that commands working on files alone need no config file.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use plumb_db::IndexPaths;
use plumb_server::{Setup, language};

use crate::config::Config;
use crate::paths;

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
        if let Some(db) = &self.db {
            self.check_output(db)?;
        }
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
            saves_dir: Some(saves_folder(config)),
        };
        Ok(self.setup.get_or_init(|| setup))
    }

    /// The neighbourhoods and working copies of this setup.
    pub fn saves(&self) -> Result<plumb_server::saves::Saves> {
        let config = self.config()?;
        Ok(plumb_server::saves::Saves::new(
            &config.game_dir,
            config.user_dir.as_deref(),
            Some(&saves_folder(config)),
        ))
    }

    /// The game index file given with `--db`.
    pub fn db(&self) -> Option<&Path> {
        self.db.as_deref()
    }

    /// The daemon file of this setup's workspace.
    pub fn daemon_file(&self) -> Result<PathBuf> {
        Ok(plumb_server::daemon_path(&self.setup()?.paths.game))
    }

    /// Refuses a path to write or delete that lies in the user's game folder in Documents, which
    /// Plumb only reads: the config's `user_dir`, and any `EA Games\The Sims 2…` folder in the
    /// system's Documents folder, so the rule holds without a config too.
    pub fn check_output(&self, path: &Path) -> Result<()> {
        let mut folders: Vec<PathBuf> = self
            .config()
            .ok()
            .and_then(|c| c.user_dir.clone())
            .into_iter()
            .collect();
        folders.extend(dirs::document_dir().map_or_else(Vec::new, |d| game_user_folders(&d)));
        paths::refuse_inside(path, &folders)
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

/// The game's user folders in a Documents folder: `EA Games\The Sims 2…`, one per edition.
fn game_user_folders(documents: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(documents.join("EA Games")) else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().to_lowercase().starts_with("the sims 2"))
        .map(|e| e.path())
        .collect()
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

/// Where working copies of neighbourhoods are kept: `saves_dir`, or `saves` in Plumb's data
/// directory.
fn saves_folder(config: &Config) -> PathBuf {
    config
        .saves_dir
        .clone()
        .or_else(|| dirs::data_dir().map(|d| d.join("Plumb").join("saves")))
        .unwrap_or_else(|| config.local_dir("saves"))
}

/// Where library declarations are read from: a `library` folder beside each annotation folder,
/// in the same order.
fn library_folders(config: &Config) -> Vec<PathBuf> {
    annotation_folders(config)
        .iter()
        .filter_map(|a| Some(a.parent()?.join("library")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `check_output` refuses the config's `user_dir` and anything in it however the path is
    /// spelled, and an explicit index file there.
    #[test]
    fn check_output_refuses_the_user_folder() {
        let dir = std::env::temp_dir().join(format!("plumb-check-output-{}", std::process::id()));
        let user = dir.join("Documents/EA Games/The Sims 2 Ultimate Collection");
        std::fs::create_dir_all(user.join("Downloads")).unwrap();
        let config = dir.join("plumb.local.toml");
        let text = format!("game_dir = '{}'\nuser_dir = '{}'\n", dir.display(), user.display());
        std::fs::write(&config, text).unwrap();
        let cx = Context::new(Some(config.clone()), None);

        assert!(cx.check_output(&user).is_err());
        assert!(cx.check_output(&user.join("Downloads/ts2test-x.package")).is_err());
        assert!(cx.check_output(&user.join("Neighborhoods/N001/new")).is_err());
        let around = dir.join("out/../Documents/EA Games/The Sims 2 Ultimate Collection/x");
        assert!(cx.check_output(&around).is_err());
        if cfg!(windows) {
            let shouted = PathBuf::from(user.to_string_lossy().to_uppercase()).join("Downloads");
            assert!(cx.check_output(&shouted).is_err());
        }
        assert!(cx.check_output(&dir.join("out/x.package")).is_ok());
        assert!(cx.check_output(&user.join("../../other")).is_ok());

        let cx = Context::new(Some(config), Some(user.join("game.db")));
        let Err(error) = cx.setup() else {
            panic!("an index file in the user folder")
        };
        assert!(format!("{error:#}").contains("only reads"), "{error:#}");

        assert_eq!(game_user_folders(&dir.join("Documents")), vec![user.clone()]);
        assert!(game_user_folders(&dir.join("missing")).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
