//! A profile's mods: the player's groups, and every other package as a mod of its own.

use std::collections::{HashMap, HashSet};

use crate::{Inventory, PackageDigest, Suggestion, state::ProfileState, suggest_groups};

#[derive(Debug, Clone)]
pub struct Mod {
    pub name: String,
    /// Inventory positions, in load order.
    pub packages: Vec<usize>,
    /// Its record in [`ProfileState::mods`], for a mod the player grouped.
    pub record: Option<usize>,
    /// A package of it was added since the first scan and not yet reviewed.
    pub new: bool,
    pub size: u64,
    /// The folder of its first package under the user folder.
    pub folder: String,
}

/// The mods of a profile and the groups suggested among its one-package mods.
#[derive(Debug, Clone)]
pub struct ModList {
    pub mods: Vec<Mod>,
    pub suggestions: Vec<Suggestion>,
}

impl ModList {
    pub fn new_count(&self) -> usize {
        self.mods.iter().filter(|m| m.new).count()
    }
}

/// The mods in `inventory`, with `state`'s groups. Mods are in the load order of their first
/// package; the UI sorts them as it likes.
pub fn mod_list(inventory: &Inventory, state: &ProfileState) -> ModList {
    let record_of: HashMap<&str, usize> = state
        .mods
        .iter()
        .enumerate()
        .flat_map(|(i, m)| m.packages.iter().map(move |p| (p.as_str(), i)))
        .collect();
    let hex: Vec<Option<String>> = inventory
        .packages
        .iter()
        .map(|p| p.digest.map(PackageDigest::to_hex))
        .collect();
    let is_new = |i: usize| hex[i].as_ref().is_some_and(|h| state.new.contains(h));

    let mut grouped: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut mods = Vec::new();
    for (i, p) in inventory.packages.iter().enumerate() {
        match hex[i].as_deref().and_then(|h| record_of.get(h)) {
            Some(&record) => grouped.entry(record).or_default().push(i),
            None => mods.push(Mod {
                name: p.stem().to_owned(),
                packages: vec![i],
                record: None,
                new: is_new(i),
                size: p.size,
                folder: p.folder.clone(),
            }),
        }
    }
    for (record, packages) in grouped {
        let first = &inventory.packages[packages[0]];
        mods.push(Mod {
            name: state.mods[record].name.clone(),
            new: packages.iter().any(|&i| is_new(i)),
            size: packages.iter().map(|&i| inventory.packages[i].size).sum(),
            folder: first.folder.clone(),
            packages,
            record: Some(record),
        });
    }
    mods.sort_by_key(|m| m.packages[0]);

    let in_groups: HashSet<usize> = mods
        .iter()
        .filter(|m| m.record.is_some())
        .flat_map(|m| m.packages.iter().copied())
        .collect();
    let suggestions = suggest_groups(&inventory.packages, &in_groups)
        .into_iter()
        .filter(|s| {
            let digests: Vec<PackageDigest> = s
                .packages
                .iter()
                .filter_map(|&i| inventory.packages[i].digest)
                .collect();
            !state.dismissed.contains(&ProfileState::suggestion_key(&digests))
        })
        .collect();
    ModList { mods, suggestions }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DigestCache, Profile, ProfileId, inventory,
        testing::{TempDir, write_package},
    };

    #[test]
    fn grouped_packages_make_one_mod_and_the_rest_one_each() {
        let dir = TempDir::new("mods");
        let user = dir.path();
        write_package(&user.join("Downloads/a.package"), &[(1, b"a")]);
        write_package(&user.join("Downloads/b.package"), &[(1, b"b")]);
        write_package(&user.join("Downloads/c.package"), &[(1, b"c")]);
        write_package(&user.join("Downloads/Set/x.package"), &[(1, b"x")]);
        write_package(&user.join("Downloads/Set/y.package"), &[(1, b"y")]);
        let profile = Profile {
            id: ProfileId("default@test".into()),
            name: "Default".into(),
            install: "test".into(),
            dev: false,
            user_dir: user.to_owned(),
        };
        let inv = inventory(&profile, &mut DigestCache::in_memory());
        let mut state = ProfileState::default();
        state.see(inv.packages.iter().filter_map(|p| p.digest));

        let list = mod_list(&inv, &state);
        assert_eq!(list.mods.len(), 5);
        assert_eq!(list.suggestions.len(), 1, "the Set folder");
        assert_eq!(list.new_count(), 0);

        let digest = |name: &str| {
            inv.packages
                .iter()
                .find(|p| p.file_name == name)
                .unwrap()
                .digest
                .unwrap()
        };
        state.group("A and C", &[digest("a.package"), digest("c.package")]);
        let set: Vec<_> = list.suggestions[0]
            .packages
            .iter()
            .map(|&i| inv.packages[i].digest.unwrap())
            .collect();
        state.dismissed.insert(ProfileState::suggestion_key(&set));

        let list = mod_list(&inv, &state);
        let names: Vec<&str> = list.mods.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["A and C", "b", "x", "y"]);
        assert_eq!(list.mods[0].packages.len(), 2);
        assert!(list.suggestions.is_empty());
    }
}
