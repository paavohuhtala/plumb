//! RCOL, the container of the game's scenegraph resources (textures, materials, meshes): what
//! every block reader needs. See `docs/research/r5-previews.md#formats`.

use crate::bin::{Error, Reader, Result};

/// A .NET string: a 7-bit varint length, then the bytes.
pub fn string(r: &mut Reader) -> Result<String> {
    let mut len = 0usize;
    let mut shift = 0;
    loop {
        let b = r.u8()?;
        len |= usize::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 28 {
            return Err(Error::Invalid("string length too long"));
        }
    }
    Ok(String::from_utf8_lossy(r.bytes(len)?).into_owned())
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
    r.bytes(4 * blocks as usize)?;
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
