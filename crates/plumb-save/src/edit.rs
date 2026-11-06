//! A working copy's edits: `edits.toml`, a list of field operations, each naming its target by
//! address, the field by its path and the value it replaces
//! ([save-editing.md](../../../docs/save-editing.md#edits)):
//!
//! ```toml
//! [[edit]]
//! target = "plumb:sim/N001/0x0012"
//! field = "skills.cooking"
//! old = 300
//! new = 1000
//! ```
//!
//! An edit's `old` is the value in the copy's snapshot. Applying edits to a package checks it,
//! so an edit made against another save never applies.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use plumb_core::dbpf::Entry;
use plumb_core::{Package, ResourceKey};
use serde::{Deserialize, Serialize};

use crate::address::Source;
use crate::fields::{self, Field};
use crate::{Address, Sdsc, types};

/// One field operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    /// The entity's address without `?copy=`: `plumb:sim/N001/0x0012`.
    pub target: String,
    pub field: String,
    pub old: i32,
    pub new: i32,
}

/// `edits.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edits {
    #[serde(default, rename = "edit")]
    pub edits: Vec<Edit>,
}

impl Edits {
    /// The edits at `path`; none if the file doesn't exist.
    pub fn read(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).with_context(|| format!("reading {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    pub fn to_toml(&self) -> String {
        if self.edits.is_empty() {
            return String::new();
        }
        toml::to_string(self).expect("edits serialise")
    }
}

impl Edit {
    /// The target's address.
    pub fn address(&self) -> Result<Address> {
        let address: Address = self.target.parse()?;
        if address.hood().source != Source::User {
            bail!("{}: an edit's target names no copy or template", self.target);
        }
        Ok(address)
    }

    /// The target's address and the field.
    pub fn resolve(&self) -> Result<(Address, Field)> {
        let address = self.address()?;
        let field = fields::find(address.kind(), &self.field)?;
        Ok((address, field))
    }
}

/// The entry of `package` that `address`'s fields live in.
pub fn entry_of<'p>(package: &'p Package, address: &Address) -> Result<&'p Entry> {
    let (type_id, instance) = fields::resource_of(address)?;
    let mut candidates = package
        .entries
        .iter()
        .filter(|e| e.key.type_id == type_id && e.key.instance == instance);
    let found = if type_id == types::SDSC {
        // A sim is its description's NID; the instance is the NID in every package seen.
        let nid = instance as u16;
        candidates.find(|e| {
            package
                .read(e)
                .ok()
                .and_then(|d| Sdsc::parse(&d).ok())
                .is_some_and(|s| s.nid == nid)
        })
    } else {
        candidates.next()
    };
    match found {
        Some(e) => Ok(e),
        None => bail!(
            "{address} has no {} in its package",
            crate::type_name(type_id).unwrap_or("resource")
        ),
    }
}

/// The current value of `field` on `address` in `package`.
pub fn read(package: &Package, address: &Address, field: &Field) -> Result<i32> {
    let entry = entry_of(package, address)?;
    field.read(&package.read(entry)?)
}

/// The contents of the resources `edits` change in `package`, every edit's target in it. Each
/// edit's `old` must be the value `package` holds.
pub fn changes<'e>(
    package: &Package,
    edits: impl IntoIterator<Item = &'e Edit>,
) -> Result<HashMap<ResourceKey, Vec<u8>>> {
    let mut out: HashMap<ResourceKey, Vec<u8>> = HashMap::new();
    for edit in edits {
        let (address, field) = edit.resolve()?;
        let entry = entry_of(package, &address)?;
        let current = match out.remove(&entry.key) {
            Some(data) => data,
            None => package.read(entry)?.into_owned(),
        };
        let now = field.read(&current)?;
        if now != edit.old {
            bail!(
                "{} {}: the copy holds {now}, the edit replaces {}",
                edit.target,
                edit.field,
                edit.old
            );
        }
        let data = field
            .write(&current, edit.new)
            .with_context(|| format!("{} {}", edit.target, edit.field))?;
        out.insert(entry.key, data);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_round_trip_through_toml() {
        let edits = Edits {
            edits: vec![Edit {
                target: "plumb:sim/N001/0x0012".into(),
                field: "skills.cooking".into(),
                old: 300,
                new: 1000,
            }],
        };
        let text = edits.to_toml();
        assert!(
            text.starts_with("[[edit]]\ntarget = \"plumb:sim/N001/0x0012\"\n"),
            "{text}"
        );
        assert_eq!(toml::from_str::<Edits>(&text).unwrap(), edits);
        assert_eq!(toml::from_str::<Edits>("").unwrap(), Edits::default());
        let copy = Edit {
            target: "plumb:sim/N001/0x0012?copy=x".into(),
            ..edits.edits[0].clone()
        };
        assert!(copy.resolve().is_err());
    }
}
