//! TXTR and LIFO textures: the RCOL blocks `cImageData` and `cLevelInfo`, and decoding their
//! pixel formats to RGBA. See `docs/formats/txtr.md`.

use crate::bin::{Error, Reader, Result};

/// A texture: its first image's mip chain, level 0 (full size) first.
#[derive(Debug, Clone)]
pub struct Txtr {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: u32,
    /// Images: 1, or 6 for a cube map; each a mip chain, level 0 first.
    pub textures: Vec<Vec<Level>>,
}

/// One mip level's pixels, or the LIFO that holds them.
#[derive(Debug, Clone)]
pub enum Level {
    Inline(Vec<u8>),
    Lifo(String),
}

/// A large mip level stored apart from its TXTR.
#[derive(Debug, Clone)]
pub struct Lifo {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// A .NET string: a 7-bit varint length, then the bytes.
fn string(r: &mut Reader) -> Result<String> {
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
fn rcol_first_block(r: &mut Reader) -> Result<String> {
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
fn block_head(r: &mut Reader) -> Result<(u32, String)> {
    let version = r.u32()?;
    string(r)?; // "cSGResource"
    r.u32()?; // its block id
    r.u32()?; // its version
    Ok((version, string(r)?))
}

/// The byte size of a `w × h` level in `format`, if the format is known.
pub fn level_size(format: u32, w: u32, h: u32) -> Option<usize> {
    let (w, h) = (w as usize, h as usize);
    let blocks = w.div_ceil(4) * h.div_ceil(4);
    Some(match format {
        1 => 4 * w * h,
        2 | 9 => 3 * w * h,
        3 | 6 => w * h,
        7 => 2 * w * h,
        4 => 8 * blocks,
        5 | 8 => 16 * blocks,
        _ => return None,
    })
}

/// The sides of each level of a chain, level 0 first (`docs/formats/txtr.md#mip-chain`).
pub fn mip_chain(width: u32, height: u32, levels: u32) -> Vec<(u32, u32)> {
    let mut out = vec![(width.max(1), height.max(1))];
    while (out.len() as u32) < levels {
        let (w, h) = *out.last().unwrap();
        if (w == 1 && h == 1) || !w.is_power_of_two() || !h.is_power_of_two() {
            break;
        }
        out.push(((w / 2).max(1), (h / 2).max(1)));
    }
    out
}

impl Txtr {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        if rcol_first_block(&mut r)? != "cImageData" {
            return Err(Error::Invalid("not a cImageData block"));
        }
        let (version, name) = block_head(&mut r)?;
        let width = r.u32()?;
        let height = r.u32()?;
        let format = r.u32()?;
        let mip_levels = r.u32()?;
        r.f32()?;
        let count = r.u32()?;
        r.u32()?;
        if version > 6 {
            string(&mut r)?;
        }
        let chain = mip_chain(width, height, mip_levels);
        let mut textures = Vec::new();
        for _ in 0..count {
            let mut levels = Vec::new();
            if version >= 9 {
                let n = r.u32()?;
                for _ in 0..n {
                    levels.push(match r.u8()? {
                        0 => {
                            let size = r.u32()? as usize;
                            Level::Inline(r.bytes(size)?.to_vec())
                        }
                        _ => Level::Lifo(string(&mut r)?),
                    });
                }
                levels.reverse();
            } else {
                r.u32()?; // byte count, which the game ignores
                for &(w, h) in &chain {
                    let size = level_size(format, w, h).ok_or(Error::Invalid("unknown texture format"))?;
                    levels.push(Level::Inline(r.bytes(size)?.to_vec()));
                }
            }
            if version > 5 {
                r.u32()?; // colour
            }
            if version >= 8 {
                r.f32()?; // bump scale
            }
            textures.push(levels);
        }
        Ok(Self {
            name,
            width,
            height,
            format,
            textures,
        })
    }

    /// The sides of each level of the first image, level 0 first.
    pub fn levels(&self) -> Vec<(u32, u32)> {
        let n = self.textures.first().map_or(0, Vec::len) as u32;
        mip_chain(self.width, self.height, n)
    }
}

impl Lifo {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        if rcol_first_block(&mut r)? != "cLevelInfo" {
            return Err(Error::Invalid("not a cLevelInfo block"));
        }
        let (_, name) = block_head(&mut r)?;
        let width = r.u32()?;
        let height = r.u32()?;
        r.u32()?; // pitch
        let size = r.u32()? as usize;
        Ok(Self {
            name,
            width,
            height,
            data: r.bytes(size)?.to_vec(),
        })
    }
}

/// The name of a pixel format, as previews show it.
pub fn format_name(format: u32) -> &'static str {
    match format {
        1 => "ARGB8",
        2 => "RGB8",
        3 => "A8",
        4 => "DXT1",
        5 => "DXT3",
        6 => "L8",
        7 => "L16",
        8 => "DXT5",
        9 => "RGB8 normal map",
        _ => "unknown",
    }
}

