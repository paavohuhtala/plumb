//! TXMT: a material definition, the RCOL block `cMaterialDefinition`. See
//! `docs/research/r5-previews.md#formats`.

use crate::bin::{Error, Put, Reader, Result};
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

/// The class name of the block a TXMT holds.
pub const CLASS: &[u8] = b"cMaterialDefinition";
/// The type ID an RCOL's block list gives a material block.
pub const BLOCK_TYPE: u32 = 0x4959_6978;

/// Every byte of a TXMT: the RCOL container, its one `cMaterialDefinition` block and anything
/// after it, for text forms that build back to the same bytes. Strings stay bytes. A block that
/// ends early (some custom content holds only the name) keeps the fields it has: each later
/// field is `None` only if every one after it is too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Material {
    /// Whether the link list starts with the `0xFFFF0001` marker, whose entries carry a
    /// resource ID.
    pub extended_links: bool,
    /// Each link's words: group, instance, (resource,) type.
    pub links: Vec<Vec<u32>>,
    /// The block list's type IDs; one.
    pub block_type: u32,
    pub class: Vec<u8>,
    pub block_id: u32,
    pub version: u32,
    pub resource_class: Vec<u8>,
    pub resource_id: u32,
    pub resource_version: u32,
    pub name: Vec<u8>,
    pub description: Option<Vec<u8>>,
    pub kind: Option<Vec<u8>>,
    pub properties: Option<Vec<(Vec<u8>, Vec<u8>)>>,
    pub textures: Option<Vec<Vec<u8>>>,
    pub trailing: Vec<u8>,
}

/// A .NET string's bytes, rejecting a length written in more bytes than it needs, which
/// wouldn't write back the same.
fn net_bytes(r: &mut Reader) -> Result<Vec<u8>> {
    let mut len = 0usize;
    let mut shift = 0;
    loop {
        let b = r.u8()?;
        len |= usize::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            if b == 0 && shift > 0 {
                return Err(Error::Invalid("a string length with extra bytes"));
            }
            break;
        }
        shift += 7;
        if shift > 28 {
            return Err(Error::Invalid("string length too long"));
        }
    }

    Ok(r.bytes(len)?.to_vec())
}

fn put_net(out: &mut Vec<u8>, s: &[u8]) {
    let mut len = s.len();
    while len >= 0x80 {
        out.push(len as u8 | 0x80);
        len >>= 7;
    }
    out.push(len as u8);
    out.extend_from_slice(s);
}

impl Material {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let mut count = r.u32()?;
        let extended_links = count == 0xFFFF_0001;
        if extended_links {
            count = r.u32()?;
        }
        let words = if extended_links { 4 } else { 3 };
        if (count as usize).saturating_mul(words * 4) > r.remaining() {
            return Err(Error::Invalid("more links than bytes"));
        }
        let mut links = Vec::new();
        for _ in 0..count {
            links.push((0..words).map(|_| r.u32()).collect::<Result<Vec<_>>>()?);
        }
        if r.u32()? != 1 {
            return Err(Error::Invalid("not one block"));
        }
        let block_type = r.u32()?;
        let class = net_bytes(&mut r)?;
        if class != CLASS {
            return Err(Error::Invalid("not a cMaterialDefinition block"));
        }
        let block_id = r.u32()?;
        let version = r.u32()?;
        let resource_class = net_bytes(&mut r)?;
        let resource_id = r.u32()?;
        let resource_version = r.u32()?;
        let name = net_bytes(&mut r)?;
        let mut m = Self {
            extended_links,
            links,
            block_type,
            class,
            block_id,
            version,
            resource_class,
            resource_id,
            resource_version,
            name,
            description: None,
            kind: None,
            properties: None,
            textures: None,
            trailing: Vec::new(),
        };
        // Each later field is read only while bytes remain, so a stub keeps what it has.
        if r.remaining() > 0 {
            m.description = Some(net_bytes(&mut r)?);
        }
        if r.remaining() > 0 && m.description.is_some() {
            m.kind = Some(net_bytes(&mut r)?);
        }
        if r.remaining() >= 4 && m.kind.is_some() {
            let n = r.u32()? as usize;
            if n.saturating_mul(2) > r.remaining() {
                return Err(Error::Invalid("more properties than bytes"));
            }
            let mut props = Vec::with_capacity(n);
            for _ in 0..n {
                props.push((net_bytes(&mut r)?, net_bytes(&mut r)?));
            }
            m.properties = Some(props);
        }
        if r.remaining() >= 4 && m.properties.is_some() {
            let n = r.u32()? as usize;
            if n > r.remaining() {
                return Err(Error::Invalid("more textures than bytes"));
            }
            m.textures = Some((0..n).map(|_| net_bytes(&mut r)).collect::<Result<_>>()?);
        }
        m.trailing = r.rest();
        Ok(m)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.extended_links {
            out.put_u32(0xFFFF_0001);
        }
        out.put_u32(self.links.len() as u32);
        for link in &self.links {
            for &w in link {
                out.put_u32(w);
            }
        }
        out.put_u32(1);
        out.put_u32(self.block_type);
        put_net(&mut out, &self.class);
        out.put_u32(self.block_id);
        out.put_u32(self.version);
        put_net(&mut out, &self.resource_class);
        out.put_u32(self.resource_id);
        out.put_u32(self.resource_version);
        put_net(&mut out, &self.name);
        if let Some(d) = &self.description {
            put_net(&mut out, d);
            if let Some(k) = &self.kind {
                put_net(&mut out, k);
                if let Some(props) = &self.properties {
                    out.put_u32(props.len() as u32);
                    for (n, v) in props {
                        put_net(&mut out, n);
                        put_net(&mut out, v);
                    }
                    if let Some(textures) = &self.textures {
                        out.put_u32(textures.len() as u32);
                        for t in textures {
                            put_net(&mut out, t);
                        }
                    }
                }
            }
        }
        out.extend_from_slice(&self.trailing);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn materials_write_back_every_byte() {
        for bytes in [
            material(11, Some(&["chair_base"])),
            material(8, None),
            material(11, None),
        ] {
            assert_eq!(Material::parse(&bytes).unwrap().to_bytes(), bytes);
        }
        // A stub: the container and the name only.
        let stub = container("cMaterialDefinition", 11, "stub_txmt");
        let m = Material::parse(&stub).unwrap();
        assert_eq!((m.name.as_slice(), m.description.as_ref()), (&b"stub_txmt"[..], None));
        assert_eq!(m.to_bytes(), stub);
    }
}
