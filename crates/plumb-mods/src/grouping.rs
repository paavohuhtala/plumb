//! Suggested groups: packages that probably make one mod, grouped only when the player accepts
//! ([design](../../../docs/mod-manager-design.md#grouping)).

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::InstalledPackage;

/// Packages count as added together when each was created within this many seconds of the
/// previous one in the same folder. Provisional, until a survey of real Downloads folders.
const ADDED_TOGETHER_SECS: u64 = 120;
/// The shortest prefix, in letters and digits, a *Shared prefix* suggestion uses.
const MIN_PREFIX_CHARS: usize = 3;

/// Why packages are suggested as one mod.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// They share a subfolder of a mod folder (the folder, with `/`).
    SameFolder(String),
    /// They were added together to one folder and their names share this prefix.
    SharedPrefix(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub reason: Reason,
    /// Positions in the inventory, in load order.
    pub packages: Vec<usize>,
}

impl Suggestion {
    /// A name for the mod the group would make: the folder's last part, or the prefix without
    /// its separator.
    pub fn name(&self) -> String {
        match &self.reason {
            Reason::SameFolder(folder) => folder.rsplit('/').next().unwrap_or(folder).to_owned(),
            Reason::SharedPrefix(prefix) => prefix.trim_end_matches(is_separator).to_owned(),
        }
    }
}

/// Suggested groups among `packages` (an inventory, in load order), leaving out the positions in
/// `grouped` and duplicates. Each package is in at most one suggestion: packages in a subfolder
/// are suggested by folder, and packages at a mod folder's root by shared prefix.
pub fn suggest_groups(packages: &[InstalledPackage], grouped: &HashSet<usize>) -> Vec<Suggestion> {
    let free: Vec<&InstalledPackage> = packages
        .iter()
        .filter(|p| !grouped.contains(&p.position) && p.duplicate_of.is_none())
        .collect();
    let mut out = Vec::new();

    let mut by_folder: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for p in free.iter().filter(|p| !p.at_mod_folder_root()) {
        by_folder.entry(&p.folder).or_default().push(p.position);
    }
    out.extend(
        by_folder
            .into_iter()
            .filter(|(_, ps)| ps.len() >= 2)
            .map(|(folder, packages)| Suggestion {
                reason: Reason::SameFolder(folder.to_owned()),
                packages,
            }),
    );

    // Every prefix of every package, with the batches it occurs in: a prefix seen in more than
    // one batch is a creator's, which they put on everything they release.
    let roots: Vec<&InstalledPackage> = packages.iter().filter(|p| p.at_mod_folder_root()).collect();
    let batches = batches(&roots);
    let mut prefix_batches: HashMap<String, HashSet<usize>> = HashMap::new();
    for (p, &batch) in packages.iter().zip(&batch_of(packages, &batches)) {
        for prefix in prefixes(p.stem()) {
            prefix_batches.entry(prefix.to_lowercase()).or_default().insert(batch);
        }
    }
    let free_roots: HashSet<usize> = free
        .iter()
        .filter(|p| p.at_mod_folder_root())
        .map(|p| p.position)
        .collect();
    for batch in &batches {
        let members: Vec<&InstalledPackage> = batch
            .iter()
            .filter(|p| free_roots.contains(&p.position))
            .copied()
            .collect();
        let mut counts: HashMap<String, usize> = HashMap::new();
        for p in &members {
            for prefix in prefixes(p.stem()) {
                *counts.entry(prefix.to_lowercase()).or_default() += 1;
            }
        }
        // Each package takes its shortest prefix that is shared in the batch and not a creator's.
        let mut groups: BTreeMap<String, (String, Vec<usize>)> = BTreeMap::new();
        for p in &members {
            let chosen = prefixes(p.stem()).into_iter().find(|prefix| {
                let key = prefix.to_lowercase();
                counts[&key] >= 2 && prefix_batches[&key].len() == 1
            });
            if let Some(prefix) = chosen {
                let entry = groups
                    .entry(prefix.to_lowercase())
                    .or_insert_with(|| (prefix.to_owned(), Vec::new()));
                entry.1.push(p.position);
            }
        }
        out.extend(
            groups
                .into_values()
                .filter(|(_, ps)| ps.len() >= 2)
                .map(|(prefix, packages)| Suggestion {
                    reason: Reason::SharedPrefix(prefix),
                    packages,
                }),
        );
    }
    out.sort_by_key(|s| s.packages[0]);
    out
}