/// Whether a format carries alpha.
pub fn has_alpha(format: u32) -> bool {
    matches!(format, 1 | 3 | 4 | 5 | 8)
}

/// A `w × h` level in `format` as RGBA8 rows, top first. Alpha-only textures show their alpha
/// as white with that alpha; luminance as grey.
pub fn decode(format: u32, w: u32, h: u32, data: &[u8]) -> Result<Vec<u8>> {
    let need = level_size(format, w, h).ok_or(Error::Invalid("unknown texture format"))?;
    if data.len() < need {
        return Err(Error::Invalid("texture data is too short"));
    }
    let (w, h) = (w as usize, h as usize);
    let mut out = vec![0u8; 4 * w * h];
    match format {
        1 => {
            for (px, s) in out.as_chunks_mut::<4>().0.iter_mut().zip(data.as_chunks::<4>().0) {
                px.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
            }
        }
        2 | 9 => {
            for (px, s) in out.as_chunks_mut::<4>().0.iter_mut().zip(data.as_chunks::<3>().0) {
                px.copy_from_slice(&[s[2], s[1], s[0], 255]);
            }
        }
        3 => {
            for (px, &a) in out.as_chunks_mut::<4>().0.iter_mut().zip(data) {
                px.copy_from_slice(&[255, 255, 255, a]);
            }
        }
        6 => {
            for (px, &l) in out.as_chunks_mut::<4>().0.iter_mut().zip(data) {
                px.copy_from_slice(&[l, l, l, 255]);
            }
        }
        7 => {
            for (px, s) in out.as_chunks_mut::<4>().0.iter_mut().zip(data.as_chunks::<2>().0) {
                let l = s[1];
                px.copy_from_slice(&[l, l, l, 255]);
            }
        }
        4 | 5 | 8 => {
            let block_bytes = if format == 4 { 8 } else { 16 };
            let bw = w.div_ceil(4);
            for (b, block) in data.chunks_exact(block_bytes).take(bw * h.div_ceil(4)).enumerate() {
                let pixels = match format {
                    4 => dxt1(block),
                    5 => dxt3(block),
                    _ => dxt5(block),
                };
                let (bx, by) = (b % bw * 4, b / bw * 4);
                for (i, p) in pixels.iter().enumerate() {
                    let (x, y) = (bx + i % 4, by + i / 4);
                    if x < w && y < h {
                        out[4 * (y * w + x)..4 * (y * w + x) + 4].copy_from_slice(p);
                    }
                }
            }
        }
        _ => unreachable!("level_size knows the format"),
    }
    Ok(out)
}

fn rgb565(c: u16) -> [u8; 3] {
    let r = (c >> 11 & 0x1F) as u32;
    let g = (c >> 5 & 0x3F) as u32;
    let b = (c & 0x1F) as u32;
    [(r * 255 / 31) as u8, (g * 255 / 63) as u8, (b * 255 / 31) as u8]
}

