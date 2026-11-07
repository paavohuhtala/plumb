//! Floor and wall patterns: what Build mode offers, found through the effective view. A pattern
//! is defined by a line block of `Res/Catalog/Scripts/floorPatterns.txt` or `wallPatterns.txt` in
//! a pack, or by an XOBJ property set (`0xCCA8E925`) in a catalog bundle or a mod, with `type`
//! floor or wall. Its `material` names a TXMT (`<material>_txmt`), whose
//! `stdMatBaseTextureName` names the TXTR the game draws, flat. See
//! `docs/research/r5-previews.md#floors-and-walls-in-the-data`.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use plumb_api as api;
use plumb_core::hash::{crc24, crc32_mpeg2};
use plumb_core::install::find_uc_packs;
use plumb_core::{Package, SCENEGRAPH_GROUP, TypeId};
use plumb_db::{GroupQuery, Index, KeyQuery, Layer, Role, known_mod_of};
use plumb_resources::cpf::Cpf;
use plumb_resources::txmt::Txmt;

use crate::http::{Args, Failure, Shared, blocking};
use crate::mcp::{Http, Tool, tool};
use crate::workspace::Workspace;

/// A pattern property set.
const XOBJ: TypeId = TypeId(0xCCA8_E925);

const KINDS: [api::PatternKind; 2] = [api::PatternKind::Floor, api::PatternKind::Wall];

fn word(kind: api::PatternKind) -> &'static str {
    kind.as_str()
}

/// One block of a pattern script.
#[derive(Debug, Default, PartialEq)]
struct Script {
    name: String,
    material: String,
    subsort: String,
    surface: String,
    not_in_catalog: bool,
    deprecated: bool,
}

/// The pattern blocks of a script. `kind` is the word that starts one (`floorPattern`); the
/// `#` lines are comments, including the `#catalogTextIndex` ones.
fn parse_script(text: &str, kind: &str) -> Vec<Script> {
    let mut out: Vec<Script> = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let value = rest.trim().trim_matches('"').to_owned();
        if word.eq_ignore_ascii_case(&format!("{kind}Pattern")) {
            out.push(Script {
                name: value,
                ..Script::default()
            });
            continue;
        }
        let Some(current) = out.last_mut() else {
            continue;
        };
        match word.to_ascii_lowercase().as_str() {
            "material" => current.material = value,
            "subsort" => current.subsort = value,
            "surfacetype" => current.surface = value,
            "notincatalog" => current.not_in_catalog = true,
            "deprecated" => current.deprecated = true,
            _ => {}
        }
    }
    out
}

/// Every pattern, and where the game's seed thumbnail of each is.
#[derive(Default)]
pub struct Patterns {
    pub items: Vec<api::PatternSummary>,
    /// By pattern URI: the seed cache package and the entry in it.
    seeds: HashMap<String, (PathBuf, usize)>,
}

/// Build mode thumbnails by (type, instance, resource); a cache of index version 7.1, the base
/// game's and University's, has no resource word and is matched by instance alone.
#[derive(Default)]
struct Seeds {
    by_key: HashMap<(u32, u32, u32), (PathBuf, usize)>,
    by_instance: HashMap<(u32, u32), (PathBuf, usize)>,
}

impl Seeds {
    /// The seed of a pattern: its thumbnail's instance is the CRC-32/MPEG-2 and its resource the
    /// CRC-24 of the lower case XOBJ GUID in 8 hex digits, or of the script's pattern name.
    fn of(&self, p: &api::PatternSummary) -> Option<&(PathBuf, usize)> {
        let kind = match p.kind {
            api::PatternKind::Floor => 0x8C31_1262,
            api::PatternKind::Wall => 0x8C31_125E,
        };
        let names = p.guid.map(|g| format!("{g:08x}")).into_iter().chain(p.pattern.clone());
        names.into_iter().find_map(|name| {
            let name = name.to_ascii_lowercase();
            let (instance, resource) = (crc32_mpeg2(name.as_bytes()), crc24(name.as_bytes()));
            self.by_key
                .get(&(kind, instance, resource))
                .or_else(|| self.by_instance.get(&(kind, instance)))
        })
    }
}

