//! `.meta` sidecars, recorded next to a file: the instances `plumb build` allocates for the trees
//! of a `.sasm` or `.sima` file that don't give one, so they stay the same from build to build,
//! and for a fork, the content hash of the base copy it was made from. The format is specified
//! in `docs/formats/source-tree.md#allocated-instances` and `#inheritance`.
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
pub const SUFFIX: &str = ".meta";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Sidecar {
    /// For a fork, the content hash of the base copy it was made from: 32 hex digits.
    pub fork: Option<String>,
    /// Tree name → instance.
    pub trees: BTreeMap<String, u32>,
}

impl Sidecar {
    /// A fork's sidecar.
    pub fn fork(base: String) -> Self {
        Self {
            fork: Some(base),
            trees: BTreeMap::new(),
        }
    }

    pub fn parse(data: &[u8]) -> Result<Self> {
        let table: toml::Table = toml::from_str(std::str::from_utf8(data)?)?;
        let mut out = Self::default();
        for (key, value) in table {
            match (key.as_str(), value) {
                ("bhav", toml::Value::Table(t)) => {
                    for (name, v) in t {
                        let instance = v
                            .as_integer()
                            .and_then(|i| u32::try_from(i).ok())
                            .ok_or_else(|| anyhow!("bhav.{name:?} must be an instance"))?;
                        out.trees.insert(name, instance);
                    }
                }
                ("fork", toml::Value::Table(t)) => {
                    for (k, v) in t {
                        match (k.as_str(), v) {
                            ("base", toml::Value::String(s)) => out.fork = Some(s),
                            _ => bail!("unknown key `fork.{k}`"),
                        }
                    }
                }
                _ => bail!("unknown key `{key}`"),
            }
        }
        Ok(out)
    }

    /// Whether it records nothing, so it can be deleted.
    pub fn is_empty(&self) -> bool {
        self.fork.is_none() && self.trees.is_empty()
    }

    pub fn to_toml(&self) -> String {
        let mut o = String::from(match (&self.fork, self.trees.is_empty()) {
            (None, _) => "# Instances plumb build allocated for this file's trees. Keep this file next to it.\n",
            (Some(_), true) => "# The base copy plumb fork made this file from. Keep this file next to it.\n",
            (Some(_), false) => {
                "# The base copy plumb fork made this file from, and the instances plumb build allocated\n\
                 # for its trees. Keep this file next to it.\n"
            }
        });
        if let Some(base) = &self.fork {
            writeln!(o, "[fork]\nbase = \"{base}\"").unwrap();
        }
        if !self.trees.is_empty() {
            o.push_str("[bhav]\n");
        }
        for (name, instance) in &self.trees {
            writeln!(o, "{} = 0x{instance:04X}", toml::Value::String(name.clone())).unwrap();
        }
        o
    }
}

/// The sidecar's instance for each of a file's trees without one, by name. When exactly one
/// tree and one entry are left unmatched, the tree was renamed and keeps the entry's instance,
/// unless another tree has `taken` it since.
pub fn match_trees(names: &[String], sidecar: &Sidecar, taken: impl Fn(u32) -> bool) -> Vec<Option<u32>> {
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
pub fn lowest_free(range: RangeInclusive<u32>, used: &BTreeSet<u32>) -> Option<u32> {
    range.into_iter().find(|i| !used.contains(i))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let sidecar = Sidecar {
            trees: [("Interaction - Dance \"Fast\"".to_owned(), 0x1012)].into(),
            fork: None,
        };
        let text = sidecar.to_toml();
        assert!(
            text.ends_with("[bhav]\n'Interaction - Dance \"Fast\"' = 0x1012\n"),
            "{text}"
        );
        assert_eq!(Sidecar::parse(text.as_bytes()).unwrap(), sidecar);
        assert!(Sidecar::parse(b"uid = 1").is_err());

        let fork = Sidecar {
            fork: Some("00112233445566778899aabbccddeeff".to_owned()),
            ..sidecar.clone()
        };
        let text = fork.to_toml();
        assert!(text.contains("[fork]\nbase = \"0011"), "{text}");
        assert_eq!(Sidecar::parse(text.as_bytes()).unwrap(), fork);
        let only = Sidecar::fork("ab".to_owned());
        assert!(!only.is_empty() && !only.to_toml().contains("[bhav]"));
        assert!(Sidecar::parse(b"[fork]\nother = 1\n").is_err());
    }

    #[test]
    fn a_lone_rename_keeps_its_instance() {
        let sidecar = Sidecar {
            trees: [("A".to_owned(), 0x1001), ("B".to_owned(), 0x1002)].into(),
            fork: None,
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
