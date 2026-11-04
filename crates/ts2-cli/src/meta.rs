//! `.meta` sidecars: the instances `plumb build` allocates for the trees of a `.sasm` file that
//! don't give one, recorded next to the file so they stay the same from build to build. The
//! format is specified in `docs/formats/source-tree.md#allocated-instances`.
//!
//! ```toml
//! # Instances plumb build allocated for this file's trees. Keep this file next to it.
//! [bhav]
//! "Interaction - Dance" = 0x1012
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::ops::RangeInclusive;

use anyhow::{Result, anyhow, bail};

/// A sidecar's file name is its file's with this appended.
pub(crate) const SUFFIX: &str = ".meta";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Sidecar {
    /// Tree name → instance.
    pub trees: BTreeMap<String, u32>,
}

impl Sidecar {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let table: toml::Table = toml::from_str(std::str::from_utf8(data)?)?;
        let mut trees = BTreeMap::new();
        for (key, value) in table {
            let (true, toml::Value::Table(t)) = (key == "bhav", value) else {
                bail!("unknown key `{key}`");
            };
            for (name, v) in t {
                let instance = v
                    .as_integer()
                    .and_then(|i| u32::try_from(i).ok())
                    .ok_or_else(|| anyhow!("bhav.{name:?} must be an instance"))?;
                trees.insert(name, instance);
            }
        }
        Ok(Self { trees })
    }

    pub fn to_toml(&self) -> String {
        let mut o =
            String::from("# Instances plumb build allocated for this file's trees. Keep this file next to it.\n[bhav]\n");
        for (name, instance) in &self.trees {
            writeln!(o, "{} = 0x{instance:04X}", toml::Value::String(name.clone())).unwrap();
        }
        o
    }
}

/// The sidecar's instance for each of a file's trees without one, by name. When exactly one
/// tree and one entry are left unmatched, the tree was renamed and keeps the entry's instance,
/// unless another tree has `taken` it since.
pub(crate) fn match_trees(names: &[String], sidecar: &Sidecar, taken: impl Fn(u32) -> bool) -> Vec<Option<u32>> {
    let mut out: Vec<_> = names.iter().map(|n| sidecar.trees.get(n).copied()).collect();
    let unmatched: Vec<u32> = sidecar
        .trees
        .iter()
        .filter(|&(n, &i)| !names.contains(n) && !taken(i))
        .map(|(_, &i)| i)
        .collect();
    let missing: Vec<usize> = (0..names.len()).filter(|&i| out[i].is_none()).collect();
    if let ([i], [instance]) = (missing.as_slice(), unmatched.as_slice()) {
        out[*i] = Some(*instance);
    }
    out
}

/// The lowest instance in `range` that isn't `used`.
pub(crate) fn lowest_free(range: RangeInclusive<u32>, used: &BTreeSet<u32>) -> Option<u32> {
    range.into_iter().find(|i| !used.contains(i))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let sidecar = Sidecar {
            trees: [("Interaction - Dance \"Fast\"".to_owned(), 0x1012)].into(),
        };
        let text = sidecar.to_toml();
        assert!(
            text.ends_with("[bhav]\n'Interaction - Dance \"Fast\"' = 0x1012\n"),
            "{text}"
        );
        assert_eq!(Sidecar::parse(text.as_bytes()).unwrap(), sidecar);
        assert!(Sidecar::parse(b"uid = 1").is_err());
    }

    #[test]
    fn a_lone_rename_keeps_its_instance() {
        let sidecar = Sidecar {
            trees: [("A".to_owned(), 0x1001), ("B".to_owned(), 0x1002)].into(),
        };
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let free = |_| false;
        assert_eq!(
            match_trees(&names(&["A", "C"]), &sidecar, free),
            [Some(0x1001), Some(0x1002)]
        );
        assert_eq!(match_trees(&names(&["C", "D"]), &sidecar, free), [None, None]);
        assert_eq!(
            match_trees(&names(&["B", "C", "D"]), &sidecar, free),
            [Some(0x1002), None, None]
        );
        // B's header now gives 0x1002 itself.
        assert_eq!(
            match_trees(&names(&["A", "C"]), &sidecar, |i| i == 0x1002),
            [Some(0x1001), None]
        );
    }

    #[test]
    fn lowest_free_skips_used() {
        let used = [0x1000, 0x1001, 0x1003].into();
        assert_eq!(lowest_free(0x1000..=0x1FFF, &used), Some(0x1002));
        assert_eq!(lowest_free(0x1000..=0x1001, &used), None);
    }
}
