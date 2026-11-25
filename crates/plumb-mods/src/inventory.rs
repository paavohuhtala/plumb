//! The packages a profile loads from its user folder, in load order.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use plumb_db::{PackageDigest, Role, scan::is_user_game_data, scan_user};

use crate::{DigestCache, Profile, digests::Digested};

/// A package the profile loads from its user folder.
#[derive(Debug, Clone)]
pub struct InstalledPackage {
    /// Full path to the file.
    pub path: PathBuf,
    /// The path under the user folder, with `/`.
    pub rel: String,
    pub file_name: String,
    /// The folder under the user folder holding the file, with `/` (`Downloads/Hair`).
    pub folder: String,
    /// The top folder under the user folder (`Downloads`, `zCEP-EXTRA`): the mod folder.
    pub mod_folder: String,
    pub size: u64,
    /// When the file was created on this machine, in seconds since 1970: when it was added.
    pub created: Option<u64>,
    /// Its place in the user load order, from 0; later wins.
    pub position: usize,
    /// `None` when the file isn't a readable package; `error` says why.
    pub digest: Option<PackageDigest>,
    pub entries: u32,
    pub error: Option<String>,
    /// The position of an earlier package with the same digest: this one is a duplicate of it.
    pub duplicate_of: Option<usize>,
}

impl InstalledPackage {
    /// The file name without `.package`.
    pub fn stem(&self) -> &str {
        let n = &self.file_name;
        if plumb_core::install::is_package_name(n) {
            &n[..n.len() - ".package".len()]
        } else {
            n
        }
    }

    /// Whether the file sits directly in its mod folder rather than a subfolder of it.
    pub fn at_mod_folder_root(&self) -> bool {
        self.folder == self.mod_folder
    }
}

/// A profile's packages in load order.
#[derive(Debug, Clone)]
pub struct Inventory {
    pub packages: Vec<InstalledPackage>,
}

impl Inventory {
    pub fn total_size(&self) -> u64 {
        self.packages.iter().map(|p| p.size).sum()
    }
}

/// Every package the profile loads from its user folder, in load order: mod folders, not the
/// game's own data the game keeps there (`Collections`, `PetBreeds`, `PetCoats`) and not saves.
/// Digests come from `cache`, which reads the packages that changed.
pub fn inventory(profile: &Profile, cache: &mut DigestCache) -> Inventory {
    let found: Vec<_> = scan_user(&profile.user_dir)
        .into_iter()
        .filter(|f| f.role == Role::Live && !is_user_game_data(&f.rel))
        .collect();
    let paths: Vec<PathBuf> = found.iter().map(|f| f.path.clone()).collect();
    let digested = cache.digest_all(&paths);
    let mut first_by_digest: HashMap<PackageDigest, usize> = HashMap::new();
    let packages = found
        .into_iter()
        .zip(digested)
        .enumerate()
        .map(|(position, (f, digested))| {
            let meta = std::fs::metadata(&f.path).ok();
            let (folder, file_name) = match f.rel.rsplit_once('/') {
                Some((folder, name)) => (folder.to_owned(), name.to_owned()),
                None => (String::new(), f.rel.clone()),
            };
            let mod_folder = folder.split('/').next().unwrap_or_default().to_owned();
            let (digest, entries, error) = match digested {
                Digested::Package { digest, entries } => (Some(digest), entries, None),
                Digested::Error(e) => (None, 0, Some(e)),
            };
            let duplicate_of = digest.and_then(|d| match first_by_digest.get(&d) {
                Some(&first) => Some(first),
                None => {
                    first_by_digest.insert(d, position);
                    None
                }
            });
            InstalledPackage {
                path: f.path,
                rel: f.rel,
                file_name,
                folder,
                mod_folder,
                size: meta.as_ref().map_or(0, |m| m.len()),
                created: meta.and_then(|m| m.created().ok()).and_then(seconds),
                position,
                digest,
                entries,
                error,
                duplicate_of,
            }
        })
        .collect();
    Inventory { packages }
}

fn seconds(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TempDir, write_package};

    #[test]
    fn the_inventory_lists_mod_folders_in_load_order_with_duplicates() {
        let dir = TempDir::new("inventory");
        let user = dir.path();
        write_package(&user.join("Downloads/b.package"), &[(1, b"b")]);
        write_package(&user.join("Downloads/A/a.package"), &[(1, b"a")]);
        write_package(&user.join("Downloads/copy of b.package"), &[(1, b"b")]);
        write_package(&user.join("zCEP-EXTRA/cep.package"), &[(2, b"cep")]);
        write_package(&user.join("Collections/c.package"), &[(3, b"c")]);
        write_package(&user.join("Neighborhoods/N001/N001_Neighborhood.package"), &[(4, b"n")]);
        let profile = Profile {
            id: crate::ProfileId("default@test".into()),
            name: "Default".into(),
            install: "test".into(),
            dev: false,
            user_dir: user.to_owned(),
        };

        let inv = inventory(&profile, &mut DigestCache::in_memory());
        let rels: Vec<&str> = inv.packages.iter().map(|p| p.rel.as_str()).collect();
        assert_eq!(
            rels,
            [
                "Downloads/A/a.package",
                "Downloads/b.package",
                "Downloads/copy of b.package",
                "zCEP-EXTRA/cep.package"
            ]
        );
        assert_eq!(inv.packages[0].folder, "Downloads/A");
        assert_eq!(inv.packages[0].mod_folder, "Downloads");
        assert!(!inv.packages[0].at_mod_folder_root());
        assert_eq!(inv.packages[1].stem(), "b");
        assert_eq!(inv.packages[2].duplicate_of, Some(1));
        assert_eq!(inv.packages[1].duplicate_of, None);
    }
}
