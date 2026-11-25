//! The package content digest: a package's identity by what it holds, not by its file
//! ([editor-design.md](../../../docs/editor-design.md), "Package content digest").

use plumb_core::{Package, TypeId, dbpf::DbpfError};

/// A package content digest: xxh3-128 over the `(key, content hash)` pairs of the package's
/// entries in key order, without the compression directory. A renamed, moved or recompressed
/// copy has the same digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageDigest(pub [u8; 16]);

impl PackageDigest {
    /// The digest of `package`. Every resource is decompressed, so a package whose entries
    /// expand past its budget, or one that can't be decompressed, is an error.
    pub fn of(package: &Package) -> Result<Self, DbpfError> {
        package.check_budget()?;
        let mut pairs = Vec::with_capacity(package.entries.len());
        for entry in package.entries.iter().filter(|e| e.key.type_id != TypeId::DIR) {
            let data = package.read(entry)?;
            pairs.push((entry.key, xxhash_rust::xxh3::xxh3_128(&data)));
        }
        pairs.sort_unstable();
        let mut bytes = Vec::with_capacity(pairs.len() * 32);
        for (key, hash) in pairs {
            for word in [key.type_id.0, key.group, key.instance, key.resource] {
                bytes.extend_from_slice(&word.to_le_bytes());
            }
            bytes.extend_from_slice(&hash.to_le_bytes());
        }
        Ok(Self(xxhash_rust::xxh3::xxh3_128(&bytes).to_le_bytes()))
    }

    /// 32 lower-case hex digits.
    pub fn to_hex(self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn from_hex(text: &str) -> Option<Self> {
        if text.len() != 32 || !text.is_ascii() {
            return None;
        }
        let mut out = [0u8; 16];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self(out))
    }
}

impl std::fmt::Display for PackageDigest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_hex())
    }
}

#[cfg(test)]
mod tests {
    use plumb_core::{
        ResourceKey,
        dbpf::{Compression, IndexFormat, PackageWriter},
    };

    use super::*;

    fn package(entries: &[(u32, &[u8], Compression)]) -> Package {
        let mut writer = PackageWriter::new(IndexFormat::Long);
        for &(instance, data, compression) in entries {
            writer
                .add(
                    ResourceKey::new(TypeId(0x4247_4E50), 0x7FD4_6CD0, instance, 0),
                    data,
                    compression,
                )
                .unwrap();
        }
        Package::parse(writer.write().unwrap()).unwrap()
    }

    #[test]
    fn the_digest_ignores_entry_order_and_compression() {
        let data = vec![7u8; 4000];
        let a = package(&[(1, b"one", Compression::None), (2, &data, Compression::None)]);
        let b = package(&[(2, &data, Compression::RefPack), (1, b"one", Compression::None)]);
        assert_eq!(PackageDigest::of(&a).unwrap(), PackageDigest::of(&b).unwrap());
    }

    #[test]
    fn the_digest_follows_contents_and_keys() {
        let a = PackageDigest::of(&package(&[(1, b"one", Compression::None)])).unwrap();
        let b = PackageDigest::of(&package(&[(1, b"two", Compression::None)])).unwrap();
        let c = PackageDigest::of(&package(&[(2, b"one", Compression::None)])).unwrap();
        assert_ne!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn hex_round_trips() {
        let digest = PackageDigest::of(&package(&[(1, b"one", Compression::None)])).unwrap();
        assert_eq!(PackageDigest::from_hex(&digest.to_hex()), Some(digest));
        assert_eq!(PackageDigest::from_hex("xyz"), None);
    }
}
