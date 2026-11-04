use std::fmt;

/// Identifies a resource within the game's resource system.
///
/// `resource` is the "instance high" / "sub type" word that only exists in packages with the
/// long index format (DBPF 1.1, index minor version 2). It is zero everywhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct ResourceKey {
    pub type_id: TypeId,
    pub group: u32,
    pub instance: u32,
    pub resource: u32,
}

impl ResourceKey {
    pub const fn new(type_id: TypeId, group: u32, instance: u32, resource: u32) -> Self {
        Self {
            type_id,
            group,
            instance,
            resource,
        }
    }
}

impl fmt::Display for ResourceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {:08X} {:08X}", self.type_id, self.group, self.instance)?;
        if self.resource != 0 {
            write!(f, " {:08X}", self.resource)?;
        }
        Ok(())
    }
}

/// A resource type ID. Most Sims 2 type IDs are big-endian FourCCs (`BHAV`, `OBJD`, `STR#`),
/// the rest are opaque 32-bit hashes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct TypeId(pub u32);

impl TypeId {
    pub const BHAV: Self = Self::fourcc(b"BHAV");
    pub const BCON: Self = Self::fourcc(b"BCON");
    pub const CTSS: Self = Self::fourcc(b"CTSS");
    pub const FWAV: Self = Self::fourcc(b"FWAV");
    pub const GLOB: Self = Self::fourcc(b"GLOB");
    pub const OBJD: Self = Self::fourcc(b"OBJD");
    pub const OBJF: Self = Self::fourcc(b"OBJf");
    pub const SLOT: Self = Self::fourcc(b"SLOT");
    pub const STR: Self = Self::fourcc(b"STR#");
    pub const TPRP: Self = Self::fourcc(b"TPRP");
    pub const TRCN: Self = Self::fourcc(b"TRCN");
    pub const TTAB: Self = Self::fourcc(b"TTAB");
    pub const TTAS: Self = Self::fourcc(b"TTAs");
    /// Material override: a CPF naming an object (by GUID), a mesh subset and a material.
    pub const MMAT: Self = Self(0x4C69_7E5A);
    /// Compression directory: lists every compressed resource in the package with its
    /// uncompressed size.
    pub const DIR: Self = Self(0xE86B_1EEF);

    pub const fn fourcc(code: &[u8; 4]) -> Self {
        Self(u32::from_be_bytes(*code))
    }

    /// The FourCC spelling of this type, if every byte is printable ASCII.
    pub fn as_fourcc(self) -> Option<String> {
        let bytes = self.0.to_be_bytes();
        bytes
            .iter()
            .all(|b| b.is_ascii_graphic() || *b == b' ')
            .then(|| bytes.iter().map(|&b| b as char).collect())
    }

    /// Short human-readable name: a known name, the FourCC, or the hex value.
    pub fn name(self) -> String {
        match self {
            Self::DIR => "DIR".to_owned(),
            _ => self.as_fourcc().unwrap_or_else(|| format!("{:08X}", self.0)),
        }
    }
}

impl fmt::Display for TypeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}

impl fmt::Debug for TypeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TypeId({} = 0x{:08X})", self.name(), self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fourcc_names() {
        assert_eq!(TypeId::BHAV.0, 0x4248_4156);
        assert_eq!(TypeId::STR.name(), "STR#");
        assert_eq!(TypeId::DIR.name(), "DIR");
        assert_eq!(TypeId(0x0000_0001).name(), "00000001");
    }
}
