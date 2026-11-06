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