/// The seed thumbnails of every installed pack, applied in load order.
fn scan_seeds(game_dir: &Path) -> Seeds {
    let mut out = Seeds::default();
    for pack in find_uc_packs(game_dir) {
        let path = pack
            .data_dir
            .join("Res/UserData/Thumbnails/BuildModeThumbnails.package");
        let Ok(package) = crate::budget::open(&path) else {
            continue;
        };
        for (i, e) in package.entries.iter().enumerate() {
            let k = e.key;
            if k.type_id.0 != 0x8C31_1262 && k.type_id.0 != 0x8C31_125E {
                continue;
            }
            let at = (path.clone(), i);
            if k.resource == 0 {
                out.by_instance.insert((k.type_id.0, k.instance), at);
            } else {
                out.by_key.insert((k.type_id.0, k.instance, k.resource), at);
            }
        }
    }
    out
}

/// What a material leads to.
#[derive(Debug, Clone, Default)]
struct Resolved {
    material_key: Option<String>,
    texture_key: Option<String>,
    texture_name: Option<String>,
    scale: Option<(f32, f32)>,
}

/// The key of the winning live copy of the scenegraph resource named `name`, without reading it.
fn lookup(index: &Index, type_id: TypeId, near: &GroupQuery, name: &str) -> Result<Option<KeyQuery>> {
    use plumb_core::hash::NameGroup;
    let named = plumb_core::hash::scenegraph_key(name);
    let group = match named.group {
        NameGroup::Context => near.clone(),
        NameGroup::Group(g) => GroupQuery::Group(g),
    };
    let key = KeyQuery {
        type_id,
        group,
        instance: named.instance,
        resource: Some(named.resource),
    };
    let mut copies: Vec<_> = index
        .copies(&key)?
        .into_iter()
        .filter(|c| c.role == Role::Live && c.hash.is_some())
        .collect();
    copies.sort_by_key(|c| (c.layer != Layer::User, std::cmp::Reverse(c.position), c.idx));
    Ok(copies.first().map(|c| KeyQuery {
        resource: Some(c.resource),
        ..key
    }))
}

/// A material's TXMT, its base texture and its floor scale, by the material's name.
fn resolve(index: &Index, material: &str) -> Result<Resolved> {
    let near = GroupQuery::Group(SCENEGRAPH_GROUP);
    let name = format!("{material}_txmt");
    let Some((key, data)) = crate::image::find_named(index, TypeId::TXMT, &near, &name, |d| {
        Txmt::parse(d).ok().map(|m| m.name)
    })?
    else {
        return Ok(Resolved::default());
    };
    let mut out = Resolved {
        material_key: Some(key.to_string()),
        ..Resolved::default()
    };
    let Ok(txmt) = Txmt::parse(&data) else {
        return Ok(out);
    };
    let scale = |name: &str| txmt.property(name).and_then(|v| v.trim().parse::<f32>().ok());
    if let (Some(u), Some(v)) = (scale("floorMaterialScaleU"), scale("floorMaterialScaleV")) {
        out.scale = Some((u, v));
    }
    let base = txmt
        .property("stdMatBaseTextureName")
        .map(str::trim)
        .filter(|v| !v.is_empty());
    if let Some(value) = base {
        // A reference may carry a group: `##0x1c050000!name`.
        let (group, bare) = match value.strip_prefix("##0x").and_then(|v| v.split_once('!')) {
            Some((g, n)) => (u32::from_str_radix(g, 16).ok().map(GroupQuery::Group), n),
            None => (None, value),
        };
        let texture = format!("{bare}_txtr");
        let near = group.unwrap_or_else(|| key.group.clone());
        out.texture_key = lookup(index, TypeId::TXTR, &near, &texture)?.map(|k| k.to_string());
        out.texture_name = Some(texture);
    }
    Ok(out)
}

