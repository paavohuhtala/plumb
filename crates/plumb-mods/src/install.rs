//! Installs: game folders on this machine, each with its packs and default user folder.

use std::path::{Path, PathBuf};

use plumb_core::install::{InstalledPack, find_uc_packs};

/// The launcher the game is started through when present; it passes switches on to the game.
const LAUNCHER: &str = "Sims2RPC.exe";
/// The final engine's executable, in the newest pack's `TSBin`.
const GAME: &str = "Sims2EP9.exe";

/// A game folder with its packs and default user folder.
#[derive(Debug, Clone)]
pub struct Install {
    /// Short and stable, for profile ids: derived from the game folder's name.
    pub id: String,
    /// The game folder's name, for people.
    pub name: String,
    pub game_dir: PathBuf,
    /// The default user folder (`Documents\EA Games\…`), which holds `Downloads`.
    pub user_dir: PathBuf,
    pub packs: Vec<InstalledPack>,
}

impl Install {
    pub fn new(game_dir: &Path, user_dir: &Path) -> Self {
        let folder = game_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| game_dir.display().to_string());
        let packs = find_uc_packs(game_dir);
        // Packs in the Ultimate Collection's layout name the edition; otherwise the folder does.
        let name = if packs.is_empty() {
            folder.clone()
        } else {
            "The Sims 2 Ultimate Collection".into()
        };
        Self {
            id: slug(&folder),
            name,
            game_dir: game_dir.to_owned(),
            user_dir: user_dir.to_owned(),
            packs,
        }
    }

    /// The install the game's installer registered, with the Ultimate Collection's user folder
    /// in Documents. `None` when no game is registered or its folder has no packs.
    pub fn detect() -> Option<Self> {
        let game_dir = plumb_core::install::registered_game_dir()?;
        let user_dir = dirs::document_dir()?
            .join("EA Games")
            .join("The Sims 2 Ultimate Collection");
        let install = Self::new(&game_dir, &user_dir);
        (!install.packs.is_empty()).then_some(install)
    }

    /// What starts the game: the newest pack's `Sims2RPC.exe` when present, else its game
    /// executable. `None` when the install has neither.
    pub fn executable(&self) -> Option<PathBuf> {
        let bins = || {
            self.packs
                .iter()
                .rev()
                .filter_map(|p| p.data_dir.parent().map(|d| d.join("TSBin")))
        };
        [LAUNCHER, GAME]
            .iter()
            .find_map(|exe| bins().map(|bin| bin.join(exe)).find(|p| p.is_file()))
    }
}

/// Lower-case ASCII letters and digits, runs of anything else as one `-`.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() { "game".into() } else { out.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_slugs_of_the_folder_name() {
        assert_eq!(slug("The Sims 2 Ultimate Collection"), "the-sims-2-ultimate-collection");
        assert_eq!(slug("  Sims² (Legacy)! "), "sims-legacy");
        assert_eq!(slug("???"), "game");
    }
}
