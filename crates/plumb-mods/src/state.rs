//! What the launcher keeps about a profile: the mods the player grouped, the packages seen so
//! far, and dismissed suggestions. One `profile.toml` per profile, packages named by digest so
//! the records survive renames and moves.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::{PackageDigest, ProfileId};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProfileState {
    /// Mods of several packages, made by the player.
    #[serde(default, rename = "mod")]
    pub mods: Vec<ModRecord>,
    /// Every package digest seen in the profile; a package not in it is new.
    #[serde(default)]
    pub known: BTreeSet<String>,
    /// Packages added since the first scan that the player hasn't edited or marked as reviewed.
    #[serde(default)]
    pub new: BTreeSet<String>,
    /// Suggestions dismissed, each as its packages' digests sorted and joined with `+`.
    #[serde(default)]
    pub dismissed: BTreeSet<String>,
    /// The file this was read from.
    #[serde(skip)]
    pub file: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModRecord {
    pub name: String,
    /// Package digests, as hex.
    pub packages: Vec<String>,
}

impl ProfileState {
    /// Where the launcher keeps its files: `~/Plumb/Launcher`.
    pub fn launcher_dir() -> Result<PathBuf> {
        Ok(dirs::home_dir()
            .context("no home folder")?
            .join("Plumb")
            .join("Launcher"))
    }

    /// The state of `profile` under the launcher's folder.
    pub fn load(profile: &ProfileId) -> Result<Self> {
        let file = Self::launcher_dir()?
            .join("profiles")
            .join(profile.0.replace(['/', '\\', ':'], "_"))
            .join("profile.toml");
        Self::load_from(&file)
    }

    /// The state in `file`; empty when the file doesn't exist yet.
    pub fn load_from(file: &Path) -> Result<Self> {
        let mut state: Self = match std::fs::read_to_string(file) {
            Ok(text) => toml::from_str(&text).with_context(|| format!("reading {}", file.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
        };
        state.file = file.to_owned();
        Ok(state)
    }

    pub fn save(&self) -> Result<()> {
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = self.file.with_extension("toml.tmp");
        std::fs::write(&temp, toml::to_string(self)?)?;
        std::fs::rename(&temp, &self.file).with_context(|| format!("writing {}", self.file.display()))
    }

    /// Whether this is the profile's first scan: nothing has been seen yet.
    pub fn is_first_scan(&self) -> bool {
        self.known.is_empty()
    }

    /// Records the digests as seen; those not seen before are new, except at the first scan.
    /// Whether anything changed.
    pub fn see(&mut self, digests: impl IntoIterator<Item = PackageDigest>) -> bool {
        let first = self.is_first_scan();
        let mut changed = false;
        for hex in digests.into_iter().map(|d| d.to_hex()) {
            if self.known.insert(hex.clone()) {
                changed = true;
                if !first {
                    self.new.insert(hex);
                }
            }
        }
        changed
    }

    /// Takes the packages out of *New*.
    pub fn mark_reviewed<'a>(&mut self, digests: impl IntoIterator<Item = &'a PackageDigest>) {
        for d in digests {
            self.new.remove(&d.to_hex());
        }
    }

    /// Makes the packages one mod, taking them out of any mod they were in and out of *New*.
    /// A mod left with no packages is removed.
    pub fn group(&mut self, name: &str, digests: &[PackageDigest]) {
        let hex: BTreeSet<String> = digests.iter().map(|d| d.to_hex()).collect();
        for record in &mut self.mods {
            record.packages.retain(|p| !hex.contains(p));
        }
        self.mods.retain(|m| !m.packages.is_empty());
        self.mods.push(ModRecord {
            name: name.to_owned(),
            packages: hex.into_iter().collect(),
        });
        self.mark_reviewed(digests);
    }

    /// Renames a mod, making a record for a one-package mod.
    pub fn rename(&mut self, record: Option<usize>, digests: &[PackageDigest], name: &str) {
        match record.and_then(|r| self.mods.get_mut(r)) {
            Some(m) => m.name = name.to_owned(),
            None => self.group(name, digests),
        }
        self.mark_reviewed(digests);
    }

    /// Turns a mod back into one-package mods.
    pub fn ungroup(&mut self, record: usize) {
        if record < self.mods.len() {
            self.mods.remove(record);
        }
    }

    /// The key a dismissed suggestion is kept under.
    pub fn suggestion_key(digests: &[PackageDigest]) -> String {
        let mut hex: Vec<String> = digests.iter().map(|d| d.to_hex()).collect();
        hex.sort();
        hex.join("+")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn state_round_trips_through_its_file() {
        let dir = TempDir::new("state");
        let file = dir.path().join("p/profile.toml");
        let mut state = ProfileState::load_from(&file).unwrap();
        assert!(state.is_first_scan());
        state.mods.push(ModRecord {
            name: "Modern set".into(),
            packages: vec!["00".repeat(16)],
        });
        assert!(state.see([PackageDigest([1; 16])]));
        assert!(!state.see([PackageDigest([1; 16])]));
        assert!(state.new.is_empty(), "nothing is new at the first scan");
        assert!(state.see([PackageDigest([2; 16])]));
        assert_eq!(state.new.len(), 1);
        state.save().unwrap();

        let back = ProfileState::load_from(&file).unwrap();
        assert_eq!(back.mods, state.mods);
        assert_eq!(back.known, state.known);
        assert_eq!(back.new, state.new);
    }

    #[test]
    fn grouping_moves_packages_between_mods() {
        let d = |n| PackageDigest([n; 16]);
        let mut state = ProfileState::default();
        state.see([d(9)]);
        state.see([d(1), d(2), d(3)]);
        state.group("A", &[d(1), d(2)]);
        state.group("B", &[d(2), d(3)]);
        assert_eq!(state.mods.len(), 2, "A keeps one package");
        assert_eq!(state.mods[0].packages, [d(1).to_hex()]);
        assert_eq!(state.mods[1].name, "B");
        assert_eq!(state.new.len(), 0);
        state.group("C", &[d(1)]);
        assert_eq!(state.mods.len(), 2, "A is left empty and removed");
        state.ungroup(0);
        assert_eq!(state.mods[0].name, "C");
    }
}