fn yes(cpf: &Cpf, name: &str, default: bool) -> bool {
    cpf.get_u32(name).map_or(default, |v| v != 0)
}

/// Every floor and wall pattern the game and installed mods define, with its material resolved,
/// by name.
pub fn read(index: &Index, game_dir: &Path) -> Result<Patterns> {
    let rows: HashMap<String, plumb_db::PackageRow> =
        index.packages()?.into_iter().map(|r| (r.path.clone(), r)).collect();
    let mut items: Vec<api::PatternSummary> = Vec::new();

    let mut packages: HashMap<String, Package> = HashMap::new();
    for c in index.live_of_type(XOBJ)? {
        if !packages.contains_key(&c.path) {
            let Ok(p) = crate::budget::open(Path::new(&c.path)) else {
                continue;
            };
            packages.insert(c.path.clone(), p);
        }
        let package = &packages[&c.path];
        let Some(entry) = package.entries.get(c.idx) else {
            continue;
        };
        let Ok(data) = package.read(entry) else { continue };
        let Ok(cpf) = Cpf::parse(&data) else { continue };
        let kind = match cpf.get_text("type").as_deref() {
            Some("floor") => api::PatternKind::Floor,
            Some("wall") => api::PatternKind::Wall,
            _ => continue,
        };
        let material = cpf.get_text("material").unwrap_or_default();
        let guid = cpf.get_u32("guid");
        let resource = index.key_of(XOBJ, c.scope, c.instance, c.resource)?.to_string();
        let row = rows.get(&c.path);
        let name = cpf
            .get_text("name")
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| material.clone());
        let deprecated = yes(&cpf, "deprecated", false);
        items.push(api::PatternSummary {
            uri: match guid {
                Some(g) => format!("plumb:pattern/{}/{g:08X}", word(kind)),
                None => format!("plumb:pattern/{}/{}", word(kind), material),
            },
            kind,
            source: api::PatternSource::Xobj,
            name,
            description: cpf.get_text("description").filter(|d| !d.trim().is_empty()),
            pattern: None,
            guid,
            price: cpf.get_u32("cost"),
            subsort: cpf.get_text("subsort").unwrap_or_default(),
            surface: cpf.get_text("surfacetype").unwrap_or_default(),
            listed: yes(&cpf, "showincatalog", true) && !deprecated,
            deprecated,
            material,
            material_key: None,
            texture_key: None,
            texture_name: None,
            scale_u: 1.0,
            scale_v: 1.0,
            thumbnail: false,
            resource: Some(resource),
            pack: row.map_or_else(String::new, |r| r.pack.clone()),
            layer: crate::workspace::layer(c.layer),
            rel: row.map_or_else(String::new, |r| r.rel.clone()),
            provenance: row
                .and_then(|r| r.provenance)
                .filter(|p| *p != plumb_db::Provenance::Maxis)
                .map(crate::game_mods::provenance),
            mod_name: row.and_then(|r| known_mod_of(&r.evidence)).map(|m| m.name.to_owned()),
        });
    }

    // A script's pattern is the XOBJ's when both name the same material; the script then gives
    // the XOBJ the name the game's caches know it by. Of a name a later pack defines again, the
    // later pack's block counts.
    let mut by_material: HashMap<(api::PatternKind, String), usize> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        by_material
            .entry((item.kind, item.material.to_lowercase()))
            .or_insert(i);
    }
    let mut scripts: Vec<(api::PatternKind, String, String, Script)> = Vec::new();
    for pack in find_uc_packs(game_dir) {
        for kind in KINDS {
            let file = format!("{}Patterns.txt", word(kind));
            let rel = format!("Res/Catalog/Scripts/{file}");
            let Ok(text) = std::fs::read(pack.data_dir.join(&rel)) else {
                continue;
            };
            let text = String::from_utf8_lossy(&text);
            for script in parse_script(&text, word(kind)) {
                scripts.push((kind, pack.pack.code.to_owned(), rel.clone(), script));
            }
        }
    }
    let mut last: HashMap<(api::PatternKind, String), usize> = HashMap::new();
    for (i, (kind, _, _, s)) in scripts.iter().enumerate() {
        last.insert((*kind, s.name.to_lowercase()), i);
    }
    for (i, (kind, pack, rel, s)) in scripts.into_iter().enumerate() {
        if last.get(&(kind, s.name.to_lowercase())) != Some(&i) || s.material.is_empty() {
            continue;
        }
        if let Some(&at) = by_material.get(&(kind, s.material.to_lowercase())) {
            items[at].pattern.get_or_insert(s.name);
            continue;
        }
        items.push(api::PatternSummary {
            uri: format!("plumb:pattern/{}/{}", word(kind), s.name),
            kind,
            source: api::PatternSource::Script,
            name: s.name.clone(),
            description: None,
            pattern: Some(s.name),
            guid: None,
            price: None,
            subsort: s.subsort,
            surface: s.surface,
            listed: !s.not_in_catalog && !s.deprecated,
            deprecated: s.deprecated,
            material: s.material,
            material_key: None,
            texture_key: None,
            texture_name: None,
            scale_u: 1.0,
            scale_v: 1.0,
            thumbnail: false,
            resource: None,
            pack,
            layer: api::Layer::Game,
            rel,
            provenance: None,
            mod_name: None,
        });
    }

    let mut resolved: HashMap<String, Resolved> = HashMap::new();
    for item in &mut items {
        let key = item.material.to_lowercase();
        if !resolved.contains_key(&key) {
            resolved.insert(key.clone(), resolve(index, &item.material)?);
        }
        let r = &resolved[&key];
        item.material_key = r.material_key.clone();
        item.texture_key = r.texture_key.clone();
        item.texture_name = r.texture_name.clone();
        if item.kind == api::PatternKind::Floor
            && let Some((u, v)) = r.scale
        {
            (item.scale_u, item.scale_v) = (u, v);
        }
    }
    items.sort_by(|a, b| {
        (a.kind as u8, a.name.to_lowercase(), &a.uri).cmp(&(b.kind as u8, b.name.to_lowercase(), &b.uri))
    });
    let found = scan_seeds(game_dir);
    let mut seeds = HashMap::new();
    for item in &mut items {
        if let Some(at) = found.of(item) {
            item.thumbnail = true;
            seeds.insert(item.uri.clone(), at.clone());
        }
    }
    Ok(Patterns { items, seeds })
}

