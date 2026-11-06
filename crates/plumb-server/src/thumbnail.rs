//! The game's own object thumbnails, from the seed caches each pack ships in
//! `TSData/Res/UserData/Thumbnails/`. See `docs/research/r5-previews.md#thumbnails`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Result, bail};
use plumb_core::hash::crc32_mpeg2;
use plumb_core::{Package, TypeId};
use plumb_db::{GroupQuery, Index, KeyQuery};
use plumb_resources::str::StrTable;

use crate::workspace::{BadRequest, parse_key};

/// Object thumbnails: 128×128 JPEGs, with an `ALFA` segment for the alpha mask.
const OBJECT_THUMBNAIL: TypeId = TypeId(0xAC29_50C1);

/// Where each seed object thumbnail is, by (instance, resource); the newest pack's copy wins.
type Seeds = HashMap<(u32, u32), (PathBuf, usize)>;

fn seeds(game_dir: &Path) -> &'static Seeds {
    static SEEDS: OnceLock<Seeds> = OnceLock::new();
    SEEDS.get_or_init(|| {
        let mut packages: Vec<PathBuf> = std::fs::read_dir(game_dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|e| e.path().join("TSData/Res/UserData/Thumbnails/ObjectThumbnails.package"))
            .filter(|p| p.is_file())
            .collect();
        // Pack folders sort by name (Base, EP1, …, SP9); later packs replace earlier copies.
        packages.sort();
        let mut out = Seeds::new();
        for path in packages {
            let Ok(package) = Package::open_mapped(&path) else {
                continue;
            };
            for (i, e) in package.entries.iter().enumerate() {
                if e.key.type_id == OBJECT_THUMBNAIL {
                    out.insert((e.key.instance, e.key.resource), (path.clone(), i));
                }
            }
        }
        out
    })
}

/// The game's thumbnail of the object whose OBJD is `key`, as a JPEG, if a pack ships one. The
/// key comes from the OBJD's group and its default model name (STR# 0x85 entry 1).
pub fn object(index: &Index, game_dir: &Path, key: &str) -> Result<Option<Vec<u8>>> {
    let query = parse_key(key)?;
    if query.type_id != TypeId::OBJD {
        bail!(BadRequest(format!("{query} is not an object definition")));
    }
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
    let Ok(table) = StrTable::parse(&index.contents(&winner)?) else {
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
    let Some((path, idx)) = seeds(game_dir).get(&(instance, group)) else {
        return Ok(None);
    };
    let package = Package::open_mapped(path)?;
    Ok(Some(package.read(&package.entries[*idx])?.into_owned()))
}
