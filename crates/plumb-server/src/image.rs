//! Textures as images for previews: a TXTR's mip levels decoded to PNG, with the large levels
//! read from the LIFOs it names. See `docs/formats/txtr.md`.

use anyhow::{Context as _, Result, bail};
use plumb_api as api;
use plumb_core::TypeId;
use plumb_core::hash::NameGroup;
use plumb_db::{GroupQuery, Index, KeyQuery};
use plumb_resources::txmt::Txmt;
use plumb_resources::txtr::{self, Level, Lifo, Txtr};

use crate::workspace::{BadRequest, NotFound, bytes, parse_key};

const LIFO: TypeId = TypeId::LIFO;
const TXTR: TypeId = TypeId::TXTR;

fn texture(index: &Index, key: &str, copy: Option<&str>) -> Result<(KeyQuery, Txtr)> {
    let query = parse_key(key)?;
    if query.type_id != TXTR {
        bail!(BadRequest(format!("{query} is not a texture")));
    }
    let data = bytes(index, key, copy)?;
    let txtr = Txtr::parse(&data).with_context(|| format!("reading {query}"))?;
    Ok((query, txtr))
}

/// What a texture is: its size, pixel format and mip levels.
pub fn meta(index: &Index, key: &str, copy: Option<&str>) -> Result<api::Texture> {
    let (_, t) = texture(index, key, copy)?;
    Ok(api::Texture {
        name: t.name.clone(),
        width: t.width,
        height: t.height,
        format: txtr::format_name(t.format).to_owned(),
        alpha: txtr::has_alpha(t.format),
        images: t.textures.len() as u32,
        mips: t
            .levels()
            .into_iter()
            .map(|(width, height)| api::Size { width, height })
            .collect(),
    })
}

/// Mip level `mip` (0, the full size, by default) of a texture's first image, as PNG.
pub fn png(index: &Index, key: &str, copy: Option<&str>, mip: usize) -> Result<Vec<u8>> {
    Ok(render(
        index,
        key,
        copy,
        Options {
            mip,
            ..Options::default()
        },
    )?
    .bytes)
}

/// Which image of a texture to render, and how.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// The mip level, 0 the full size.
    pub mip: usize,
    /// The image of a cube map: +X, -X, +Y, -Y, +Z, -Z.
    pub face: usize,
    /// The stored DXT levels in a KTX container, every mip level, rather than one decoded PNG.
    pub ktx: bool,
    /// A height map as a tangent-space normal map.
    pub normal: bool,
}

/// An encoded image and its media type.
pub struct Rendered {
    pub kind: &'static str,
    pub bytes: Vec<u8>,
}

/// One image of a texture: a decoded PNG of one mip level (RGBA, V down as stored), that level
/// of a height map converted to a normal map, or with `ktx` all the levels as stored.
pub fn render(index: &Index, key: &str, copy: Option<&str>, o: Options) -> Result<Rendered> {
    let (query, t) = texture(index, key, copy)?;
    let Some(levels) = t.textures.get(o.face) else {
        bail!(BadRequest(format!(
            "{query} has {} images, none at {}",
            t.textures.len(),
            o.face
        )));
    };
    let sizes = t.levels();
    let level_data = |mip: usize| -> Result<Vec<u8>> {
        match levels.get(mip) {
            Some(Level::Inline(data)) => Ok(data.clone()),
            Some(Level::Lifo(name)) => Ok(lifo(index, &query, name)?.data),
            None => bail!(BadRequest(format!("{query} has no mip level {mip}"))),
        }
    };
    if o.ktx {
        let Some(internal) = ktx_format(t.format) else {
            bail!(BadRequest(format!("{query} isn't DXT, so it has no KTX form")));
        };
        let mut images = Vec::new();
        for mip in 0..sizes.len().min(levels.len()) {
            images.push(level_data(mip)?);
        }
        let (w, h) = sizes[0];
        return Ok(Rendered {
            kind: "image/ktx",
            bytes: ktx(internal, w, h, &images),
        });
    }
    let (Some(&(w, h)), true) = (sizes.get(o.mip), o.mip < levels.len()) else {
        bail!(BadRequest(format!("{query} has no mip level {}", o.mip)));
    };
    let pixels = level_data(o.mip)?;
    let rgba = txtr::decode(t.format, w, h, &pixels).with_context(|| format!("decoding {query}"))?;
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_depth(png::BitDepth::Eight);
    if o.normal {
        if !matches!(t.format, 6 | 7) {
            bail!(BadRequest(format!("{query} is no height map")));
        }
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()?
            .write_image_data(&normal_map(&rgba, w, h, t.bump_scale))?;
    } else {
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header()?.write_image_data(&rgba)?;
    }
    Ok(Rendered {
        kind: "image/png",
        bytes: out,
    })
}

