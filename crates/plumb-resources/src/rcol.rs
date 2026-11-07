//! RCOL, the container of the game's scenegraph resources (textures, materials, meshes): what
//! every block reader needs. See `docs/research/r5-previews.md#formats`.

use crate::bin::{Error, Reader, Result};

/// A .NET string's bytes: a 7-bit varint length, then the bytes. `strict` rejects a length
/// written in more bytes than it needs, which wouldn't write back the same.
pub fn net_bytes<'a>(r: &mut Reader<'a>, strict: bool) -> Result<&'a [u8]> {
    let mut len = 0usize;
    let mut shift = 0;
    loop {
        let b = r.u8()?;
        len |= usize::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            if strict && b == 0 && shift > 0 {
                return Err(Error::Invalid("a string length with extra bytes"));
            }
            break;
        }
        shift += 7;
        if shift > 28 {
            return Err(Error::Invalid("string length too long"));
        }
    }
    r.bytes(len)
}

/// A .NET string as text, whatever its length's encoding.
pub fn string(r: &mut Reader) -> Result<String> {
    Ok(String::from_utf8_lossy(net_bytes(r, false)?).into_owned())
}

/// Writes a .NET string, its length in as few bytes as it needs.
pub fn put_net(out: &mut Vec<u8>, s: &[u8]) {
    let mut len = s.len();
    while len >= 0x80 {
        out.push(len as u8 | 0x80);
        len >>= 7;
    }
    out.push(len as u8);
    out.extend_from_slice(s);
}

/// Skips an RCOL container's links and block list, leaving the reader at the first block's
/// class name, which it returns.
pub fn first_block(r: &mut Reader) -> Result<String> {
    let mut links = r.u32()?;
    let extended = links == 0xFFFF_0001;
    if extended {
        links = r.u32()?;
    }
    for _ in 0..links {
        r.bytes(if extended { 16 } else { 12 })?;
    }
    let blocks = r.u32()?;
    if blocks == 0 {
        return Err(Error::Invalid("an RCOL without blocks"));
    }
    r.bytes((blocks as usize).saturating_mul(4))?;
    let class = string(r)?;
    r.u32()?; // block id
    Ok(class)
}

/// A block's version and the name its embedded cSGResource gives.
pub fn block_head(r: &mut Reader) -> Result<(u32, String)> {
    let version = r.u32()?;
    string(r)?; // "cSGResource"
    r.u32()?; // its block id
    r.u32()?; // its version
    Ok((version, string(r)?))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::bin::Put;

    /// A .NET string's bytes.
    pub(crate) fn net_string(s: &str) -> Vec<u8> {
        let mut out = Vec::new();
        put_net(&mut out, s.as_bytes());
        out
    }

    /// An RCOL with no links and one block of `class`, up to the end of the block's
    /// cSGResource, which names it `name`.
    pub(crate) fn container(class: &str, version: u32, name: &str) -> Vec<u8> {
        let mut out = Vec::new();
        out.put_u32(0); // links
        out.put_u32(1); // blocks
        out.put_u32(0x1C4A_276C); // the block's type
        out.extend(net_string(class));
        out.put_u32(0); // block id
        out.put_u32(version);
        out.extend(net_string("cSGResource"));
        out.put_u32(0);
        out.put_u32(2);
        out.extend(net_string(name));
        out
    }

    #[test]
    fn reads_net_strings() {
        let long = "x".repeat(200);
        let mut bytes = net_string("ab");
        bytes.extend(net_string(&long));
        assert_eq!(&bytes[3..5], &[0xC8, 0x01]);
        let mut r = Reader::new(&bytes);
        assert_eq!(string(&mut r).unwrap(), "ab");
        assert_eq!(string(&mut r).unwrap(), long);
        assert_eq!(r.remaining(), 0);

        assert!(matches!(
            string(&mut Reader::new(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x01])),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            string(&mut Reader::new(&[3, b'a'])),
            Err(Error::Truncated { .. })
        ));

        // A length with a needless continuation byte reads, only not strictly.
        let padded = [0x82, 0x00, b'a', b'b'];
        assert_eq!(string(&mut Reader::new(&padded)).unwrap(), "ab");
        assert!(matches!(
            net_bytes(&mut Reader::new(&padded), true),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn finds_the_first_block() {
        let bytes = container("cMaterialDefinition", 11, "mat_txmt");
        let mut r = Reader::new(&bytes);
        assert_eq!(first_block(&mut r).unwrap(), "cMaterialDefinition");
        assert_eq!(block_head(&mut r).unwrap(), (11, "mat_txmt".to_owned()));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn skips_extended_links() {
        let mut bytes = Vec::new();
        bytes.put_u32(0xFFFF_0001);
        bytes.put_u32(2);
        bytes.extend([0xAA; 32]);
        bytes.extend_from_slice(&container("cImageData", 9, "t")[4..]);
        assert_eq!(first_block(&mut Reader::new(&bytes)).unwrap(), "cImageData");
    }

    #[test]
    fn rejects_containers_without_blocks() {
        let mut bytes = Vec::new();
        bytes.put_u32(0);
        bytes.put_u32(0);
        assert!(matches!(first_block(&mut Reader::new(&bytes)), Err(Error::Invalid(_))));
        bytes[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            first_block(&mut Reader::new(&bytes)),
            Err(Error::Truncated { .. })
        ));
    }
}
