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
    /// Name reference: an object's name, which an OBJD's TOML form holds.
    pub const NREF: Self = Self::fourcc(b"NREF");
    /// Catalog text.
    pub const CATS: Self = Self::fourcc(b"CATS");
    /// Function: simulator tuning values.
    pub const FCNS: Self = Self::fourcc(b"FCNS");
    /// Object Lua (`objLua`): a Lua script the Lua primitive `0x7E` runs for an object.
    pub const OLUA: Self = Self(0x9012_468B);
    /// Global object Lua (`globalObjLua`).
    pub const GLUA: Self = Self(0x9012_468A);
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
    /// Lighting script: text lines such as `create Name(objectlight)` that the game runs at
    /// load.
    pub const LIGHTING_SCRIPT: Self = Self(0xADEE_8D84);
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

    /// What a resource of this type is, in a few plain words for people who don't know the type codes
    /// ("3D mesh", "Lighting script"); `None` for types without one.
    pub fn summary(self) -> Option<&'static str> {
        SUMMARIES.iter().find(|(id, _)| *id == self).map(|(_, text)| *text)
    }

    /// Every type with a summary.
    pub fn summaries() -> impl Iterator<Item = (TypeId, &'static str)> {
        SUMMARIES.iter().copied()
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
    (TypeId::OLUA, "OLUA"),
    (TypeId::GLUA, "GLUA"),
];

/// Plain-language summaries for the types modders meet, as the editor shows them on hover.
const SUMMARIES: &[(TypeId, &str)] = &[
    // Behaviour
    (TypeId::BHAV, "SimAntics behaviour tree (script)"),
    (TypeId::BCON, "Constants for behaviour trees"),
    (TypeId::TRCN, "Names of behaviour constants"),
    (TypeId::TPRP, "Names of a tree's parameters and locals"),
    (TypeId::OBJD, "Object definition"),
    (TypeId::OBJF, "Which trees handle an object's engine events"),
    (TypeId::TTAB, "Interactions (pie menu entries)"),
    (TypeId::TTAS, "Interaction names"),
    (TypeId::GLOB, "Link to a semi-global group of shared trees"),
    (TypeId::SLOT, "Routing slots: where Sims stand to use an object"),
    (TypeId::NREF, "Object name"),
    (TypeId::OLUA, "Lua script for an object"),
    (TypeId::GLUA, "Global Lua script"),
    // Text
    (TypeId::STR, "Text strings"),
    (TypeId::CTSS, "Catalog name and description"),
    (TypeId::CATS, "Catalog text"),
    // Visual
    (TypeId::GMDC, "3D mesh"),
    (TypeId::GMND, "Mesh node: places a mesh in a model"),
    (TypeId::SHPE, "Shape: the meshes and materials of a model"),
    (TypeId::CRES, "Model (scene graph)"),
    (TypeId::TXMT, "Material"),
    (TypeId::TXTR, "Texture"),
    (TypeId::LIFO, "Large texture image level"),
    (TypeId::MMAT, "Colour option (material override)"),
    (TypeId::ANIM, "Animation"),
    (TypeId(0xC9C8_1B9B), "Ambient light"),
    (TypeId(0xC9C8_1BA3), "Directional light"),
    (TypeId(0xC9C8_1BA9), "Point light"),
    (TypeId(0xC9C8_1BAD), "Spot light"),
    (TypeId(0xADEE_8D84), "Lighting script"),
    (TypeId(0xCD7F_E87A), "Material shader"),
    (TypeId(0xEA51_18B0), "Visual effects list"),
    (TypeId::IMG, "Image (JPG, TGA or PNG)"),
    // Catalog and CAS
    (TypeId::THREE_IDR, "List of linked resources"),
    (TypeId::GZPS, "Property set of a CAS or catalog item"),
    (TypeId::BINX, "Catalog entry index"),
    (TypeId::AGED, "Age data (Create-a-Sim)"),
    (TypeId(0xCCA8_E925), "Object XML"),
    // Packages
    (TypeId::DIR, "Directory of compressed resources"),
    (TypeId::fourcc(b"NmaP"), "Name map: resource names in a package"),
    (TypeId(0xCDB4_67B8), "Content registry record"),
    (TypeId::VERS, "Version information"),
    // Saves
    (TypeId(0xAACE_2EFB), "Sim description"),
    (TypeId(0xCC36_4C2A), "Sim relationship"),
    (TypeId::fourcc(b"FAMI"), "Family"),
    (TypeId::fourcc(b"NGBH"), "Neighbourhood data"),
    (TypeId(0x0BF9_99E7), "Lot description"),
    (TypeId(0xAC8A_7A2E), "Neighbourhood ID"),
    (TypeId(0xCD95_548E), "Wants and fears"),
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
    fn summaries_name_each_type_once() {
        let mut ids: Vec<u32> = TypeId::summaries().map(|(t, _)| t.0).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n);
        assert_eq!(TypeId::GMDC.summary(), Some("3D mesh"));
        assert_eq!(TypeId(0x0000_0001).summary(), None);
    }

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
        assert_eq!(TypeId::OLUA.name(), "OLUA");
        assert_eq!(TypeId::from_name("glua"), Some(TypeId::GLUA));
        assert_eq!(TypeId::from_name("9012468B"), Some(TypeId::OLUA));
        assert_eq!(TypeId::TXMT.0, 0x4959_6978);
        assert_eq!(TypeId::GZPS.0, 0xEBCF_3E27);
    }

    #[test]
    fn named_groups() {
        assert_eq!(GLOBAL_GROUP, crate::hash::group_hash(b"Global"));
        assert_eq!(SCENEGRAPH_GROUP, 0x1C05_32FA);
    }
}