/// The OpenGL internal format of a DXT texture, in the variants that keep the alpha: DXT1 with
/// its 1-bit alpha.
fn ktx_format(format: u32) -> Option<u32> {
    match format {
        4 => Some(0x83F1),
        5 => Some(0x83F2),
        8 => Some(0x83F3),
        _ => None,
    }
}

/// A KTX 1 container of compressed `levels`, the largest first.
fn ktx(internal_format: u32, width: u32, height: u32, levels: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![
        0xAB, b'K', b'T', b'X', b' ', b'1', b'1', 0xBB, b'\r', b'\n', 0x1A, b'\n',
    ];
    for word in [
        0x0403_0201, // endianness
        0,           // glType
        1,           // glTypeSize
        0,           // glFormat
        internal_format,
        0x1908, // glBaseInternalFormat, RGBA
        width,
        height,
        0, // depth
        0, // array elements
        1, // faces
        levels.len() as u32,
        0, // key/value bytes
    ] {
        out.extend_from_slice(&u32::to_le_bytes(word));
    }
    for level in levels {
        out.extend_from_slice(&(level.len() as u32).to_le_bytes());
        out.extend_from_slice(level);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    out
}

/// A tangent-space normal map from the luminance of RGBA rows: the slope of the height times the
/// texture's bump scale, along U and along V (down), with wrapping edges. The game builds its
/// own with Direct3D; this is the same construction (inferred).
fn normal_map(rgba: &[u8], w: u32, h: u32, scale: f32) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let height = |x: isize, y: isize| -> f32 {
        let x = x.rem_euclid(w as isize) as usize;
        let y = y.rem_euclid(h as isize) as usize;
        f32::from(rgba[4 * (y * w + x)]) / 255.0
    };
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h as isize {
        for x in 0..w as isize {
            let dx = (height(x + 1, y) - height(x - 1, y)) * 0.5 * scale;
            let dy = (height(x, y + 1) - height(x, y - 1)) * 0.5 * scale;
            let len = (dx * dx + dy * dy + 1.0).sqrt();
            for c in [-dx / len, -dy / len, 1.0 / len] {
                out.push(((c * 0.5 + 0.5) * 255.0).round() as u8);
            }
        }
    }
    out
}

/// The LIFO a texture names.
fn lifo(index: &Index, texture: &KeyQuery, name: &str) -> Result<Lifo> {
    match find_named(index, LIFO, &texture.group, name, |d| {
        Lifo::parse(d).ok().map(|l| l.name)
    })? {
        Some((_, data)) => Lifo::parse(&data).with_context(|| format!("reading {name}")),
        None => bail!(NotFound(format!("{texture} names {name}, which isn't loaded"))),
    }
}

