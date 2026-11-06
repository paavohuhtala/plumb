use std::fmt;

/// The global group, `GroupHash("Global")`: global BHAVs, BCONs, TPRPs and TRCNs, and the
/// global STR# fallbacks.
pub const GLOBAL_GROUP: u32 = 0x7FD4_6CD0;

/// The group of the install's shared scenegraph resources, such as TXMTs and LIFOs (SimPE's
/// `MetaData.GLOBAL_GROUP`). Not the SimAntics global group.
pub const SCENEGRAPH_GROUP: u32 = 0x1C05_32FA;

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
    /// Texture image (RCOL `cImageData`).
    pub const TXTR: Self = Self(0x1C4A_276C);
    /// Large image file: a mip level stored apart from its TXTR (RCOL `cLevelInfo`).
    pub const LIFO: Self = Self(0xED53_4136);
    /// Material definition (RCOL `cMaterialDefinition`).
    pub const TXMT: Self = Self(0x4959_6978);
    /// Geometric data container (RCOL).
    pub const GMDC: Self = Self(0xAC4F_8687);
    /// Geometric node (RCOL).
    pub const GMND: Self = Self(0x7BA3_838C);
    /// Shape (RCOL).
    pub const SHPE: Self = Self(0xFC6E_B1F7);
    /// Resource node (RCOL).
    pub const CRES: Self = Self(0xE519_C933);
    /// Animation (RCOL).
    pub const ANIM: Self = Self(0xFB00_791E);
    /// `3IDR`: 3D ID referencing file.
    pub const THREE_IDR: Self = Self(0xAC50_6764);
    /// Property set (CPF) of a catalog item.
    pub const GZPS: Self = Self(0xEBCF_3E27);
    /// Version information (CPF).
    pub const VERS: Self = Self(0xEBFE_E342);
    /// JPG, TGA or PNG image.
    pub const IMG: Self = Self(0x856D_DBAC);
    /// Age data.
    pub const AGED: Self = Self(0xAC59_8EAC);
    /// Binary index.
    pub const BINX: Self = Self(0x0C56_0F39);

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
        match self.known_name() {
            Some(name) => name.to_owned(),
            None => self.as_fourcc().unwrap_or_else(|| format!("{:08X}", self.0)),
        }
    }

    /// The usual name of a type whose ID isn't its FourCC (`docs/formats/resource-types.md`).
    pub fn known_name(self) -> Option<&'static str> {
        KNOWN.iter().find(|(id, _)| *id == self).map(|(_, name)| *name)
    }

    /// The type a name gives: a known name, a FourCC, or a hex value.
    pub fn from_name(name: &str) -> Option<Self> {
        if let Some((id, _)) = KNOWN.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)) {
            return Some(*id);
        }
        match name.as_bytes() {
            [a, b, c, d] => Some(Self::fourcc(&[*a, *b, *c, *d])),
            _ => u32::from_str_radix(name.trim_start_matches("0x"), 16).ok().map(Self),
        }
    }
}

/// Types named by something other than their ID's FourCC.
const KNOWN: &[(TypeId, &str)] = &[
    (TypeId::DIR, "DIR"),
    (TypeId::TXTR, "TXTR"),
    (TypeId::LIFO, "LIFO"),
    (TypeId::GMDC, "GMDC"),
    (TypeId::GMND, "GMND"),
    (TypeId::SHPE, "SHPE"),
    (TypeId::CRES, "CRES"),
    (TypeId::TXMT, "TXMT"),
    (TypeId::ANIM, "ANIM"),
    (TypeId::THREE_IDR, "3IDR"),
    (TypeId::GZPS, "GZPS"),
    (TypeId::IMG, "IMG"),
    (TypeId::AGED, "AGED"),
    (TypeId::BINX, "BINX"),
    (TypeId::MMAT, "MMAT"),
];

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
        assert_eq!(TypeId(0x1C4A_276C).name(), "TXTR");
        assert_eq!(TypeId::from_name("TXTR"), Some(TypeId(0x1C4A_276C)));
        assert_eq!(TypeId::from_name("BHAV"), Some(TypeId::BHAV));
        assert_eq!(TypeId::from_name("1C4A276C"), Some(TypeId(0x1C4A_276C)));
    }

    #[test]
    fn known_names_round_trip() {
        for &(id, name) in KNOWN {
            assert_eq!(id.name(), name);
            assert_eq!(TypeId::from_name(name), Some(id));
        }
        assert_eq!(TypeId::from_name("3idr"), Some(TypeId::THREE_IDR));
        assert_eq!(TypeId::TXMT.0, 0x4959_6978);
        assert_eq!(TypeId::GZPS.0, 0xEBCF_3E27);
    }

    #[test]
    fn named_groups() {
        assert_eq!(GLOBAL_GROUP, crate::hash::group_hash(b"Global"));
        assert_eq!(SCENEGRAPH_GROUP, 0x1C05_32FA);
    }
}
