//! Rebuilding a save package with some resources changed: every other resource keeps its stored
//! bytes, its compression and its place in the index, so only the changed ones differ
//! ([save-editing.md](../../../docs/save-editing.md#fidelity)). The compression directory is
//! written anew and holes are dropped.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, bail};
use plumb_core::dbpf::{Compression, PackageWriter};
use plumb_core::{Package, ResourceKey, TypeId};

/// `package` with the resources in `changes`, their contents by key, put in place. A changed
/// resource is compressed again only if it was compressed. Of a key the index lists twice, the
/// first copy changes, the one the game reads.
pub fn rebuild(package: &Package, changes: &HashMap<ResourceKey, Vec<u8>>) -> Result<Vec<u8>> {
    let mut writer = PackageWriter::new(package.header.index_format()).allow_duplicate_keys();
    let mut done = HashSet::new();
    for entry in &package.entries {
        if entry.key.type_id == TypeId::DIR {
            continue;
        }
        match changes.get(&entry.key) {
            Some(data) if done.insert(entry.key) => {
                let compression = if package.is_compressed(entry) {
                    Compression::RefPack
                } else {
                    Compression::None
                };
                writer.add(entry.key, data, compression)?;
            }
            _ => {
                let len = package.is_compressed(entry).then_some(entry.dir_size).flatten();
                writer.add_stored(entry.key, package.raw(entry), len)?;
            }
        }
    }
    if let Some(missing) = changes.keys().find(|k| !done.contains(*k)) {
        bail!("the package has no resource {missing}");
    }
    Ok(writer.write()?)
}

/// Checks that `after` holds `before`'s resources in the same order, each stored as it was
/// except the keys in `changed`, whose contents are `changed`'s: no resource added, removed or
/// moved.
pub fn check_same_except(before: &Package, after: &Package, changed: &HashMap<ResourceKey, Vec<u8>>) -> Result<()> {
    let listed = |p: &Package| -> Vec<plumb_core::dbpf::Entry> {
        p.entries
            .iter()
            .copied()
            .filter(|e| e.key.type_id != TypeId::DIR)
            .collect()
    };
    let (old, new) = (listed(before), listed(after));
    if old.len() != new.len() {
        bail!("{} resources became {}", old.len(), new.len());
    }
    let mut seen = HashSet::new();
    for (a, b) in old.iter().zip(&new) {
        if a.key != b.key {
            bail!("{} moved or was replaced by {}", a.key, b.key);
        }
        let first = seen.insert(a.key);
        match changed.get(&a.key) {
            Some(data) if first => {
                if after.read(b)?.as_ref() != data.as_slice() {
                    bail!("{} doesn't hold the edited contents", a.key);
                }
            }
            _ => {
                let compressed = before.is_compressed(a);
                if before.raw(a) != after.raw(b)
                    || compressed != after.is_compressed(b)
                    || (compressed && a.dir_size != b.dir_size)
                {
                    bail!("{} changed, though nothing edited it", a.key);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use plumb_core::dbpf::IndexFormat;

    use super::*;

    fn key(instance: u32) -> ResourceKey {
        ResourceKey::new(TypeId(0x1234), 0xFFFF_FFFF, instance, 0)
    }

    #[test]
    fn changes_only_the_named_resources() {
        let mut w = PackageWriter::new(IndexFormat::Short);
        w.add(key(1), &[7; 200], Compression::RefPack).unwrap();
        w.add(key(2), b"plain", Compression::None).unwrap();
        w.add(key(3), &[9; 300], Compression::RefPack).unwrap();
        let before = Package::parse(w.write().unwrap()).unwrap();
        let unchanged = Package::parse(rebuild(&before, &HashMap::new()).unwrap()).unwrap();
        check_same_except(&before, &unchanged, &HashMap::new()).unwrap();

        let changes: HashMap<_, _> = [(key(3), vec![8; 300])].into();
        let after = Package::parse(rebuild(&before, &changes).unwrap()).unwrap();
        check_same_except(&before, &after, &changes).unwrap();
        assert!(after.is_compressed(after.find(&key(3)).unwrap()));
        assert!(check_same_except(&before, &after, &HashMap::new()).is_err());
        let missing: HashMap<_, _> = [(key(4), vec![])].into();
        assert!(rebuild(&before, &missing).is_err());
    }
}