/// The winning scenegraph resource of type `type_id` named `name`, with its contents, at the key
/// the game gives the name ([`plumb_core::hash::scenegraph_key`]); `near` is the group a `*!`
/// name means. Copies there are matched by the name `name_of` finds in them.
pub(crate) fn find_named(
    index: &Index,
    type_id: TypeId,
    near: &GroupQuery,
    name: &str,
    name_of: impl Fn(&[u8]) -> Option<String>,
) -> Result<Option<(KeyQuery, Vec<u8>)>> {
    let named = plumb_core::hash::scenegraph_key(name);
    let groups = match named.group {
        NameGroup::Context => vec![near.clone()],
        NameGroup::Group(g) => vec![GroupQuery::Group(g)],
    };
    for group in groups {
        let key = KeyQuery {
            type_id,
            group,
            instance: named.instance,
            resource: Some(named.resource),
        };
        // The copy loaded last wins: user content over the game, then the latest position. One
        // whose contents couldn't be read never does.
        let mut copies: Vec<_> = index
            .copies(&key)?
            .into_iter()
            .filter(|c| c.role == plumb_db::Role::Live && c.hash.is_some())
            .collect();
        copies.sort_by_key(|c| (c.layer != plumb_db::Layer::User, std::cmp::Reverse(c.position), c.idx));
        for copy in copies {
            let package = index.package(&copy.path)?;
            let Some(entry) = package.entries.get(copy.idx as usize) else {
                continue;
            };
            let data = package.read(entry)?.into_owned();
            let bare = name.rsplit_once('!').map_or(name, |(_, rest)| rest);
            if name_of(&data).is_some_and(|n| n.eq_ignore_ascii_case(name) || n.eq_ignore_ascii_case(bare)) {
                let found = KeyQuery {
                    resource: Some(copy.resource),
                    ..key
                };
                return Ok(Some((found, data)));
            }
        }
    }
    Ok(None)
}

/// A material: its shader, parameters and the textures it samples, found by name.
pub fn material(index: &Index, key: &str, copy: Option<&str>) -> Result<api::Material> {
    let query = parse_key(key)?;
    if query.type_id != TypeId::TXMT {
        bail!(BadRequest(format!("{query} is not a material")));
    }
    let m = Txmt::parse(&bytes(index, key, copy)?).with_context(|| format!("reading {query}"))?;
    let mut textures = Vec::new();
    for (property, value) in &m.properties {
        if !property.to_ascii_lowercase().ends_with("texturename") || value.trim().is_empty() {
            continue;
        }
        // A reference may carry a group: `##0x1c050000!name`.
        let (group, base) = match value.strip_prefix("##0x").and_then(|v| v.split_once('!')) {
            Some((g, n)) => (u32::from_str_radix(g, 16).ok().map(GroupQuery::Group), n),
            None => (None, value.as_str()),
        };
        let name = format!("{base}_txtr");
        let near = group.unwrap_or_else(|| query.group.clone());
        let found = find_named(index, TXTR, &near, &name, |d| Txtr::parse(d).ok().map(|t| t.name))?;
        textures.push(api::MaterialTexture {
            property: property.clone(),
            name,
            key: found.map(|(k, _)| k.to_string()),
        });
    }
    Ok(api::Material {
        name: m.name,
        description: m.description,
        kind: m.kind,
        properties: m
            .properties
            .into_iter()
            .map(|(name, value)| api::MaterialProperty { name, value })
            .collect(),
        textures,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ktx_holds_every_level_as_stored() {
        let out = ktx(0x83F1, 8, 4, &[vec![1; 16], vec![2; 8]]);
        assert_eq!(&out[1..6], b"KTX 1");
        let word = |i: usize| u32::from_le_bytes(out[12 + 4 * i..16 + 4 * i].try_into().unwrap());
        assert_eq!(word(0), 0x0403_0201);
        assert_eq!((word(4), word(6), word(7), word(11)), (0x83F1, 8, 4, 2));
        // Header of 64 bytes, then each level behind its size.
        assert_eq!(u32::from_le_bytes(out[64..68].try_into().unwrap()), 16);
        assert_eq!(out.len(), 64 + 4 + 16 + 4 + 8);
        assert_eq!(ktx_format(4), Some(0x83F1));
        assert_eq!(ktx_format(1), None);
    }

    #[test]
    fn a_flat_height_map_is_a_straight_up_normal_map() {
        let rgba = [90, 90, 90, 255].repeat(16);
        let normals = normal_map(&rgba, 4, 4, 10.0);
        assert_eq!(&normals[..3], &[128, 128, 255]);
        // A ramp along U leans the normal toward -U.
        let ramp: Vec<u8> = (0..16).flat_map(|i| [(i % 4) as u8 * 20, 0, 0, 255]).collect();
        let leaning = normal_map(&ramp, 4, 4, 10.0);
        assert!(leaning[3 * 5] < 128 && leaning[3 * 5 + 1] == 128);
    }
}