/// Whether `needle` (lowercased) is in the pattern's name, pattern name, material or GUID.
fn matches(p: &api::PatternSummary, needle: &str) -> bool {
    let guid = p.guid.map(|g| format!("0x{g:08x}")).unwrap_or_default();
    [p.name.as_str(), p.pattern.as_deref().unwrap_or(""), &p.material, &guid]
        .iter()
        .any(|s| s.to_lowercase().contains(needle))
}

/// The patterns `request` asks for.
pub fn list(all: &[api::PatternSummary], request: &api::PatternsRequest) -> api::Page<api::PatternSummary> {
    let needle = request.text.trim().to_lowercase();
    let subsort = request.subsort.as_deref().map(str::to_lowercase);
    let found: Vec<&api::PatternSummary> = all
        .iter()
        .filter(|p| request.kind.is_none_or(|k| k == p.kind))
        .filter(|p| request.hidden || p.listed)
        .filter(|p| subsort.as_ref().is_none_or(|s| p.subsort.to_lowercase() == *s))
        .filter(|p| needle.is_empty() || matches(p, &needle))
        .collect();
    let offset = request.offset as usize;
    api::Page {
        total: found.len() as u32,
        offset: request.offset,
        items: found
            .into_iter()
            .skip(offset)
            .take(request.limit.as_usize())
            .cloned()
            .collect(),
    }
}

