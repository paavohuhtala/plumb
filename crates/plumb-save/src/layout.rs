//! Where neighbourhoods are: the user's under `Neighborhoods/` in the user-data root, and the
//! Maxis templates in each pack's `Res/UserData/Neighborhoods` and `Res/NeighborhoodTemplate`
//! (the folders the install scan gives the template role).
//!
//! A neighbourhood folder is named by its ID (`N001`) and holds `<ID>_Neighborhood.package`, a
//! package per sub-neighbourhood (`<ID>_University001.package`, …), `Characters/` with a
//! package per sim and `Lots/` with a package per lot.

use std::path::{Path, PathBuf};

use plumb_core::install::find_uc_packs;

/// Where a neighbourhood folder comes from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Origin {
    /// The user's `Neighborhoods/`.
    User,
    /// A Maxis template in the install, never editable; the pack's code.
    Template { pack: &'static str },
    /// A working copy in Plumb's data directory, by its ID.
    Copy(String),
}

/// A neighbourhood folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoodFolder {
    /// The folder's name, the neighbourhood's ID: `N001`.
    pub id: String,
    pub path: PathBuf,
    pub origin: Origin,
    /// A folder whose files take the place of the same files under `path`: a working copy's
    /// `work/` over its snapshot.
    pub overlay: Option<PathBuf>,
}

/// A neighbourhood package of a folder: the main one or a sub-neighbourhood's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoodPackage {
    /// The file stem: `N001_Neighborhood`, `N001_University001`.
    pub stem: String,
    /// The part after the ID: `None` for the main package, `University001` for a sub-hood.
    pub sub: Option<String>,
    pub path: PathBuf,
}

impl HoodPackage {
    /// The stem the neighbourhood is addressed by: `N001` for the main package, the file stem
    /// for a sub-hood.
    pub fn address_stem(&self, id: &str) -> String {
        match &self.sub {
            None => id.to_owned(),
            Some(sub) => format!("{id}_{sub}"),
        }
    }
}

const MAIN: &str = "Neighborhood";

impl HoodFolder {
    /// The folder at `path` if it holds a main neighbourhood package.
    pub fn at(path: &Path, origin: Origin) -> Option<Self> {
        let id = path.file_name()?.to_str()?.to_owned();
        path.join(format!("{id}_{MAIN}.package")).is_file().then(|| Self {
            id,
            path: path.to_owned(),
            origin,
            overlay: None,
        })
    }

    /// The file to read for `path`, a file under the folder: the overlay's copy if it has one.
    pub fn resolve(&self, path: PathBuf) -> PathBuf {
        let Some(overlay) = &self.overlay else {
            return path;
        };
        match path.strip_prefix(&self.path) {
            Ok(rel) if overlay.join(rel).is_file() => overlay.join(rel),
            _ => path,
        }
    }

    /// `<ID>_Neighborhood.package`.
    pub fn main_package(&self) -> PathBuf {
        self.resolve(self.path.join(format!("{}_{MAIN}.package", self.id)))
    }

    /// The main package, then each sub-neighbourhood's, by file name.
    pub fn packages(&self) -> Vec<HoodPackage> {
        let prefix = format!("{}_", self.id);
        let mut subs: Vec<HoodPackage> = read_dir(&self.path)
            .filter(|p| p.is_file() && has_extension(p, "package"))
            .filter_map(|path| {
                let stem = path.file_stem()?.to_str()?.to_owned();
                let sub = stem.strip_prefix(&prefix)?.to_owned();
                (sub != MAIN).then(|| HoodPackage {
                    stem,
                    sub: Some(sub),
                    path: self.resolve(path),
                })
            })
            .collect();
        subs.sort_by(|a, b| a.stem.cmp(&b.stem));
        let main = HoodPackage {
            stem: format!("{}_{MAIN}", self.id),
            sub: None,
            path: self.main_package(),
        };
        std::iter::once(main).chain(subs).collect()
    }

    /// The package of the neighbourhood `stem` addresses: `N001` for the main one,
    /// `N001_University001` for a sub-hood.
    pub fn package(&self, stem: &str) -> Option<HoodPackage> {
        self.packages().into_iter().find(|p| p.address_stem(&self.id) == stem)
    }

    pub fn characters_dir(&self) -> PathBuf {
        self.path.join("Characters")
    }

    pub fn lots_dir(&self) -> PathBuf {
        self.path.join("Lots")
    }

    /// The character files, by name.
    pub fn character_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = read_dir(&self.characters_dir())
            .filter(|p| p.is_file() && has_extension(p, "package"))
            .collect();
        files.sort();
        files.into_iter().map(|f| self.resolve(f)).collect()
    }

    /// The lot package of lot `lot`, if there is one.
    pub fn lot_package(&self, lot: u32) -> Option<PathBuf> {
        let path = self.lots_dir().join(format!("{}_Lot{lot}.package", self.id));
        path.is_file().then(|| self.resolve(path))
    }
}

fn read_dir(dir: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
}

fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// The user's neighbourhood folders under `user_dir`, the user-data root, by ID.
pub fn user_hoods(user_dir: &Path) -> Vec<HoodFolder> {
    let mut hoods: Vec<HoodFolder> = read_dir(&user_dir.join("Neighborhoods"))
        .filter(|p| p.is_dir())
        .filter_map(|p| HoodFolder::at(&p, Origin::User))
        .collect();
    hoods.sort_by(|a, b| a.id.cmp(&b.id));
    hoods
}

/// The template neighbourhood folders of the install at `game_dir`, by pack in release order,
/// then by ID.
pub fn template_hoods(game_dir: &Path) -> Vec<HoodFolder> {
    let mut hoods = Vec::new();
    for pack in find_uc_packs(game_dir) {
        let origin = Origin::Template { pack: pack.pack.code };
        let mut found: Vec<HoodFolder> = ["Res/UserData/Neighborhoods", "Res/NeighborhoodTemplate"]
            .iter()
            .flat_map(|dir| read_dir(&pack.data_dir.join(dir)))
            .filter(|p| p.is_dir())
            .filter_map(|p| HoodFolder::at(&p, origin.clone()))
            .collect();
        found.sort_by(|a, b| a.id.cmp(&b.id));
        hoods.extend(found);
    }
    hoods
}

/// The `NeighborhoodManager.package` of the user-data root `user_dir`.
pub fn manager_package(user_dir: &Path) -> PathBuf {
    user_dir.join("Neighborhoods").join("NeighborhoodManager.package")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_folders_and_packages() {
        let root = std::env::temp_dir().join(format!("plumb-save-layout-{}", std::process::id()));
        let hood = root.join("Neighborhoods/N001");
        std::fs::create_dir_all(hood.join("Characters")).unwrap();
        std::fs::create_dir_all(root.join("Neighborhoods/Empty")).unwrap();
        for f in [
            "N001_Neighborhood.package",
            "N001_University001.package",
            "N001_Neighborhood.bkp",
            "N001_Neighborhood.png",
            "Characters/N001_User00000.package",
        ] {
            std::fs::write(hood.join(f), b"").unwrap();
        }
        let hoods = user_hoods(&root);
        assert_eq!(hoods.len(), 1);
        let packages = hoods[0].packages();
        let stems: Vec<_> = packages.iter().map(|p| p.address_stem("N001")).collect();
        assert_eq!(stems, ["N001", "N001_University001"]);
        assert_eq!(
            hoods[0].package("N001_University001").unwrap().sub.as_deref(),
            Some("University001")
        );
        assert_eq!(hoods[0].character_files().len(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
