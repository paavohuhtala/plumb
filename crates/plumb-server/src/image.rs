//! Textures as images for previews: a TXTR's mip levels decoded to PNG, with the large levels
//! read from the LIFOs it names. See `docs/formats/txtr.md`.

use anyhow::{Context as _, Result, bail};
use plumb_api as api;
use plumb_core::TypeId;
use plumb_core::hash::{crc24, crc32_mpeg2};
use plumb_db::{GroupQuery, Index, KeyQuery};
use plumb_resources::txmt::Txmt;
use plumb_resources::txtr::{self, Level, Lifo, Txtr};

use crate::workspace::{BadRequest, bytes, parse_key};

const LIFO: TypeId = TypeId(0xED53_4136);
const TXTR: TypeId = TypeId(0x1C4A_276C);
/// The group most scenegraph resources are in.
const SCENEGRAPH: u32 = 0x1C05_32FA;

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

/// The LIFO a texture names.
fn lifo(index: &Index, texture: &KeyQuery, name: &str) -> Result<Lifo> {
    match find_named(index, LIFO, &texture.group, name, |d| {
        Lifo::parse(d).ok().map(|l| l.name)
    })? {
        Some((_, data)) => Lifo::parse(&data).with_context(|| format!("reading {name}")),
        None => bail!("{texture} names {name}, which isn't loaded"),
    }
}

/// The winning scenegraph resource of type `type_id` named `name`, with its contents. Its
/// instance is the CRC-24 of the lower-cased name, with or without the high byte `0xFF`, and its
/// resource word the name's CRC-32/MPEG-2; the copies there are matched by the name `name_of`
/// finds in them, in `near` and then in the shared scenegraph group.
pub(crate) fn find_named(
    index: &Index,
    type_id: TypeId,
    near: &GroupQuery,
    name: &str,
    name_of: impl Fn(&[u8]) -> Option<String>,
) -> Result<Option<(KeyQuery, Vec<u8>)>> {
    let lower = name.trim().to_ascii_lowercase().into_bytes();
    let (hash, resource) = (crc24(&lower), crc32_mpeg2(&lower));
    let mut groups = vec![near.clone()];
    if *near != GroupQuery::Group(SCENEGRAPH) {
        groups.push(GroupQuery::Group(SCENEGRAPH));
    }
    for (group, instance) in groups
        .into_iter()
        .flat_map(|g| [(g.clone(), hash | 0xFF00_0000), (g, hash)])
    {
        let key = KeyQuery {
            type_id,
            group,
            instance,
            resource: Some(resource),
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
            let data = package.read(entry)?.into_owned();
            if name_of(&data).is_some_and(|n| n.eq_ignore_ascii_case(name)) {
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
    if query.type_id != TypeId(0x4959_6978) {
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