/// The packages at mod folder roots split into batches added together: same folder, creation
/// times in a chain of short gaps. Packages without a creation time are a batch each.
fn batches<'a>(roots: &[&'a InstalledPackage]) -> Vec<Vec<&'a InstalledPackage>> {
    let mut by_folder: BTreeMap<&str, Vec<&InstalledPackage>> = BTreeMap::new();
    for p in roots {
        by_folder.entry(&p.folder).or_default().push(p);
    }
    let mut out = Vec::new();
    for (_, mut ps) in by_folder {
        ps.sort_by_key(|p| (p.created, p.position));
        let mut current: Vec<&InstalledPackage> = Vec::new();
        for p in ps {
            let joins = match (current.last().and_then(|l| l.created), p.created) {
                (Some(last), Some(now)) => now - last <= ADDED_TOGETHER_SECS,
                _ => false,
            };
            if !joins && !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            current.push(p);
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    out
}

/// Each package's batch: its index in `batches` for packages at a root, otherwise a batch of its
/// own numbered after them.
fn batch_of(packages: &[InstalledPackage], batches: &[Vec<&InstalledPackage>]) -> Vec<usize> {
    let mut of: HashMap<usize, usize> = HashMap::new();
    for (i, batch) in batches.iter().enumerate() {
        for p in batch {
            of.insert(p.position, i);
        }
    }
    packages
        .iter()
        .enumerate()
        .map(|(i, p)| of.get(&p.position).copied().unwrap_or(batches.len() + i))
        .collect()
}

fn is_separator(c: char) -> bool {
    matches!(c, '_' | '-' | ' ' | '.')
}

/// The prefixes of a file stem ending at a separator (kept) or before a number, shortest first,
/// each with at least [`MIN_PREFIX_CHARS`] letters or digits and shorter than the stem.
fn prefixes(stem: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = stem.char_indices().collect();
    let mut out = Vec::new();
    for w in 1..chars.len() {
        let (_, prev) = chars[w - 1];
        let (at, c) = chars[w];
        let after_separator = is_separator(prev) && !is_separator(c);
        let before_number = c.is_ascii_digit() && !prev.is_ascii_digit() && !is_separator(prev);
        if after_separator || before_number {
            let prefix = &stem[..at];
            if prefix.chars().filter(|c| c.is_alphanumeric()).count() >= MIN_PREFIX_CHARS {
                out.push(prefix);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(position: usize, rel: &str, created: u64) -> InstalledPackage {
        let (folder, file_name) = rel.rsplit_once('/').unwrap();
        InstalledPackage {
            path: rel.into(),
            rel: rel.into(),
            file_name: file_name.into(),
            folder: folder.into(),
            mod_folder: folder.split('/').next().unwrap().into(),
            size: 1,
            created: Some(created),
            position,
            digest: None,
            entries: 1,
            error: None,
            duplicate_of: None,
        }
    }

    #[test]
    fn prefixes_end_at_separators_and_numbers() {
        assert_eq!(prefixes("Peggy_Hair_123"), ["Peggy_", "Peggy_Hair_"]);
        assert_eq!(prefixes("hair2 teen"), ["hair", "hair2 "]);
        assert_eq!(prefixes("ab_cd"), Vec::<&str>::new());
    }

    #[test]
    fn subfolders_are_suggested_by_folder() {
        let ps = [
            package(0, "Downloads/Set/a.package", 0),
            package(1, "Downloads/Set/b.package", 5000),
            package(2, "Downloads/Lone/c.package", 0),
        ];
        let s = suggest_groups(&ps, &HashSet::new());
        assert_eq!(
            s,
            [Suggestion {
                reason: Reason::SameFolder("Downloads/Set".into()),
                packages: vec![0, 1]
            }]
        );
        assert_eq!(s[0].name(), "Set");
        assert!(suggest_groups(&ps, &HashSet::from([0])).is_empty());
    }

    #[test]
    fn a_creators_prefix_is_skipped_for_the_longer_one() {
        let ps = [
            package(0, "Downloads/Maker_Modern_chair.package", 1000),
            package(1, "Downloads/Maker_Modern_table.package", 1010),
            package(2, "Downloads/Maker_Rustic_bed.package", 9000),
            package(3, "Downloads/Other_thing.package", 9005),
        ];
        let s = suggest_groups(&ps, &HashSet::new());
        assert_eq!(
            s,
            [Suggestion {
                reason: Reason::SharedPrefix("Maker_Modern_".into()),
                packages: vec![0, 1]
            }]
        );
        assert_eq!(s[0].name(), "Maker_Modern");
    }

    #[test]
    fn packages_added_apart_are_not_suggested() {
        let ps = [
            package(0, "Downloads/Sofa_red.package", 1000),
            package(1, "Downloads/Sofa_blue.package", 5000),
        ];
        assert!(suggest_groups(&ps, &HashSet::new()).is_empty());
    }
}
