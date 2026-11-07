//! Where an install's indexes are kept.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use crate::Index;

/// The game index, one per install in the user cache directory unless named explicitly, and the
/// user-content index next to it, one per user folder.
#[derive(Debug, Clone)]
pub struct IndexPaths {
    pub game: PathBuf,
    pub user: Option<PathBuf>,
}

impl IndexPaths {
    pub fn new(game_dir: &Path, user_dir: Option<&Path>, explicit: Option<&Path>) -> Result<Self> {
        let game = match explicit {
            Some(path) => path.to_owned(),
            None => {
                let cache = dirs::cache_dir().context("no user cache directory")?;
                cache.join("plumb").join(format!("game-{:06x}.db", folder_id(game_dir)))
            }
        };
        let user = user_dir.map(|dir| game.with_file_name(format!("user-{:06x}.db", folder_id(dir))));
        Ok(Self { game, user })
    }

    /// The user-content index with the game's attached beneath it, or the game's alone, open
    /// to read.
    pub fn open(&self) -> Result<Index> {
        match &self.user {
            Some(user) if user.exists() => {
                let mut index = Index::open(user)?;
                index.attach_game(&self.game)?;
                Ok(index)
            }
            _ => Index::open(&self.game),
        }
    }
}

/// A short id of a folder, the same however its path is spelled.
fn folder_id(dir: &Path) -> u32 {
    let dir = dir.to_string_lossy().to_ascii_lowercase().replace('\\', "/");
    plumb_core::hash::crc24(dir.trim_end_matches('/').as_bytes())
}
