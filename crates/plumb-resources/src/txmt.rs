//! TXMT: a material definition, the RCOL block `cMaterialDefinition`. See
//! `docs/research/r5-previews.md#formats`.

use crate::bin::{Error, Reader, Result};
use crate::rcol::{block_head, first_block, string};

#[derive(Debug, Clone)]
pub struct Txmt {
    pub name: String,
    pub description: String,
    /// The shader family, e.g. `StandardMaterial`, `Null`.
    pub kind: String,
    /// Shader parameters by name, in file order; names match case-insensitively.
    pub properties: Vec<(String, String)>,
    /// The texture names the material lists after its properties.
    pub textures: Vec<String>,
}

impl Txmt {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        if first_block(&mut r)? != "cMaterialDefinition" {
            return Err(Error::Invalid("not a cMaterialDefinition block"));
        }
        let (version, name) = block_head(&mut r)?;
        let description = string(&mut r)?;
        let kind = string(&mut r)?;
        let count = r.u32()?;
        let mut properties = Vec::new();
        for _ in 0..count {
            properties.push((string(&mut r)?, string(&mut r)?));
        }
        let mut textures = Vec::new();
        if version > 8 && r.remaining() >= 4 {
            for _ in 0..r.u32()? {
                textures.push(string(&mut r)?);
            }
        }
        Ok(Self {
            name,
            description,
            kind,
            properties,
            textures,
        })
    }

    /// A property's value, by case-insensitive name.
    pub fn property(&self, name: &str) -> Option<&str> {
        self.properties
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bin::Put;
    use crate::rcol::tests::{container, net_string};

    fn material(version: u32, textures: Option<&[&str]>) -> Vec<u8> {
        let mut bytes = container("cMaterialDefinition", version, "chair_txmt");
        bytes.extend(net_string("a chair"));
        bytes.extend(net_string("StandardMaterial"));
        bytes.put_u32(2);
        for s in ["stdMatDiffCoef", "0.8,0.8,0.8,1", "stdMatBaseTextureName", "chair_base"] {
            bytes.extend(net_string(s));
        }
        if let Some(textures) = textures {
            bytes.put_u32(textures.len() as u32);
            for t in textures {
                bytes.extend(net_string(t));
            }
        }
        bytes
    }

    #[test]
    fn reads_properties_and_textures() {
        let txmt = Txmt::parse(&material(11, Some(&["chair_base"]))).unwrap();
        assert_eq!(txmt.name, "chair_txmt");
        assert_eq!(txmt.description, "a chair");
        assert_eq!(txmt.kind, "StandardMaterial");
        assert_eq!(txmt.properties.len(), 2);
        assert_eq!(txmt.property("STDMATBASETEXTURENAME"), Some("chair_base"));
        assert_eq!(txmt.property("missing"), None);
        assert_eq!(txmt.textures, ["chair_base"]);
    }

    #[test]
    fn texture_list_is_optional() {
        // Version 8 has none; later versions may end after their properties.
        assert!(Txmt::parse(&material(8, None)).unwrap().textures.is_empty());
        assert!(Txmt::parse(&material(11, None)).unwrap().textures.is_empty());
    }

    #[test]
    fn rejects_other_blocks_and_truncation() {
        let bytes = container("cImageData", 9, "t");
        assert!(matches!(Txmt::parse(&bytes), Err(Error::Invalid(_))));
        let full = material(11, Some(&["chair_base"]));
        assert!(Txmt::parse(&full[..full.len() - 3]).is_err());
    }
}