/// The four colours of a DXT colour block, and whether the 1-bit alpha mode applies.
fn palette(block: &[u8], allow_alpha: bool) -> ([[u8; 4]; 4], bool) {
    let c0 = u16::from_le_bytes([block[0], block[1]]);
    let c1 = u16::from_le_bytes([block[2], block[3]]);
    let (a, b) = (rgb565(c0), rgb565(c1));
    let mix = |wa: u32, wb: u32, d: u32| -> [u8; 4] {
        let f = |i: usize| ((u32::from(a[i]) * wa + u32::from(b[i]) * wb) / d) as u8;
        [f(0), f(1), f(2), 255]
    };
    let punch = allow_alpha && c0 <= c1;
    let p = if punch {
        [
            [a[0], a[1], a[2], 255],
            [b[0], b[1], b[2], 255],
            mix(1, 1, 2),
            [0, 0, 0, 0],
        ]
    } else {
        [
            [a[0], a[1], a[2], 255],
            [b[0], b[1], b[2], 255],
            mix(2, 1, 3),
            mix(1, 2, 3),
        ]
    };
    (p, punch)
}

fn colours(block: &[u8], allow_alpha: bool) -> [[u8; 4]; 16] {
    let (p, _) = palette(block, allow_alpha);
    let bits = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    std::array::from_fn(|i| p[(bits >> (2 * i) & 3) as usize])
}

fn dxt1(block: &[u8]) -> [[u8; 4]; 16] {
    colours(block, true)
}

fn dxt3(block: &[u8]) -> [[u8; 4]; 16] {
    let mut px = colours(&block[8..], false);
    let alpha = u64::from_le_bytes(block[..8].try_into().unwrap());
    for (i, p) in px.iter_mut().enumerate() {
        p[3] = (alpha >> (4 * i) & 0xF) as u8 * 17;
    }
    px
}

fn dxt5(block: &[u8]) -> [[u8; 4]; 16] {
    let mut px = colours(&block[8..], false);
    let (a0, a1) = (u32::from(block[0]), u32::from(block[1]));
    let table: [u8; 8] = if a0 > a1 {
        std::array::from_fn(|i| match i {
            0 => a0 as u8,
            1 => a1 as u8,
            k => ((a0 * (8 - k as u32) + a1 * (k as u32 - 1)) / 7) as u8,
        })
    } else {
        std::array::from_fn(|i| match i {
            0 => a0 as u8,
            1 => a1 as u8,
            6 => 0,
            7 => 255,
            k => ((a0 * (6 - k as u32) + a1 * (k as u32 - 1)) / 5) as u8,
        })
    };
    let mut bits = 0u64;
    for (i, &b) in block[2..8].iter().enumerate() {
        bits |= u64::from(b) << (8 * i);
    }
    for (i, p) in px.iter_mut().enumerate() {
        p[3] = table[(bits >> (3 * i) & 7) as usize];
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chains_halve_to_one() {
        assert_eq!(mip_chain(8, 2, 9), [(8, 2), (4, 1), (2, 1), (1, 1)]);
        assert_eq!(mip_chain(6, 6, 3), [(6, 6)]);
    }

    #[test]
    fn decodes_dxt1_with_punch_through_alpha() {
        // c0 = black, c1 = white, so c0 <= c1 and index 3 is transparent.
        let block = [0x00, 0x00, 0xFF, 0xFF, 0b1110_0100, 0, 0, 0];
        let px = decode(4, 4, 4, &block).unwrap();
        assert_eq!(&px[0..4], &[0, 0, 0, 255]);
        assert_eq!(&px[4..8], &[255, 255, 255, 255]);
        assert_eq!(&px[12..16], &[0, 0, 0, 0]);
    }

    #[test]
    fn decodes_bgra() {
        let px = decode(1, 1, 1, &[1, 2, 3, 4]).unwrap();
        assert_eq!(px, [3, 2, 1, 4]);
    }
}
