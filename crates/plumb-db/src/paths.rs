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

#[cfg(test)]
mod tests {
    use plumb_core::TypeId;

    use super::*;
    use crate::query::Layer;
    use crate::testing::{key, live, package, scratch};
    use crate::{IndexNeedsRebuild, scan};

    #[test]
    fn folders_name_their_indexes_however_spelled() {
        let a = IndexPaths::new(Path::new("G:/Games/TS2"), Some(Path::new("C:/Docs/EA Games")), None).unwrap();
        let b = IndexPaths::new(Path::new(r"g:\games\ts2\"), Some(Path::new(r"c:\docs\ea games")), None).unwrap();
        assert_eq!((&a.game, &a.user), (&b.game, &b.user));
        let other = IndexPaths::new(Path::new("G:/Games/TS2 Copy"), None, None).unwrap();
        assert_ne!(a.game, other.game);
        assert_eq!(other.user, None);

        let explicit = Path::new("/scratch/game.db");
        let c = IndexPaths::new(
            Path::new("G:/Games/TS2"),
            Some(Path::new("C:/Docs/EA Games")),
            Some(explicit),
        )
        .unwrap();
        assert_eq!(c.game, explicit);
        let user = c.user.unwrap();
        assert_eq!(
            user.parent(),
            explicit.parent(),
            "the user index sits beside the game's"
        );
        assert_eq!(user.file_name(), a.user.unwrap().file_name());
    }

    /// Opening reads the game index alone until the user index exists, and both after.
    #[test]
    fn open_attaches_the_user_index_once_it_exists() {
        let dir = scratch("paths");
        let paths = IndexPaths {
            game: dir.join("game.db"),
            user: Some(dir.join("user.db")),
        };
        let e = paths.open().err().unwrap();
        assert_eq!(e.downcast::<IndexNeedsRebuild>().unwrap().path, paths.game);

        let (base, fix) = (dir.join("base.package"), dir.join("fix.package"));
        package(&base, &[(key(TypeId::OBJD, 0x7F00_0001, 1), b"one".to_vec())]);
        package(&fix, &[(key(TypeId::OBJD, 0x7F00_0001, 2), b"two".to_vec())]);
        let mut game = Index::open_writer(&paths.game).unwrap();
        game.update(&[live(&base, "Base", 0)]).unwrap();
        let layers = |index: &Index| -> Vec<Layer> { index.packages().unwrap().iter().map(|p| p.layer).collect() };
        assert_eq!(layers(&paths.open().unwrap()), [Layer::Game]);

        let mut user = Index::open_writer(paths.user.as_ref().unwrap()).unwrap();
        user.attach_game(&paths.game).unwrap();
        user.update(&[live(&fix, scan::USER_PACK, 0)]).unwrap();
        let reader = paths.open().unwrap();
        assert_eq!(layers(&reader), [Layer::Game, Layer::User]);
        assert_eq!(reader.live_of_type(TypeId::OBJD).unwrap().len(), 2);
        drop((game, user, reader));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