/// A page of patterns as text.
pub fn text(page: &api::Page<api::PatternSummary>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{} patterns, from {}", page.total, page.offset);
    for p in &page.items {
        let mut flags = Vec::new();
        if p.deprecated {
            flags.push("deprecated");
        } else if !p.listed {
            flags.push("hidden");
        }
        let flags = if flags.is_empty() {
            String::new()
        } else {
            format!(" ({})", flags.join(", "))
        };
        let _ = writeln!(
            out,
            "{} {} {}{flags}\n    {} / {}  material {} -> {}",
            p.uri,
            p.subsort,
            p.name,
            p.pack,
            p.mod_name.as_deref().unwrap_or(&p.rel),
            p.material_key.as_deref().unwrap_or(&p.material),
            p.texture_key
                .as_deref()
                .or(p.texture_name.as_deref())
                .unwrap_or("no texture"),
        );
        if p.kind == api::PatternKind::Floor && (p.scale_u != 1.0 || p.scale_v != 1.0) {
            let _ = writeln!(out, "    scale {} x {}", p.scale_u, p.scale_v);
        }
    }
    out
}

/// Every pattern, read once per index update.
pub fn all(ws: &Workspace) -> Result<Arc<Patterns>> {
    ws.patterns.get_or_try_init(ws.generation(), || {
        ws.with_index(|index| read(index, &ws.setup.game_dir))
    })
}

pub(crate) fn tools() -> Vec<Tool> {
    vec![tool(
        "patterns",
        Http::Query,
        "The floor and wall patterns Build mode offers, from the pattern scripts and XOBJ property sets of the game and installed mods, with each one's subsort, surface type, material, the texture the material draws, floor scale and the package it comes from. Deprecated and hidden ones only with hidden. Same as `plumb resource patterns`.",
        |ws, a: api::PatternsRequest| Ok(text(&list(&all(ws)?.items, &a))),
    )]
}

pub(crate) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/patterns", get(patterns))
        .route("/api/pattern/thumbnail", get(thumbnail))
        .route("/api/record", get(record_route))
}

async fn patterns(
    State(state): State<Shared>,
    Args(q): Args<api::PatternsRequest>,
) -> Result<Json<api::Page<api::PatternSummary>>, Failure> {
    let page = blocking(&state, move |ws| Ok(list(&all(ws)?.items, &q))).await?;
    Ok(Json(page))
}

#[derive(serde::Deserialize)]
struct RecordQuery {
    key: String,
    /// A copy's content hash, to read it instead of the winning copy.
    copy: Option<String>,
}

/// A catalog record as a table, with the pattern it defines.
pub fn record(index: &Index, all: &Patterns, key: &str, copy: Option<&str>) -> Result<api::CatalogRecord> {
    let query = crate::workspace::parse_key(key)?;
    let data = crate::workspace::bytes(index, key, copy)?;
    let cpf = Cpf::parse(&data)?;
    let key = query.to_string();
    Ok(api::CatalogRecord {
        pattern: all
            .items
            .iter()
            .find(|p| copy.is_none() && p.resource.as_deref() == Some(&key))
            .cloned(),
        properties: cpf
            .properties()
            .into_iter()
            .map(|(name, kind, value)| api::RecordProperty {
                name,
                kind: kind.to_owned(),
                value,
            })
            .collect(),
        key,
    })
}

async fn record_route(
    State(state): State<Shared>,
    Query(q): Query<RecordQuery>,
) -> Result<Json<api::CatalogRecord>, Failure> {
    let found = blocking(&state, move |ws| {
        let all = all(ws)?;
        ws.with_index(|index| record(index, &all, &q.key, q.copy.as_deref()))
    })
    .await?;
    Ok(Json(found))
}

#[derive(serde::Deserialize)]
struct ThumbnailQuery {
    uri: String,
}

