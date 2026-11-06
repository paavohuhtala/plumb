//! Textures as images for previews: a TXTR's mip levels decoded to PNG, with the large levels
//! read from the LIFOs it names. See `docs/formats/txtr.md`.

use anyhow::{Context as _, Result, bail};
use plumb_api as api;
use plumb_core::TypeId;
use plumb_core::hash::crc24;
use plumb_db::{GroupQuery, Index, KeyQuery};
use plumb_resources::txtr::{self, Level, Lifo, Txtr};

use crate::workspace::{BadRequest, bytes, parse_key};

const LIFO: TypeId = TypeId(0xED53_4136);
/// The group most scenegraph resources are in.
const SCENEGRAPH: u32 = 0x1C05_32FA;

fn texture(index: &Index, key: &str, copy: Option<&str>) -> Result<(KeyQuery, Txtr)> {
    let query = parse_key(key)?;
    if query.type_id != TypeId(0x1C4A_276C) {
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
    let (query, t) = texture(index, key, copy)?;
    let sizes = t.levels();
    let (Some(&(w, h)), Some(level)) = (sizes.get(mip), t.textures.first().and_then(|l| l.get(mip))) else {
        bail!(BadRequest(format!("{query} has no mip level {mip}")));
    };
    let pixels = match level {
        Level::Inline(data) => data.clone(),
        Level::Lifo(name) => lifo(index, &query, name)?.data,
    };
    let rgba = txtr::decode(t.format, w, h, &pixels).with_context(|| format!("decoding {query}"))?;
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&rgba)?;
    Ok(out)
}

/// The LIFO a texture names. Its instance is the CRC-24 of the lower-cased name, with or without
/// the high byte `0xFF`; the resource word is some other hash, so the copies with that instance
/// are read and matched by name, in the texture's group and then in the shared scenegraph group.
fn lifo(index: &Index, texture: &KeyQuery, name: &str) -> Result<Lifo> {
    let hash = crc24(&name.trim().to_ascii_lowercase().into_bytes());
    let mut groups = vec![texture.group.clone()];
    if texture.group != GroupQuery::Group(SCENEGRAPH) {
        groups.push(GroupQuery::Group(SCENEGRAPH));
    }
    for (group, instance) in groups
        .into_iter()
        .flat_map(|g| [(g.clone(), hash | 0xFF00_0000), (g, hash)])
    {
        let key = KeyQuery {
            type_id: LIFO,
            group,
            instance,
            resource: None,
        };
        // The copy loaded last wins: user content over the game, then the latest position.
        let mut copies: Vec<_> = index
            .copies(&key)?
            .into_iter()
            .filter(|c| c.role == plumb_db::Role::Live)
            .collect();
        copies.sort_by_key(|c| (c.layer != plumb_db::Layer::User, std::cmp::Reverse(c.position), c.idx));
        for copy in copies {
            let package = plumb_core::Package::open_mapped(&copy.path)?;
            let Some(entry) = package.entries.get(copy.idx as usize) else {
                continue;
            };
            if let Ok(lifo) = Lifo::parse(&package.read(entry)?)
                && lifo.name.eq_ignore_ascii_case(name)
            {
                return Ok(lifo);
            }
        }
    }
    bail!("{texture} names {name}, which isn't loaded")
}
