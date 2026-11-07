//! The game's own object thumbnails, from the seed caches each pack ships in
//! `TSData/Res/UserData/Thumbnails/`. See `docs/research/r5-previews.md#thumbnails`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use plumb_core::TypeId;
use plumb_core::hash::crc32_mpeg2;
use plumb_core::install::find_uc_packs;
use plumb_db::{GroupQuery, Index, KeyQuery};
use plumb_resources::Objd;
use plumb_resources::str::StrTable;

use crate::cache::At;
use crate::workspace::{BadRequest, parse_key};

/// Object thumbnails: 128×128 JPEGs, with an `ALFA` segment for the alpha mask.
const OBJECT_THUMBNAIL: TypeId = TypeId(0xAC29_50C1);

/// Where each seed object thumbnail is; the newest pack's copy wins.
#[derive(Default)]
pub struct Seeds {
    /// By (instance, resource), the resource being the object's group.
    by_key: HashMap<(u32, u32), (PathBuf, usize)>,
    /// The thumbnails with no resource word, by instance: the base game's and University's
    /// caches are of an index version without one. The instance hashes the group already.
    by_instance: HashMap<u32, (PathBuf, usize)>,
}

impl Seeds {
    fn get(&self, instance: u32, group: u32) -> Option<&(PathBuf, usize)> {
        self.by_key
            .get(&(instance, group))
            .or_else(|| self.by_instance.get(&instance))
    }
}

/// The seed thumbnails of every installed pack, applied in load order.
fn scan(game_dir: &Path) -> Seeds {
    let mut out = Seeds::default();
    for pack in find_uc_packs(game_dir) {
        let path = pack.data_dir.join("Res/UserData/Thumbnails/ObjectThumbnails.package");
        let Ok(package) = crate::budget::open(&path) else {
            continue;
        };
        for (i, e) in package.entries.iter().enumerate() {
            if e.key.type_id != OBJECT_THUMBNAIL {
                continue;
            }
            let at = (path.clone(), i);
            if e.key.resource == 0 {
                out.by_instance.insert(e.key.instance, at);
            } else {
                out.by_key.insert((e.key.instance, e.key.resource), at);
            }
        }
    }
    out
}

/// A thumbnail as a PNG with its alpha mask applied, if it has a mask.
pub fn with_alpha(jpeg: &[u8]) -> Result<Option<Vec<u8>>> {
    let mut decoder = jpeg_decoder::Decoder::new(jpeg);
    let pixels = decoder.decode()?;
    let Some(info) = decoder.info() else {
        return Ok(None);
    };
    let (w, h) = (usize::from(info.width), usize::from(info.height));
    let Some(mask) = plumb_resources::thumbnail::alpha_mask(jpeg, w, h) else {
        return Ok(None);
    };
    let rgb: Vec<u8> = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => pixels,
        jpeg_decoder::PixelFormat::L8 => pixels.iter().flat_map(|&l| [l, l, l]).collect(),
        _ => return Ok(None),
    };
    if rgb.len() != w * h * 3 {
        return Ok(None);
    }
    let rgba: Vec<u8> = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .zip(&mask)
        .flat_map(|(&[r, g, b], &a)| [r, g, b, a])
        .collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, u32::from(info.width), u32::from(info.height));
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&rgba)?;
    Ok(Some(out))
}

/// The game's thumbnail of the object whose OBJD is `key`, as a JPEG, if a pack ships one. The
/// key comes from the OBJD's group and its default model name (STR# 0x85 entry 1). An object
/// replacing another of the same GUID, as `Res/Overrides` objects do from another group, falls
/// back to the thumbnails of the other copies.
pub fn object(index: &Index, game_dir: &Path, seeds: &At<Seeds>, key: &str) -> Result<Option<Vec<u8>>> {
    let query = parse_key(key)?;
    if query.type_id != TypeId::OBJD {
        bail!(BadRequest(format!("{query} is not an object definition")));
    }
    let seeds = seeds.get(|| Ok(scan(game_dir)))?;
    let mut found = seed_of(index, &seeds, &query)?;
    if found.is_none()
        && let Some(winner) = index.winner_of(&query)?
        && let Ok(objd) = Objd::parse(&crate::budget::contents(index, &winner)?)
    {
        for other in index.objects_with_guid(objd.guid())? {
            if other != query
                && let Some(at) = seed_of(index, &seeds, &other)?
            {
                found = Some(at);
                break;
            }
        }
    }
    let Some((path, idx)) = found else {
        return Ok(None);
    };
    let package = crate::budget::open(&path)?;
    let Some(entry) = package.entries.get(idx) else {
        return Ok(None);
    };
    Ok(Some(package.read(entry)?.into_owned()))
}

/// Where the seed thumbnail keyed by the OBJD `query`'s group and model name is.
fn seed_of(index: &Index, seeds: &Seeds, query: &KeyQuery) -> Result<Option<(PathBuf, usize)>> {
    let GroupQuery::Group(group) = query.group else {
        return Ok(None);
    };
    let names = KeyQuery {
        type_id: TypeId::STR,
        group: query.group.clone(),
        instance: 0x85,
        resource: None,
    };
    let Some(winner) = index.winner_of(&names)? else {
        return Ok(None);
    };
    let Ok(table) = StrTable::parse(&crate::budget::contents(index, &winner)?) else {
        return Ok(None);
    };
    let english: Vec<_> = table.language(1).collect();
    let entries = if english.is_empty() {
        table.entries.iter().collect()
    } else {
        english
    };
    let Some(model) = entries.get(1).map(|e| e.value.clone()) else {
        return Ok(None);
    };
    let mut input = group.to_string().into_bytes();
    input.extend_from_slice(&model);
    let instance = crc32_mpeg2(&input.to_ascii_lowercase());
    Ok(seeds.get(instance, group).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_without_a_resource_word_match_by_instance() {
        let mut seeds = Seeds::default();
        seeds.by_key.insert((1, 0x7F00_0001), (PathBuf::from("sp9"), 0));
        seeds.by_instance.insert(2, (PathBuf::from("base"), 5));
        assert_eq!(seeds.get(1, 0x7F00_0001).map(|s| s.1), Some(0));
        assert_eq!(seeds.get(1, 0x7F00_0002), None);
        assert_eq!(seeds.get(2, 0x7F00_0003).map(|s| s.1), Some(5));
    }
}