/// The game's seed thumbnail of a pattern, or 404 when no pack ships one.
async fn thumbnail(State(state): State<Shared>, Query(q): Query<ThumbnailQuery>) -> Result<Response, Failure> {
    let found = blocking(&state, move |ws| {
        let all = all(ws)?;
        let Some((path, idx)) = all.seeds.get(&q.uri) else {
            return Ok(None);
        };
        let package = crate::budget::open(path)?;
        let Some(entry) = package.entries.get(*idx) else {
            return Ok(None);
        };
        let jpeg = package.read(entry)?.into_owned();
        Ok(Some(match crate::thumbnail::with_alpha(&jpeg) {
            Ok(Some(png)) => ("image/png", png),
            _ => ("image/jpeg", jpeg),
        }))
    })
    .await?;
    Ok(match found {
        Some((kind, image)) => ([(header::CONTENT_TYPE, kind)], image).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "message": "no thumbnail" })),
        )
            .into_response(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> api::PatternsRequest {
        serde_json::from_value(serde_json::json!({})).unwrap()
    }

    fn pattern(kind: api::PatternKind, name: &str, subsort: &str, listed: bool) -> api::PatternSummary {
        api::PatternSummary {
            uri: format!("plumb:pattern/{}/{name}", word(kind)),
            kind,
            source: api::PatternSource::Script,
            name: name.to_owned(),
            description: None,
            pattern: None,
            guid: None,
            price: None,
            subsort: subsort.to_owned(),
            surface: String::new(),
            listed,
            deprecated: false,
            material: format!("{name}_material"),
            material_key: None,
            texture_key: None,
            texture_name: None,
            scale_u: 1.0,
            scale_v: 1.0,
            thumbnail: false,
            resource: None,
            pack: "Base".to_owned(),
            layer: api::Layer::Game,
            rel: String::new(),
            provenance: None,
            mod_name: None,
        }
    }

    #[test]
    fn reads_the_blocks_of_a_script() {
        let text = "# floorPatterns.txt\nversion 1\n\nfloorPattern \"noFloor\"\nnotInCatalog\n\n\
                    floorPattern \"Harvest\"\nmaterial \"floor_harvest\"\n#catalogTextIndex 4\n\
                    subsort \"carpet\"\nsurfaceType \"cpet\"\ndeprecated  # old\n";
        let blocks = parse_script(text, "floor");
        assert_eq!(blocks.len(), 2);
        assert!(blocks[0].not_in_catalog && blocks[0].material.is_empty());
        assert_eq!(
            blocks[1],
            Script {
                name: "Harvest".to_owned(),
                material: "floor_harvest".to_owned(),
                subsort: "carpet".to_owned(),
                surface: "cpet".to_owned(),
                not_in_catalog: false,
                deprecated: true,
            }
        );
        assert!(parse_script(text, "wall").is_empty());
    }

    #[test]
    fn filters_by_kind_subsort_text_and_whether_the_catalog_offers_them() {
        let all = vec![
            pattern(api::PatternKind::Floor, "Harvest Carpet", "carpet", true),
            pattern(api::PatternKind::Floor, "Slate", "tile", true),
            pattern(api::PatternKind::Floor, "Old Slate", "tile", false),
            pattern(api::PatternKind::Wall, "Olive", "paint", true),
        ];
        let names = |r: &api::PatternsRequest| list(&all, r).items.into_iter().map(|p| p.name).collect::<Vec<_>>();
        assert_eq!(names(&request()), ["Harvest Carpet", "Slate", "Olive"]);
        let floors = api::PatternsRequest {
            kind: Some(api::PatternKind::Floor),
            hidden: true,
            ..request()
        };
        assert_eq!(names(&floors), ["Harvest Carpet", "Slate", "Old Slate"]);
        let tiles = api::PatternsRequest {
            subsort: Some("TILE".to_owned()),
            ..request()
        };
        assert_eq!(names(&tiles), ["Slate"]);
        let text = api::PatternsRequest {
            text: "harvest_carpet".to_owned(),
            ..request()
        };
        assert!(names(&text).is_empty());
        let text = api::PatternsRequest {
            text: "CARPET_material".to_owned(),
            ..request()
        };
        assert_eq!(names(&text), ["Harvest Carpet"]);
        let page = list(&all, &api::PatternsRequest { offset: 1, ..request() });
        assert_eq!((page.total, page.items.len()), (3, 2));
    }
}
