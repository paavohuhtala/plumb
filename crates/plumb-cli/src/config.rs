use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use plumb_core::install::find_uc_packs;

/// Machine-specific settings, read from `plumb.local.toml` (gitignored) unless `--config` or
/// `PLUMB_CONFIG` names another file.
#[derive(Debug, serde::Deserialize)]
pub struct Config {
    /// Game install root (the folder containing the pack folders).
    pub game_dir: PathBuf,
    /// The user's Sims 2 documents folder (containing `Downloads`).
    pub user_dir: Option<PathBuf>,
    /// Languages to make strings searchable in besides US English and the game's language,
    /// by code (`fi`, `de`, …).
    #[serde(default)]
    pub languages: Vec<String>,
    /// Where annotations are written without an active project (default: `annotations` in
    /// Plumb's data directory).
    pub annotations_dir: Option<PathBuf>,
    /// Where working copies of neighbourhoods are kept (default: `saves` in Plumb's data
    /// directory). Never inside `user_dir`.
    pub saves_dir: Option<PathBuf>,
    /// The command line the IDE opens files with, `{path}` and `{line}` replaced, e.g.
    /// `code --goto {path}:{line}` (default: the system's handler).
    pub editor: Option<String>,
    /// The file this was read from.
    #[serde(skip)]
    pub path: PathBuf,
}

impl Config {
    pub fn load(explicit: Option<&Path>) -> Result<Self> {
        let path = explicit
            .map(Path::to_path_buf)
            .or_else(|| std::env::var_os("PLUMB_CONFIG").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("plumb.local.toml"));
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading config {} (see plumb.example.toml)", path.display()))?;
        let mut config: Self = toml::from_str(&text).with_context(|| format!("parsing config {}", path.display()))?;
        config.path = std::path::absolute(&path)?;
        Ok(config)
    }

    /// `docs/local/<name>` next to the config file: the default output folder of reports, so
    /// they land in the same place from any working directory.
    pub fn local_dir(&self, name: &str) -> PathBuf {
        let base = self.path.parent().unwrap_or(Path::new("."));
        base.join("docs/local").join(name)
    }

    pub fn downloads_dir(&self) -> Option<PathBuf> {
        self.user_dir.as_ref().map(|d| d.join("Downloads"))
    }

    /// The newest pack's `objects.package`, the only copy the game reads (R3).
    pub fn objects_package(&self) -> Result<PathBuf> {
        let pack = find_uc_packs(&self.game_dir)
            .into_iter()
            .rev()
            .map(|p| p.data_dir.join("Res/Objects/objects.package"))
            .find(|p| p.is_file());
        pack.context("no objects.package found under the game folder")
    }
}
